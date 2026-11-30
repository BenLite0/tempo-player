//! Audio output. Opens the device at the track's native sample rate whenever possible:
//!  - Windows: WASAPI **exclusive** mode (bit-perfect), falling back to shared mode + resampling
//!  - macOS:   switches the device's nominal sample rate to the track's, then plays through CoreAudio
//!  - Linux:   ALSA; choose a `hw:` device for bit-perfect output
//! Decoded audio flows through a lock-free ring buffer into the device callback.
use super::OutputInfo;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SampleRate, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

pub struct Shared {
    pub paused: AtomicBool,
    pub flush: AtomicBool,
    pub volume: AtomicU32,
    pub played_frames: AtomicU64,
    pub channels: usize,
    pub failed: AtomicBool,
}

impl Shared {
    pub fn new(channels: usize, volume: f32) -> Self {
        Self {
            paused: AtomicBool::new(false),
            flush: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
            played_frames: AtomicU64::new(0),
            channels,
            failed: AtomicBool::new(false),
        }
    }
}

/// Fills `out` (interleaved f32, device channel layout) from the ring buffer. Real-time safe:
/// no allocation, no locks.
pub fn fill(out: &mut [f32], cons: &mut Consumer<f32>, sh: &Shared) {
    if sh.flush.load(Ordering::Acquire) {
        let n = cons.slots();
        if let Ok(c) = cons.read_chunk(n) {
            c.commit_all();
        }
        sh.flush.store(false, Ordering::Release);
    }
    if sh.paused.load(Ordering::Relaxed) {
        out.fill(0.0);
        return;
    }
    let ch = sh.channels.max(1);
    let n = (cons.slots().min(out.len()) / ch) * ch;
    if n > 0 {
        if let Ok(chunk) = cons.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            out[..a.len()].copy_from_slice(a);
            out[a.len()..a.len() + b.len()].copy_from_slice(b);
            chunk.commit_all();
        }
    }
    out[n..].fill(0.0);
    // Software volume only when below 100% — at 100% samples pass through untouched.
    let vol = f32::from_bits(sh.volume.load(Ordering::Relaxed));
    if vol < 0.9999 {
        let gain = vol * vol; // perceptual curve
        for s in &mut out[..n] {
            *s *= gain;
        }
    }
    sh.played_frames.fetch_add((n / ch) as u64, Ordering::Relaxed);
}

/// Holds the output stream so it keeps playing; never read, only dropped.
#[allow(dead_code)]
pub(crate) enum Keep {
    Cpal(cpal::Stream),
    #[cfg(all(windows, feature = "exclusive"))]
    Exclusive(super::wasapi_excl::Handle),
}

pub struct Output {
    pub producer: Producer<f32>,
    pub shared: Arc<Shared>,
    pub info: OutputInfo,
    pub rate: u32,
    pub channels: usize,
    pub capacity: usize,
    pub(crate) _keep: Keep,
}

impl Output {
    pub fn buffered(&self) -> usize {
        self.capacity - self.producer.slots()
    }
    /// Discards everything queued for the device (used when seeking / switching tracks).
    pub fn flush(&self) {
        self.shared.flush.store(true, Ordering::Release);
        let start = std::time::Instant::now();
        while self.shared.flush.load(Ordering::Acquire) && start.elapsed().as_millis() < 300 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.shared.played_frames.store(0, Ordering::Relaxed);
    }
    pub fn is_exclusive(&self) -> bool {
        self.info.mode == "exclusive"
    }
}

pub fn ring(rate: u32, channels: usize) -> (Producer<f32>, Consumer<f32>, usize) {
    // ~0.5 s of audio between decoder and device
    let cap = (rate as usize / 2).max(4096) * channels;
    let (p, c) = RingBuffer::new(cap);
    (p, c, cap)
}

pub struct DeviceEntry {
    pub name: String,
    pub is_default: bool,
}

pub fn list_devices() -> Vec<DeviceEntry> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.name().ok());
    let mut out = vec![];
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            if let Ok(name) = d.name() {
                out.push(DeviceEntry { is_default: Some(&name) == default.as_ref(), name });
            }
        }
    }
    out
}

fn find_device(name: Option<&str>) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    if let Some(n) = name {
        if let Ok(mut devs) = host.output_devices() {
            if let Some(d) = devs.find(|d| d.name().map(|x| x == n).unwrap_or(false)) {
                return Ok(d);
            }
        }
        log::warn!("output device '{n}' not found, using default");
    }
    host.default_output_device().ok_or_else(|| "No audio output device found".to_string())
}

fn format_rank(f: SampleFormat) -> i32 {
    match f {
        SampleFormat::F32 => 5,
        SampleFormat::I32 => 4,
        SampleFormat::F64 => 3,
        SampleFormat::I16 => 2,
        SampleFormat::U16 => 1,
        _ => 0,
    }
}

fn format_name(f: SampleFormat) -> &'static str {
    match f {
        SampleFormat::F32 => "32-bit float",
        SampleFormat::F64 => "64-bit float",
        SampleFormat::I32 => "32-bit int",
        SampleFormat::I16 => "16-bit int",
        SampleFormat::U16 => "16-bit uint",
        SampleFormat::I8 => "8-bit int",
        _ => "other",
    }
}

