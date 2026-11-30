//! symphonia-based decoder producing interleaved f32 frames.
//! f32 holds 24-bit integer PCM exactly, so FLAC/ALAC/WAV up to 24-bit survive the trip bit-for-bit.
use super::{Source, SourceInfo};
use std::io::ErrorKind;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder as _, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

pub struct Decoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    pub rate: u32,
    pub channels: usize,
    pub duration: f64,
    pub info: SourceInfo,
    sbuf: Option<SampleBuffer<f32>>,
    first: Option<Vec<f32>>,
}

impl Decoder {
    pub fn open(source: Source) -> Result<Self, String> {
        let mut hint = Hint::new();
        let media: Box<dyn MediaSource> = match source {
            Source::File(path) => {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    hint.with_extension(ext);
                }
                Box::new(std::fs::File::open(&path).map_err(|e| format!("Can't open file: {e}"))?)
            }
            Source::Memory { data, ext } => {
                hint.with_extension(&ext);
                Box::new(std::io::Cursor::new(data))
            }
        };
        let mss = MediaSourceStream::new(media, Default::default());
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions { enable_gapless: true, ..Default::default() },
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("Unsupported or corrupt file: {e}"))?;
        let format = probed.format;
        let track =
            format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("No audio track found")?;
        let params = track.codec_params.clone();
        let track_id = track.id;
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| format!("No decoder for this codec: {e}"))?;
        let codec = symphonia::default::get_codecs()
            .get_codec(params.codec)
            .map(|d| d.short_name.to_string())
            .unwrap_or_default();
        let duration = match (params.n_frames, params.time_base) {
            (Some(n), Some(tb)) => {
                let t = tb.calc_time(n);
                t.seconds as f64 + t.frac
            }
            (Some(n), None) => params.sample_rate.map(|r| n as f64 / r as f64).unwrap_or(0.0),
            _ => 0.0,
        };

        let mut d = Decoder {
            format,
            decoder,
            track_id,
            rate: params.sample_rate.unwrap_or(0),
            channels: params.channels.map(|c| c.count()).unwrap_or(0),
            duration,
            info: SourceInfo {
                codec,
                sample_rate: params.sample_rate.unwrap_or(0),
                bits: params.bits_per_sample.or(params.bits_per_coded_sample),
                channels: params.channels.map(|c| c.count() as u16).unwrap_or(0),
            },
            sbuf: None,
            first: None,
        };
        // Decode the first packet so rate/channels are known even for streams (ADTS/AAC) whose
        // headers don't carry them.
        match d.decode_next() {
            Some(Ok(samples)) => d.first = Some(samples),
            Some(Err(e)) => return Err(e),
            None => return Err("File contains no audio".into()),
        }
        if d.rate == 0 || d.channels == 0 {
            return Err("Couldn't determine sample rate / channels".into());
        }
        d.info.sample_rate = d.rate;
        d.info.channels = d.channels as u16;
        Ok(d)
    }

    /// Next chunk of interleaved samples (`channels` per frame). None = end of stream.
    pub fn next(&mut self) -> Option<Result<Vec<f32>, String>> {
        if let Some(f) = self.first.take() {
            return Some(Ok(f));
        }
        self.decode_next()
    }

    fn decode_next(&mut self) -> Option<Result<Vec<f32>, String>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => return None,
                Err(SymError::ResetRequired) => return None,
                Err(e) => return Some(Err(e.to_string())),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    let spec = *buf.spec();
                    if self.rate == 0 {
                        self.rate = spec.rate;
                    }
                    if self.channels == 0 {
                        self.channels = spec.channels.count();
                    }
                    let frames = buf.capacity() as u64;
                    let need_new = match &self.sbuf {
                        Some(sb) => (sb.capacity() as u64) < frames * spec.channels.count() as u64,
                        None => true,
                    };
                    if need_new {
                        self.sbuf = Some(SampleBuffer::<f32>::new(frames, spec));
                    }
                    let sb = self.sbuf.as_mut().unwrap();
                    sb.copy_interleaved_ref(buf);
                    let samples = sb.samples();
                    // If a stream changes channel count mid-way (rare), conform it to the opening layout.
                    let ch_now = spec.channels.count();
                    if ch_now != self.channels && ch_now > 0 {
                        return Some(Ok(remap(samples, ch_now, self.channels)));
                    }
                    return Some(Ok(samples.to_vec()));
                }
                Err(SymError::DecodeError(e)) => {
                    log::warn!("decode error (skipping packet): {e}");
                    continue;
                }
                Err(SymError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => return None,
                Err(e) => return Some(Err(e.to_string())),
            }
        }
    }

    /// Seeks and returns the actual position in seconds.
    pub fn seek(&mut self, secs: f64) -> Result<f64, String> {
        self.first = None;
        let to = SeekTo::Time {
            time: Time::new(secs.max(0.0).trunc() as u64, secs.max(0.0).fract()),
            track_id: Some(self.track_id),
        };
        let seeked = self.format.seek(SeekMode::Accurate, to).map_err(|e| format!("Seek failed: {e}"))?;
        self.decoder.reset();
        let tb = self.format.tracks().iter().find(|t| t.id == self.track_id).and_then(|t| t.codec_params.time_base);
        Ok(match tb {
            Some(tb) => {
                let t = tb.calc_time(seeked.actual_ts);
                t.seconds as f64 + t.frac
            }
            None => secs,
        })
    }
}

/// Channel conversion: mono→N duplicates, otherwise copies the first min(src,dst) channels.
pub fn remap(samples: &[f32], src: usize, dst: usize) -> Vec<f32> {
    if src == dst {
        return samples.to_vec();
    }
    let frames = samples.len() / src;
    let mut out = vec![0.0f32; frames * dst];
    for f in 0..frames {
        let i = &samples[f * src..f * src + src];
        let o = &mut out[f * dst..f * dst + dst];
        if src == 1 {
            o.iter_mut().for_each(|s| *s = i[0]);
        } else {
            for c in 0..src.min(dst) {
                o[c] = i[c];
            }
        }
    }
    out
}
