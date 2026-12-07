//! Release Radar: what the artists you follow have put out lately, and what's coming.
//!
//! - Out now: the last 8 weeks of releases from the artists you follow.
//!   - ListenBrainz's list of fresh releases (MusicBrainz data, free, no account, no Spotify
//!     requests), matched to everyone you follow. Volunteers add these, so it misses some,
//!     mostly singles from smaller artists.
//!   - Spotify, artist by artist (their albums and singles, plus features and compilations if you
//!     ask for them): only when you press "Check Spotify", within Release Radar's share of
//!     Spotify's small daily allowance, or by itself in the background if you turn that on.
//!     Spotify has no "new from who I follow" list for apps like Tempo, so it's a request or two
//!     per artist, and artist pages seem to have their own, smaller allowance.
//!   - New uploads from the people you follow on SoundCloud (one feed).
//! - Coming soon: the same ListenBrainz list, up to 90 days ahead.
//!
//! Checked slowly, so it never gets in the way of playback, waiting whenever a service asks Tempo
//! to slow down. Saved in `radar.json`.
use crate::settings::{now_ms, write_atomic};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const LB: &str = "https://api.listenbrainz.org/1";
const HOUR: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;
/// How far back Out now goes (counted from today, not by calendar month).
pub const WINDOW_DAYS: i64 = 56;
/// How far ahead Coming soon looks (the most ListenBrainz returns).
const AHEAD_DAYS: i64 = 90;
/// Each followed Spotify artist is checked every other day: most artists release rarely, and
/// Spotify's limit for apps like Tempo is low.
const ARTIST_EVERY: u64 = 44 * HOUR;
/// Albums come out far less often than singles (and usually after one), so an artist's albums are
/// looked at on every third check. That makes a check usually 1 request instead of 2.
const ALBUMS_EVERY: u64 = 5 * 24 * HOUR;
const FEED_EVERY: u64 = 6 * HOUR;
/// ListenBrainz's list (Out now and Coming soon): one request, so it's checked often.
const UPCOMING_EVERY: u64 = 6 * HOUR;
/// Who you follow on Spotify is looked up again once a day (a few requests).
const FOLLOWING_EVERY: u64 = 24 * HOUR;
/// "Check Spotify" skips artists checked less than this long ago.
const MANUAL_EVERY: u64 = 20 * HOUR;
/// Between Spotify requests when you pressed "Check Spotify" (in the background: 12 s).
const MANUAL_GAP: Duration = Duration::from_secs(3);
/// Between MusicBrainz lookups. (Spotify requests are paced by `spotify::background_turn`.)
const GAP: Duration = Duration::from_secs(2);
/// How many SoundCloud follows (most recent first) get looked up on MusicBrainz for Coming soon.
const SC_UPCOMING_MAX: usize = 300;
/// Pages of 10 per kind of release, per artist (a very busy artist: 20 singles in 8 weeks).
const MAX_PAGES: u32 = 2;

