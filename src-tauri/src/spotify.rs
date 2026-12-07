//! Spotify: library + search from the Web API, playback via **Spotify Connect**.
//!
//! Spotify's Lossless tier (FLAC up to 24-bit/44.1 kHz, Premium) is DRM-protected and only decoded
//! by Spotify's own apps/devices. Tempo tells one of your Spotify devices (normally the Spotify
//! desktop app on this computer, with Audio quality set to Lossless) what to play, and shows it in
//! one unified queue. Uses the post-February-2026 Development Mode endpoints.
use crate::oauth;
use crate::settings::{now_ms, Token};
use crate::state::AppState;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::AppHandle;

const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";
pub const CALLBACK: &str = "/spotify/callback";
// `streaming` + `user-read-email` are what the Web Playback SDK needs ("Play Spotify inside Tempo").
const SCOPES: &str = "user-library-read playlist-read-private playlist-read-collaborative user-read-playback-state user-modify-playback-state user-read-currently-playing user-read-private user-read-email streaming user-library-modify user-follow-read user-follow-modify playlist-modify-public playlist-modify-private";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub source: &'static str,
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub artwork: String,
    pub quality: String,
    pub link: String,
    /// Each credited artist, for opening their page.
    pub artists: Vec<Value>,
    pub album_id: String,
    /// The recording's ISRC, for finding the same song on SoundCloud.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub isrc: String,
    /// When you liked it (ISO 8601), in your liked songs; empty elsewhere.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub liked_at: String,
    /// When it was added to the playlist being listed (ISO 8601); empty elsewhere.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub added_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub tracks: Vec<T>,
    pub next: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub count: Option<u64>,
    pub artwork: String,
    pub uri: String,
    pub owner: String,
    /// You own it or collaborate on it. Since February 2026 Spotify only lets Development Mode apps
    /// read the songs of these; others can still be played as a whole.
    pub readable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connected: bool,
    pub name: Option<String>,
    pub error: Option<String>,
    /// The sign-in includes the `streaming` scope, so Spotify can play inside Tempo.
    pub can_stream: bool,
    /// The sign-in allows saving to Liked Songs (tokens from before Tempo asked for it don't).
    pub can_like: bool,
    /// Granted following artists (older logins need a reconnect).
    pub can_follow: bool,
    /// Granted adding songs to your playlists (logins before Tempo 0.1.18 need a reconnect).
    pub can_edit_playlists: bool,
}

fn client_id(st: &AppState) -> Result<String, String> {
    let id = st.settings().spotify_client_id.clone();
    if id.is_empty() {
        return Err("Add your Spotify Client ID in Settings first.".into());
    }
    Ok(id)
}

async fn token_request(st: &AppState, form: &[(&str, &str)]) -> Result<Value, String> {
    let res = st.http.post(format!("{ACCOUNTS}/api/token")).form(form).send().await.map_err(|e| e.to_string())?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(format!(
            "Spotify auth error: {}",
            v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("unknown")
        ));
    }
    Ok(v)
}

fn save_token(st: &AppState, v: &Value, previous_refresh: Option<String>) -> Token {
    // Refresh responses may omit `scope`; keep what the original sign-in granted.
    let scope = v["scope"].as_str().map(String::from).or_else(|| st.tokens.get("spotify").and_then(|t| t.scope));
    let t = Token {
        scope,
        access_token: v["access_token"].as_str().unwrap_or_default().to_string(),
        refresh_token: v["refresh_token"].as_str().map(String::from).or(previous_refresh),
        expires_at: now_ms() + v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60) * 1000,
    };
    st.tokens.set("spotify", Some(&t));
    t
}

pub async fn login(app: &AppHandle, st: &AppState) -> Result<Status, String> {
    let cid = client_id(st)?;
    let auth =
        oauth::authorize(app, &format!("{ACCOUNTS}/authorize"), &[("client_id", &cid), ("scope", SCOPES)], CALLBACK)
            .await?;
    let v = token_request(
        st,
        &[
            ("grant_type", "authorization_code"),
            ("code", &auth.code),
            ("redirect_uri", &auth.redirect_uri),
            ("client_id", &cid),
            ("code_verifier", &auth.verifier),
        ],
    )
    .await?;
    save_token(st, &v, None);
    Ok(status(st).await)
}

pub fn logout(st: &AppState) {
    st.tokens.set("spotify", None);
    *FOLLOWED.lock().unwrap() = None;
}

async fn access_token(st: &AppState) -> Result<String, String> {
    let _guard = st.sp_refresh.lock().await;
    let t = st.tokens.get("spotify").ok_or("Spotify is not connected.")?;
    if now_ms() < t.expires_at {
        return Ok(t.access_token);
    }
    let refresh = t.refresh_token.clone().ok_or("Spotify session expired — reconnect in Settings.")?;
    let cid = client_id(st)?;
    let v =
        token_request(st, &[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &cid)]).await?;
    Ok(save_token(st, &v, Some(refresh)).access_token)
}

fn expire(st: &AppState) {
    if let Some(mut t) = st.tokens.get("spotify") {
        t.expires_at = 0;
        st.tokens.set("spotify", Some(&t));
    }
}

