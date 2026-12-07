//! Genre tags for artists, and artists by genre.
//!
//! - MusicBrainz (free, no login) says which artist is which, through the Spotify and SoundCloud
//!   links its community attaches to artists, and which genres and tags each artist has.
//!   Its tag data is CC BY-NC-SA 3.0: the UI credits it wherever it shows it.
//! - ListenBrainz gives listener counts for a whole page of artists in one request, so a genre
//!   page has an order straight away.
//! - Pictures and SoundCloud follower counts are filled in afterwards, slowly, in the
//!   background: one artist every few seconds, pausing whenever SoundCloud has asked Tempo to slow
//!   down, so playback never waits on it. The picture is the artist's Spotify photo when
//!   MusicBrainz links them to Spotify, else their SoundCloud avatar. Each artist is looked up
//!   once and remembered.
//!
//! Everything is cached in `genres.json`. MusicBrainz and ListenBrainz each get at most one
//! request a second, with a User-Agent naming Tempo, as both services ask.
use crate::settings::{now_ms, write_atomic};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const MB: &str = "https://musicbrainz.org/ws/2";
const LB: &str = "https://api.listenbrainz.org/1";
pub(crate) const UA: &str = concat!("Tempo/", env!("CARGO_PKG_VERSION"), " ( https://github.com/BenLite0/tempo-player )");
const DAY: u64 = 86_400_000;
/// How long each kind of answer is trusted.
const IDS_FOR: u64 = 30 * DAY;
const TAGS_FOR: u64 = 14 * DAY;
const PAGE_FOR: u64 = 7 * DAY;
const SC_FOR: u64 = 30 * DAY;
/// Gap between background SoundCloud lookups (each is one MusicBrainz and one SoundCloud request).
const FILL_GAP: Duration = Duration::from_secs(4);
const MAX_PAGES: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tag {
    pub name: String,
    pub count: i64,
    /// One of MusicBrainz's curated genres (the rest are free-form tags).
    pub genre: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    pub spotify: Option<String>,
    pub soundcloud: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScHit {
    pub urn: String,
    pub followers: Option<u64>,
    #[serde(default)]
    pub image: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TagArtist {
    pub mbid: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    /// How many MusicBrainz users gave the artist this tag.
    #[serde(default)]
    pub votes: i64,
    pub listeners: Option<u64>,
    pub listens: Option<u64>,
    /// Filled in from the SoundCloud cache when the page is handed to the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sc_followers: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sc_urn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Picture or follower count still being looked up in the background.
    #[serde(default)]
    pub pending: bool,
}

/// An album or EP with a tag.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TagAlbum {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub artist_mbid: String,
    /// "album" or "ep".
    pub kind: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub votes: i64,
    pub listeners: Option<u64>,
    pub listens: Option<u64>,
    #[serde(default)]
    pub artwork: String,
}

/// A song for a genre page. Played from whichever of your services has it.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TagSong {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub isrc: String,
    pub listeners: Option<u64>,
    pub listens: Option<u64>,
    /// "top": one of the genre's top artists' most played songs; "tagged": tagged with the genre.
    pub why: String,
    #[serde(default)]
    pub artwork: String,
}

/// Keeps the newest `max` entries of a tag -> (list, when) cache.
trait Prune {
    fn prune(&mut self, max: usize);
}
impl<T> Prune for HashMap<String, (Vec<T>, u64)> {
    fn prune(&mut self, max: usize) {
        if self.len() <= max {
            return;
        }
        let mut oldest: Vec<(String, u64)> = self.iter().map(|(k, v)| (k.clone(), v.1)).collect();
        oldest.sort_by_key(|x| x.1);
        for (k, _) in oldest.into_iter().take(self.len() - max) {
            self.remove(&k);
        }
    }
}

/// "Name1 & Name2" from a MusicBrainz artist credit.
fn credit_of(v: &Value) -> String {
    v["artist-credit"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| format!("{}{}", c["name"].as_str().unwrap_or_default(), c["joinphrase"].as_str().unwrap_or_default()))
        .collect::<String>()
        .trim()
        .to_string()
}

/// How many people gave `v` this tag.
fn votes_for(v: &Value, tag: &str) -> i64 {
    v["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["name"].as_str().and_then(clean_tag).as_deref() == Some(tag))
        .and_then(|t| t["count"].as_i64())
        .unwrap_or(0)
}

fn albums_of(v: &Value, tag: &str) -> Vec<TagAlbum> {
    v["release-groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let mbid = g["id"].as_str().filter(|id| is_mbid(id))?.to_string();
            let kind = match g["primary-type"].as_str() {
                Some("Album") => "album",
                Some("EP") => "ep",
                _ => return None,
            };
            Some(TagAlbum {
                artwork: format!("https://coverartarchive.org/release-group/{mbid}/front-250"),
                mbid,
                title: g["title"].as_str()?.to_string(),
                artist: credit_of(g),
                artist_mbid: g["artist-credit"][0]["artist"]["id"].as_str().filter(|id| is_mbid(id)).unwrap_or_default().to_string(),
                kind: kind.into(),
                year: g["first-release-date"].as_str().unwrap_or_default().get(..4).unwrap_or_default().to_string(),
                votes: votes_for(g, tag),
                listeners: None,
                listens: None,
            })
        })
        .collect()
}