/// The followed artist a release was found through.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Followed {
    pub source: String,
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// "sp:album:<id>" or "sc:<urn>".
    pub id: String,
    pub source: String,
    /// album, ep, single, compilation, feature (Spotify), track or album (SoundCloud).
    pub kind: String,
    pub title: String,
    pub artist: String,
    /// YYYY-MM-DD.
    pub date: String,
    #[serde(default)]
    pub artwork: String,
    #[serde(default)]
    pub link: String,
    /// What opens it: a Spotify album id or a SoundCloud playlist urn.
    #[serde(default)]
    pub open_id: String,
    #[serde(default)]
    pub count: u32,
    /// Its songs (Spotify releases, and a SoundCloud upload's one song).
    #[serde(default)]
    pub tracks: Vec<Value>,
    #[serde(default)]
    pub tracks_known: bool,
    pub followed: Followed,
    /// When Tempo first saw it (0: found on an artist's first check, so not "new since last time").
    #[serde(default)]
    pub found_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Upcoming {
    /// MusicBrainz release group.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub date: String,
    pub kind: String,
    #[serde(default)]
    pub artwork: String,
    pub link: String,
    pub followed: Followed,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Cache {
    /// "sp:<artist id>", "feed", "upcoming" → when last checked.
    #[serde(default)]
    checked: HashMap<String, u64>,
    /// Whether the checks so far included features and compilations.
    #[serde(default)]
    features: bool,
    #[serde(default)]
    releases: HashMap<String, Release>,
    #[serde(default)]
    upcoming: Vec<Upcoming>,
    /// When you last opened Release Radar.
    #[serde(default)]
    seen_at: u64,
    /// Everyone you follow, as of the last check (for "Your genres").
    #[serde(default)]
    followed: Vec<Followed>,
}

pub struct Radar {
    path: PathBuf,
    cache: Mutex<Cache>,
    running: AtomicBool,
    /// (done, total, what) while checking.
    progress: Mutex<Option<(usize, usize, String)>>,
    /// Why something couldn't be checked, by what ("spotify", "soundcloud", "upcoming").
    notes: Mutex<HashMap<&'static str, String>>,
    /// "Check Spotify" was pressed: the next run asks Spotify.
    manual: AtomicBool,
}

// ---------------------------------------------------------------- dates

/// Days since 1970-01-01 (proleptic Gregorian calendar).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// "YYYY-MM-DD" → day number.
pub fn day_of(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = date.get(..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    let d: i64 = date.get(8..10)?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

pub fn ymd(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn today() -> i64 {
    (now_ms() / DAY_MS) as i64
}

/// Spotify's release date at its precision: a month counts as its 1st; a bare year is too vague.
fn sp_date(date: &str, precision: Option<&str>) -> Option<String> {
    match precision.unwrap_or("day") {
        "day" => day_of(date).map(|_| date[..10].to_string()),
        "month" => day_of(&format!("{}-01", date.get(..7)?)).map(ymd),
        _ => None,
    }
}

/// Titles compared loosely: "Song (feat. X)" and "SONG" are the same name.
fn loose(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.to_lowercase().chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            c if depth == 0 && c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Spotify's kind of release. Spotify calls EPs singles; 4 or more songs makes it an EP.
fn sp_kind(a: &Value) -> &'static str {
    match a["album_group"].as_str().or(a["album_type"].as_str()).unwrap_or("album") {
        "appears_on" => "feature",
        "compilation" => "compilation",
        "single" if a["total_tracks"].as_u64().unwrap_or(1) >= 4 => "ep",
        "single" => "single",
        _ => "album",
    }
}

fn sp_release(a: &Value, who: &Followed) -> Option<Release> {
    let id = a["id"].as_str().filter(|i| !i.is_empty())?;
    let date = sp_date(a["release_date"].as_str()?, a["release_date_precision"].as_str())?;
    Some(Release {
        id: format!("sp:album:{id}"),
        source: "spotify".into(),
        kind: sp_kind(a).into(),
        title: a["name"].as_str().unwrap_or_default().to_string(),
        artist: a["artists"].as_array().map(|x| x.iter().filter_map(|y| y["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
        date,
        artwork: a["images"][0]["url"].as_str().unwrap_or_default().to_string(),
        link: a["external_urls"]["spotify"].as_str().unwrap_or_default().to_string(),
        open_id: id.to_string(),
        count: a["total_tracks"].as_u64().unwrap_or(0) as u32,
        tracks: vec![],
        tracks_known: false,
        followed: who.clone(),
        found_at: 0,
    })
}

/// A SoundCloud upload from `soundcloud::followed_uploads`.
fn sc_release(u: &Value) -> Option<Release> {
    let who = Followed {
        source: "soundcloud".into(),
        id: u["user"]["id"].as_str().unwrap_or_default().to_string(),
        name: u["user"]["name"].as_str().unwrap_or_default().to_string(),
    };
    let date = u["date"].as_str().filter(|d| day_of(d).is_some())?.to_string();
    if let Some(t) = u.get("track").filter(|t| t.is_object()) {
        let urn = t["urn"].as_str()?;
        return Some(Release {
            id: format!("sc:{urn}"),
            source: "soundcloud".into(),
            kind: "track".into(),
            title: t["title"].as_str().unwrap_or_default().to_string(),
            artist: t["artist"].as_str().unwrap_or_default().to_string(),
            date,
            artwork: t["artwork"].as_str().unwrap_or_default().to_string(),
            link: t["link"].as_str().unwrap_or_default().to_string(),
            open_id: String::new(),
            count: 1,
            tracks: vec![t.clone()],
            tracks_known: true,
            followed: who,
            found_at: 0,
        });
    }
    let set = u.get("set").filter(|s| s.is_object())?;
    let urn = set["id"].as_str()?;
    let kind = match u["setType"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
        "ep" => "ep",
        "single" => "single",
        _ => "album",
    };
    Some(Release {
        id: format!("sc:{urn}"),
        source: "soundcloud".into(),
        kind: kind.into(),
        title: set["name"].as_str().unwrap_or_default().to_string(),
        artist: who.name.clone(),
        date,
        artwork: set["artwork"].as_str().unwrap_or_default().to_string(),
        link: u["link"].as_str().unwrap_or_default().to_string(),
        open_id: urn.to_string(),
        count: set["count"].as_u64().unwrap_or(0) as u32,
        tracks: vec![],
        tracks_known: false,
        followed: who,
        found_at: 0,
    })
}

/// One entry of ListenBrainz's fresh releases, kept only while matching.
struct Fresh {
    group: String,
    title: String,
    credit: String,
    mbids: Vec<String>,
    date: String,
    kind: &'static str,
    artwork: String,
}

fn fresh_of(r: &Value) -> Option<Fresh> {
    let group = r["release_group_mbid"].as_str().filter(|m| crate::genres::is_mbid(m))?.to_string();
    let date = r["release_date"].as_str().filter(|d| day_of(d).is_some())?.to_string();
    let kind = match (r["release_group_primary_type"].as_str(), r["release_group_secondary_type"].as_str()) {
        (_, Some("Compilation")) => "compilation",
        (Some("Album"), _) => "album",
        (Some("EP"), _) => "ep",
        (Some("Single"), _) => "single",
        _ => return None, // broadcasts, "other"
    };
    let artwork = match (r["caa_release_mbid"].as_str(), r["caa_id"].as_u64()) {
        (Some(m), Some(id)) if crate::genres::is_mbid(m) => format!("https://coverartarchive.org/release/{m}/{id}-250.jpg"),
        _ => String::new(),
    };
    Some(Fresh {
        group,
        title: r["release_name"].as_str().unwrap_or_default().to_string(),
        credit: r["artist_credit_name"].as_str().unwrap_or_default().to_string(),
        mbids: r["artist_mbids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect(),
        date,
        kind,
        artwork,
    })
}

/// The names in an artist credit like "A & B feat. C".
fn credit_names(credit: &str) -> Vec<String> {
    let mut s = format!(" {} ", credit.to_lowercase());
    for sep in [" feat. ", " feat ", " ft. ", " with ", " x ", " & ", " and ", ", "] {
        s = s.replace(sep, "\u{1}");
    }
    s.split('\u{1}').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// Upcoming releases by the artists you follow. An artist matches by their MusicBrainz id; one
/// MusicBrainz couldn't place (no link, or two artists with that name) matches by exact name.
fn match_upcoming(fresh: &[Fresh], followed: &[(Followed, Option<String>)]) -> Vec<Upcoming> {
    let by_mbid: HashMap<&str, &Followed> = followed.iter().filter_map(|(f, m)| Some((m.as_deref()?, f))).collect();
    let by_name: HashMap<String, &Followed> =
        followed.iter().filter(|(_, m)| m.is_none()).map(|(f, _)| (f.name.trim().to_lowercase(), f)).filter(|(n, _)| n.chars().count() >= 2).collect();
    let mut out: Vec<Upcoming> = vec![];
    for r in fresh {
        let who = r.mbids.iter().find_map(|m| by_mbid.get(m.as_str()).copied()).or_else(|| credit_names(&r.credit).iter().find_map(|n| by_name.get(n).copied()));
        let Some(who) = who else { continue };
        if out.iter().any(|u| u.id == r.group) {
            continue;
        }
        out.push(Upcoming {
            id: r.group.clone(),
            title: r.title.clone(),
            artist: r.credit.clone(),
            date: r.date.clone(),
            kind: r.kind.into(),
            artwork: r.artwork.clone(),
            link: format!("https://musicbrainz.org/release-group/{}", r.group),
            followed: who.clone(),
        });
    }
    out.sort_by(|a, b| a.date.cmp(&b.date).then(a.artist.cmp(&b.artist)));
    out
}

impl Radar {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join("radar.json");
        let cache = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self {
            path,
            cache: Mutex::new(cache),
            running: AtomicBool::new(false),
            progress: Mutex::new(None),
            notes: Mutex::new(HashMap::new()),
            manual: AtomicBool::new(false),
        }
    }

    fn save(&self) {
        let bytes = {
            let mut c = self.cache.lock().unwrap();
            let oldest = ymd(today() - WINDOW_DAYS - 7);
            c.releases.retain(|_, r| r.date >= oldest);
            let now = ymd(today());
            c.upcoming.retain(|u| u.date >= now);
            serde_json::to_vec(&*c)
        };
        if let Ok(b) = bytes {
            if let Err(e) = write_atomic(&self.path, b) {
                log::warn!("radar cache: {e}");
            }
        }
    }

    fn due(&self, key: &str, every: u64) -> bool {
        self.cache.lock().unwrap().checked.get(key).is_none_or(|at| now_ms().saturating_sub(*at) >= every)
    }

    fn mark(&self, key: &str) {
        self.cache.lock().unwrap().checked.insert(key.to_string(), now_ms());
    }

    fn set_progress(&self, app: &AppHandle, p: Option<(usize, usize, &str)>) {
        *self.progress.lock().unwrap() = p.map(|(d, t, w)| (d, t, w.to_string()));
        let _ = app.emit("radar://update", ());
    }

    fn note(&self, what: &'static str, msg: Option<String>) {
        let mut n = self.notes.lock().unwrap();
        match msg {
            Some(m) => n.insert(what, m),
            None => n.remove(what),
        };
    }

    /// Adds or refreshes a release, keeping when it was first seen and its songs.
    fn put(&self, mut r: Release, first_check: bool) -> bool {
        let mut guard = self.cache.lock().unwrap();
        let releases = &mut guard.releases;
        let old = releases.get(&r.id).map(|o| (o.found_at, o.tracks_known.then(|| o.tracks.clone())));
        let new = old.is_none();
        match old {
            Some((found_at, tracks)) => {
                r.found_at = found_at;
                if let (Some(t), false) = (tracks, r.tracks_known) {
                    r.tracks = t;
                    r.tracks_known = true;
                }
            }
            None => r.found_at = if first_check { 0 } else { now_ms() },
        }
        releases.insert(r.id.clone(), r);
        new
    }

    /// What the page shows.
    pub fn view(&self, features: bool) -> Value {
        let c = self.cache.lock().unwrap();
        let from = ymd(today() - WINDOW_DAYS);
        let now = ymd(today());
        // A release ListenBrainz listed that Spotify or SoundCloud also found shows once, as theirs
        // (it plays from there and says how many songs it has).
        let from_services: HashSet<(String, String)> = c
            .releases
            .values()
            .filter(|r| r.source != "listenbrainz")
            .map(|r| (r.followed.name.to_lowercase(), loose(&r.title)))
            .collect();
        let mut releases: Vec<&Release> = c
            .releases
            .values()
            .filter(|r| r.date >= from && r.date <= now)
            .filter(|r| features || !matches!(r.kind.as_str(), "feature" | "compilation"))
            .filter(|r| r.source != "listenbrainz" || !from_services.contains(&(r.followed.name.to_lowercase(), loose(&r.title))))
            .collect();
        releases.sort_by(|a, b| b.date.cmp(&a.date).then(b.found_at.cmp(&a.found_at)).then(a.artist.cmp(&b.artist)));
        // Coming soon drops an album once it's out on Spotify or SoundCloud (same artist and title).
        let out_now: HashSet<(String, String)> = c.releases.values().map(|r| (r.followed.name.to_lowercase(), loose(&r.title))).collect();
        let upcoming: Vec<&Upcoming> = c
            .upcoming
            .iter()
            .filter(|u| u.date >= now)
            .filter(|u| features || u.kind != "compilation")
            .filter(|u| !out_now.contains(&(u.followed.name.to_lowercase(), loose(&u.title))))
            .collect();
        let progress = self.progress.lock().unwrap().clone();
        json!({
            "releases": releases,
            "upcoming": upcoming,
            "checking": progress.map(|(done, total, what)| json!({ "done": done, "total": total, "what": what })),
            "checkedAt": c.checked.values().max(),
            "seenAt": c.seen_at,
            "windowDays": WINDOW_DAYS,
            "spotifyLeft": crate::spotify::radar_left(),
            "spotifyMax": crate::spotify::BACKGROUND_PER_DAY,
            "notes": self.notes.lock().unwrap().values().cloned().collect::<Vec<_>>(),
        })
    }

    /// How many releases turned up since you last opened Release Radar.
    pub fn unseen(&self, features: bool) -> usize {
        let c = self.cache.lock().unwrap();
        let from = ymd(today() - WINDOW_DAYS);
        c.releases
            .values()
            .filter(|r| r.found_at > c.seen_at && r.date >= from)
            .filter(|r| features || !matches!(r.kind.as_str(), "feature" | "compilation"))
            .count()
    }

    pub fn mark_seen(&self) {
        self.cache.lock().unwrap().seen_at = now_ms();
        self.save();
    }

    /// Who you follow on Spotify and SoundCloud: (source, id).
    pub fn followed(&self) -> Vec<(String, String)> {
        self.cache.lock().unwrap().followed.iter().map(|f| (f.source.clone(), f.id.clone())).collect()
    }

    /// "Check Spotify" was pressed.
    pub fn want_spotify(&self) {
        self.manual.store(true, Ordering::SeqCst);
    }

    /// When an artist was last checked on Spotify (0: never).
    fn checked_at(&self, key: &str) -> u64 {
        self.cache.lock().unwrap().checked.get(key).copied().unwrap_or(0)
    }

    /// Check everything again now.
    pub fn reset(&self) {
        self.cache.lock().unwrap().checked.clear();
    }
}

/// Waits while a service has asked Tempo to slow down (playback comes first).
async fn wait_for_services() {
    while crate::spotify::busy() || crate::soundcloud::check_backoff().is_err() {
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// One Spotify artist: their releases from the window, newest first, a few at a time.
async fn check_artist(st: &AppState, who: &Followed, features: bool, albums: bool, gap: Duration) -> Result<Vec<Release>, String> {
    let from = ymd(today() - WINDOW_DAYS);
    let mut groups = vec!["single"];
    if albums {
        groups.insert(0, "album");
    }
    if features {
        groups.extend(["appears_on", "compilation"]);
    }
    let mut out = vec![];
    for g in groups {
        let mut offset = 0;
        for _ in 0..MAX_PAGES {
            crate::spotify::background_turn_every(gap).await;
            let v = crate::spotify::artist_releases(st, &who.id, g, offset).await?;
            let items = v["items"].as_array().cloned().unwrap_or_default();
            let mut older = false;
            for a in &items {
                match sp_release(a, who) {
                    Some(r) if r.date >= from => out.push(r),
                    Some(_) => older = true,
                    None => {}
                }
            }
            if older || items.is_empty() || v["next"].is_null() {
                break;
            }
            offset += items.len() as u32;
        }
    }
    Ok(out)
}

/// Who you follow on Spotify: from the last look if it's less than a day old (it's several
/// requests), else asked again.
async fn spotify_follows(st: &AppState, radar: &Radar) -> Result<Vec<Followed>, String> {
    let saved: Vec<Followed> = radar.cache.lock().unwrap().followed.iter().filter(|f| f.source == "spotify").cloned().collect();
    if !saved.is_empty() && !radar.due("following", FOLLOWING_EVERY) {
        return Ok(saved);
    }
    let list = crate::spotify::followed_artists(st).await?;
    let out: Vec<Followed> = list
        .iter()
        .filter_map(|a| Some(Followed { source: "spotify".into(), id: a["id"].as_str()?.to_string(), name: a["name"].as_str().unwrap_or_default().to_string() }))
        .collect();
    {
        let mut c = radar.cache.lock().unwrap();
        c.followed.retain(|f| f.source != "spotify");
        c.followed.extend(out.iter().cloned());
    }
    radar.mark("following");
    Ok(out)
}

/// A release out now that ListenBrainz listed for someone you follow.
fn lb_release(u: Upcoming) -> Release {
    Release {
        id: format!("mb:{}", u.id),
        source: "listenbrainz".into(),
        kind: u.kind,
        title: u.title,
        artist: u.artist,
        date: u.date,
        artwork: u.artwork,
        link: u.link,
        open_id: u.id,
        count: 0,
        tracks: vec![],
        tracks_known: false,
        followed: u.followed,
        found_at: 0,
    }
}

async fn run(app: &AppHandle) {
    let st = app.state::<AppState>();
    let radar = &st.radar;
    let features = st.settings().radar_features;
    {
        let mut c = radar.cache.lock().unwrap();
        if c.features != features {
            // Features were turned on or off: everyone gets checked again.
            c.features = features;
            c.checked.retain(|k, _| !k.starts_with("sp:"));
            if !features {
                c.releases.retain(|_, r| !matches!(r.kind.as_str(), "feature" | "compilation"));
            }
        }
    }
    let mut followed: Vec<Followed> = vec![];

    // 1. Spotify: the artists you follow ("sp:all" marks a finished round; an interrupted one
    // carries on where it stopped, since each artist keeps its own time).
    let sp_connected = st.tokens.get("spotify").is_some();
    let sp_on = crate::spotify::can_read_follows(&st);
    radar.note(
        "spotify-scope",
        (sp_connected && !sp_on).then(|| "Reconnect Spotify once (Settings → Spotify) so Tempo can see the artists you follow.".to_string()),
    );
    // Asking Spotify about each artist: when you pressed "Check Spotify", or by itself if you
    // turned that on. Either way within Release Radar's share of Spotify's daily allowance.
    let manual = radar.manual.swap(false, Ordering::SeqCst);
    let auto = st.settings().radar_spotify_auto;
    if sp_on && (manual || (auto && radar.due("sp:all", ARTIST_EVERY))) {
        match spotify_follows(&st, radar).await {
            Ok(list) => {
                radar.note("spotify", None);
                followed = list;
                // Unfollowed artists drop out.
                let ids: HashSet<&str> = followed.iter().map(|f| f.id.as_str()).collect();
                radar.cache.lock().unwrap().releases.retain(|_, r| r.source != "spotify" || ids.contains(r.followed.id.as_str()));
                // Longest-unchecked first, so pressing the button again carries on from there.
                let every = if manual { MANUAL_EVERY } else { ARTIST_EVERY };
                let mut todo: Vec<&Followed> = followed.iter().filter(|f| radar.due(&format!("sp:{}", f.id), every)).collect();
                todo.sort_by_key(|f| radar.checked_at(&format!("sp:{}", f.id)));
                let gap = if manual { MANUAL_GAP } else { Duration::from_secs(12) };
                let total = todo.len();
                let mut checked = 0;
                let mut finished = true;
                for (i, who) in todo.into_iter().enumerate() {
                    // An artist takes 1 request (2 when their albums are due): stop while there's
                    // room for a whole one. The rest carry on next time.
                    if crate::spotify::radar_left() < 3 || crate::spotify::catalog_blocked() {
                        finished = false;
                        break;
                    }
                    radar.set_progress(app, Some((i, total, "Checking the artists you follow on Spotify")));
                    wait_for_services().await;
                    let key = format!("sp:{}", who.id);
                    let first = !radar.cache.lock().unwrap().checked.contains_key(&key);
                    let album_key = format!("spa:{}", who.id);
                    let albums = first || radar.due(&album_key, ALBUMS_EVERY);
                    match check_artist(&st, who, features, albums, gap).await {
                        Ok(found) => {
                            for r in found {
                                radar.put(r, first);
                            }
                            radar.mark(&key);
                            if albums {
                                radar.mark(&album_key);
                            }
                            checked += 1;
                        }
                        Err(e) => {
                            log::warn!("radar: {}: {e}", who.name);
                            if crate::spotify::catalog_blocked() {
                                finished = false;
                                break; // Spotify asked Tempo to wait: no point trying the rest
                            }
                        }
                    }
                    if i % 10 == 9 {
                        radar.save();
                    }
                }
                let never = followed.iter().filter(|f| radar.checked_at(&format!("sp:{}", f.id)) == 0).count();
                let blocked = crate::spotify::catalog_blocked();
                radar.note(
                    "spotify-pace",
                    (!finished).then(|| {
                        if blocked {
                            return format!(
                                "Checked {checked} artists on Spotify this time. Spotify asked Tempo to wait before asking about artists again; the rest wait until then."
                            );
                        }
                        format!(
                            "Checked {checked} artists on Spotify this time{}. Release Radar asks Spotify at most {} times a day, and stops once Tempo has opened {} artist and album pages in a day (Spotify allows only about 110), so the rest wait for {}.",
                            if never > 0 { format!(" ({never} of the {} you follow not yet)", followed.len()) } else { String::new() },
                            crate::spotify::BACKGROUND_PER_DAY,
                            crate::spotify::CATALOG_BACKGROUND_MAX,
                            if auto { "the next days" } else { "another press of Check Spotify, once there's room again" }
                        )
                    }),
                );
                if finished && auto {
                    radar.mark("sp:all");
                }
                radar.save();
            }
            Err(e) => radar.note("spotify", Some(e)),
        }
    }

    // 2. SoundCloud: new uploads from the people you follow (one feed, a few requests).
    let sc_on = crate::scweb::active(&st) || st.tokens.get("soundcloud").is_some();
    if sc_on && radar.due("feed", FEED_EVERY) {
        radar.set_progress(app, Some((0, 1, "Checking new uploads on SoundCloud")));
        wait_for_services().await;
        let first = !radar.cache.lock().unwrap().checked.contains_key("feed");
        match crate::soundcloud::followed_uploads(&st, &ymd(today() - WINDOW_DAYS)).await {
            Ok(items) => {
                let fresh: Vec<Release> = items.iter().filter_map(sc_release).collect();
                let ids: HashSet<String> = fresh.iter().map(|r| r.id.clone()).collect();
                // The feed covers the whole window, so it replaces what was there.
                radar.cache.lock().unwrap().releases.retain(|id, r| r.source != "soundcloud" || ids.contains(id));
                for r in fresh {
                    radar.put(r, first);
                }
                radar.mark("feed");
                radar.note("soundcloud", None);
                radar.save();
            }
            Err(e) => {
                log::warn!("radar: SoundCloud: {e}");
                radar.note("soundcloud", Some(format!("Couldn't check SoundCloud: {e}")));
            }
        }
    }

    // 3. Coming soon: ListenBrainz's upcoming releases, matched to who you follow.
    if (sp_on || sc_on) && radar.due("upcoming", UPCOMING_EVERY) {
        radar.set_progress(app, Some((0, 1, "Looking for upcoming releases")));
        if followed.is_empty() && sp_on {
            match spotify_follows(&st, radar).await {
                Ok(list) => followed = list,
                Err(e) => log::warn!("radar: Spotify follows: {e}"),
            }
        }
        match fetch_fresh(&st).await {
            Ok(fresh) => {
                // (artist, their SoundCloud profile link)
                let mut who: Vec<(Followed, Option<String>)> = followed.iter().map(|f| (f.clone(), None)).collect();
                if sc_on {
                    if let Ok(list) = crate::soundcloud::followings(&st).await {
                        who.extend(list.iter().take(SC_UPCOMING_MAX).filter_map(|p| {
                            let f = Followed { source: "soundcloud".into(), id: p["id"].as_str()?.to_string(), name: p["name"].as_str().unwrap_or_default().to_string() };
                            Some((f, p["link"].as_str().map(String::from)))
                        }));
                    }
                }
                radar.cache.lock().unwrap().followed = who.iter().map(|(f, _)| f.clone()).collect();
                // Each artist's MusicBrainz id and genres: looked up once (saved for weeks), through
                // the same one-a-second queue as genre tags. The genres feed "Your genres".
                let mut placed: Vec<(Followed, Option<String>)> = vec![];
                let total = who.len();
                for (i, (f, link)) in who.into_iter().enumerate() {
                    let cached = st.genres.cached_mbid(&f.source, &f.id);
                    let needs = match &cached {
                        None => true,
                        Some(Some(m)) => !st.genres.has_tags(m),
                        Some(None) => false,
                    };
                    let mbid = if needs {
                        if i % 5 == 0 {
                            radar.set_progress(app, Some((i, total, "Matching the artists you follow to upcoming releases")));
                        }
                        wait_for_services().await;
                        let found = st.genres.artist_tags(&st, &f.source, &f.id, &f.name, link.as_deref()).await;
                        tokio::time::sleep(GAP).await;
                        match found {
                            Ok(v) => v["mbid"].as_str().map(String::from),
                            Err(_) => cached.flatten(),
                        }
                    } else {
                        cached.flatten()
                    };
                    placed.push((f, mbid));
                }
                // Out now and Coming soon from the same list.
                let today_s = ymd(today());
                let (out_now, ahead): (Vec<Upcoming>, Vec<Upcoming>) = match_upcoming(&fresh, &placed).into_iter().partition(|u| u.date <= today_s);
                let first = !radar.cache.lock().unwrap().checked.contains_key("lb-out");
                {
                    let mut c = radar.cache.lock().unwrap();
                    c.upcoming = ahead;
                    let keep: HashSet<String> = out_now.iter().map(|u| format!("mb:{}", u.id)).collect();
                    c.releases.retain(|id, r| r.source != "listenbrainz" || keep.contains(id));
                }
                for u in out_now {
                    radar.put(lb_release(u), first);
                }
                radar.mark("lb-out");
                radar.mark("upcoming");
                radar.note("upcoming", None);
                radar.save();
            }
            Err(e) => {
                log::warn!("radar: ListenBrainz: {e}");
                radar.note("upcoming", Some("Couldn't reach ListenBrainz for upcoming releases. Tempo will try again later.".into()));
            }
        }
    }
    radar.set_progress(app, None);
}

/// Every release MusicBrainz knows of in the last and next 90 days (one request, a few thousand entries).
async fn fetch_fresh(st: &AppState) -> Result<Vec<Fresh>, String> {
    let res = st
        .http
        .get(format!("{LB}/explore/fresh-releases/"))
        .query(&[("days", AHEAD_DAYS.to_string()), ("past", "true".into()), ("future", "true".into()), ("sort", "release_date".into())])
        .header(reqwest::header::USER_AGENT, crate::genres::UA)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(v["payload"]["releases"].as_array().into_iter().flatten().filter_map(fresh_of).collect())
}

/// Starts a background check of whatever is due (does nothing if one is running).
pub fn start(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st.radar.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        run(&app).await;
        let st = app.state::<AppState>();
        // "Check Spotify" pressed while a check was already running: go again for it.
        while st.radar.manual.load(Ordering::SeqCst) {
            run(&app).await;
        }
        st.radar.running.store(false, Ordering::SeqCst);
        let _ = app.emit("radar://update", ());
    });
}

/// Checks a little after launch, then hourly for anything due.
pub fn schedule(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            start(&app);
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for d in ["1970-01-01", "2000-02-29", "2026-12-03", "2027-03-01"] {
            assert_eq!(ymd(day_of(d).unwrap()), d);
        }
        assert_eq!(day_of("2026-12-03").unwrap() - day_of("2026-11-03").unwrap(), 30);
        assert_eq!(day_of("2026"), None);
        assert_eq!(sp_date("2026-11", Some("month")).as_deref(), Some("2026-11-01"));
        assert_eq!(sp_date("2026", Some("year")), None);
    }

    #[test]
    fn spotify_kinds() {
        assert_eq!(sp_kind(&json!({ "album_group": "single", "total_tracks": 1 })), "single");
        assert_eq!(sp_kind(&json!({ "album_group": "single", "total_tracks": 5 })), "ep");
        assert_eq!(sp_kind(&json!({ "album_group": "appears_on", "album_type": "album" })), "feature");
        assert_eq!(sp_kind(&json!({ "album_type": "album" })), "album");
    }

    #[test]
    fn upcoming_matches_by_id_then_name() {
        let f = |id: &str, name: &str| Followed { source: "spotify".into(), id: id.into(), name: name.into() };
        let fresh = vec![
            Fresh { group: "g1".into(), title: "One".into(), credit: "Alpha".into(), mbids: vec!["m-alpha".into()], date: "2027-01-01".into(), kind: "album", artwork: String::new() },
            Fresh { group: "g2".into(), title: "Two".into(), credit: "Beta & Gamma".into(), mbids: vec!["m-x".into()], date: "2026-12-20".into(), kind: "ep", artwork: String::new() },
            Fresh { group: "g3".into(), title: "Three".into(), credit: "Alpha Tribute Band".into(), mbids: vec!["m-z".into()], date: "2026-12-21".into(), kind: "album", artwork: String::new() },
        ];
        let placed = vec![(f("a", "Alpha"), Some("m-alpha".to_string())), (f("g", "Gamma"), None)];
        let got = match_upcoming(&fresh, &placed);
        assert_eq!(got.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["g2", "g1"]);
        assert_eq!(got[0].followed.name, "Gamma");
    }

    #[test]
    fn loose_titles() {
        assert_eq!(loose("Song (feat. X)"), loose("SONG"));
        assert_ne!(loose("Song"), loose("Song 2"));
    }
}