async fn api(
    st: &AppState,
    method: reqwest::Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
) -> Result<Value, String> {
    if let Some(left) = backoff_left() {
        return Err(rate_limited(left));
    }
    if is_catalog(path) {
        if let Some(left) = catalog_left() {
            return Err(catalog_limited(left));
        }
    }
    let mut query: Vec<(&str, String)> = query.to_vec();
    let mut shrunk = false;
    for attempt in 0..3 {
        let mut req =
            st.http.request(method.clone(), format!("{API}{path}")).bearer_auth(access_token(st).await?).query(&query);
        req = match &body {
            Some(b) => req.json(b),
            None if method != reqwest::Method::GET => req.header("Content-Length", "0"),
            None => req,
        };
        record_request(path);
        let res = req.send().await.map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        log_request(method.as_str(), path, status);
        if status == 401 && attempt == 0 {
            expire(st);
            continue;
        }
        if status == 429 {
            // Spotify's rate limit. Respect its Retry-After for every request (more requests while
            // limited only extend the penalty); a short wait on the first try is waited out here.
            let wait = res
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(5u64)
                .max(1);
            // A used-up daily allowance (development apps' quota) rather than a burst.
            let quota = res.text().await.unwrap_or_default().contains("QUOTA_EXCEEDED");
            // Artist and album pages seem to have their own, smaller allowance (both lockouts came
            // after ~110 of them, among 1,270 and 404 requests in all). A long wait there blocks
            // just those; the next other request shows whether the rest still works, and if
            // Spotify refuses that too, everything waits.
            if is_catalog(path) && wait > 60 {
                set_catalog_backoff(std::time::Duration::from_secs(wait));
                return Err(catalog_limited(std::time::Duration::from_secs(wait)));
            }
            set_backoff(std::time::Duration::from_secs(wait));
            QUOTA_HIT.store(quota, std::sync::atomic::Ordering::Relaxed);
            if attempt == 0 && wait <= 3 && !quota {
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                continue;
            }
            return Err(rate_limited(std::time::Duration::from_secs(wait)));
        }
        if status == 204 || status == 202 {
            return Ok(Value::Null);
        }
        let text = res.text().await.unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !(200..300).contains(&status) {
            let msg = v["error"]["message"].as_str().unwrap_or("request failed").to_string();
            // Spotify keeps lowering page sizes for apps like Tempo (often unannounced, e.g. artist
            // albums went from 50 to 10 in 2026). Retry once with 10; callers page by what came back.
            if status == 400 && !shrunk && msg.to_ascii_lowercase().contains("invalid limit") {
                if let Some(l) = query.iter_mut().find(|(k, _)| *k == "limit") {
                    if l.1.parse::<u32>().is_ok_and(|n| n > 10) {
                        l.1 = "10".into();
                        shrunk = true;
                        continue;
                    }
                }
            }
            if path.contains("/items") && status == 403 {
                return Err("Spotify only lets apps like Tempo see the songs in playlists you own or collaborate on. \
                            You can still play this one as a whole."
                    .into());
            }
            if path.starts_with("/me/player") && status == 404 {
                return Err("No active Spotify device. Open the Spotify app and choose it under Output.".into());
            }
            if path.starts_with("/me/player") && status == 403 {
                return Err(format!(
                    "Spotify refused playback control ({msg}). Spotify Connect control requires Premium."
                ));
            }
            return Err(format!("Spotify: {msg}"));
        }
        return Ok(v);
    }
    Err("Spotify: request failed".into())
}

fn norm_track(t: &Value) -> Option<Track> {
    norm_track_in(t, None)
}

