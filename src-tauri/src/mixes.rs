//! Mixes: Tempo's own playlists, which can hold Spotify, SoundCloud and local tracks side by side.
//!
//! Each track is stored as the same JSON object the UI already uses for that source (a snapshot),
//! so a mix plays back without having to look anything up again. Saved as `mixes.json` in the app
//! data directory.
use crate::settings::{now_ms, write_atomic};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_TRACKS: usize = 10_000;
const SOURCES: &[&str] = &["spotify", "soundcloud", "local"];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Mix {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub tracks: Vec<Value>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MixSummary {
    pub id: String,
    pub name: String,
    pub count: usize,
    pub spotify: usize,
    pub soundcloud: usize,
    pub local: usize,
}

pub struct Mixes {
    path: PathBuf,
    inner: Mutex<Vec<Mix>>,
}

fn track_id(t: &Value) -> Option<&str> {
    t.get("id").and_then(Value::as_str)
}

pub(crate) fn valid(t: &Value) -> bool {
    t.is_object()
        && track_id(t).is_some_and(|s| !s.is_empty())
        && t.get("source").and_then(Value::as_str).is_some_and(|s| SOURCES.contains(&s))
}

fn new_id() -> String {
    let mut b = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Mixes {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("mixes.json");
        let list: Vec<Mix> =
            std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self { path, inner: Mutex::new(list) }
    }

    fn save(&self, list: &[Mix]) -> Result<(), String> {
        write_atomic(&self.path, serde_json::to_vec(list).map_err(|e| e.to_string())?)
    }

    fn with<T>(&self, f: impl FnOnce(&mut Vec<Mix>) -> Result<T, String>) -> Result<T, String> {
        let mut list = self.inner.lock().unwrap();
        let out = f(&mut list)?;
        self.save(&list)?;
        Ok(out)
    }

    pub fn list(&self) -> Vec<MixSummary> {
        let list = self.inner.lock().unwrap();
        list.iter().map(summary).collect()
    }

    pub fn get(&self, id: &str) -> Option<Mix> {
        self.inner.lock().unwrap().iter().find(|m| m.id == id).cloned()
    }

    pub fn create(&self, name: &str) -> Result<MixSummary, String> {
        let name = clean_name(name)?;
        self.with(|list| {
            let m = Mix { id: new_id(), name, created: now_ms(), tracks: vec![] };
            let s = summary(&m);
            list.push(m);
            Ok(s)
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let name = clean_name(name)?;
        self.with(|list| {
            let m = list.iter_mut().find(|m| m.id == id).ok_or("Mix not found")?;
            m.name = name;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        self.with(|list| {
            list.retain(|m| m.id != id);
            Ok(())
        })
    }

    /// Appends tracks, skipping ones already in the mix. Returns how many were added.
    pub fn add(&self, id: &str, tracks: Vec<Value>) -> Result<usize, String> {
        self.with(|list| {
            let m = list.iter_mut().find(|m| m.id == id).ok_or("Mix not found")?;
            Ok(add_tracks(m, tracks))
        })
    }

    pub fn remove(&self, id: &str, track_ids: &[String]) -> Result<(), String> {
        self.with(|list| {
            let m = list.iter_mut().find(|m| m.id == id).ok_or("Mix not found")?;
            m.tracks.retain(|t| !track_id(t).is_some_and(|tid| track_ids.iter().any(|x| x == tid)));
            Ok(())
        })
    }

    pub fn move_track(&self, id: &str, from: usize, to: usize) -> Result<(), String> {
        self.with(|list| {
            let m = list.iter_mut().find(|m| m.id == id).ok_or("Mix not found")?;
            move_in(&mut m.tracks, from, to);
            Ok(())
        })
    }
}

fn clean_name(name: &str) -> Result<String, String> {
    let n: String = name.trim().chars().take(100).collect();
    if n.is_empty() {
        return Err("Give the mix a name".into());
    }
    Ok(n)
}

fn summary(m: &Mix) -> MixSummary {
    let count_of = |src: &str| m.tracks.iter().filter(|t| t.get("source").and_then(Value::as_str) == Some(src)).count();
    MixSummary {
        id: m.id.clone(),
        name: m.name.clone(),
        count: m.tracks.len(),
        spotify: count_of("spotify"),
        soundcloud: count_of("soundcloud"),
        local: count_of("local"),
    }
}

fn add_tracks(m: &mut Mix, tracks: Vec<Value>) -> usize {
    let mut added = 0;
    for mut t in tracks.into_iter().filter(valid) {
        if m.tracks.len() >= MAX_TRACKS {
            break;
        }
        let Some(tid) = track_id(&t).map(String::from) else { continue };
        if m.tracks.iter().any(|x| track_id(x) == Some(tid.as_str())) {
            continue;
        }
        // UI-only fields (all start with "_") that shouldn't be persisted; and when it was added,
        // for sorting by date added.
        if let Some(o) = t.as_object_mut() {
            o.retain(|k, _| !k.starts_with('_'));
            o.insert("addedAt".into(), serde_json::json!(crate::settings::now_ms()));
        }
        m.tracks.push(t);
        added += 1;
    }
    added
}

fn move_in<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() || from == to {
        return;
    }
    let item = v.remove(from);
    let to = to.min(v.len());
    v.insert(to, item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mix() -> Mix {
        Mix { id: "m".into(), name: "x".into(), created: 0, tracks: vec![] }
    }

    #[test]
    fn add_dedupes_and_validates() {
        let mut m = mix();
        let n = add_tracks(
            &mut m,
            vec![
                json!({"id": "sp:1", "source": "spotify"}),
                json!({"id": "sp:1", "source": "spotify"}),
                json!({"id": "sc:2", "source": "soundcloud"}),
                json!({"id": "x", "source": "youtube"}),
                json!({"source": "local"}),
                json!("nope"),
            ],
        );
        assert_eq!(n, 2);
        assert_eq!(summary(&m).spotify, 1);
        assert_eq!(summary(&m).soundcloud, 1);
    }

    #[test]
    fn moves() {
        let mut v = vec![1, 2, 3, 4];
        move_in(&mut v, 0, 3);
        assert_eq!(v, vec![2, 3, 4, 1]);
        move_in(&mut v, 3, 0);
        assert_eq!(v, vec![1, 2, 3, 4]);
        move_in(&mut v, 9, 0);
        assert_eq!(v, vec![1, 2, 3, 4]);
        move_in(&mut v, 1, 99);
        assert_eq!(v, vec![1, 3, 4, 2]);
    }
}
