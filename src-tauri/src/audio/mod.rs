//! Tempo's audio engine: one dedicated thread that decodes (symphonia), optionally resamples
//! (rubato — only when the device can't run at the file's rate) and feeds the output device through a
//! lock-free ring buffer. The UI gets `player://status` events and a `player://ended` event.
pub mod decoder;
pub mod loudness;
#[cfg(target_os = "macos")]
mod mac_rate;
pub mod output;
pub mod pcm;
pub mod resample;
#[cfg(all(windows, feature = "exclusive"))]
mod wasapi_excl;

use decoder::{remap, Decoder};
use output::Output;
use resample::Resampler;
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    Memory { data: Vec<u8>, ext: String },
}

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OutputInfo {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub format: String,
    /// "exclusive" (WASAPI), "direct" (ALSA hw), "shared"
    pub mode: String,
    pub resampled: bool,
    pub bit_perfect: bool,
}

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub bits: Option<u32>,
    pub channels: u16,
}

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// idle | loading | playing | paused | ended | error
    pub state: String,
    pub track_id: Option<String>,
    pub position: f64,
    pub duration: f64,
    pub volume: f32,
    pub output: Option<OutputInfo>,
    pub source: Option<SourceInfo>,
    pub label: Option<String>,
    pub error: Option<String>,
}

#[allow(dead_code)] // `gen` is carried for debugging; loads are matched by track id
enum Cmd {
    Load {
        gen: u64,
        track_id: String,
        source: Source,
        label: String,
        /// Normalize this track's loudness; the key identifies it in the measurement cache.
        loudness_key: Option<String>,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// A background loudness measurement finished.
    Measured { key: String, m: loudness::Measurement },
    /// Normalization level, or None to turn it off.
    LoudnessTarget(Option<loudness::Level>),
    Pause,
    Resume,
    Stop,
    Seek(f64),
    Volume(f32),
    Output { device: Option<String>, bit_perfect: bool },
}

pub struct Engine {
    tx: Mutex<mpsc::Sender<Cmd>>,
    status: Arc<Mutex<Status>>,
    gen: AtomicU64,
}

impl Engine {
    pub fn new(
        app: AppHandle,
        device: Option<String>,
        bit_perfect: bool,
        volume: f32,
        loudness_target: Option<loudness::Level>,
        loudness_cache: PathBuf,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status { state: "idle".into(), volume, ..Default::default() }));
        let st = status.clone();
        let tx2 = tx.clone();
        std::thread::Builder::new()
            .name("audio-engine".into())
            .spawn(move || {
                let mut t = EngineThread::new(app, st, device, bit_perfect, volume);
                t.tx = Some(tx2);
                t.loudness_target = loudness_target;
                t.loudness = Some(loudness::Cache::open(loudness_cache));
                t.run(rx)
            })
            .expect("spawn audio thread");
        Self { tx: Mutex::new(tx), status, gen: AtomicU64::new(0) }
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.lock().unwrap().send(c);
    }

    /// Starts a new load "generation"; any slower, older load that finishes later is ignored.
    pub fn begin_load(&self, track_id: &str, app: &AppHandle) -> u64 {
        let g = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        let mut s = self.status.lock().unwrap();
        s.state = "loading".into();
        s.track_id = Some(track_id.to_string());
        s.position = 0.0;
        s.error = None;
        let _ = app.emit("player://status", s.clone());
        g
    }

    pub fn is_current(&self, gen: u64) -> bool {
        self.gen.load(Ordering::SeqCst) == gen
    }

    pub fn load(
        &self,
        gen: u64,
        track_id: String,
        source: Source,
        label: String,
        loudness_key: Option<String>,
    ) -> Result<(), String> {
        if !self.is_current(gen) {
            return Ok(());
        }
        let (reply, rx) = mpsc::channel();
        self.send(Cmd::Load { gen, track_id, source, label, loudness_key, reply });
        rx.recv_timeout(Duration::from_secs(15)).map_err(|_| "Audio engine didn't respond".to_string())?
    }

    pub fn pause(&self) {
        self.send(Cmd::Pause)
    }
    pub fn resume(&self) {
        self.send(Cmd::Resume)
    }
    pub fn stop(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        self.send(Cmd::Stop)
    }
    pub fn seek(&self, secs: f64) {
        self.send(Cmd::Seek(secs))
    }
    pub fn set_volume(&self, v: f32) {
        self.send(Cmd::Volume(v.clamp(0.0, 1.0)))
    }
    pub fn set_output(&self, device: Option<String>, bit_perfect: bool) {
        self.send(Cmd::Output { device, bit_perfect })
    }
    pub fn set_loudness_target(&self, level: Option<loudness::Level>) {
        self.send(Cmd::LoudnessTarget(level))
    }
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}