/// `album`: for album track lists, whose tracks don't carry their album.
fn norm_track_in(t: &Value, album: Option<&Value>) -> Option<Track> {
    if t["type"].as_str() != Some("track") || t["id"].as_str().is_none() {
        return None; // podcasts, local Spotify files
    }
    let al = album.unwrap_or(&t["album"]);
    Some(Track {
        id: format!("sp:{}", t["id"].as_str()?),
        source: "spotify",
        uri: t["uri"].as_str()?.to_string(),
        title: t["name"].as_str().unwrap_or_default().to_string(),
        artist: t["artists"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default(),
        album: al["name"].as_str().unwrap_or_default().to_string(),
        duration_ms: t["duration_ms"].as_u64().unwrap_or(0),
        artwork: al["images"][0]["url"].as_str().unwrap_or_default().to_string(),
        quality: "Spotify Connect".into(),
        link: t["external_urls"]["spotify"].as_str().unwrap_or_default().to_string(),
        artists: t["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| Some(json!({ "id": a["id"].as_str()?, "name": a["name"] })))
            .collect(),
        album_id: al["id"].as_str().unwrap_or_default().to_string(),
        isrc: crate::soundcloud::isrc_of(t["external_ids"]["isrc"].as_str()),
        liked_at: String::new(),
        added_at: String::new(),
    })
}

fn album_card(a: &Value) -> Option<Value> {
    Some(json!({
        "id": a["id"].as_str()?,
        "name": a["name"],
        "artwork": a["images"][0]["url"].as_str().unwrap_or_default(),
        "year": a["release_date"].as_str().unwrap_or_default().get(..4).unwrap_or_default(),
        "type": a["album_type"].as_str().unwrap_or("album"),
        "artist": a["artists"].as_array().map(|x| x.iter().filter_map(|y| y["name"].as_str()).collect::<Vec<_>>().join(", ")),
        "count": a["total_tracks"],
    }))
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// An artist's page: profile, their albums/singles, and their most popular songs.
/// (Spotify removed "top tracks" for apps like Tempo in 2026; search ranks by popularity, so the
/// first results for the artist stand in for it.)
pub async fn artist(st: &AppState, id: &str) -> Result<Value, String> {
    let a = api(st, reqwest::Method::GET, &format!("/artists/{}", enc(id)), &[], None).await?;
    let name = a["name"].as_str().unwrap_or_default().to_string();

    // Releases come 10 a page (since Feb 2026) and artist and album requests have a small daily
    // allowance, so the page opens with the newest 10 albums and 10 singles; "Show more" asks for
    // more of one kind (and compilations only when asked).
    let mut albums: Vec<Value> = vec![];
    let mut more = serde_json::Map::new();
    for group in ["album", "single"] {
        let (items, next) = artist_group(st, id, group, 0).await?;
        for card in items {
            if !albums.iter().any(|x| x["id"] == card["id"]) {
                albums.push(card);
            }
        }
        more.insert(group.into(), json!(next));
    }
    more.insert("compilation".into(), json!(0));

    let mut popular: Vec<Track> = vec![];
    let q = format!("artist:\"{}\"", name.replace('"', ""));
    for off in [0, 10] {
        let Ok(v) = api(
            st,
            reqwest::Method::GET,
            "/search",
            &[("q", q.clone()), ("type", "track".into()), ("limit", "10".into()), ("offset", off.to_string())],
            None,
        )
        .await
        else {
            break;
        };
        for t in v["tracks"]["items"].as_array().into_iter().flatten() {
            let theirs = t["artists"].as_array().is_some_and(|x| x.iter().any(|y| y["id"].as_str() == Some(id)));
            let Some(tr) = norm_track(t).filter(|_| theirs) else { continue };
            if !popular.iter().any(|p| p.title.eq_ignore_ascii_case(&tr.title)) {
                popular.push(tr);
            }
        }
    }

    Ok(json!({
        "id": id,
        "name": name,
        "artwork": a["images"][0]["url"].as_str().unwrap_or_default(),
        "genres": a["genres"],
        "link": a["external_urls"]["spotify"],
        "popular": popular,
        "albums": albums,
        "more": more,
    }))
}

/// One page of an artist's releases of one kind for their page: cards, and the offset of the
/// next page (None: that's all).
pub async fn artist_group(st: &AppState, id: &str, group: &str, offset: u64) -> Result<(Vec<Value>, Option<u64>), String> {
    if !matches!(group, "album" | "single" | "compilation") {
        return Err("Unknown kind of release".into());
    }
    let v = api(
        st,
        reqwest::Method::GET,
        &format!("/artists/{}/albums", enc(id)),
        &[("include_groups", group.into()), ("limit", "10".into()), ("offset", offset.to_string())],
        None,
    )
    .await?;
    let items = v["items"].as_array().cloned().unwrap_or_default();
    let next = (!v["next"].is_null() && !items.is_empty()).then(|| offset + items.len() as u64);
    Ok((items.iter().filter_map(album_card).collect(), next))
}

/// Songs to keep playing after `artist_ids`' songs (autoplay). Spotify removed recommendations and
/// related artists for apps like Tempo, so this uses what's left: the artists' popular songs and
/// songs in their genres, both via search.
pub async fn more_like(st: &AppState, artist_ids: Vec<String>) -> Result<Vec<Track>, String> {
    fn push(t: Track, out: &mut Vec<Track>) {
        if !out.iter().any(|x| x.id == t.id || x.title.eq_ignore_ascii_case(&t.title)) {
            out.push(t);
        }
    }
    let mut out: Vec<Track> = vec![];
    let mut genres: Vec<String> = vec![];
    for id in artist_ids.iter().filter(|i| i.len() == 22 && i.bytes().all(|b| b.is_ascii_alphanumeric())).take(2) {
        let Ok(a) = api(st, reqwest::Method::GET, &format!("/artists/{id}"), &[], None).await else { continue };
        for g in a["genres"].as_array().into_iter().flatten().filter_map(Value::as_str).take(2) {
            if !genres.iter().any(|x| x == g) {
                genres.push(g.to_string());
            }
        }
        let name = a["name"].as_str().unwrap_or_default().replace('"', "");
        if let Ok(v) = api(
            st,
            reqwest::Method::GET,
            "/search",
            &[("q", format!("artist:\"{name}\"")), ("type", "track".into()), ("limit", "10".into())],
            None,
        )
        .await
        {
            for t in v["tracks"]["items"].as_array().into_iter().flatten().filter_map(norm_track) {
                push(t, &mut out);
            }
        }
    }
    // A random slice of each genre keeps autoplay from replaying the same hits every time.
    let seed = crate::settings::now_ms();
    for (i, g) in genres.iter().take(3).enumerate() {
        let offset = (seed / 7 + i as u64 * 13) % 40;
        if let Ok(v) = api(
            st,
            reqwest::Method::GET,
            "/search",
            &[
                ("q", format!("genre:\"{}\"", g.replace('"', ""))),
                ("type", "track".into()),
                ("limit", "10".into()),
                ("offset", offset.to_string()),
            ],
            None,
        )
        .await
        {
            for t in v["tracks"]["items"].as_array().into_iter().flatten().filter_map(norm_track) {
                push(t, &mut out);
            }
        }
    }
    Ok(out)
}

/// An album (or single/EP): its details and tracks, 50 at a time.
pub async fn album(st: &AppState, id: &str, cursor: Option<Value>) -> Result<Value, String> {
    let a = api(st, reqwest::Method::GET, &format!("/albums/{}", enc(id)), &[], None).await?;
    let offset = offset_of(cursor);
    let items = if offset == 0 {
        a["tracks"].clone()
    } else {
        api(
            st,
            reqwest::Method::GET,
            &format!("/albums/{}/tracks", enc(id)),
            &[("limit", "50".into()), ("offset", offset.to_string())],
            None,
        )
        .await?
    };
    let got = items["items"].as_array().map(|x| x.len() as u64).unwrap_or(0);
    let tracks: Vec<Track> =
        items["items"].as_array().into_iter().flatten().filter_map(|t| norm_track_in(t, Some(&a))).collect();
    Ok(json!({
        "tracks": tracks,
        "next": (!items["next"].is_null()).then(|| json!(offset + got.max(1))),
        "album": album_card(&a),
        "artists": a["artists"].as_array().into_iter().flatten()
            .filter_map(|x| Some(json!({ "id": x["id"].as_str()?, "name": x["name"] }))).collect::<Vec<_>>(),
        "label": a["copyrights"][0]["text"],
    }))
}

pub async fn status(st: &AppState) -> Status {
    let Some(tok) = st.tokens.get("spotify") else {
        return Status { connected: false, name: None, error: None, can_stream: false, can_like: false, can_follow: false, can_edit_playlists: false };
    };
    let can_stream = has_scope(&tok, "streaming");
    let can_like = has_scope(&tok, "user-library-modify");
    let can_follow = has_scope(&tok, "user-follow-modify");
    let can_edit_playlists = has_scope(&tok, "playlist-modify-private") && has_scope(&tok, "playlist-modify-public");
    match api(st, reqwest::Method::GET, "/me", &[], None).await {
        Ok(me) => Status {
            connected: true,
            name: me["display_name"].as_str().or(me["id"].as_str()).map(String::from),
            error: None,
            can_stream,
            can_like,
            can_follow,
            can_edit_playlists,
        },
        Err(e) => Status {
            connected: false,
            name: None,
            error: Some(explain(&e)),
            can_stream: false,
            can_like: false,
            can_follow: false,
            can_edit_playlists: false,
        },
    }
}

fn has_scope(tok: &crate::settings::Token, scope: &str) -> bool {
    tok.scope.as_deref().is_some_and(|s| s.split(' ').any(|x| x == scope))
}

/// Until when Spotify asked Tempo to stop sending requests (HTTP 429 + Retry-After).
static BACKOFF: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// Where that wait is saved, so restarting Tempo doesn't ask again early (which only makes
/// Spotify's wait longer).
static BACKOFF_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Until when Spotify refuses artist and album pages (Release Radar's checks, artist and album
/// pages, pictures), while everything else still works.
static CATALOG_BACKOFF: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static CATALOG_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Artist and album requests (`/artists/…`, `/albums/…`).
fn is_catalog(path: &str) -> bool {
    path.starts_with("/artists") || path.starts_with("/albums")
}

/// Whether the last request Spotify refused (in the request log) was for an artist or album.
fn last_refusal_was_catalog(log: &std::path::Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(log) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(16 * 1024)));
    let mut tail = String::new();
    if f.read_to_string(&mut tail).is_err() {
        return false;
    }
    // Lines: "<unix secs> <METHOD> <path> <status>"
    tail.lines().rev().map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|p| p.len() == 4 && p[3] == "429").is_some_and(|p| is_catalog(p[2]))
}

/// A saved "until" time (ms since 1970), if it's still ahead.
fn load_until(path: &std::path::Path) -> Option<std::time::Instant> {
    let until_ms = std::fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()?;
    let now = crate::settings::now_ms();
    (until_ms > now).then(|| std::time::Instant::now() + std::time::Duration::from_millis(until_ms - now))
}

/// Picks up a wait Spotify asked for before Tempo was last closed.
pub fn load_backoff(cache_dir: &std::path::Path) {
    let path = cache_dir.join("spotify-wait.txt");
    let catalog = cache_dir.join("spotify-wait-artists.txt");
    let log = cache_dir.join("spotify-requests.log");
    if let Some(at) = load_until(&path) {
        // A long wait saved by an older Tempo, which waited on everything: if the refusal was for
        // an artist or album request, wait on just those (the next other request shows whether
        // the rest works).
        if last_refusal_was_catalog(&log) && at.saturating_duration_since(std::time::Instant::now()) > std::time::Duration::from_secs(3600) {
            let _ = std::fs::rename(&path, &catalog);
        } else {
            *BACKOFF.lock().unwrap() = Some(at);
        }
    }
    let _ = BACKOFF_FILE.set(path);
    if let Some(at) = load_until(&catalog) {
        *CATALOG_BACKOFF.lock().unwrap() = Some(at);
    }
    let _ = CATALOG_FILE.set(catalog);
    let usage = cache_dir.join("spotify-usage.json");
    if let Some(v) = std::fs::read_to_string(&usage).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        let list = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect::<std::collections::VecDeque<u64>>();
        let mut u = USAGE.lock().unwrap();
        u.all = list("all");
        u.background = list("background");
        u.catalog = list("catalog");
        u.prune(crate::settings::now_ms());
    }
    let _ = USAGE_FILE.set(usage);
    let _ = LOG_FILE.set(cache_dir.join("spotify-requests.log"));
}

