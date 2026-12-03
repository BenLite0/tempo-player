//! Where you left off: the queue, which song in it, how far into it, and shuffle/repeat. The UI
//! saves it as you listen and restores it (paused) the next time Tempo starts. Kept in
//! `resume.json` in the data folder.
use crate::settings::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// More than anyone queues by hand; an "Add all" of a huge playlist is cut off here.
const MAX_TRACKS: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Resume {
    pub queue: Vec<Value>,
    pub index: i64,
    /// Seconds into the current song.
    pub position: f64,
    pub shuffle: bool,
    pub repeat: String,
}

pub struct ResumeStore {
    path: PathBuf,
    last: Mutex<Option<Vec<u8>>>,
}

impl ResumeStore {
    pub fn open(data_dir: &Path) -> Self {
        Self { path: data_dir.join("resume.json"), last: Mutex::new(None) }
    }

    pub fn get(&self) -> Resume {
        std::fs::read(&self.path).ok().and_then(|b| serde_json::from_slice(&b).ok()).map(clean).unwrap_or_else(|| clean(Resume::default()))
    }

    pub fn set(&self, r: Resume) -> Result<(), String> {
        let bytes = serde_json::to_vec(&clean(r)).map_err(|e| e.to_string())?;
        let mut last = self.last.lock().unwrap();
        if last.as_deref() == Some(bytes.as_slice()) {
            return Ok(()); // unchanged: no disk write
        }
        write_atomic(&self.path, bytes.clone())?;
        *last = Some(bytes);
        Ok(())
    }
}

/// Only real tracks, without UI-only fields, and an index and position that make sense.
fn clean(mut r: Resume) -> Resume {
    r.queue.retain(crate::mixes::valid);
    r.queue.truncate(MAX_TRACKS);
    for t in &mut r.queue {
        if let Some(o) = t.as_object_mut() {
            o.retain(|k, _| !k.starts_with('_'));
        }
    }
    if r.queue.is_empty() || r.index < 0 || r.index as usize >= r.queue.len() {
        r.index = if r.queue.is_empty() { -1 } else { 0 };
        r.position = 0.0;
    }
    r.position = if r.position.is_finite() { r.position.clamp(0.0, 24.0 * 3600.0) } else { 0.0 };
    if !["off", "all", "one"].contains(&r.repeat.as_str()) {
        r.repeat = "off".into();
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track(id: &str) -> Value {
        json!({ "id": id, "source": "spotify", "title": "Song", "_copyOf": { "id": "x" } })
    }

    #[test]
    fn saves_and_restores() {
        let dir = std::env::temp_dir().join(format!("tempo-resume-{}", std::process::id()));
        let s = ResumeStore::open(&dir);
        assert_eq!(s.get().index, -1);
        s.set(Resume { queue: vec![track("sp:a"), track("sp:b")], index: 1, position: 42.5, shuffle: true, repeat: "all".into() })
            .unwrap();
        let r = ResumeStore::open(&dir).get();
        assert_eq!((r.queue.len(), r.index, r.position, r.shuffle, r.repeat.as_str()), (2, 1, 42.5, true, "all"));
        assert!(r.queue[0].get("_copyOf").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nonsense_is_tidied() {
        let r = clean(Resume {
            queue: vec![json!({ "title": "no id" }), track("sp:a")],
            index: 7,
            position: f64::NAN,
            shuffle: false,
            repeat: "sideways".into(),
        });
        assert_eq!((r.queue.len(), r.index, r.position, r.repeat.as_str()), (1, 0, 0.0, "off"));
    }
}
