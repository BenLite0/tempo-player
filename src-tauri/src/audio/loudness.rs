//! Loudness normalization for SoundCloud, so it plays at about the same volume as Spotify.
//!
//! Spotify measures every track (ITU-R BS.1770 integrated loudness, in LUFS) and turns it up or
//! down to a target: Quiet −19, Normal −14 (default), Loud −11 LUFS. Tempo does the same for
//! SoundCloud, at levels tuned by ear to sit alongside Spotify's (see `target_for`): it measures the whole track in the background the first time it plays, remembers
//! the result, and applies the gain while playing. Like Spotify's Quiet and Normal levels, a quiet
//! track is only turned up as far as its peaks allow (no clipping, no limiter); like Spotify's Loud
//! level, Loud turns it up all the way and a limiter keeps the peaks from clipping. A fine-tune
//! offset (±6 dB) moves the target, for matching the two sources by ear.
//!
//! Before the full measurement is ready, the first few seconds are measured synchronously so the
//! track starts at a sensible level; that early estimate only ever turns the volume *down*, so a
//! quiet intro can't make the rest of the song blast. When the full measurement arrives the gain
//! glides to its final value.
use super::decoder::Decoder;
use super::Source;
use ebur128::{EbuR128, Mode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How loud a track is: integrated loudness (LUFS) and its highest sample (linear, 1.0 = full scale).
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct Measurement {
    pub lufs: f64,
    pub peak: f64,
}

/// Seconds measured before a track starts, when there's no stored measurement yet.
pub const QUICK_SECS: f64 = 12.0;
/// Peaks are kept at least this far below full scale when a track is turned up.
const HEADROOM_DB: f64 = -1.0;
/// Full measurements running at once; more than this and later tracks keep their quick estimate.
const MAX_PARALLEL: usize = 2;
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// What normalization aims for: a loudness, and whether a limiter may catch peaks (so quiet tracks
/// can be turned all the way up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub lufs: f64,
    pub limit: bool,
}

/// The level for the setting value and fine-tune offset (dB); None when normalization is off.
pub fn level_for(setting: &str, trim_db: f64) -> Option<Level> {
    let trim = if trim_db.is_finite() { trim_db.clamp(-6.0, 6.0) } else { 0.0 };
    let lufs = target_for(setting)? + trim;
    // Spotify uses a limiter on Loud; turning the level up by hand also needs one to have an effect.
    Some(Level { lufs, limit: setting == "loud" || trim > 0.0 })
}

/// The target loudness for a setting value. Spotify's own levels are −19 / −14 / −11 LUFS, but
/// played side by side, SoundCloud at those numbers sounded clearly quieter than Spotify (even Loud
/// against Spotify's Normal), so Tempo's levels sit 4 dB higher; the fine-tune covers the rest.
pub fn target_for(setting: &str) -> Option<f64> {
    match setting {
        "quiet" => Some(-15.0),
        "normal" => Some(-10.0),
        "loud" => Some(-7.0),
        _ => None, // "off"
    }
}

/// Linear gain that brings a track to `target` LUFS. Without a limiter (`limit` false) a track is
/// only turned up as far as its peaks allow. `estimate` (from the first seconds only) never turns
/// a track up.
pub fn gain_for(m: Measurement, target: f64, estimate: bool, limit: bool) -> f32 {
    // Silence, or too short to measure: leave it alone.
    if !m.lufs.is_finite() || m.lufs < -70.0 {
        return 1.0;
    }
    let mut db = (target - m.lufs).clamp(-24.0, 12.0);
    if db > 0.0 {
        if !limit {
            let peak_db = if m.peak > 0.0 { 20.0 * m.peak.log10() } else { -120.0 };
            db = db.min((HEADROOM_DB - peak_db).max(0.0));
        }
        if estimate {
            db = 0.0;
        }
    }
    10f64.powf(db / 20.0) as f32
}