struct Session {
    track_id: String,
    dec: Decoder,
    out: Output,
    rs: Option<Resampler>,
    pending: Vec<f32>,
    pos: usize,
    eof: bool,
    base: f64,
    paused: bool,
    label: String,
    norm: loudness::Norm,
}

struct EngineThread {
    app: AppHandle,
    status: Arc<Mutex<Status>>,
    device: Option<String>,
    bit_perfect: bool,
    volume: f32,
    session: Option<Session>,
    /// Kept open between tracks when the next track has the same rate and bit depth.
    idle_out: Option<(Output, u32, Option<u32>)>,
    /// When `idle_out` was parked; an exclusive device is let go soon after so other apps can play.
    idle_since: Option<Instant>,
    last_emit: Instant,
    /// For background loudness measurements to report back.
    tx: Option<mpsc::Sender<Cmd>>,
    loudness_target: Option<loudness::Level>,
    loudness: Option<loudness::Cache>,
}

/// Exclusive ("bit-perfect") output only makes sense for lossless audio. Lossy streams (SoundCloud,
/// MP3, AAC) play in shared mode so other apps (a browser, a call) keep their sound.
fn wants_exclusive(bit_perfect: bool, codec: &str) -> bool {
    let c = codec.to_ascii_lowercase();
    bit_perfect && (c == "flac" || c == "alac" || c.starts_with("pcm") || c == "wavpack")
}

/// How long an idle exclusive device is kept before Windows gets it back.
const EXCLUSIVE_IDLE_RELEASE: Duration = Duration::from_secs(4);

impl EngineThread {
    fn new(app: AppHandle, status: Arc<Mutex<Status>>, device: Option<String>, bit_perfect: bool, volume: f32) -> Self {
        Self {
            app,
            status,
            device,
            bit_perfect,
            volume,
            session: None,
            idle_out: None,
            idle_since: None,
            last_emit: Instant::now(),
            tx: None,
            loudness_target: None,
            loudness: None,
        }
    }

