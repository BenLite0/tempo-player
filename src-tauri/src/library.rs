//! Local library: imported files (copied into the library folder) + watched folders (read in place).
//! Tags/art come from `lofty`; codec, sample rate and bit depth from a symphonia probe, so the UI
//! shows exactly what the engine will decode.
use crate::settings::write_atomic;
use crate::util::hex;
use lofty::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use symphonia::core::codecs::CODEC_TYPE_NULL;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use walkdir::WalkDir;

pub const AUDIO_EXT: &[&str] = &[
    "flac", "wav", "wave", "aiff", "aif", "aifc", "mp3", "m4a", "mp4", "aac", "alac", "ogg", "oga", "opus", "webm",
    "mka", "mkv", "caf", "wma", "ape", "wv", "dsf", "dff",
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LocalTrack {
    pub id: String,
    pub source: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_no: u32,
    pub disc: u32,
    pub duration_ms: u64,
    /// cover file name inside the covers dir (served via the `cover:` protocol)
    pub artwork_file: String,
    pub codec: String,
    pub sample_rate: u32,
    pub bits_per_sample: u32,
    pub channels: u32,
    pub lossless: bool,
    pub quality: String,
    pub playable: bool,
    pub unplayable_reason: String,
    pub mtime: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Db {
    tracks: HashMap<String, LocalTrack>,
}

pub struct Library {
    db: Mutex<Db>,
    db_path: PathBuf,
    pub covers_dir: PathBuf,
}

pub fn track_id(path: &Path) -> String {
    // In portable mode, files inside the portable folder are identified by their relative path, so
    // mixes keep working when the folder moves to another drive letter.
    let key = match crate::portable::relative(path) {
        Some(rel) => format!("portable:{rel}"),
        None => path.to_string_lossy().into_owned(),
    };
    format!("lf:{}", &hex(&Sha256::digest(key.as_bytes()))[..24])
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXT.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn walk(dir: &Path) -> Vec<PathBuf> {
    WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.into_path())
        .filter(|p| is_audio(p))
        .collect()
}

struct Probe {
    codec: String,
    sample_rate: u32,
    bits: u32,
    channels: u32,
    duration_ms: u64,
    lossless: bool,
    decodable: bool,
}

fn probe(path: &Path) -> Option<Probe> {
    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let track = probed.format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let p = &track.codec_params;
    let descriptor = symphonia::default::get_codecs().get_codec(p.codec);
    let codec = descriptor.map(|d| d.short_name.to_string()).unwrap_or_else(|| "unknown".into());
    let duration_ms = match (p.n_frames, p.time_base, p.sample_rate) {
        (Some(n), Some(tb), _) => {
            let t = tb.calc_time(n);
            t.seconds * 1000 + (t.frac * 1000.0) as u64
        }
        (Some(n), None, Some(sr)) => n * 1000 / sr as u64,
        _ => 0,
    };
    let lossless = codec.starts_with("pcm") || codec == "flac" || codec == "alac";
    Some(Probe {
        sample_rate: p.sample_rate.unwrap_or(0),
        bits: p.bits_per_sample.or(p.bits_per_coded_sample).unwrap_or(0),
        channels: p.channels.map(|c| c.count() as u32).unwrap_or(0),
        duration_ms,
        lossless,
        decodable: descriptor.is_some(),
        codec,
    })
}

fn quality_label(codec: &str, lossless: bool, bits: u32, rate: u32, kbps: Option<u32>, ext: &str) -> String {
    let name = if codec.starts_with("pcm") {
        match ext {
            "aiff" | "aif" | "aifc" => "AIFF".to_string(),
            _ => "WAV".to_string(),
        }
    } else {
        codec.to_uppercase()
    };
    if lossless {
        let mut parts = vec![];
        if bits > 0 {
            parts.push(format!("{bits}"));
        }
        if rate > 0 {
            let khz = rate as f64 / 1000.0;
            parts.push(if khz.fract() == 0.0 { format!("{khz:.0}") } else { format!("{khz:.1}") });
        }
        if parts.is_empty() {
            name
        } else {
            format!("{name} {}", parts.join("/"))
        }
    } else {
        match kbps {
            Some(k) if k > 0 => format!("{name} {k} kbps"),
            _ => name,
        }
    }
}

impl Library {
    pub fn open(data_dir: &Path) -> Self {
        let db_path = data_dir.join("library.json");
        let db = std::fs::read_to_string(&db_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self { db: Mutex::new(db), db_path, covers_dir: data_dir.join("covers") }
    }

    fn persist(&self, db: &Db) {
        if let Ok(bytes) = serde_json::to_vec(db) {
            let _ = write_atomic(&self.db_path, bytes);
        }
    }

    pub fn list(&self) -> Vec<LocalTrack> {
        let mut v: Vec<_> = self.db.lock().unwrap().tracks.values().cloned().collect();
        v.sort_by(|a, b| {
            a.artist
                .to_lowercase()
                .cmp(&b.artist.to_lowercase())
                .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then(a.disc.cmp(&b.disc))
                .then(a.track_no.cmp(&b.track_no))
                .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        v
    }

    pub fn get(&self, id: &str) -> Option<LocalTrack> {
        self.db.lock().unwrap().tracks.get(id).cloned()
    }

    pub fn contains_path(&self, path: &str) -> bool {
        self.db.lock().unwrap().tracks.values().any(|t| t.path == path)
    }

    fn read_track(&self, path: &Path) -> LocalTrack {
        let mtime = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let id = track_id(path);
        if let Some(existing) = self.db.lock().unwrap().tracks.get(&id) {
            if existing.mtime == mtime {
                return existing.clone();
            }
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();

        let (mut title, mut artist, mut album, mut track_no, mut disc) =
            (stem, String::from("Unknown artist"), String::new(), 0, 0);
        let mut artwork_file = String::new();
        let mut kbps = None;
        let mut tag_duration = 0u64;
        if let Ok(tagged) = lofty::read_from_path(path) {
            let props = tagged.properties();
            kbps = props.audio_bitrate();
            tag_duration = props.duration().as_millis() as u64;
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(t) = tag.title() {
                    if !t.trim().is_empty() {
                        title = t.into_owned();
                    }
                }
                if let Some(a) = tag.artist() {
                    if !a.trim().is_empty() {
                        artist = a.into_owned();
                    }
                }
                if let Some(a) = tag.album() {
                    album = a.into_owned();
                }
                track_no = tag.track().unwrap_or(0);
                disc = tag.disk().unwrap_or(0);
                if let Some(pic) = tag.pictures().first() {
                    let data = pic.data();
                    let ext = match pic.mime_type() {
                        Some(lofty::picture::MimeType::Png) => "png",
                        _ => "jpg",
                    };
                    let name = format!("{}.{}", &hex(&Sha256::digest(data))[..20], ext);
                    let out = self.covers_dir.join(&name);
                    if !out.exists() {
                        let _ = std::fs::create_dir_all(&self.covers_dir);
                        let _ = std::fs::write(&out, data);
                    }
                    artwork_file = name;
                }
            }
        }

        let pr = probe(path);
        let (codec, rate, bits, channels, dur, lossless, decodable) = match &pr {
            Some(p) => (p.codec.clone(), p.sample_rate, p.bits, p.channels, p.duration_ms, p.lossless, p.decodable),
            None => (ext.clone(), 0, 0, 0, 0, false, false),
        };
        let playable = decodable;
        let unplayable_reason = if playable {
            String::new()
        } else if ext == "opus" || codec == "opus" {
            "Opus isn't supported by the audio engine yet — convert to FLAC or Vorbis.".into()
        } else {
            format!("{} can't be decoded by the audio engine — convert to FLAC.", ext.to_uppercase())
        };

        LocalTrack {
            id,
            source: "local".into(),
            path: path.to_string_lossy().into_owned(),
            title,
            artist,
            album,
            track_no,
            disc,
            duration_ms: if dur > 0 { dur } else { tag_duration },
            artwork_file,
            quality: quality_label(&codec, lossless, bits, rate, kbps, &ext),
            codec,
            sample_rate: rate,
            bits_per_sample: bits,
            channels,
            lossless,
            playable,
            unplayable_reason,
            mtime,
        }
    }

    /// Indexes files, calling `progress(done, total)` along the way.
    pub fn index(&self, files: &[PathBuf], progress: &dyn Fn(usize, usize)) {
        let total = files.len();
        for (i, f) in files.iter().enumerate() {
            let t = self.read_track(f);
            self.db.lock().unwrap().tracks.insert(t.id.clone(), t);
            if i % 10 == 0 || i + 1 == total {
                progress(i + 1, total);
            }
        }
        let db = self.db.lock().unwrap();
        self.persist(&db);
    }

    /// Copies files (or whole dropped folders) into `<library>/Imported`, then indexes the copies.
    pub fn import(
        &self,
        paths: &[PathBuf],
        library_dir: &Path,
        progress: &dyn Fn(usize, usize),
    ) -> Result<usize, String> {
        let dest = library_dir.join("Imported");
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let mut sources = vec![];
        for p in paths {
            if p.is_dir() {
                sources.extend(walk(p));
            } else if is_audio(p) {
                sources.push(p.clone());
            }
        }
        let mut copied = vec![];
        let mut failed: Option<String> = None;
        for src in &sources {
            let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "track".into());
            let target = unique_target(&dest, &name);
            // One unreadable file shouldn't stop the rest (or leave the copied ones out of the library).
            match std::fs::copy(src, &target) {
                Ok(_) => copied.push(target),
                Err(e) => {
                    log::warn!("import {}: {e}", src.display());
                    let _ = std::fs::remove_file(&target);
                    failed.get_or_insert_with(|| format!("Couldn't copy {}: {e}", src.display()));
                }
            }
        }
        self.index(&copied, progress);
        match failed {
            Some(e) if copied.is_empty() => Err(e),
            _ => Ok(copied.len()),
        }
    }

    pub fn rescan(&self, roots: &[PathBuf], progress: &dyn Fn(usize, usize)) -> usize {
        let mut files = vec![];
        for r in roots {
            if r.exists() {
                files.extend(walk(r));
            }
        }
        {
            let set: std::collections::HashSet<String> =
                files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
            self.db.lock().unwrap().tracks.retain(|_, t| set.contains(&t.path));
        }
        self.index(&files, progress);
        files.len()
    }

    pub fn remove_under(&self, dir: &Path) {
        let mut db = self.db.lock().unwrap();
        db.tracks.retain(|_, t| !Path::new(&t.path).starts_with(dir));
        self.persist(&db);
    }

    pub fn remove(&self, id: &str) {
        let mut db = self.db.lock().unwrap();
        db.tracks.remove(id);
        self.persist(&db);
    }
}

fn unique_target(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut candidate = dir.join(name);
    let mut i = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({i}){ext}"));
        i += 1;
    }
    candidate
}