/// Songs from a MusicBrainz recording search.
fn songs_of(v: &Value, why: &str) -> Vec<TagSong> {
    v["recordings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["video"].as_bool() != Some(true))
        .filter_map(|r| {
            let release = &r["releases"][0];
            Some(TagSong {
                mbid: r["id"].as_str().filter(|id| is_mbid(id))?.to_string(),
                title: r["title"].as_str()?.to_string(),
                artist: credit_of(r),
                album: release["title"].as_str().unwrap_or_default().to_string(),
                duration_ms: r["length"].as_u64().unwrap_or(0),
                isrc: r["isrcs"][0].as_str().map(|i| crate::soundcloud::isrc_of(Some(i))).unwrap_or_default(),
                listeners: None,
                listens: None,
                why: why.into(),
                artwork: release["id"].as_str().filter(|id| is_mbid(id)).map(|id| format!("https://coverartarchive.org/release/{id}/front-250")).unwrap_or_default(),
            })
        })
        .collect()
}

/// "Song (Live)" and "song" are the same song for picking one of each.
fn song_key(s: &TagSong) -> String {
    let t: String = s.title.to_lowercase().split(['(', '[']).next().unwrap_or_default().chars().filter(|c| c.is_alphanumeric()).collect();
    format!("{}|{t}", s.artist.to_lowercase())
}

#[derive(Serialize, Deserialize, Default)]
struct Cache {
    /// "spotify:<id>" / "soundcloud:<urn>" -> the artist's MBID ("" = not in MusicBrainz).
    ids: HashMap<String, (String, u64)>,
    tags: HashMap<String, (Vec<Tag>, u64)>,
    pages: HashMap<String, (Vec<TagArtist>, u64)>,
    links: HashMap<String, (Links, u64)>,
    /// MBID -> their SoundCloud profile, or None when none was found.
    sc: HashMap<String, (Option<ScHit>, u64)>,
    /// MBID -> their picture, or None when none was found.
    #[serde(default)]
    pics: HashMap<String, (Option<String>, u64)>,
    /// Tag -> albums and EPs with that tag.
    #[serde(default)]
    albums: HashMap<String, (Vec<TagAlbum>, u64)>,
    /// Tag -> songs for that genre.
    #[serde(default)]
    songs: HashMap<String, (Vec<TagSong>, u64)>,
    /// Every genre MusicBrainz knows.
    #[serde(default)]
    genre_names: (Vec<String>, u64),
}

pub struct Genres {
    path: PathBuf,
    cache: Mutex<Cache>,
    mb_gate: tokio::sync::Mutex<Option<Instant>>,
    lb_gate: tokio::sync::Mutex<Option<Instant>>,
    /// Artists waiting for a SoundCloud follower count: (MBID, name), next first.
    queue: Mutex<VecDeque<(String, String)>>,
    filling: AtomicBool,
}

fn fresh(at: u64, for_ms: u64) -> bool {
    now_ms().saturating_sub(at) < for_ms
}

pub fn is_mbid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// A tag as MusicBrainz writes them: lower case, single spaces.
pub fn clean_tag(t: &str) -> Option<String> {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (!t.is_empty() && t.chars().count() <= 60 && !t.chars().any(|c| c.is_control())).then_some(t)
}

/// Quotes a value for a MusicBrainz (Lucene) search.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Spotify artist id and SoundCloud profile link from an artist's MusicBrainz relations.
fn links_of(v: &Value) -> Links {
    let mut l = Links::default();
    for r in v["relations"].as_array().into_iter().flatten() {
        let Some(url) = r["url"]["resource"].as_str() else { continue };
        if let Some(rest) = url.strip_prefix("https://open.spotify.com/artist/") {
            let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if !id.is_empty() && l.spotify.is_none() {
                l.spotify = Some(id);
            }
        } else if url.starts_with("https://soundcloud.com/") && l.soundcloud.is_none() {
            l.soundcloud = Some(url.trim_end_matches('/').to_string());
        }
    }
    l
}

/// An artist's genres first (most votes first), then other tags with votes, up to 8.
fn tags_of(v: &Value) -> Vec<Tag> {
    let list = |key: &str, genre: bool| -> Vec<Tag> {
        let mut out: Vec<Tag> = v[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| Some(Tag { name: clean_tag(t["name"].as_str()?)?, count: t["count"].as_i64().unwrap_or(0), genre }))
            .filter(|t| t.count > 0)
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count));
        out
    };
    let mut tags = list("genres", true);
    for t in list("tags", false) {
        if !tags.iter().any(|g| g.name == t.name) {
            tags.push(t);
        }
    }
    tags.truncate(8);
    tags
}