fn set_catalog_backoff(wait: std::time::Duration) {
    *CATALOG_BACKOFF.lock().unwrap() = Some(std::time::Instant::now() + wait);
    if let Some(path) = CATALOG_FILE.get() {
        let until = crate::settings::now_ms() + wait.as_millis() as u64;
        let _ = std::fs::write(path, until.to_string());
    }
}

fn catalog_left() -> Option<std::time::Duration> {
    let until = (*CATALOG_BACKOFF.lock().unwrap())?;
    until.checked_duration_since(std::time::Instant::now()).filter(|d| !d.is_zero())
}

/// Spotify is refusing artist and album pages for now (the rest may still work).
pub(crate) fn catalog_blocked() -> bool {
    catalog_left().is_some() || backoff_left().is_some()
}

fn catalog_limited(left: std::time::Duration) -> String {
    let s = left.as_secs().max(1);
    let when = match s {
        0..=5399 => format!("{} minutes", s.div_ceil(60)),
        _ => format!("{} hours", s.div_ceil(3600)),
    };
    format!(
        "Spotify asked Tempo to wait {when} before opening artist and album pages again (they seem to have a small allowance of their own). \
         Playing, search and your likes still work."
    )
}

fn set_backoff(wait: std::time::Duration) {
    *BACKOFF.lock().unwrap() = Some(std::time::Instant::now() + wait);
    if let Some(path) = BACKOFF_FILE.get() {
        let until = crate::settings::now_ms() + wait.as_millis() as u64;
        let _ = std::fs::write(path, until.to_string());
    }
}