/// Measures `source`, or only its first `limit_secs` seconds.
pub fn measure(source: Source, limit_secs: Option<f64>) -> Option<Measurement> {
    let mut dec = Decoder::open(source).ok()?;
    let ch = dec.channels.max(1);
    let mut meter = EbuR128::new(ch as u32, dec.rate, Mode::I | Mode::SAMPLE_PEAK).ok()?;
    let limit = limit_secs.map(|s| (s * dec.rate as f64) as usize);
    let mut frames = 0usize;
    while let Some(next) = dec.next() {
        let Ok(buf) = next else { break };
        meter.add_frames_f32(&buf).ok()?;
        frames += buf.len() / ch;
        if limit.is_some_and(|l| frames >= l) {
            break;
        }
    }
    let lufs = meter.loudness_global().ok()?;
    let peak = (0..ch as u32).filter_map(|c| meter.sample_peak(c).ok()).fold(0.0, f64::max);
    Some(Measurement { lufs, peak })
}

/// Runs a full measurement on its own thread and hands the result to `done`. Returns false (and
/// does nothing) if enough measurements are already running.
pub fn measure_in_background(source: Source, done: impl FnOnce(Measurement) + Send + 'static) -> bool {
    if RUNNING.fetch_add(1, Ordering::SeqCst) >= MAX_PARALLEL {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        return false;
    }
    let spawned = std::thread::Builder::new().name("loudness".into()).spawn(move || {
        let m = measure(source, None);
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        if let Some(m) = m {
            done(m);
        }
    });
    if spawned.is_err() {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
        return false;
    }
    true
}

/// Stored measurements (`loudness.json` in the cache folder), keyed by SoundCloud track and
/// variant (stream or original file), so each track is only measured once.
pub struct Cache {
    path: PathBuf,
    map: HashMap<String, Measurement>,
}

const CACHE_MAX: usize = 20_000;

impl Cache {
    pub fn open(path: PathBuf) -> Self {
        let map = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, map }
    }

    pub fn get(&self, key: &str) -> Option<Measurement> {
        self.map.get(key).copied()
    }

    pub fn put(&mut self, key: String, m: Measurement) {
        if self.map.len() >= CACHE_MAX {
            self.map.clear(); // rare; tracks are simply measured again
        }
        self.map.insert(key, m);
        if let Ok(bytes) = serde_json::to_vec(&self.map) {
            let _ = crate::settings::write_atomic(&self.path, bytes);
        }
    }
}

/// Per-track gain state, applied by the engine as it feeds the output.
#[derive(Clone, Debug)]
pub struct Norm {
    /// Cache key; None for tracks that aren't normalized (local files, Spotify).
    pub key: Option<String>,
    pub measured: Option<Measurement>,
    /// True while `measured` is only the quick estimate.
    pub estimate: bool,
    pub target: f32,
    pub current: f32,
    /// Catch peaks that the gain pushes past full scale.
    pub limit: bool,
    /// The limiter's current gain reduction (1 = none).
    pub reduction: f32,
}

impl Default for Norm {
    fn default() -> Self {
        Self { key: None, measured: None, estimate: false, target: 1.0, current: 1.0, limit: false, reduction: 1.0 }
    }
}

impl Norm {
    /// Recomputes the target gain for a loudness level (None = normalization off).
    pub fn retarget(&mut self, level: Option<Level>) {
        self.limit = level.is_some_and(|l| l.limit);
        self.target = match (level, self.measured, &self.key) {
            (Some(l), Some(m), Some(_)) => gain_for(m, l.lufs, self.estimate, l.limit),
            _ => 1.0,
        };
    }

    /// Untouched samples: keeps local files bit-perfect.
    pub fn is_unity(&self) -> bool {
        self.current == 1.0 && self.target == 1.0
    }