/// Artists from a MusicBrainz tag search, with how many people gave each one that tag.
fn tag_artists_of(v: &Value, tag: &str) -> Vec<TagArtist> {
    v["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let mbid = a["id"].as_str().filter(|id| is_mbid(id))?.to_string();
            let votes = a["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| t["name"].as_str().and_then(clean_tag).as_deref() == Some(tag))
                .and_then(|t| t["count"].as_i64())
                .unwrap_or(0);
            let note = [a["disambiguation"].as_str(), a["country"].as_str()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            Some(TagArtist {
                mbid,
                name: a["name"].as_str()?.to_string(),
                note,
                votes,
                listeners: None,
                listens: None,
                sc_followers: None,
                sc_urn: None,
                image: None,
                pending: false,
            })
        })
        .collect()
}

async fn wait_turn(gate: &tokio::sync::Mutex<Option<Instant>>, gap: Duration) {
    let mut last = gate.lock().await;
    if let Some(t) = *last {
        let since = t.elapsed();
        if since < gap {
            tokio::time::sleep(gap - since).await;
        }
    }
    *last = Some(Instant::now());
}

impl Genres {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("genres.json");
        let cache = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self {
            path,
            cache: Mutex::new(cache),
            mb_gate: tokio::sync::Mutex::new(None),
            lb_gate: tokio::sync::Mutex::new(None),
            queue: Mutex::new(VecDeque::new()),
            filling: AtomicBool::new(false),
        }
    }

    fn save(&self) {
        let bytes = {
            let mut c = self.cache.lock().unwrap();
            // Album and song lists are bigger than artist pages: keep fewer, so genres.json stays
            // small enough to rewrite often.
            c.albums.prune(MAX_PAGES / 4);
            c.songs.prune(MAX_PAGES / 4);
            if c.pages.len() > MAX_PAGES {
                let mut oldest: Vec<(String, u64)> = c.pages.iter().map(|(k, v)| (k.clone(), v.1)).collect();
                oldest.sort_by_key(|x| x.1);
                for (k, _) in oldest.into_iter().take(c.pages.len() - MAX_PAGES) {
                    c.pages.remove(&k);
                }
            }
            serde_json::to_vec(&*c)
        };
        if let Ok(b) = bytes {
            if let Err(e) = write_atomic(&self.path, b) {
                log::warn!("genres cache: {e}");
            }
        }
    }

    /// GET from MusicBrainz, one request a second. None when it has no such thing (404).
    async fn mb(&self, st: &AppState, path: &str, query: &[(&str, String)]) -> Result<Option<Value>, String> {
        for attempt in 0..2 {
            wait_turn(&self.mb_gate, Duration::from_millis(1100)).await;
            let res = st
                .http
                .get(format!("{MB}{path}"))
                .query(query)
                .query(&[("fmt", "json")])
                .header(reqwest::header::USER_AGENT, UA)
                .header("accept", "application/json")
                .send()
                .await
                .map_err(|e| format!("Couldn't reach MusicBrainz: {e}"))?;
            match res.status().as_u16() {
                200 => return res.json().await.map(Some).map_err(|e| format!("MusicBrainz: {e}")),
                404 | 400 => return Ok(None),
                503 | 429 if attempt == 0 => tokio::time::sleep(Duration::from_secs(3)).await,
                code => return Err(format!("MusicBrainz: HTTP {code}")),
            }
        }
        Err("MusicBrainz is busy right now. Try again in a moment.".into())
    }

    /// ListenBrainz listener and listen counts for many artists, 50 per request.
    async fn listeners(&self, st: &AppState, mbids: &[String]) -> HashMap<String, (Option<u64>, Option<u64>)> {
        let mut out = HashMap::new();
        for chunk in mbids.chunks(50) {
            wait_turn(&self.lb_gate, Duration::from_millis(1100)).await;
            let res = st.http.post(format!("{LB}/popularity/artist")).header(reqwest::header::USER_AGENT, UA).json(&json!({ "artist_mbids": chunk })).send().await;
            let res = match res {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    log::warn!("ListenBrainz popularity: HTTP {}", r.status());
                    break;
                }
                Err(e) => {
                    log::warn!("ListenBrainz popularity: {e}");
                    break;
                }
            };
            let Ok(v) = res.json::<Value>().await else { break };
            for a in v.as_array().into_iter().flatten() {
                if let Some(id) = a["artist_mbid"].as_str() {
                    out.insert(id.to_string(), (a["total_user_count"].as_u64(), a["total_listen_count"].as_u64()));
                }
            }
        }
        out
    }

    /// The MusicBrainz artist behind a Spotify or SoundCloud artist page. Their link in
    /// MusicBrainz finds them exactly; an exact, unambiguous name is the fallback.
    pub(crate) async fn mbid_for(&self, st: &AppState, source: &str, id: &str, name: &str, link: Option<&str>) -> Result<Option<String>, String> {
        let key = format!("{source}:{id}");
        if let Some((m, at)) = self.cache.lock().unwrap().ids.get(&key) {
            if fresh(*at, IDS_FOR) {
                return Ok((!m.is_empty()).then(|| m.clone()));
            }
        }
        let url = match source {
            "spotify" if id.bytes().all(|b| b.is_ascii_alphanumeric()) && !id.is_empty() && id.len() <= 40 => Some(format!("https://open.spotify.com/artist/{id}")),
            "soundcloud" => link.filter(|l| l.starts_with("https://soundcloud.com/") && l.len() < 300).map(|l| l.trim_end_matches('/').to_string()),
            _ => None,
        };
        let mut found = None;
        if let Some(url) = url {
            if let Some(v) = self.mb(st, "/url", &[("resource", url), ("inc", "artist-rels".into())]).await? {
                found = v["relations"].as_array().into_iter().flatten().find_map(|r| r["artist"]["id"].as_str().filter(|x| is_mbid(x)).map(String::from));
            }
        }
        let name = name.trim();
        if found.is_none() && !name.is_empty() && name.chars().count() <= 200 {
            if let Some(v) = self.mb(st, "/artist", &[("query", format!("artist:{}", quoted(name))), ("limit", "5".into())]).await? {
                let exact: Vec<&Value> = v["artists"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| a["score"].as_i64().unwrap_or(0) >= 95 && a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .collect();
                // Two artists with the same name: rather none than the wrong one.
                if exact.len() == 1 {
                    found = exact[0]["id"].as_str().filter(|x| is_mbid(x)).map(String::from);
                }
            }
        }
        self.cache.lock().unwrap().ids.insert(key, (found.clone().unwrap_or_default(), now_ms()));
        self.save();
        Ok(found)
    }

    /// The MusicBrainz artist already looked up for a Spotify or SoundCloud artist: Some(None)
    /// when the lookup found nobody, None when it hasn't been looked up (recently).
    pub(crate) fn cached_mbid(&self, source: &str, id: &str) -> Option<Option<String>> {
        let c = self.cache.lock().unwrap();
        let (m, at) = c.ids.get(&format!("{source}:{id}"))?;
        fresh(*at, IDS_FOR).then(|| (!m.is_empty()).then(|| m.clone()))
    }

    /// Genres and tags for the artist on a Spotify or SoundCloud artist page.
    pub async fn artist_tags(&self, st: &AppState, source: &str, id: &str, name: &str, link: Option<&str>) -> Result<Value, String> {
        let Some(mbid) = self.mbid_for(st, source, id, name, link).await? else {
            return Ok(Value::Null);
        };
        let cached = self.cache.lock().unwrap().tags.get(&mbid).filter(|(_, at)| fresh(*at, TAGS_FOR)).map(|(t, _)| t.clone());
        let tags = match cached {
            Some(t) => t,
            None => {
                let v = self.mb(st, &format!("/artist/{mbid}"), &[("inc", "genres tags url-rels".into())]).await?.unwrap_or(Value::Null);
                let tags = tags_of(&v);
                {
                    let mut c = self.cache.lock().unwrap();
                    c.tags.insert(mbid.clone(), (tags.clone(), now_ms()));
                    c.links.insert(mbid.clone(), (links_of(&v), now_ms()));
                }
                self.save();
                tags
            }
        };
        Ok(json!({ "mbid": mbid, "tags": tags }))
    }

    /// Artists with a tag, most listened first (ListenBrainz), with any SoundCloud follower
    /// counts already known. Starts filling in the rest in the background.
    pub async fn tag_artists(&self, app: &AppHandle, st: &AppState, tag: &str) -> Result<Vec<TagArtist>, String> {
        let tag = clean_tag(tag).ok_or("Not a valid tag")?;
        let cached = self.cache.lock().unwrap().pages.get(&tag).filter(|(_, at)| fresh(*at, PAGE_FOR)).map(|(p, _)| p.clone());
        let mut list = match cached {
            Some(p) => p,
            None => {
                let v = self.mb(st, "/artist", &[("query", format!("tag:{}", quoted(&tag))), ("limit", "100".into())]).await?.unwrap_or(Value::Null);
                let mut list = tag_artists_of(&v, &tag);
                let ids: Vec<String> = list.iter().map(|a| a.mbid.clone()).collect();
                let counts = self.listeners(st, &ids).await;
                for a in &mut list {
                    if let Some((users, listens)) = counts.get(&a.mbid) {
                        a.listeners = *users;
                        a.listens = *listens;
                    }
                }
                list.sort_by(|a, b| b.listeners.unwrap_or(0).cmp(&a.listeners.unwrap_or(0)).then(b.votes.cmp(&a.votes)));
                self.cache.lock().unwrap().pages.insert(tag.clone(), (list.clone(), now_ms()));
                self.save();
                list
            }
        };
        // Pictures and follower counts found so far; the rest are queued, top of the page first.
        let sc_on = crate::scweb::active(st) || st.tokens.get("soundcloud").is_some();
        let sp_on = st.tokens.get("spotify").is_some();
        let mut missing = vec![];
        {
            let c = self.cache.lock().unwrap();
            for a in &mut list {
                let sc = c.sc.get(&a.mbid).filter(|(_, at)| fresh(*at, SC_FOR));
                if let Some((hit, _)) = sc {
                    a.sc_followers = hit.as_ref().and_then(|h| h.followers);
                    a.sc_urn = hit.as_ref().map(|h| h.urn.clone());
                }
                let pic = c.pics.get(&a.mbid).filter(|(_, at)| fresh(*at, SC_FOR));
                if let Some((img, _)) = pic {
                    a.image = img.clone();
                }
                a.pending = (sc_on && sc.is_none()) || ((sc_on || sp_on) && pic.is_none());
                if a.pending {
                    missing.push((a.mbid.clone(), a.name.clone()));
                }
            }
        }
        if !missing.is_empty() {
            {
                let mut q = self.queue.lock().unwrap();
                q.retain(|(m, _)| !missing.iter().any(|(x, _)| x == m));
                for item in missing.into_iter().rev() {
                    q.push_front(item);
                }
                q.truncate(1000);
            }
            start_fill(app);
        }
        Ok(list)
    }

    /// An artist's Spotify id and SoundCloud profile link, from MusicBrainz.
    pub async fn links(&self, st: &AppState, mbid: &str) -> Result<Links, String> {
        if !is_mbid(mbid) {
            return Err("Not a MusicBrainz artist".into());
        }
        if let Some((l, at)) = self.cache.lock().unwrap().links.get(mbid) {
            if fresh(*at, IDS_FOR) {
                return Ok(l.clone());
            }
        }
        let v = self.mb(st, &format!("/artist/{mbid}"), &[("inc", "url-rels".into())]).await?.unwrap_or(Value::Null);
        let l = links_of(&v);
        self.cache.lock().unwrap().links.insert(mbid.to_string(), (l.clone(), now_ms()));
        self.save();
        Ok(l)
    }

    /// Where to open an artist from a genre page: their Spotify id and/or SoundCloud profile.
    pub async fn locate(&self, st: &AppState, mbid: &str, name: &str) -> Result<Value, String> {
        let l = self.links(st, mbid).await?;
        let known = self.cache.lock().unwrap().sc.get(mbid).and_then(|(h, _)| h.as_ref().map(|h| h.urn.clone()));
        let sc = match known {
            Some(urn) => Some(urn),
            None if l.spotify.is_none() => {
                crate::soundcloud::find_user(st, l.soundcloud.as_deref(), name).await.ok().flatten().and_then(|p| p["id"].as_str().map(String::from))
            }
            None => None,
        };
        Ok(json!({ "spotify": l.spotify, "soundcloud": sc }))
    }

    /// Whether an artist still needs a picture or follower count looked up.
    fn needs_extras(&self, mbid: &str, sc_on: bool, sp_on: bool) -> bool {
        let c = self.cache.lock().unwrap();
        let sc = c.sc.get(mbid).is_some_and(|(_, at)| fresh(*at, SC_FOR));
        let pic = c.pics.get(mbid).is_some_and(|(_, at)| fresh(*at, SC_FOR));
        (sc_on && !sc) || ((sc_on || sp_on) && !pic)
    }

    /// One background lookup: an artist's SoundCloud profile and follower count, and picture.
    async fn extras(&self, st: &AppState, mbid: &str, name: &str) -> Result<Value, String> {
        let sc_on = crate::scweb::active(st) || st.tokens.get("soundcloud").is_some();
        let sp_on = st.tokens.get("spotify").is_some();
        let (have_sc, have_pic) = {
            let c = self.cache.lock().unwrap();
            (
                c.sc.get(mbid).filter(|(_, at)| fresh(*at, SC_FOR)).map(|(h, _)| h.clone()),
                c.pics.get(mbid).is_some_and(|(_, at)| fresh(*at, SC_FOR)),
            )
        };
        let l = self.links(st, mbid).await?;
        let sc = match have_sc {
            Some(h) => h,
            None if sc_on => {
                let hit = crate::soundcloud::find_user(st, l.soundcloud.as_deref(), name).await?.and_then(|p| {
                    Some(ScHit {
                        urn: p["id"].as_str().filter(|u| !u.is_empty())?.to_string(),
                        followers: p["followers"].as_u64(),
                        image: p["artwork"].as_str().filter(|u| u.starts_with("https://")).map(String::from),
                    })
                });
                self.cache.lock().unwrap().sc.insert(mbid.to_string(), (hit.clone(), now_ms()));
                hit
            }
            None => None,
        };
        if !have_pic {
            // Their SoundCloud avatar when there is one (no extra request); else their Spotify photo,
            // within background work's daily share of Spotify requests. When that's used up the
            // picture is skipped for now (and not remembered as missing), so it comes another day.
            let mut img = sc.as_ref().and_then(|h| h.image.clone());
            let mut skipped = false;
            if let (true, Some(id), true) = (img.is_none(), l.spotify.as_deref(), sp_on) {
                if !crate::spotify::catalog_blocked() && crate::spotify::catalog_room() > 0 && crate::spotify::try_background_turn().await {
                    match crate::spotify::artist_image(st, id).await {
                        Ok(found) => img = found,
                        Err(_) => skipped = true, // try again another day, rather than remember "none"
                    }
                } else {
                    skipped = true;
                }
            }
            if !skipped {
                self.cache.lock().unwrap().pics.insert(mbid.to_string(), (img, now_ms()));
            }
        }
        self.save();
        let image = self.cache.lock().unwrap().pics.get(mbid).and_then(|(i, _)| i.clone());
        Ok(json!({ "mbid": mbid, "urn": sc.as_ref().map(|h| h.urn.clone()), "followers": sc.and_then(|h| h.followers), "image": image }))
    }
}