/// Background work (Release Radar, genre page pictures) asks Spotify at most once per this long,
/// all of it together. Anything you click doesn't wait.
const BACKGROUND_GAP: std::time::Duration = std::time::Duration::from_secs(12);
static BACKGROUND_NEXT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Spotify gives development apps like Tempo a daily allowance of requests (on top of its rate
/// limit), shared by every developer app on your account, and doesn't say how big it is. Using it
/// up locks Tempo out for about a day, however slowly the requests came. So background work gets
/// at most this many requests in any 24 hours...
/// (Lockouts came after about 1,270 requests one day and about 400 the next, so the allowance
/// isn't simply a fixed number a day; Tempo stays well under the lower one.)
pub const BACKGROUND_PER_DAY: usize = 50;
/// ...and stops altogether once Tempo has made this many in 24 hours, leaving the rest for you.
const ALL_PER_DAY: usize = 250;
const DAY_MS: u64 = 86_400_000;

/// When requests were made in the last 24 hours (ms), all of them and background work's.
struct Usage {
    all: std::collections::VecDeque<u64>,
    background: std::collections::VecDeque<u64>,
    /// Artist and album requests, which have a small allowance of their own (about 110 a day).
    catalog: std::collections::VecDeque<u64>,
}
impl Usage {
    fn prune(&mut self, now: u64) {
        for q in [&mut self.all, &mut self.background, &mut self.catalog] {
            while q.front().is_some_and(|t| t + DAY_MS <= now) {
                q.pop_front();
            }
        }
    }
    /// How long until background work may ask again (None = now).
    fn background_wait(&mut self, now: u64) -> Option<std::time::Duration> {
        self.prune(now);
        let free_at = |q: &std::collections::VecDeque<u64>, max: usize| (q.len() >= max).then(|| q[q.len() - max] + DAY_MS);
        let at = free_at(&self.background, BACKGROUND_PER_DAY).max(free_at(&self.all, ALL_PER_DAY))?;
        Some(std::time::Duration::from_millis(at.saturating_sub(now).max(1000)))
    }
}
static USAGE: std::sync::Mutex<Usage> =
    std::sync::Mutex::new(Usage {
        all: std::collections::VecDeque::new(),
        background: std::collections::VecDeque::new(),
        catalog: std::collections::VecDeque::new(),
    });
static USAGE_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static LOG_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static QUOTA_HIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn save_usage(u: &Usage) {
    if let Some(path) = USAGE_FILE.get() {
        let _ = std::fs::write(path, json!({ "all": u.all, "background": u.background, "catalog": u.catalog }).to_string());
    }
}
fn record_request(path: &str) {
    let now = crate::settings::now_ms();
    let mut u = USAGE.lock().unwrap();
    u.prune(now);
    u.all.push_back(now);
    if is_catalog(path) {
        u.catalog.push_back(now);
    }
    save_usage(&u);
}
fn record_background() {
    let now = crate::settings::now_ms();
    let mut u = USAGE.lock().unwrap();
    u.prune(now);
    u.background.push_back(now);
    save_usage(&u);
}

/// A line per request (time, method, path, status; never tokens), so a lockout can be traced.
/// Kept to the most recent few thousand lines.
fn log_request(method: &str, path: &str, status: u16) {
    let Some(file) = LOG_FILE.get() else { return };
    let path = path.split('?').next().unwrap_or(path);
    let line = format!("{} {method} {path} {status}\n", crate::settings::now_ms() / 1000);
    use std::io::Write;
    if std::fs::metadata(file).is_ok_and(|m| m.len() > 400_000) {
        if let Ok(text) = std::fs::read_to_string(file) {
            let keep = text.len() / 2;
            let cut = text[keep..].find('\n').map_or(keep, |i| keep + i + 1);
            let _ = std::fs::write(file, &text[cut..]);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// How many requests Tempo made to Spotify in the last 24 hours, for Settings.
pub fn usage() -> Value {
    let now = crate::settings::now_ms();
    let mut u = USAGE.lock().unwrap();
    let wait = u.background_wait(now);
    json!({
        "day": u.all.len(),
        "background": u.background.len(),
        "backgroundMax": BACKGROUND_PER_DAY,
        "backgroundPausedMin": wait.map(|w| w.as_secs().div_ceil(60)),
        "waitMin": backoff_left().map(|w| w.as_secs().div_ceil(60)),
        "artistsWaitMin": catalog_left().map(|w| w.as_secs().div_ceil(60)),
        "artists": u.catalog.len(),
        "artistsBackgroundMax": CATALOG_BACKGROUND_MAX,
    })
}

/// Artist and album requests seem to have an allowance of about 110 a day. Release Radar's Spotify
/// check and genre pictures stop once Tempo has made this many in 24 hours, leaving the rest for
/// the artist and album pages you open.
pub const CATALOG_BACKGROUND_MAX: usize = 60;

/// How many more artist or album requests background work may make (Release Radar, pictures).
pub(crate) fn catalog_room() -> usize {
    let mut u = USAGE.lock().unwrap();
    u.prune(crate::settings::now_ms());
    CATALOG_BACKGROUND_MAX.saturating_sub(u.catalog.len())
}

/// How many more requests Release Radar's Spotify check may make now: within background work's
/// daily share and the artist-and-album room.
pub(crate) fn radar_left() -> usize {
    background_left().min(catalog_room())
}

/// How many more requests background work may make today (within both limits).
pub(crate) fn background_left() -> usize {
    let mut u = USAGE.lock().unwrap();
    u.prune(crate::settings::now_ms());
    BACKGROUND_PER_DAY.saturating_sub(u.background.len()).min(ALL_PER_DAY.saturating_sub(u.all.len()))
}

/// How long background work has to wait for its share of the daily allowance (None = it may go).
pub(crate) fn background_wait() -> Option<std::time::Duration> {
    USAGE.lock().unwrap().background_wait(crate::settings::now_ms())
}

/// Waits for background work's next turn to ask Spotify something: out any rate limit, within the
/// daily share, and spaced out.
pub(crate) async fn background_turn() {
    background_turn_every(BACKGROUND_GAP).await
}

/// `background_turn`, spaced `gap` apart (shorter when you asked for it, e.g. "Check Spotify").
pub(crate) async fn background_turn_every(gap: std::time::Duration) {
    loop {
        if let Some(left) = backoff_left().or_else(background_wait) {
            tokio::time::sleep(left.min(std::time::Duration::from_secs(600))).await;
            continue;
        }
        let wait = {
            let mut next = BACKGROUND_NEXT.lock().unwrap();
            let now = std::time::Instant::now();
            let at = next.filter(|t| *t > now).unwrap_or(now);
            *next = Some(at + gap);
            at - now
        };
        tokio::time::sleep(wait).await;
        if backoff_left().is_none() && background_wait().is_none() {
            record_background();
            return;
        }
    }
}

/// Like `background_turn`, for things that are better skipped than kept waiting (a picture):
/// false when the daily share is used up or Spotify asked Tempo to wait.
pub(crate) async fn try_background_turn() -> bool {
    if backoff_left().is_some() || background_wait().is_some() {
        return false;
    }
    background_turn().await;
    true
}

fn backoff_left() -> Option<std::time::Duration> {
    let until = (*BACKOFF.lock().unwrap())?;
    until.checked_duration_since(std::time::Instant::now()).filter(|d| !d.is_zero())
}

/// "Spotify: too many requests" with how long until Tempo may ask again.
fn rate_limited(left: std::time::Duration) -> String {
    let s = left.as_secs().max(1);
    let when = match s {
        0..=89 => format!("{s} seconds"),
        90..=5399 => format!("{} minutes", s.div_ceil(60)),
        _ => format!("{} hours", s.div_ceil(3600)),
    };
    if QUOTA_HIT.load(std::sync::atomic::Ordering::Relaxed) {
        return format!(
            "Spotify: the daily allowance of requests for your Spotify developer account is used up (all your developer apps share it). \
             Spotify asked Tempo to wait {when}; it'll work again after that."
        );
    }
    format!("Spotify: too many requests. Spotify asked Tempo to wait {when}; it'll work again after that.")
}

/// A bare Spotify track id (the part after `spotify:track:`).
fn track_uri(id: &str) -> Result<String, String> {
    let id = id.strip_prefix("sp:").unwrap_or(id);
    if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Not a Spotify track".into());
    }
    Ok(format!("spotify:track:{id}"))
}

fn artist_uri(id: &str) -> Result<String, String> {
    let id = id.strip_prefix("spotify:artist:").unwrap_or(id);
    if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Not a Spotify artist".into());
    }
    Ok(format!("spotify:artist:{id}"))
}

/// Whether you follow an artist; None when this login can't tell (it predates the permission).
pub async fn is_following(st: &AppState, id: &str) -> Result<Option<bool>, String> {
    let uri = artist_uri(id)?;
    if !st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "user-follow-read")) {
        return Ok(None);
    }
    let v = api(st, reqwest::Method::GET, "/me/library/contains", &[("uris", uri)], None).await?;
    Ok(v[0].as_bool())
}

