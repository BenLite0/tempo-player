//! High-quality sinc resampling, used ONLY when the output device can't run at the file's native rate
//! (e.g. Windows shared mode). The UI flags these tracks as "resampled".
use rubato::{Resampler as _, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction};

pub struct Resampler {
    inner: SincFixedIn<f32>,
    channels: usize,
    input: Vec<Vec<f32>>,
    from: u32,
    to: u32,
}

fn params() -> SincInterpolationParameters {
    SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Cubic,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    }
}

impl Resampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Result<Self, String> {
        let inner = SincFixedIn::<f32>::new(to as f64 / from as f64, 1.0, params(), 1024, channels)
            .map_err(|e| e.to_string())?;
        Ok(Self { inner, channels, input: vec![Vec::new(); channels], from, to })
    }

    /// Recreates internal state (used after seeking).
    pub fn reset(&mut self) {
        if let Ok(r) = Self::new(self.from, self.to, self.channels) {
            *self = r;
        }
    }

    pub fn process(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let ch = self.channels;
        for frame in interleaved.chunks_exact(ch) {
            for (c, s) in frame.iter().enumerate() {
                self.input[c].push(*s);
            }
        }
        let mut out = Vec::new();
        loop {
            let need = self.inner.input_frames_next();
            if self.input[0].len() < need {
                break;
            }
            let chunk: Vec<&[f32]> = self.input.iter().map(|c| &c[..need]).collect();
            match self.inner.process(&chunk, None) {
                Ok(res) => interleave_into(&res, &mut out),
                Err(e) => {
                    log::error!("resampler: {e}");
                    break;
                }
            }
            for c in self.input.iter_mut() {
                c.drain(..need);
            }
        }
        out
    }

    /// Pushes out whatever is buffered at end of stream (zero-padded).
    pub fn flush(&mut self) -> Vec<f32> {
        let remaining = self.input[0].len();
        if remaining == 0 {
            return vec![];
        }
        let need = self.inner.input_frames_next();
        for c in self.input.iter_mut() {
            c.resize(need, 0.0);
        }
        let chunk: Vec<&[f32]> = self.input.iter().map(|c| &c[..need]).collect();
        let mut out = vec![];
        if let Ok(res) = self.inner.process(&chunk, None) {
            let keep = ((remaining as f64) * self.to as f64 / self.from as f64).ceil() as usize;
            let trimmed: Vec<Vec<f32>> = res
                .into_iter()
                .map(|mut c| {
                    c.truncate(keep);
                    c
                })
                .collect();
            interleave_into(&trimmed, &mut out);
        }
        for c in self.input.iter_mut() {
            c.clear();
        }
        out
    }
}

fn interleave_into(chs: &[Vec<f32>], out: &mut Vec<f32>) {
    let frames = chs.first().map(Vec::len).unwrap_or(0);
    out.reserve(frames * chs.len());
    for f in 0..frames {
        for c in chs {
            out.push(c[f]);
        }
    }
}