/// Works through the queue of artists waiting for a SoundCloud follower count, slowly.
pub fn start_fill(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st.genres.filling.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        loop {
            let sc_on = crate::scweb::active(&st) || st.tokens.get("soundcloud").is_some();
            if !sc_on && st.tokens.get("spotify").is_none() {
                st.genres.queue.lock().unwrap().clear();
                break;
            }
            // SoundCloud asked Tempo to slow down: playback comes first, wait it out.
            if sc_on && crate::soundcloud::check_backoff().is_err() {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            }
            let next = st.genres.queue.lock().unwrap().pop_front();
            let Some((mbid, name)) = next else { break };
            if !st.genres.needs_extras(&mbid, sc_on, st.tokens.get("spotify").is_some()) {
                continue;
            }
            match st.genres.extras(&st, &mbid, &name).await {
                Ok(found) => {
                    let _ = app.emit("genres://sc", found);
                }
                Err(e) => log::warn!("picture/followers for {name}: {e}"),
            }
            tokio::time::sleep(FILL_GAP).await;
        }
        st.genres.filling.store(false, Ordering::SeqCst);
    });
}


/// Genre browsing beyond artists: the genres themselves, and albums and songs in a genre.
impl Genres {
    /// Listen and listener counts from ListenBrainz for recordings or release groups ("recording",
    /// "release-group"), many per request. No account needed.
    async fn popularity(&self, st: &AppState, entity: &str, mbids: &[String]) -> HashMap<String, (Option<u64>, Option<u64>)> {
        let field = entity.replace('-', "_");
        let mut out = HashMap::new();
        for chunk in mbids.chunks(500) {
            wait_turn(&self.lb_gate, Duration::from_millis(1100)).await;
            let mut body = serde_json::Map::new();
            body.insert(format!("{field}_mbids"), json!(chunk));
            let res = st.http.post(format!("{LB}/popularity/{entity}")).header(reqwest::header::USER_AGENT, UA).json(&Value::Object(body)).send().await;
            let Ok(res) = res else { break };
            if !res.status().is_success() {
                log::warn!("ListenBrainz {entity} popularity: HTTP {}", res.status());
                break;
            }
            let Ok(v) = res.json::<Value>().await else { break };
            for x in v.as_array().into_iter().flatten() {
                if let Some(id) = x[format!("{field}_mbid").as_str()].as_str() {
                    out.insert(id.to_string(), (x["total_user_count"].as_u64(), x["total_listen_count"].as_u64()));
                }
            }
        }
        out
    }