/// Follows (or unfollows) an artist. Since 2026 this goes through the same library endpoint as likes.
pub async fn set_following(st: &AppState, id: &str, follow: bool) -> Result<(), String> {
    let uri = artist_uri(id)?;
    if !st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "user-follow-modify")) {
        return Err("Reconnect Spotify once (Settings → Spotify) so Tempo is allowed to follow artists for you.".into());
    }
    let method = if follow { reqwest::Method::PUT } else { reqwest::Method::DELETE };
    api(st, method, "/me/library", &[("uris", uri)], None).await?;
    *FOLLOWED.lock().unwrap() = None; // the list changed
    Ok(())
}

/// Who you follow, kept for a few hours: Release Radar, Coming soon and the Following page all
/// need it, and it's several requests each time.
static FOLLOWED: std::sync::Mutex<Option<(u64, Vec<Value>)>> = std::sync::Mutex::new(None);
const FOLLOWED_TTL_MS: u64 = 6 * 3_600_000;

/// The artists you follow on Spotify (up to 500), newest first as Spotify lists them.
pub async fn followed_artists(st: &AppState) -> Result<Vec<Value>, String> {
    if !st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "user-follow-read")) {
        return Err("Reconnect Spotify once (Settings → Spotify) so Tempo can see the artists you follow.".into());
    }
    if let Some((at, list)) = FOLLOWED.lock().unwrap().as_ref() {
        if now_ms().saturating_sub(*at) < FOLLOWED_TTL_MS {
            return Ok(list.clone());
        }
    }
    let mut out = vec![];
    let mut after: Option<String> = None;
    for _ in 0..10 {
        let mut q = vec![("type", "artist".to_string()), ("limit", "50".to_string())];
        if let Some(a) = &after {
            q.push(("after", a.clone()));
        }
        let v = api(st, reqwest::Method::GET, "/me/following", &q, None).await?;
        let page = &v["artists"];
        out.extend(page["items"].as_array().into_iter().flatten().filter_map(|a| {
            Some(json!({
                "id": a["id"].as_str()?,
                "name": a["name"],
                "artwork": a["images"][0]["url"].as_str().unwrap_or_default(),
                "sub": a["genres"].as_array().map(|g| g.iter().filter_map(Value::as_str).take(2).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            }))
        }));
        after = page["cursors"]["after"].as_str().map(String::from);
        if after.is_none() || page["next"].is_null() {
            break;
        }
    }
    *FOLLOWED.lock().unwrap() = Some((now_ms(), out.clone()));
    Ok(out)
}

/// One page of an artist's releases of one kind ("album", "single", "appears_on" or
/// "compilation"), newest first. Small pages: Release Radar only needs the latest few.
pub(crate) async fn artist_releases(st: &AppState, id: &str, group: &str, offset: u32) -> Result<Value, String> {
    api(
        st,
        reqwest::Method::GET,
        &format!("/artists/{}/albums", enc(id)),
        &[("include_groups", group.into()), ("limit", "10".into()), ("offset", offset.to_string())],
        None,
    )
    .await
}

/// Spotify asked Tempo to slow down and the wait isn't over (background work waits it out).
pub(crate) fn busy() -> bool {
    backoff_left().is_some()
}

/// Connected, with permission to see the artists you follow.
pub(crate) fn can_read_follows(st: &AppState) -> bool {
    st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "user-follow-read"))
}

/// Whether a track is in Liked Songs.
pub async fn is_liked(st: &AppState, id: &str) -> Result<bool, String> {
    let uri = track_uri(id)?;
    let v = api(st, reqwest::Method::GET, "/me/library/contains", &[("uris", uri)], None).await?;
    Ok(v.as_array().and_then(|a| a.first()).and_then(Value::as_bool).unwrap_or(false))
}

