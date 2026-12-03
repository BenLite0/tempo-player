//! Listening history: every song you listen to for at least 30 seconds (or to the end, if it's
//! shorter), from any source, newest first. Saved as `history.json` in the data folder. Each entry
//! keeps the same track snapshot mixes use, so a song plays again straight from the history.
use crate::settings::{now_ms, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Oldest entries drop off past this.
const MAX_ENTRIES: usize = 1000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// When it was played (unix millis).
    pub played_at: u64,
    pub track: Value,
}

pub struct History {
    path: PathBuf,
    /// Newest first.
    inner: Mutex<Vec<Entry>>,
}

impl History {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("history.json");
        let list = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, inner: Mutex::new(list) }
    }

    fn save(&self, list: &[Entry]) -> Result<(), String> {
        write_atomic(&self.path, serde_json::to_vec(list).map_err(|e| e.to_string())?)
    }

    pub fn list(&self) -> Vec<Entry> {
        self.inner.lock().unwrap().clone()
    }

    pub fn add(&self, mut track: Value) -> Result<(), String> {
        if !crate::mixes::valid(&track) {
            return Err("Not a track".into());
        }
        if let Some(o) = track.as_object_mut() {
            // UI-only fields
            o.retain(|k, _| !k.starts_with('_'));
            o.remove("autoplay");
        }
        let mut list = self.inner.lock().unwrap();
        // played_at doubles as the entry's id, so keep it unique.
        let played_at = now_ms().max(list.first().map_or(0, |e| e.played_at + 1));
        list.insert(0, Entry { played_at, track });
        list.truncate(MAX_ENTRIES);
        self.save(&list)
    }

    /// Removes one entry, identified by when it was played.
    pub fn remove(&self, played_at: u64) -> Result<(), String> {
        let mut list = self.inner.lock().unwrap();
        list.retain(|e| e.played_at != played_at);
        self.save(&list)
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut list = self.inner.lock().unwrap();
        list.clear();
        self.save(&list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp() -> PathBuf {
        // Tests run in parallel and can start in the same millisecond: a counter keeps their
        // folders apart (one test deleting its folder mustn't pull the other's away).
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("tempo-history-{}-{}-{n}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn newest_first_capped_and_persisted() {
        let dir = temp();
        let h = History::open(&dir);
        for i in 0..(MAX_ENTRIES + 5) {
            h.add(json!({ "id": format!("t{i}"), "source": "spotify", "title": "x", "_i": 3, "autoplay": true }))
                .unwrap();
        }
        let list = h.list();
        assert_eq!(list.len(), MAX_ENTRIES);
        assert_eq!(list[0].track["id"], format!("t{}", MAX_ENTRIES + 4));
        assert!(list[0].track.get("_i").is_none() && list[0].track.get("autoplay").is_none());

        let again = History::open(&dir);
        assert_eq!(again.list().len(), MAX_ENTRIES);
        again.clear().unwrap();
        assert!(History::open(&dir).list().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_non_tracks_and_removes_one() {
        let dir = temp();
        let h = History::open(&dir);
        assert!(h.add(json!({ "id": "x", "source": "evil" })).is_err());
        assert!(h.add(json!("nope")).is_err());
        h.add(json!({ "id": "a", "source": "local" })).unwrap();
        let at = h.list()[0].played_at;
        h.remove(at).unwrap();
        assert!(h.list().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