    /// Albums and EPs tagged with a genre, most listened first.
    pub async fn tag_albums(&self, st: &AppState, tag: &str) -> Result<Vec<TagAlbum>, String> {
        let tag = clean_tag(tag).ok_or("Not a valid tag")?;
        if let Some((list, at)) = self.cache.lock().unwrap().albums.get(&tag) {
            if fresh(*at, PAGE_FOR) {
                return Ok(list.clone());
            }
        }
        let q = format!("tag:{} AND (primarytype:album OR primarytype:ep) AND status:official", quoted(&tag));
        let v = self.mb(st, "/release-group", &[("query", q), ("limit", "100".into())]).await?.unwrap_or(Value::Null);
        let mut list = albums_of(&v, &tag);
        let ids: Vec<String> = list.iter().map(|a| a.mbid.clone()).collect();
        let counts = self.popularity(st, "release-group", &ids).await;
        for a in &mut list {
            if let Some((users, listens)) = counts.get(&a.mbid) {
                a.listeners = *users;
                a.listens = *listens;
            }
        }
        list.sort_by(|a, b| b.listeners.unwrap_or(0).cmp(&a.listeners.unwrap_or(0)).then(b.votes.cmp(&a.votes)));
        self.cache.lock().unwrap().albums.insert(tag, (list.clone(), now_ms()));
        self.save();
        Ok(list)
    }