    fn run(mut self, rx: mpsc::Receiver<Cmd>) {
        loop {
            let busy = self.session.as_ref().map(|s| !s.paused).unwrap_or(false);
            let timeout = if busy { Duration::from_millis(5) } else { Duration::from_millis(100) };
            match rx.recv_timeout(timeout) {
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            while let Ok(cmd) = rx.try_recv() {
                self.handle(cmd);
            }
            self.pump();
            if self.session.is_none()
                && self.idle_out.as_ref().is_some_and(|(o, _, _)| o.is_exclusive())
                && self.idle_since.is_some_and(|t| t.elapsed() > EXCLUSIVE_IDLE_RELEASE)
            {
                self.idle_out = None; // give the device back to Windows
                self.idle_since = None;
            }
            if self.last_emit.elapsed() >= Duration::from_millis(200) {
                self.publish(false);
            }
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load { gen: _, track_id, source, label, loudness_key, reply } => {
                let r = self.load(track_id, source, label, loudness_key);
                if let Err(e) = &r {
                    let mut s = self.status.lock().unwrap();
                    s.state = "error".into();
                    s.error = Some(e.clone());
                }
                self.publish(true);
                let _ = reply.send(r);
            }
            Cmd::Pause => {
                if let Some(s) = &mut self.session {
                    s.paused = true;
                    s.out.shared.paused.store(true, Ordering::Relaxed);
                }
                self.publish(true);
            }
            Cmd::Resume => {
                if let Some(s) = &mut self.session {
                    s.paused = false;
                    s.out.shared.paused.store(false, Ordering::Relaxed);
                }
                self.publish(true);
            }
            Cmd::Stop => {
                self.end_session(false);
                let mut s = self.status.lock().unwrap();
                s.state = "idle".into();
                s.track_id = None;
                s.position = 0.0;
                drop(s);
                self.publish(true);
            }
            Cmd::Seek(secs) => {
                if let Some(s) = &mut self.session {
                    match s.dec.seek(secs) {
                        Ok(actual) => {
                            s.out.flush();
                            s.pending.clear();
                            s.pos = 0;
                            s.eof = false;
                            s.base = actual;
                            if let Some(rs) = &mut s.rs {
                                rs.reset();
                            }
                        }
                        Err(e) => log::warn!("{e}"),
                    }
                }
                self.publish(true);
            }
            Cmd::Volume(v) => {
                self.volume = v;
                if let Some(s) = &self.session {
                    s.out.shared.volume.store(v.to_bits(), Ordering::Relaxed);
                }
                if let Some((o, _, _)) = &self.idle_out {
                    o.shared.volume.store(v.to_bits(), Ordering::Relaxed);
                }
                self.status.lock().unwrap().volume = v;
                self.publish(true);
            }
            Cmd::Measured { key, m } => {
                if let Some(c) = &mut self.loudness {
                    c.put(key.clone(), m);
                }
                let target = self.loudness_target;
                if let Some(s) = &mut self.session {
                    if s.norm.key.as_deref() == Some(key.as_str()) {
                        s.norm.measured = Some(m);
                        s.norm.estimate = false;
                        s.norm.retarget(target);
                    }
                }
                self.mark_if_normalized();
            }
            Cmd::LoudnessTarget(t) => {
                self.loudness_target = t;
                if let Some(s) = &mut self.session {
                    s.norm.retarget(t);
                }
            }
            Cmd::Output { device, bit_perfect } => {
                self.device = device;
                self.bit_perfect = bit_perfect;
                self.idle_out = None;
                // Re-open the current track on the new device at the same position.
                if let Some(s) = self.session.take() {
                    let pos = s.base + s.out.shared.played_frames.load(Ordering::Relaxed) as f64 / s.out.rate as f64;
                    let paused = s.paused;
                    let (id, label) = (s.track_id.clone(), s.label.clone());
                    let mut norm = s.norm;
                    let dec = s.dec;
                    drop(s.out);
                    match self.start(id, dec, label, pos, paused) {
                        Ok(()) => {
                            norm.current = norm.target; // the new device starts at the settled level
                            if let Some(s) = &mut self.session {
                                s.norm = norm;
                            }
                            self.mark_if_normalized();
                        }
                        Err(e) => self.status.lock().unwrap().error = Some(e),
                    }
                }
                self.publish(true);
            }
        }
    }

    fn load(&mut self, track_id: String, source: Source, label: String, key: Option<String>) -> Result<(), String> {
        let target = self.loudness_target;
        let key = key.filter(|_| target.is_some());
        let mut norm = loudness::Norm { key: key.clone(), ..Default::default() };
        if let Some(k) = &key {
            norm.measured = self.loudness.as_ref().and_then(|c| c.get(k));
            if norm.measured.is_none() {
                // First play: measure the opening seconds now (a few tens of milliseconds) so the
                // track starts at a sensible level, and the whole track in the background.
                norm.measured = loudness::measure(source.clone(), Some(loudness::QUICK_SECS));
                norm.estimate = true;
                if let Some(tx) = self.tx.clone() {
                    let k = k.clone();
                    loudness::measure_in_background(source.clone(), move |m| {
                        let _ = tx.send(Cmd::Measured { key: k, m });
                    });
                }
            }
            norm.retarget(target);
            norm.current = norm.target;
        }
        let dec = Decoder::open(source)?;
        self.start(track_id, dec, label, 0.0, false)?;
        if let Some(s) = &mut self.session {
            s.norm = norm;
        }
        self.mark_if_normalized();
        Ok(())
    }

    /// Normalized audio isn't the file's original samples, so it isn't shown as bit-perfect.
    fn mark_if_normalized(&mut self) {
        if self.session.as_ref().is_some_and(|s| !s.norm.is_unity()) {
            if let Some(o) = &mut self.status.lock().unwrap().output {
                o.bit_perfect = false;
            }
        }
    }

    fn start(
        &mut self,
        track_id: String,
        mut dec: Decoder,
        label: String,
        at: f64,
        paused: bool,
    ) -> Result<(), String> {
        // Retire the previous track; keep its device open if the format matches.
        if let Some(prev) = self.session.take() {
            prev.out.flush();
            let (r, b) = (prev.dec.rate, prev.dec.info.bits);
            self.idle_out = Some((prev.out, r, b));
        }
        let exclusive = wants_exclusive(self.bit_perfect, &dec.info.codec);
        let reuse = match &self.idle_out {
            Some((o, r, b)) => {
                o.is_exclusive() == exclusive
                    && *r == dec.rate
                    && (!o.is_exclusive() || *b == dec.info.bits)
                    && !o.shared.failed.load(Ordering::Relaxed)
                    && o.channels >= dec.channels.min(2)
            }
            None => false,
        };
        let out = if reuse {
            self.idle_out.take().unwrap().0
        } else {
            self.idle_out = None; // release exclusive devices before reopening
            output::open(self.device.as_deref(), dec.rate, dec.channels, dec.info.bits, exclusive, self.volume)?
        };
        out.shared.volume.store(self.volume.to_bits(), Ordering::Relaxed);
        out.shared.paused.store(paused, Ordering::Relaxed);
        out.shared.played_frames.store(0, Ordering::Relaxed);

        let rs = if out.rate != dec.rate { Some(Resampler::new(dec.rate, out.rate, out.channels)?) } else { None };
        let mut base = 0.0;
        if at > 0.5 {
            base = dec.seek(at).unwrap_or(0.0);
        }
        {
            let mut s = self.status.lock().unwrap();
            s.state = if paused { "paused" } else { "playing" }.into();
            s.track_id = Some(track_id.clone());
            s.duration = dec.duration;
            s.position = base;
            s.source = Some(dec.info.clone());
            let mut info = out.info.clone();
            info.resampled = rs.is_some();
            if rs.is_some() {
                info.bit_perfect = false;
            }
            s.output = Some(info);
            s.label = Some(label.clone());
            s.error = None;
        }
        self.session = Some(Session {
            track_id,
            dec,
            out,
            rs,
            pending: vec![],
            pos: 0,
            eof: false,
            base,
            paused,
            label,
            norm: loudness::Norm::default(),
        });
        Ok(())
    }

    fn end_session(&mut self, keep_device: bool) {
        if let Some(s) = self.session.take() {
            if keep_device {
                let (r, b) = (s.dec.rate, s.dec.info.bits);
                self.idle_out = Some((s.out, r, b));
                self.idle_since = Some(Instant::now());
            }
        }
        if !keep_device {
            self.idle_out = None;
        }
    }

    /// Moves decoded audio into the ring buffer until it's full.
    fn pump(&mut self) {
        let Some(s) = &mut self.session else { return };
        if s.paused {
            return;
        }
        if s.out.shared.failed.load(Ordering::Relaxed) {
            let id = s.track_id.clone();
            self.end_session(false);
            let mut st = self.status.lock().unwrap();
            st.state = "error".into();
            st.error = Some("The audio device stopped responding (unplugged or taken by another app).".into());
            st.track_id = Some(id);
            drop(st);
            self.publish(true);
            return;
        }
        let ch_out = s.out.channels;
        loop {
            let free = s.out.producer.slots();
            if free < ch_out {
                break;
            }
            if s.pos >= s.pending.len() {
                if s.eof {
                    break;
                }
                match s.dec.next() {
                    Some(Ok(samples)) => {
                        let mapped = remap(&samples, s.dec.channels, ch_out);
                        s.pending = match &mut s.rs {
                            Some(rs) => rs.process(&mapped),
                            None => mapped,
                        };
                        s.pos = 0;
                    }
                    Some(Err(e)) => {
                        log::error!("decode: {e}");
                        s.eof = true;
                    }
                    None => {
                        s.eof = true;
                        if let Some(rs) = &mut s.rs {
                            s.pending = rs.flush();
                            s.pos = 0;
                        }
                    }
                }
                continue;
            }
            let avail = s.pending.len() - s.pos;
            let n = (free.min(avail) / ch_out) * ch_out;
            if n == 0 {
                break;
            }
            if let Ok(chunk) = s.out.producer.write_chunk_uninit(n) {
                let src = &mut s.pending[s.pos..s.pos + n];
                if !s.norm.is_unity() {
                    s.norm.apply(src, ch_out, s.out.rate);
                }
                chunk.fill_from_iter(src.iter().copied());
            }
            s.pos += n;
        }

        // Finished: decoder drained and the device has played everything.
        if s.eof && s.pos >= s.pending.len() && s.out.buffered() == 0 {
            let id = s.track_id.clone();
            self.end_session(true);
            {
                let mut st = self.status.lock().unwrap();
                st.state = "ended".into();
                st.position = st.duration;
            }
            self.publish(true);
            let _ = self.app.emit("player://ended", json!({ "trackId": id }));
        }
    }

    fn publish(&mut self, force: bool) {
        let mut st = self.status.lock().unwrap();
        if let Some(s) = &self.session {
            st.position = s.base + s.out.shared.played_frames.load(Ordering::Relaxed) as f64 / s.out.rate as f64;
            if st.duration > 0.0 {
                st.position = st.position.min(st.duration);
            }
            st.state = if s.paused { "paused" } else { "playing" }.into();
        } else if !force {
            return;
        }
        st.volume = self.volume;
        let snapshot = st.clone();
        drop(st);
        self.last_emit = Instant::now();
        let _ = self.app.emit("player://status", snapshot);
    }
}

#[cfg(test)]
mod exclusive_tests {
    use super::wants_exclusive;

    #[test]
    fn only_lossless_takes_the_device() {
        for c in ["flac", "alac", "pcm_s16le", "pcm_s24le", "pcm_f32le", "FLAC"] {
            assert!(wants_exclusive(true, c), "{c}");
        }
        for c in ["aac", "mp3", "vorbis", "opus", ""] {
            assert!(!wants_exclusive(true, c), "{c}");
        }
        assert!(!wants_exclusive(false, "flac"));
    }
}