    /// Applies the gain to interleaved samples, gliding towards the target (time constant `tau`
    /// seconds at `rate`).
    pub fn apply(&mut self, samples: &mut [f32], channels: usize, rate: u32) {
        let ch = channels.max(1);
        let k = 1.0 - (-1.0 / (rate.max(1) as f32 * 0.4)).exp();
        // Limiter: drops the gain instantly when a peak would pass the ceiling, then lets it
        // recover over ~80 ms. One gain for all channels, so the stereo image doesn't shift.
        let release = 1.0 - (-1.0 / (rate.max(1) as f32 * 0.08)).exp();
        let (mut g, t, mut r) = (self.current, self.target, self.reduction);
        for frame in samples.chunks_exact_mut(ch) {
            if g != t {
                g += (t - g) * k;
                if (g - t).abs() < 1e-4 {
                    g = t;
                }
            }
            if self.limit && (g > 1.0 || r < 1.0) {
                let peak = frame.iter().fold(0.0f32, |m, s| m.max(s.abs())) * g;
                let needed = if peak > LIMIT_CEILING { LIMIT_CEILING / peak } else { 1.0 };
                r = if needed < r { needed } else { r + (1.0 - r) * release };
                if r > 0.9999 {
                    r = 1.0;
                }
            }
            let gain = g * r;
            for s in frame {
                *s *= gain;
            }
        }
        self.current = g;
        self.reduction = r;
    }
}