    /// Songs for a genre: the most played songs of its best-matching artists first (three each),
    /// then songs tagged with the genre itself, most played first.
    pub async fn tag_songs(&self, app: &AppHandle, st: &AppState, tag: &str) -> Result<Vec<TagSong>, String> {
        let tag = clean_tag(tag).ok_or("Not a valid tag")?;
        if let Some((list, at)) = self.cache.lock().unwrap().songs.get(&tag) {
            if fresh(*at, PAGE_FOR) {
                return Ok(list.clone());
            }
        }
        let mut artists = self.tag_artists(app, st, &tag).await?;
        artists.sort_by(|a, b| b.votes.cmp(&a.votes).then(b.listeners.unwrap_or(0).cmp(&a.listeners.unwrap_or(0))));
        artists.truncate(8);

        // Each artist's songs (a sample for very prolific ones), ranked by ListenBrainz listens.
        let mut by_artist: Vec<Vec<TagSong>> = vec![];
        for a in &artists {
            let q = format!("arid:{} AND status:official AND NOT secondarytype:live AND NOT secondarytype:compilation", a.mbid);
            match self.mb(st, "/recording", &[("query", q), ("limit", "100".into())]).await {
                Ok(Some(v)) => by_artist.push(songs_of(&v, "top")),
                Ok(None) => {}
                Err(e) => log::warn!("songs for {}: {e}", a.name), // one busy moment shouldn't sink the page
            }
        }
        let tagged_q = format!("tag:{}", quoted(&tag));
        let mut tagged = match self.mb(st, "/recording", &[("query", tagged_q), ("limit", "100".into())]).await {
            Ok(v) => v.map(|v| songs_of(&v, "tagged")).unwrap_or_default(),
            Err(e) if by_artist.is_empty() => return Err(e),
            Err(_) => vec![],
        };

        let ids: Vec<String> = by_artist.iter().flatten().chain(tagged.iter()).map(|s| s.mbid.clone()).collect();
        let counts = self.popularity(st, "recording", &ids).await;
        let fill = |s: &mut TagSong| {
            if let Some((users, listens)) = counts.get(&s.mbid) {
                s.listeners = *users;
                s.listens = *listens;
            }
        };
        let by_listens = |a: &TagSong, b: &TagSong| b.listens.unwrap_or(0).cmp(&a.listens.unwrap_or(0));

        let mut out: Vec<TagSong> = vec![];
        let mut seen = std::collections::HashSet::new();
        for mut songs in by_artist {
            songs.iter_mut().for_each(fill);
            songs.sort_by(by_listens);
            let mut took = 0;
            for s in songs.into_iter().filter(|s| s.listens.unwrap_or(0) > 0) {
                if took == 3 {
                    break;
                }
                if seen.insert(song_key(&s)) {
                    out.push(s);
                    took += 1;
                }
            }
        }
        tagged.iter_mut().for_each(fill);
        tagged.sort_by(by_listens);
        let mut took = 0;
        for s in tagged {
            if took == 16 {
                break;
            }
            if seen.insert(song_key(&s)) {
                out.push(s);
                took += 1;
            }
        }
        self.cache.lock().unwrap().songs.insert(tag, (out.clone(), now_ms()));
        self.save();
        Ok(out)
    }

