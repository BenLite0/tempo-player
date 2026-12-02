//! Listening time on this computer, per source (Spotify, SoundCloud, your files). Counted by the UI
//! while something is actually playing and saved as `stats.json` in the data folder.
use crate::settings::{now_ms, write_atomic};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Stats {
    pub spotify_secs: f64,
    pub soundcloud_secs: f64,
    pub local_secs: f64,
    /// When counting started (unix millis): first launch with stats, or the last reset.
    pub since: u64,
}

pub struct StatsStore {
    path: PathBuf,
    inner: Mutex<Stats>,
}

/// The most one report may add: the UI reports every half minute, so anything bigger is a bug or
/// a forged call, not listening.
const MAX_REPORT_SECS: f64 = 120.0;

impl StatsStore {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("stats.json");
        let mut s: Stats = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if s.since == 0 {
            s.since = now_ms();
        }
        Self { path, inner: Mutex::new(s) }
    }

    pub fn get(&self) -> Stats {
        self.inner.lock().unwrap().clone()
    }

    pub fn add(&self, source: &str, secs: f64) -> Result<(), String> {
        if !secs.is_finite() || secs <= 0.0 {
            return Ok(());
        }
        let secs = secs.min(MAX_REPORT_SECS);
        let mut s = self.inner.lock().unwrap();
        match source {
            "spotify" => s.spotify_secs += secs,
            "soundcloud" => s.soundcloud_secs += secs,
            "local" => s.local_secs += secs,
            _ => return Err("Unknown source".into()),
        }
        write_atomic(&self.path, serde_json::to_vec(&*s).map_err(|e| e.to_string())?)
    }

    pub fn reset(&self) -> Result<(), String> {
        let mut s = self.inner.lock().unwrap();
        *s = Stats { since: now_ms(), ..Default::default() };
        write_atomic(&self.path, serde_json::to_vec(&*s).map_err(|e| e.to_string())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_per_source_caps_reports_and_persists() {
        let dir = std::env::temp_dir().join(format!("tempo-stats-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = StatsStore::open(&dir);
        assert!(st.get().since > 0);
        st.add("spotify", 30.0).unwrap();
        st.add("spotify", 15.5).unwrap();
        st.add("soundcloud", 10_000.0).unwrap(); // capped
        st.add("local", f64::NAN).unwrap(); // ignored
        st.add("local", -5.0).unwrap(); // ignored
        assert!(st.add("youtube", 5.0).is_err());
        let s = StatsStore::open(&dir).get();
        assert_eq!(s.spotify_secs, 45.5);
        assert_eq!(s.soundcloud_secs, MAX_REPORT_SECS);
        assert_eq!(s.local_secs, 0.0);
        st.reset().unwrap();
        let s = StatsStore::open(&dir).get();
        assert_eq!((s.spotify_secs, s.soundcloud_secs), (0.0, 0.0));
        let _ = std::fs::remove_dir_all(dir);
    }
}