/// Highest sample the limiter lets through (−0.3 dBFS).
const LIMIT_CEILING: f32 = 0.966;

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(seconds: f64, rate: u32, amp: f32, freq: f32) -> Vec<u8> {
        let n = (seconds * rate as f64) as usize;
        let mut pcm = Vec::with_capacity(n * 4);
        for i in 0..n {
            let v = (amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 32767.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes()); // left
            pcm.extend_from_slice(&v.to_le_bytes()); // right
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&2u16.to_le_bytes()); // stereo
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    #[test]
    fn measures_a_sine_like_bs1770() {
        // A 997 Hz stereo sine at −20 dBFS measures −20 LUFS (each channel −23.01, summed).
        let data = wav(5.0, 48_000, 0.1, 997.0);
        let m = measure(Source::Memory { data, ext: "wav".into() }, None).expect("measured");
        assert!((m.lufs + 20.0).abs() < 0.3, "{}", m.lufs);
        assert!((m.peak - 0.1).abs() < 0.01, "{}", m.peak);
    }

    #[test]
    fn quick_measure_stops_early() {
        let data = wav(6.0, 44_100, 0.5, 440.0);
        let m = measure(Source::Memory { data, ext: "wav".into() }, Some(1.0)).expect("measured");
        assert!(m.lufs.is_finite());
    }

    #[test]
    fn loud_tracks_are_turned_down() {
        let g = gain_for(Measurement { lufs: -8.0, peak: 1.0 }, -14.0, false, false);
        assert!((20.0 * g.log10() + 6.0).abs() < 0.01);
    }

    #[test]
    fn quiet_tracks_are_turned_up_only_to_their_peaks() {
        // −20 LUFS wants +6 dB, but a peak at −3 dBFS only leaves room for +2 dB.
        let peak = 10f64.powf(-3.0 / 20.0);
        let g = gain_for(Measurement { lufs: -20.0, peak }, -14.0, false, false);
        assert!((20.0 * g.log10() - 2.0).abs() < 0.01, "{}", 20.0 * g.log10());
        // Plenty of headroom: the full +6 dB.
        let g = gain_for(Measurement { lufs: -20.0, peak: 0.1 }, -14.0, false, false);
        assert!((20.0 * g.log10() - 6.0).abs() < 0.01);
        // A track at full-scale peaks that's already near the target isn't turned down for it.
        assert_eq!(gain_for(Measurement { lufs: -14.5, peak: 1.0 }, -14.0, false, false), 1.0);
    }

    #[test]
    fn estimates_never_boost_and_silence_is_left_alone() {
        assert_eq!(gain_for(Measurement { lufs: -30.0, peak: 0.01 }, -14.0, true, true), 1.0);
        assert!(gain_for(Measurement { lufs: -6.0, peak: 1.0 }, -14.0, true, false) < 1.0);
        assert_eq!(gain_for(Measurement { lufs: f64::NEG_INFINITY, peak: 0.0 }, -14.0, false, true), 1.0);
    }

    #[test]
    fn loud_turns_quiet_tracks_all_the_way_up_and_limits_peaks() {
        // −18 LUFS with peaks at −3 dBFS: Normal stops at +2 dB, Loud (−7) goes the full +11 dB.
        let peak = 10f64.powf(-3.0 / 20.0);
        let m = Measurement { lufs: -18.0, peak };
        let normal = level_for("normal", 0.0).unwrap();
        assert!((20.0 * gain_for(m, normal.lufs, false, normal.limit).log10() - 2.0).abs() < 0.01);
        let loud = level_for("loud", 0.0).unwrap();
        assert!(loud.limit && loud.lufs == -7.0);
        let g = gain_for(m, loud.lufs, false, loud.limit);
        assert!((20.0 * g.log10() - 11.0).abs() < 0.01);
        // The limiter keeps every sample inside full scale and leaves quiet ones untouched.
        let mut n = Norm { key: Some("k".into()), measured: Some(m), ..Default::default() };
        n.retarget(Some(loud));
        n.current = n.target;
        let mut buf = vec![0.05f32, -0.05, 0.7, -0.7, 0.95, -0.95];
        n.apply(&mut buf, 2, 48_000);
        assert!(buf.iter().all(|s| s.abs() <= LIMIT_CEILING + 1e-6), "{buf:?}");
        assert!((buf[0] - 0.05 * n.target).abs() < 1e-6, "quiet samples are only gained");
        assert!(buf[4] >= buf[2] - 1e-6, "louder doesn't become quieter");
        // ...and the gain comes back once the peaks pass.
        let mut tail = vec![0.05f32; 2 * 48_000];
        n.apply(&mut tail, 2, 48_000);
        assert!((tail[tail.len() - 1] - 0.05 * n.target).abs() < 1e-4, "{}", tail[tail.len() - 1]);
    }

    #[test]
    fn fine_tune_moves_the_target_and_enables_the_limiter_when_boosting() {
        assert_eq!(level_for("normal", 3.0), Some(Level { lufs: -7.0, limit: true }));
        assert_eq!(level_for("normal", -2.0), Some(Level { lufs: -12.0, limit: false }));
        assert_eq!(level_for("quiet", 50.0).unwrap().lufs, -9.0, "clamped to ±6 dB");
        assert_eq!(level_for("off", 3.0), None);
    }

    #[test]
    fn levels_sit_4_db_above_spotifys_numbers() {
        assert_eq!(target_for("quiet"), Some(-15.0));
        assert_eq!(target_for("normal"), Some(-10.0));
        assert_eq!(target_for("loud"), Some(-7.0));
        assert_eq!(target_for("off"), None);
    }

    #[test]
    fn gain_glides_and_unity_is_untouched() {
        let mut n = Norm::default();
        let mut buf = vec![0.5f32; 2 * 48_000];
        n.apply(&mut buf, 2, 48_000);
        assert!(buf.iter().all(|&s| s == 0.5));

        n.key = Some("k".into());
        n.measured = Some(Measurement { lufs: -8.0, peak: 1.0 });
        n.retarget(level_for("normal", 0.0));
        let mut buf = vec![1.0f32; 2 * 48_000 * 3];
        n.apply(&mut buf, 2, 48_000);
        assert!(buf[0] > 0.99, "starts where it was");
        assert!((buf[buf.len() - 1] - n.target).abs() < 1e-3, "ends at the target");
        assert!(buf.windows(2).all(|w| w[1] <= w[0]), "no jumps");

        n.retarget(None);
        assert_eq!(n.target, 1.0);
    }
}