    /// Every genre MusicBrainz knows (about 2,000), for the search box.
    pub async fn genre_names(&self, st: &AppState) -> Result<Vec<String>, String> {
        {
            let c = self.cache.lock().unwrap();
            if !c.genre_names.0.is_empty() && fresh(c.genre_names.1, 30 * DAY) {
                return Ok(c.genre_names.0.clone());
            }
        }
        let mut names: Vec<String> = vec![];
        let mut offset = 0u64;
        for _ in 0..40 {
            let Some(v) = self.mb(st, "/genre/all", &[("limit", "100".into()), ("offset", offset.to_string())]).await? else { break };
            let page: Vec<String> = v["genres"].as_array().into_iter().flatten().filter_map(|g| clean_tag(g["name"].as_str()?)).collect();
            if page.is_empty() {
                break;
            }
            offset += page.len() as u64;
            names.extend(page);
            if offset >= v["genre-count"].as_u64().unwrap_or(0) {
                break;
            }
        }
        names.sort();
        names.dedup();
        if !names.is_empty() {
            self.cache.lock().unwrap().genre_names = (names.clone(), now_ms());
            self.save();
        }
        Ok(names)
    }

    /// Whether an artist's tags are saved (and recent).
    pub(crate) fn has_tags(&self, mbid: &str) -> bool {
        self.cache.lock().unwrap().tags.get(mbid).is_some_and(|(_, at)| fresh(*at, TAGS_FOR))
    }