/// Opens an output for a source with `src_rate`/`src_ch`. The returned output may run at a different
/// rate (then the caller resamples) and with ≥ the source channel count (caller remaps).
pub fn open(
    device_name: Option<&str>,
    src_rate: u32,
    src_ch: usize,
    src_bits: Option<u32>,
    bit_perfect: bool,
    volume: f32,
) -> Result<Output, String> {
    // Linux has no rate-switching or exclusive path here: the device opens at the source rate if it can.
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = bit_perfect;
    #[cfg(all(windows, feature = "exclusive"))]
    if bit_perfect {
        match super::wasapi_excl::open(device_name, src_rate, src_ch, src_bits, volume) {
            Ok(o) => return Ok(o),
            Err(e) => log::warn!("WASAPI exclusive unavailable ({e}); falling back to shared mode"),
        }
    }

    #[allow(unused_mut)]
    let mut rate_locked = false;
    #[cfg(target_os = "macos")]
    if bit_perfect {
        rate_locked = super::mac_rate::set_device_rate(device_name, src_rate);
    }

    let device = find_device(device_name)?;
    let dev_name = device.name().unwrap_or_else(|_| "Output".into());
    let ranges: Vec<_> = device.supported_output_configs().map_err(|e| e.to_string())?.collect();
    let default_cfg = device.default_output_config().map_err(|e| e.to_string())?;

    // Score every supported config: native rate first, then matching channels, then sample format.
    let mut best: Option<(i32, cpal::SupportedStreamConfig)> = None;
    for r in &ranges {
        let ch = r.channels() as usize;
        if ch < src_ch.min(2) {
            continue;
        }
        let has_rate = r.min_sample_rate().0 <= src_rate && src_rate <= r.max_sample_rate().0;
        let rate = if has_rate {
            src_rate
        } else if r.min_sample_rate().0 <= default_cfg.sample_rate().0
            && default_cfg.sample_rate().0 <= r.max_sample_rate().0
        {
            default_cfg.sample_rate().0
        } else {
            r.max_sample_rate().0
        };
        let mut score = format_rank(r.sample_format());
        if has_rate {
            score += 100;
        }
        if ch == src_ch {
            score += 20;
        } else if ch == 2 {
            score += 10;
        }
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, r.clone().with_sample_rate(SampleRate(rate))));
        }
    }
    let chosen = best.map(|(_, c)| c).unwrap_or(default_cfg);
    let config = cpal::StreamConfig {
        channels: chosen.channels(),
        sample_rate: chosen.sample_rate(),
        buffer_size: cpal::BufferSize::Default,
    };
    let out_rate = config.sample_rate.0;
    let out_ch = config.channels as usize;
    let fmt = chosen.sample_format();

    let shared = Arc::new(Shared::new(out_ch, volume));
    let (producer, consumer, capacity) = ring(out_rate, out_ch);

    let stream = match fmt {
        SampleFormat::F32 => build::<f32>(&device, &config, consumer, shared.clone()),
        SampleFormat::F64 => build::<f64>(&device, &config, consumer, shared.clone()),
        SampleFormat::I32 => build::<i32>(&device, &config, consumer, shared.clone()),
        SampleFormat::I16 => build::<i16>(&device, &config, consumer, shared.clone()),
        SampleFormat::U16 => build::<u16>(&device, &config, consumer, shared.clone()),
        other => Err(format!("Unsupported device sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;

    let resampled = out_rate != src_rate;
    let depth_ok = match fmt {
        SampleFormat::F32 | SampleFormat::F64 | SampleFormat::I32 => true,
        SampleFormat::I16 => src_bits.map(|b| b <= 16).unwrap_or(false),
        _ => false,
    };
    let mode = if cfg!(target_os = "linux") && dev_name.starts_with("hw:") { "direct" } else { "shared" };
    let bit_perfect_now = !resampled
        && depth_ok
        && (out_ch == src_ch || src_ch == 1)
        && (cfg!(target_os = "linux") && mode == "direct" || cfg!(target_os = "macos") && rate_locked);

    Ok(Output {
        producer,
        shared,
        info: OutputInfo {
            device: dev_name,
            sample_rate: out_rate,
            channels: out_ch as u16,
            format: format_name(fmt).into(),
            mode: mode.into(),
            resampled,
            bit_perfect: bit_perfect_now,
        },
        rate: out_rate,
        channels: out_ch,
        capacity,
        _keep: Keep::Cpal(stream),
    })
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut consumer: Consumer<f32>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let mut scratch: Vec<f32> = Vec::with_capacity(16384);
    let err_shared = shared.clone();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _info: &cpal::OutputCallbackInfo| {
                if scratch.len() < data.len() {
                    scratch.resize(data.len(), 0.0); // first callback only
                }
                let buf = &mut scratch[..data.len()];
                fill(buf, &mut consumer, &shared);
                for (o, s) in data.iter_mut().zip(buf.iter()) {
                    *o = T::from_sample(*s);
                }
            },
            move |err| {
                log::error!("audio stream error: {err}");
                err_shared.failed.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| format!("Couldn't open audio device: {e}"))
}