/// Adds songs to one of your playlists (own or collaborative), 100 per request. Spotify allows the
/// same song twice in a playlist, so they're added as asked. Returns how many were added.
pub async fn playlist_add(st: &AppState, id: &str, ids: &[String]) -> Result<usize, String> {
    if !st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "playlist-modify-private")) {
        return Err("Sign in to Spotify again (Settings → Spotify) to let Tempo add songs to your playlists.".into());
    }
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Unknown Spotify playlist".into());
    }
    let uris = ids.iter().map(|x| track_uri(x)).collect::<Result<Vec<_>, _>>()?;
    for chunk in uris.chunks(100) {
        api(st, reqwest::Method::POST, &format!("/playlists/{id}/items"), &[], Some(json!({ "uris": chunk }))).await?;
    }
    Ok(uris.len())
}

/// Whether each of several tracks (up to 40) is in Liked Songs: one request for all of them.
pub async fn liked_many(st: &AppState, ids: &[String]) -> Result<Vec<bool>, String> {
    let uris = ids.iter().take(40).map(|id| track_uri(id)).collect::<Result<Vec<_>, _>>()?;
    if uris.is_empty() {
        return Ok(Vec::new());
    }
    let v = api(st, reqwest::Method::GET, "/me/library/contains", &[("uris", uris.join(","))], None).await?;
    Ok(v.as_array().map(|a| a.iter().map(|x| x.as_bool().unwrap_or(false)).collect()).unwrap_or_default())
}

/// Adds a track to (or removes it from) Liked Songs.
pub async fn set_liked(st: &AppState, id: &str, liked: bool) -> Result<(), String> {
    let uri = track_uri(id)?;
    if !st.tokens.get("spotify").is_some_and(|t| has_scope(&t, "user-library-modify")) {
        return Err("Reconnect Spotify once (Settings → Spotify → Disconnect, then Connect) so Tempo may save to your Liked Songs.".into());
    }
    let method = if liked { reqwest::Method::PUT } else { reqwest::Method::DELETE };
    api(st, method, "/me/library", &[("uris", uri)], None).await.map(|_| ())
}

/// Turns Spotify's terse errors into something actionable.
fn explain(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("not registered") || l.contains("user not") {
        return "This Spotify account isn't allowed to use this Client ID. Use your own Client ID \
                (Settings → Spotify → Set up step by step), or ask the app's owner to add your Spotify \
                email under User Management."
            .into();
    }
    if l.contains("premium") {
        return "Spotify requires Premium for this.".into();
    }
    e.to_string()
}

/// A current access token for the in-app player (Web Playback SDK asks for it periodically).
pub async fn sdk_token(st: &AppState) -> Result<String, String> {
    access_token(st).await
}

/// How many items a page returned (at least 1, so paging always moves forward).
fn count(items: &Value) -> u64 {
    items.as_array().map(|a| a.len() as u64).unwrap_or(0).max(1)
}

fn offset_of(cursor: Option<Value>) -> u64 {
    cursor.and_then(|c| c.as_u64()).unwrap_or(0)
}

pub async fn saved(st: &AppState, cursor: Option<Value>) -> Result<Page<Track>, String> {
    let offset = offset_of(cursor);
    let v =
        api(st, reqwest::Method::GET, "/me/tracks", &[("limit", "50".into()), ("offset", offset.to_string())], None)
            .await?;
    Ok(Page {
        tracks: v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| {
                let mut t = norm_track(&i["track"])?;
                t.liked_at = i["added_at"].as_str().unwrap_or_default().to_string();
                Some(t)
            })
            .collect(),
        next: (!v["next"].is_null()).then(|| json!(offset + count(&v["items"]))),
    })
}

pub async fn playlists(st: &AppState) -> Result<Vec<Playlist>, String> {
    let me = api(st, reqwest::Method::GET, "/me", &[], None).await?;
    let my_id = me["id"].as_str().unwrap_or_default().to_string();
    let mut out = vec![];
    let mut offset = 0u64;
    loop {
        let v = api(
            st,
            reqwest::Method::GET,
            "/me/playlists",
            &[("limit", "50".into()), ("offset", offset.to_string())],
            None,
        )
        .await?;
        for p in v["items"].as_array().into_iter().flatten() {
            if p.is_null() {
                continue;
            }
            out.push(Playlist {
                id: p["id"].as_str().unwrap_or_default().to_string(),
                name: p["name"].as_str().unwrap_or_default().to_string(),
                // `tracks` was renamed to `items` in 2026; accept both
                count: p["items"]["total"].as_u64().or(p["tracks"]["total"].as_u64()),
                artwork: p["images"][0]["url"].as_str().unwrap_or_default().to_string(),
                uri: p["uri"].as_str().unwrap_or_default().to_string(),
                owner: p["owner"]["display_name"].as_str().or(p["owner"]["id"].as_str()).unwrap_or_default().to_string(),
                readable: p["collaborative"].as_bool().unwrap_or(false)
                    || (!my_id.is_empty() && p["owner"]["id"].as_str() == Some(my_id.as_str())),
            });
        }
        if v["next"].is_null() {
            break;
        }
        offset += count(&v["items"]);
    }
    Ok(out)
}

pub async fn playlist(st: &AppState, id: &str, cursor: Option<Value>) -> Result<Page<Track>, String> {
    let offset = offset_of(cursor);
    let path = format!("/playlists/{}/items", url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>());
    let v =
        api(st, reqwest::Method::GET, &path, &[("limit", "50".into()), ("offset", offset.to_string())], None).await?;
    Ok(Page {
        tracks: v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| {
                let mut t = norm_track(if i["item"].is_object() { &i["item"] } else { &i["track"] })?;
                t.added_at = i["added_at"].as_str().unwrap_or_default().to_string();
                Some(t)
            })
            .collect(),
        next: (!v["next"].is_null()).then(|| json!(offset + count(&v["items"]))),
    })
}