    /// The genres of the artists you follow, by how many of them have it, from what's already been
    /// looked up (Release Radar looks everyone up in the background). Also how many are still to do.
    pub fn my_genres(&self, artists: &[(String, String)]) -> Value {
        let c = self.cache.lock().unwrap();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut pending = 0;
        for (source, id) in artists {
            let Some((mbid, _)) = c.ids.get(&format!("{source}:{id}")) else {
                pending += 1;
                continue;
            };
            if mbid.is_empty() {
                continue;
            }
            let Some((tags, _)) = c.tags.get(mbid) else {
                pending += 1;
                continue;
            };
            for t in tags.iter().filter(|t| t.genre) {
                *counts.entry(t.name.as_str()).or_default() += 1;
            }
        }
        let mut list: Vec<(&str, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        list.truncate(24);
        json!({
            "genres": list.iter().map(|(name, n)| json!({ "name": name, "artists": n })).collect::<Vec<_>>(),
            "pending": pending,
            "followed": artists.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albums_and_songs_are_read() {
        let v = json!({ "release-groups": [
            { "id": "f27ec8db-af05-4f36-916e-3d57f91ecf5e", "title": "Blonde", "primary-type": "Album", "first-release-date": "2016-08-20",
              "artist-credit": [{ "name": "Frank Ocean", "joinphrase": "", "artist": { "id": "e520459c-dff4-491d-a6e4-c97be35e0044" } }],
              "tags": [{ "name": "Alternative R&B", "count": 4 }] },
            { "id": "f27ec8db-af05-4f36-916e-3d57f91ecf5f", "title": "A Single", "primary-type": "Single" }
        ]});
        let a = albums_of(&v, "alternative r&b");
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].title.as_str(), a[0].artist.as_str(), a[0].year.as_str(), a[0].votes), ("Blonde", "Frank Ocean", "2016", 4));
        let r = json!({ "recordings": [
            { "id": "13dd61c7-ce73-4e97-9f0c-9f0e53144411", "title": "Closer", "length": 373133, "isrcs": ["USIR19400001"],
              "artist-credit": [{ "name": "A", "joinphrase": " & " }, { "name": "B" }], "releases": [{ "id": "ba8701ba-dc7c-4bca-9c83-846ee8c3d576", "title": "TDS" }] },
            { "id": "13dd61c7-ce73-4e97-9f0c-9f0e53144412", "title": "Video", "video": true }
        ]});
        let s = songs_of(&r, "top");
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].artist.as_str(), s[0].isrc.as_str(), s[0].album.as_str()), ("A & B", "USIR19400001", "TDS"));
        assert_eq!(song_key(&TagSong { title: "Closer (Live)".into(), ..s[0].clone() }), song_key(&s[0]));
    }

    #[test]
    fn mbids_and_tags_are_checked() {
        assert!(is_mbid("f27ec8db-af05-4f36-916e-3d57f91ecf5e"));
        assert!(!is_mbid("f27ec8db-af05-4f36-916e-3d57f91ecf5"));
        assert!(!is_mbid("f27ec8dbXaf05-4f36-916e-3d57f91ecf5e"));
        assert_eq!(clean_tag("  Deep   House "), Some("deep house".into()));
        assert_eq!(clean_tag(""), None);
        assert_eq!(quoted("a \"b\" \\"), "\"a \\\"b\\\" \\\\\"");
    }

    #[test]
    fn links_tags_and_pages_are_read() {
        let v = json!({
            "relations": [
                { "url": { "resource": "https://open.spotify.com/artist/2CIMQHirSU0MQqyYHq0eOx?si=x" } },
                { "url": { "resource": "https://soundcloud.com/deadmau5/" } }
            ],
            "genres": [{ "name": "Electro House", "count": 7 }, { "name": "progressive house", "count": 12 }],
            "tags": [{ "name": "progressive house", "count": 12 }, { "name": "canadian", "count": 3 }, { "name": "meh", "count": 0 }]
        });
        let l = links_of(&v);
        assert_eq!(l.spotify.as_deref(), Some("2CIMQHirSU0MQqyYHq0eOx"));
        assert_eq!(l.soundcloud.as_deref(), Some("https://soundcloud.com/deadmau5"));
        let t = tags_of(&v);
        assert_eq!(t.iter().map(|x| (x.name.as_str(), x.genre)).collect::<Vec<_>>(), vec![("progressive house", true), ("electro house", true), ("canadian", false)]);

        let page = json!({ "artists": [
            { "id": "f27ec8db-af05-4f36-916e-3d57f91ecf5e", "name": "deadmau5", "country": "CA", "tags": [{ "name": "Progressive House", "count": 9 }] },
            { "id": "not-an-id", "name": "nope" }
        ]});
        let a = tag_artists_of(&page, "progressive house");
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].votes, a[0].note.as_str()), (9, "CA"));
    }
}