pub async fn search(st: &AppState, q: &str, cursor: Option<Value>) -> Result<Page<Track>, String> {
    let offset = offset_of(cursor);
    let v = api(
        st,
        reqwest::Method::GET,
        "/search",
        &[("q", q.into()), ("type", "track".into()), ("limit", "10".into()), ("offset", offset.to_string())],
        None,
    )
    .await?;
    Ok(Page {
        tracks: v["tracks"]["items"].as_array().into_iter().flatten().filter_map(norm_track).collect(),
        next: (!v["tracks"]["next"].is_null()).then(|| json!(offset + count(&v["tracks"]["items"]))),
    })
}

// ---------- Spotify Connect ----------
pub async fn devices(st: &AppState) -> Result<Value, String> {
    let v = api(st, reqwest::Method::GET, "/me/player/devices", &[], None).await?;
    Ok(json!(v["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| json!({
            "id": d["id"], "name": d["name"], "type": d["type"],
            "active": d["is_active"], "restricted": d["is_restricted"], "volume": d["volume_percent"]
        }))
        .collect::<Vec<_>>()))
}

fn dev(device_id: &Option<String>) -> Vec<(&'static str, String)> {
    device_id.iter().filter(|d| !d.is_empty()).map(|d| ("device_id", d.clone())).collect()
}

pub async fn play(
    st: &AppState,
    device_id: Option<String>,
    uris: Vec<String>,
    position_ms: Option<u64>,
) -> Result<(), String> {
    let body = json!({ "uris": uris, "position_ms": position_ms.unwrap_or(0) });
    api(st, reqwest::Method::PUT, "/me/player/play", &dev(&device_id), Some(body)).await.map(|_| ())
}
/// Plays a whole playlist/album on Spotify (used for playlists whose songs Tempo can't read).
pub async fn play_context(
    st: &AppState,
    device_id: Option<String>,
    context_uri: String,
    shuffle: bool,
    offset: Option<u64>,
) -> Result<(), String> {
    if !context_uri.starts_with("spotify:") {
        return Err("Not a Spotify playlist".into());
    }
    let mut body = json!({ "context_uri": context_uri });
    if let Some(o) = offset {
        body["offset"] = json!({ "position": o });
    }
    api(st, reqwest::Method::PUT, "/me/player/play", &dev(&device_id), Some(body)).await?;
    let mut q = dev(&device_id);
    q.push(("state", shuffle.to_string()));
    // Best effort: the device may need a moment before it accepts shuffle.
    let _ = api(st, reqwest::Method::PUT, "/me/player/shuffle", &q, None).await;
    Ok(())
}
pub async fn skip(st: &AppState, forward: bool, device_id: Option<String>) -> Result<(), String> {
    let path = if forward { "/me/player/next" } else { "/me/player/previous" };
    api(st, reqwest::Method::POST, path, &dev(&device_id), None).await.map(|_| ())
}
pub async fn resume(st: &AppState, device_id: Option<String>) -> Result<(), String> {
    api(st, reqwest::Method::PUT, "/me/player/play", &dev(&device_id), None).await.map(|_| ())
}
/// Whether Tempo has Spotify playing right now, and on which device: told by the UI, so that
/// closing Tempo can pause the Spotify app instead of leaving it playing on its own.
static PLAYING_HERE: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

pub fn set_playing_here(playing: bool, device_id: Option<String>) {
    *PLAYING_HERE.lock().unwrap() = playing.then_some(device_id.filter(|d| !d.is_empty() && d.len() <= 100));
}

/// Tempo is closing: pause what it was playing on Spotify (waits at most 2 seconds).
pub fn pause_on_exit(st: &AppState) {
    let Some(device) = PLAYING_HERE.lock().unwrap().take() else { return };
    let done = tauri::async_runtime::block_on(tokio::time::timeout(std::time::Duration::from_secs(2), pause(st, device)));
    if let Ok(Err(e)) = done {
        log::warn!("pausing Spotify on exit: {e}");
    }
}

/// An artist's picture (the medium size), for genre pages.
pub async fn artist_image(st: &AppState, id: &str) -> Result<Option<String>, String> {
    if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Not a Spotify artist".into());
    }
    let v = api(st, reqwest::Method::GET, &format!("/artists/{id}"), &[], None).await?;
    let imgs = v["images"].as_array().cloned().unwrap_or_default();
    // Images come largest first; the middle one (~320 px) suits a tile.
    let pick = imgs.get(1).or(imgs.first());
    Ok(pick.and_then(|i| i["url"].as_str()).filter(|u| u.starts_with("https://")).map(String::from))
}

pub async fn pause(st: &AppState, device_id: Option<String>) -> Result<(), String> {
    api(st, reqwest::Method::PUT, "/me/player/pause", &dev(&device_id), None).await.map(|_| ())
}
pub async fn seek(st: &AppState, ms: u64, device_id: Option<String>) -> Result<(), String> {
    let mut q = dev(&device_id);
    q.push(("position_ms", ms.to_string()));
    api(st, reqwest::Method::PUT, "/me/player/seek", &q, None).await.map(|_| ())
}
pub async fn volume(st: &AppState, percent: u8, device_id: Option<String>) -> Result<(), String> {
    let mut q = dev(&device_id);
    q.push(("volume_percent", percent.min(100).to_string()));
    api(st, reqwest::Method::PUT, "/me/player/volume", &q, None).await.map(|_| ())
}

pub async fn state(st: &AppState) -> Result<Value, String> {
    let v = api(st, reqwest::Method::GET, "/me/player", &[], None).await?;
    if v.is_null() {
        return Ok(Value::Null);
    }
    Ok(json!({
        "isPlaying": v["is_playing"],
        "progressMs": v["progress_ms"],
        "uri": v["item"]["uri"],
        "durationMs": v["item"]["duration_ms"],
        "contextUri": v["context"]["uri"],
        "track": norm_track(&v["item"]),
        "deviceId": v["device"]["id"],
        "deviceName": v["device"]["name"],
    }))
}
