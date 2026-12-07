//! SoundCloud via the official API (OAuth 2.1 + PKCE).
//!
//! Quality: the public API's best stream is AAC 160 kbps over HLS (`hls_aac_160_url`). When an artist
//! enables downloads, the API also exposes their ORIGINAL upload — often WAV/FLAC/AIFF. Tempo
//! prefers that file when available, which is the only lossless path SoundCloud offers.
use crate::hls::{self, Packaging, Playlist, TsState};
use crate::oauth;
use crate::settings::{now_ms, Token};
use crate::state::AppState;
use crate::util::safe_filename;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

const API: &str = "https://api.soundcloud.com";
const AUTH: &str = "https://secure.soundcloud.com";
pub const CALLBACK: &str = "/soundcloud/callback";

const LOSSLESS: &[&str] = &["wav", "flac", "aiff", "aif", "alac"];
/// Formats the Rust engine (symphonia) can decode.
const DECODABLE: &[&str] = &["wav", "flac", "aiff", "aif", "alac", "mp3", "m4a", "aac", "ogg", "mp4"];

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub source: String,
    pub urn: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub artwork: String,
    pub access: String,
    pub original: bool,
    pub original_format: String,
    pub original_lossless: bool,
    pub original_playable: bool,
    pub quality: String,
    pub link: String,
    /// The uploader, for opening their page (`soundcloud:users:<id>`).
    pub artist_id: String,
    /// How many times it's been played on SoundCloud (when SoundCloud says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plays: Option<u64>,
    /// The recording's ISRC, when the uploader (usually a label or distributor) filled it in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub isrc: String,
    /// The credited artist from the release metadata, when it differs from the uploader's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pub_artist: String,
    /// When you liked it (ISO 8601), in your likes when SoundCloud says; empty elsewhere.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub liked_at: String,
}

#[derive(Serialize)]
pub struct Page {
    pub tracks: Vec<Track>,
    pub next: Option<Value>,
}

/// Where SoundCloud app credentials come from: your own keys, or a friend's relay (which holds the
/// secret and finishes sign-ins for you).
enum Via {
    Own(String, String),
    Relay { relay: String, key: String },
}

fn creds(st: &AppState) -> Result<Via, String> {
    let s = st.settings();
    if !s.soundcloud_client_id.is_empty() && !s.soundcloud_client_secret.is_empty() {
        return Ok(Via::Own(s.soundcloud_client_id, s.soundcloud_client_secret));
    }
    if !s.soundcloud_relay_url.is_empty() && !s.soundcloud_relay_key.is_empty() {
        return Ok(Via::Relay { relay: s.soundcloud_relay_url, key: s.soundcloud_relay_key });
    }
    Err("Add SoundCloud keys in Settings, or open a SoundCloud invite link from a friend.".into())
}

/// Sign-in steps that need the app secret, done by the relay.
async fn relay_token(st: &AppState, relay: &str, key: &str, body: Value) -> Result<Value, String> {
    let res = st
        .http
        .post(format!("{}/soundcloud/token", relay.trim_end_matches('/')))
        .header("x-tempo-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach the relay: {e}"))?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(format!(
            "SoundCloud sign-in: {}",
            v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("the relay refused")
        ));
    }
    Ok(v)
}

async fn relay_config(st: &AppState, relay: &str, key: &str) -> Result<Value, String> {
    let res = st
        .http
        .get(format!("{}/soundcloud/config", relay.trim_end_matches('/')))
        .header("x-tempo-key", key.trim())
        .send()
        .await
        .map_err(|e| format!("Couldn't reach {relay}: {e}"))?;
    let code = res.status().as_u16();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    match code {
        200 => Ok(v),
        403 => Err("This invite isn't valid (anymore). Ask for a new one.".into()),
        404 => Err("That relay doesn't offer SoundCloud.".into()),
        _ => Err(v["error"].as_str().map(String::from).unwrap_or_else(|| format!("Relay error {code}"))),
    }
}

pub async fn relay_check(st: &AppState, relay: &str, key: &str) -> Result<(), String> {
    if !relay.starts_with("http") {
        return Err("That invite is missing the relay address.".into());
    }
    relay_config(st, relay, key).await.map(|_| ())
}

pub async fn create_invite(st: &AppState, name: &str) -> Result<Value, String> {
    let s = st.settings();
    let relay = s.relay_url.trim_end_matches('/').to_string();
    if relay.is_empty() {
        return Err("Set your relay server first (Settings → Listen together).".into());
    }
    if s.relay_admin_key.is_empty() {
        return Err("Enter your relay's admin key first.".into());
    }
    let res = st
        .http
        .post(format!("{relay}/soundcloud/keys"))
        .bearer_auth(&s.relay_admin_key)
        .json(&json!({ "name": name }))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach your relay: {e}"))?;
    let code = res.status().as_u16();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    match code {
        200 => {
            let key = v["key"].as_str().unwrap_or_default();
            Ok(json!({
                "link": format!("{relay}/connect/{key}"),
                "id": v["id"],
                "soundcloud": v["soundcloud"],
            }))
        }
        401 => Err("Your relay rejected the admin key. Check it matches ADMIN_KEY on the relay.".into()),
        404 => Err("Your relay doesn't have invites turned on. Set ADMIN_KEY on it (see README).".into()),
        _ => Err(v["error"].as_str().map(String::from).unwrap_or_else(|| format!("Relay error {code}"))),
    }
}

async fn token_request(st: &AppState, form: &[(&str, &str)]) -> Result<Value, String> {
    let res = st
        .http
        .post(format!("{AUTH}/oauth/token"))
        .header("accept", "application/json; charset=utf-8")
        .form(form)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(format!(
            "SoundCloud auth error: {}",
            v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("unknown")
        ));
    }
    Ok(v)
}

fn save_token(st: &AppState, v: &Value) -> Token {
    let t = Token {
        scope: None,
        access_token: v["access_token"].as_str().unwrap_or_default().to_string(),
        refresh_token: v["refresh_token"].as_str().map(String::from), // single-use: always replace
        expires_at: now_ms() + v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60) * 1000,
    };
    st.tokens.set("soundcloud", Some(&t));
    t
}

pub async fn login(app: &AppHandle, st: &AppState) -> Result<Value, String> {
    let (id, secret) = match creds(st)? {
        Via::Own(id, secret) => (id, secret),
        Via::Relay { relay, key } => {
            let cfg = relay_config(st, &relay, &key).await?;
            let id = cfg["clientId"].as_str().ok_or("The relay didn't send a Client ID")?.to_string();
            let auth = oauth::authorize(app, &format!("{AUTH}/authorize"), &[("client_id", &id)], CALLBACK).await?;
            let v = relay_token(
                st,
                &relay,
                &key,
                json!({
                    "grantType": "authorization_code",
                    "code": auth.code,
                    "redirectUri": auth.redirect_uri,
                    "codeVerifier": auth.verifier,
                }),
            )
            .await?;
            save_token(st, &v);
            return Ok(status(st).await);
        }
    };
    let auth = oauth::authorize(app, &format!("{AUTH}/authorize"), &[("client_id", &id)], CALLBACK).await?;
    let v = token_request(
        st,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &id),
            ("client_secret", &secret),
            ("redirect_uri", &auth.redirect_uri),
            ("code_verifier", &auth.verifier),
            ("code", &auth.code),
        ],
    )
    .await?;
    save_token(st, &v);
    Ok(status(st).await)
}

pub fn logout(st: &AppState) {
    st.tokens.set("soundcloud", None);
}

async fn access_token(st: &AppState) -> Result<String, String> {
    // Refresh tokens are single-use, so refreshes must never run concurrently.
    let _guard = st.sc_refresh.lock().await;
    let t = st.tokens.get("soundcloud").ok_or("SoundCloud is not connected.")?;
    if now_ms() < t.expires_at {
        return Ok(t.access_token);
    }
    let refresh = t.refresh_token.ok_or("SoundCloud session expired — reconnect in Settings.")?;
    let v = match creds(st)? {
        Via::Own(id, secret) => {
            token_request(
                st,
                &[("grant_type", "refresh_token"), ("client_id", &id), ("client_secret", &secret), ("refresh_token", &refresh)],
            )
            .await?
        }
        Via::Relay { relay, key } => {
            relay_token(st, &relay, &key, json!({ "grantType": "refresh_token", "refreshToken": refresh })).await?
        }
    };
    Ok(save_token(st, &v).access_token)
}

fn expire(st: &AppState) {
    if let Some(mut t) = st.tokens.get("soundcloud") {
        t.expires_at = 0;
        st.tokens.set("soundcloud", Some(&t));
    }
}

/// Who vouches for us at a relay when we aren't signed in to SoundCloud ourselves.
enum RelayAuth {
    /// A personal invite key: works any time.
    Key { relay: String, key: String },
    /// Being in a listening session on that relay.
    Session(crate::group::RelayContext),
}

/// When you haven't signed in to SoundCloud yourself, public requests (search, playback) go
/// through a relay that holds the app credentials: yours via an invite, or the session's.
fn relay(st: &AppState) -> Option<RelayAuth> {
    if st.tokens.get("soundcloud").is_some() {
        return None;
    }
    let s = st.settings();
    if !s.soundcloud_relay_url.is_empty() && !s.soundcloud_relay_key.is_empty() {
        return Some(RelayAuth::Key { relay: s.soundcloud_relay_url, key: s.soundcloud_relay_key });
    }
    st.group.sc_relay.lock().unwrap().clone().map(RelayAuth::Session)
}

// ---------------------------------------------------------------- rate limits
// SoundCloud gives each app about 100 requests a minute (and 15,000 plays a day); the relay adds
// its own per-invite caps. When told to slow down (HTTP 429), Tempo stops asking until the wait is
// over: more requests while limited only extend it, and playback would skip from song to song.

static BACKOFF: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Errors if SoundCloud asked Tempo to wait and that time isn't up.
pub(crate) fn check_backoff() -> Result<(), String> {
    let until = *BACKOFF.lock().unwrap();
    match until.and_then(|u| u.checked_duration_since(std::time::Instant::now())).filter(|d| !d.is_zero()) {
        Some(left) => Err(limited(left)),
        None => Ok(()),
    }
}

/// Records a 429 (using its Retry-After, or a minute) and returns the message to show.
pub(crate) fn hit_limit(headers: &reqwest::header::HeaderMap) -> String {
    let secs = headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(1, 24 * 3600);
    let wait = std::time::Duration::from_secs(secs);
    *BACKOFF.lock().unwrap() = Some(std::time::Instant::now() + wait);
    limited(wait)
}

fn limited(left: std::time::Duration) -> String {
    let s = left.as_secs().max(1);
    let when = match s {
        0..=89 => format!("{s} seconds"),
        90..=5399 => format!("{} minutes", s.div_ceil(60)),
        _ => format!("{} hours", s.div_ceil(3600)),
    };
    format!("SoundCloud: too many requests. SoundCloud asked Tempo to wait {when}; it'll work again after that.")
}

async fn relay_get(st: &AppState, r: &RelayAuth, url_or_path: &str, query: &[(&str, String)]) -> Result<Value, String> {
    check_backoff()?;
    let path = url_or_path.strip_prefix(API).unwrap_or(url_or_path);
    let base = match r {
        RelayAuth::Key { relay, .. } => relay,
        RelayAuth::Session(c) => &c.relay,
    };
    let url = format!("{}/sc{}", base.trim_end_matches('/'), path);
    let mut req = st.http.get(&url).query(query);
    req = match r {
        RelayAuth::Key { key, .. } => req.header("x-tempo-key", key),
        RelayAuth::Session(c) => req.header("x-tempo-room", &c.room).header("x-tempo-client", &c.client_id),
    };
    let res = req
        .send()
        .await
        .map_err(|e| format!("Couldn't reach the relay: {e}"))?;
    let code = res.status().as_u16();
    if code == 429 {
        return Err(hit_limit(res.headers()));
    }
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !(200..300).contains(&code) {
        return Err(format!(
            "SoundCloud (through the relay): {}",
            v["error"].as_str().or(v["message"].as_str()).map(String::from).unwrap_or(code.to_string())
        ));
    }
    Ok(v)
}

async fn get(st: &AppState, url_or_path: &str, query: &[(&str, String)]) -> Result<Value, String> {
    if let Some(r) = relay(st) {
        return relay_get(st, &r, url_or_path, query).await;
    }
    check_backoff()?;
    let url = if url_or_path.starts_with("http") { url_or_path.to_string() } else { format!("{API}{url_or_path}") };
    // Paging links come back through the UI; the sign-in token only ever goes to SoundCloud's API.
    if !url.starts_with(&format!("{API}/")) {
        return Err("Not a SoundCloud API link".into());
    }
    for attempt in 0..2 {
        let res = st
            .http
            .get(&url)
            .query(query)
            .header("Authorization", format!("OAuth {}", access_token(st).await?))
            .header("accept", "application/json; charset=utf-8")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if res.status().as_u16() == 401 && attempt == 0 {
            expire(st);
            continue;
        }
        if res.status().as_u16() == 429 {
            return Err(hit_limit(res.headers()));
        }
        let ok = res.status().is_success();
        let code = res.status().as_u16();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if !ok {
            return Err(format!(
                "SoundCloud: {}",
                v["error"].as_str().or(v["message"].as_str()).map(String::from).unwrap_or(code.to_string())
            ));
        }
        return Ok(v);
    }
    Err("SoundCloud: unauthorized".into())
}

/// A signed-in write (like / unlike) against the official API.
async fn write(st: &AppState, method: reqwest::Method, path: &str) -> Result<(), String> {
    write_body(st, method, path, None).await
}

async fn write_body(st: &AppState, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<(), String> {
    check_backoff()?;
    for attempt in 0..2 {
        let res = st
            .http
            .request(method.clone(), format!("{API}{path}"))
            .header("Authorization", format!("OAuth {}", access_token(st).await?))
            .header("accept", "application/json; charset=utf-8");
        let res = match body {
            Some(b) => res.json(b),
            None => res.header("Content-Length", "0"),
        }
        .send()
        .await
        .map_err(|e| e.to_string())?;
        let code = res.status().as_u16();
        if code == 401 && attempt == 0 {
            expire(st);
            continue;
        }
        if code == 429 {
            return Err(hit_limit(res.headers()));
        }
        // Liking something already liked (or unliking something that isn't) is fine.
        if res.status().is_success() || (code == 404 && method == reqwest::Method::DELETE) {
            return Ok(());
        }
        let v: Value = res.json().await.unwrap_or(Value::Null);
        return Err(format!(
            "SoundCloud: {}",
            v["error"].as_str().or(v["message"].as_str()).map(String::from).unwrap_or(code.to_string())
        ));
    }
    Err("SoundCloud: unauthorized".into())
}

/// Whether a track is in your SoundCloud likes; None when that can't be told (not signed in).
pub async fn is_liked(st: &AppState, urn: &str) -> Result<Option<bool>, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::is_liked(st, urn).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Ok(None);
    }
    // Track objects fetched with your sign-in say whether you've liked them.
    let v = get(st, &format!("/tracks/{urn}"), &[]).await?;
    Ok(v["user_favorite"].as_bool())
}

/// Likes (or unlikes) a track on SoundCloud.
pub async fn set_liked(st: &AppState, urn: &str, liked: bool) -> Result<(), String> {
    if !urn.starts_with("soundcloud:tracks:") {
        return Err("Not a SoundCloud track".into());
    }
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::set_liked(st, urn, liked).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Err("Sign in to your SoundCloud account (Settings → SoundCloud) to like songs.".into());
    }
    let method = if liked { reqwest::Method::POST } else { reqwest::Method::DELETE };
    write(st, method, &format!("/likes/tracks/{urn}")).await
}

/// Whether you follow a SoundCloud user; None when that can't be told (not signed in).
pub async fn is_following(st: &AppState, urn: &str) -> Result<Option<bool>, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::is_following(st, urn).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Ok(None);
    }
    check_backoff()?;
    // GET /me/followings/{urn}: 200 if you follow them, 404 if not.
    let res = st
        .http
        .get(format!("{API}/me/followings/{urn}"))
        .header("Authorization", format!("OAuth {}", access_token(st).await?))
        .header("accept", "application/json; charset=utf-8")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    match res.status().as_u16() {
        200..=299 => Ok(Some(true)),
        404 => Ok(Some(false)),
        429 => Err(hit_limit(res.headers())),
        _ => Ok(None),
    }
}

/// Follows (or unfollows) a SoundCloud user.
pub async fn set_following(st: &AppState, urn: &str, follow: bool) -> Result<(), String> {
    if !urn.starts_with("soundcloud:users:") {
        return Err("Not a SoundCloud artist".into());
    }
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::set_following(st, urn, follow).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Err("Sign in to your SoundCloud account (Settings → SoundCloud) to follow artists.".into());
    }
    let method = if follow { reqwest::Method::PUT } else { reqwest::Method::DELETE };
    write(st, method, &format!("/me/followings/{urn}")).await
}

/// The people you follow (up to 1,000).
pub async fn followings(st: &AppState) -> Result<Vec<Value>, String> {
    if crate::scweb::active(st) {
        return crate::scweb::followings(st).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Err("Sign in to your SoundCloud account (Settings → SoundCloud) to see who you follow.".into());
    }
    let mut out = vec![];
    let mut next: Option<String> = None;
    for _ in 0..5 {
        let v = match &next {
            Some(url) => get(st, url, &[]).await?,
            None => get(st, "/me/followings", &[("limit", "200".into()), ("linked_partitioning", "true".into())]).await?,
        };
        out.extend(v["collection"].as_array().into_iter().flatten().map(profile));
        next = v["next_href"].as_str().map(String::from);
        if next.is_none() {
            break;
        }
    }
    Ok(out)
}

/// "2026/11/20 18:00:00 +0000" (official API) or "2026-11-20T18:00:00Z" (website) → "2026-11-20".
pub(crate) fn upload_date(s: Option<&str>) -> String {
    s.unwrap_or_default().get(..10).unwrap_or_default().replace('/', "-")
}

/// New uploads from the people you follow, newest first, back to `since` (YYYY-MM-DD). Each is
/// `{ date, user: {id, name}, track }` or, for an album or EP (website mode only), `{ date, user, set }`.
/// Reposts aren't included: only what people upload themselves.
pub(crate) async fn followed_uploads(st: &AppState, since: &str) -> Result<Vec<Value>, String> {
    if crate::scweb::active(st) {
        return crate::scweb::followed_uploads(st, since).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        return Err("Sign in to SoundCloud to see new uploads from people you follow.".into());
    }
    let mut out = vec![];
    let mut next: Option<String> = None;
    for _ in 0..8 {
        let v = match &next {
            Some(url) => get(st, url, &[]).await?,
            None => {
                get(
                    st,
                    "/me/followings/tracks",
                    &[("limit", "50".into()), ("linked_partitioning", "true".into()), ("access", "playable,preview,blocked".into())],
                )
                .await?
            }
        };
        let items = if v.is_array() { v.as_array().cloned().unwrap_or_default() } else { v["collection"].as_array().cloned().unwrap_or_default() };
        let mut older = false;
        for t in &items {
            let date = upload_date(t["created_at"].as_str());
            if date.len() != 10 || date.as_str() < since {
                older = true;
                continue;
            }
            if let Some(tr) = norm_track(t) {
                out.push(json!({ "date": date, "user": { "id": user_urn(&t["user"]), "name": t["user"]["username"] }, "track": tr }));
            }
        }
        next = v["next_href"].as_str().map(String::from);
        if older || next.is_none() || items.is_empty() {
            break;
        }
    }
    Ok(out)
}

/// Finds an artist's SoundCloud profile: from their profile link when known, otherwise the
/// account whose name matches exactly (the most-followed one, so fan pages lose out).
pub async fn find_user(st: &AppState, url: Option<&str>, name: &str) -> Result<Option<Value>, String> {
    let url = url.filter(|u| u.starts_with("https://soundcloud.com/") && u.len() < 300);
    let users: Vec<Value> = if crate::scweb::active(st) {
        if let Some(u) = url {
            if let Some(p) = crate::scweb::resolve_user(st, u).await? {
                return Ok(Some(p));
            }
        }
        crate::scweb::search_users(st, name).await?
    } else {
        if st.tokens.get("soundcloud").is_none() {
            return Ok(None);
        }
        if let Some(u) = url {
            if let Ok(v) = get(st, "/resolve", &[("url", u.to_string())]).await {
                if v["kind"] == "user" {
                    return Ok(Some(profile(&v)));
                }
            }
        }
        let v = get(st, "/users", &[("q", name.to_string()), ("limit", "10".into())]).await?;
        v.as_array().or(v["collection"].as_array()).cloned().unwrap_or_default()
    };
    Ok(best_user(&users, name).map(profile))
}

/// Of search results, the account named exactly `name` with the most followers.
pub(crate) fn best_user<'a>(users: &'a [Value], name: &str) -> Option<&'a Value> {
    let want = name.trim().to_lowercase();
    users
        .iter()
        .filter(|u| {
            [u["username"].as_str(), u["full_name"].as_str()]
                .into_iter()
                .flatten()
                .any(|n| n.trim().to_lowercase() == want)
        })
        .max_by_key(|u| u["followers_count"].as_u64().unwrap_or(0))
}

fn urn_of(t: &Value) -> String {
    t["urn"].as_str().map(String::from).unwrap_or_else(|| format!("soundcloud:tracks:{}", t["id"]))
}

pub(crate) fn norm_track(t: &Value) -> Option<Track> {
    if let Some(kind) = t["kind"].as_str() {
        if kind != "track" {
            return None;
        }
    }
    t["title"].as_str()?;
    let fmt = t["original_format"].as_str().unwrap_or_default().to_lowercase();
    let original = t["downloadable"].as_bool().unwrap_or(false);
    let urn = urn_of(t);
    Some(Track {
        id: format!("sc:{urn}"),
        source: "soundcloud".into(),
        urn,
        title: t["title"].as_str().unwrap_or_default().to_string(),
        artist: t["user"]["username"].as_str().unwrap_or_default().to_string(),
        album: String::new(),
        duration_ms: t["duration"].as_u64().unwrap_or(0),
        artwork: t["artwork_url"]
            .as_str()
            .or(t["user"]["avatar_url"].as_str())
            .unwrap_or_default()
            .replace("-large", "-t500x500"),
        access: t["access"].as_str().unwrap_or("playable").to_string(),
        original,
        original_lossless: original && LOSSLESS.contains(&fmt.as_str()),
        original_playable: original && DECODABLE.contains(&fmt.as_str()),
        original_format: fmt,
        quality: "AAC 160 kbps".into(),
        link: t["permalink_url"].as_str().unwrap_or_default().to_string(),
        artist_id: user_urn(&t["user"]),
        plays: t["playback_count"].as_u64(),
        isrc: isrc_of(t["publisher_metadata"]["isrc"].as_str().or(t["isrc"].as_str())),
        pub_artist: t["publisher_metadata"]["artist"].as_str().unwrap_or_default().trim().chars().take(120).collect(),
        liked_at: String::new(),
    })
}

/// A well-formed ISRC (CC-XXX-YY-NNNNN, with or without dashes), uppercased; empty otherwise.
pub(crate) fn isrc_of(v: Option<&str>) -> String {
    let s: String = v.unwrap_or_default().chars().filter(|c| *c != '-' && !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let b = s.as_bytes();
    let ok = b.len() == 12
        && b[..2].iter().all(u8::is_ascii_alphabetic)
        && b[2..5].iter().all(u8::is_ascii_alphanumeric)
        && b[5..].iter().all(u8::is_ascii_digit);
    if ok { s } else { String::new() }
}

/// SoundCloud ids end up in API paths, and some arrive from other people (Listen together), so only
/// well-formed urns are accepted.
pub(crate) fn check_urn(urn: &str) -> Result<&str, String> {
    let ok = ["soundcloud:tracks:", "soundcloud:users:", "soundcloud:playlists:", "soundcloud:system-playlists:"]
        .iter()
        .any(|p| urn.strip_prefix(p).is_some_and(|rest| !rest.is_empty() && rest.len() <= 80 && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'-' || b == b'_')));
    if ok {
        Ok(urn)
    } else {
        Err("Not a valid SoundCloud id".into())
    }
}

pub(crate) fn user_urn(u: &Value) -> String {
    match (u["urn"].as_str(), u["id"].as_u64()) {
        (Some(urn), _) => urn.to_string(),
        (None, Some(id)) => format!("soundcloud:users:{id}"),
        _ => String::new(),
    }
}

pub(crate) fn big_art(u: Option<&str>) -> String {
    u.unwrap_or_default().replace("-large", "-t500x500")
}

/// A SoundCloud profile, in the shape the artist page uses.
pub(crate) fn profile(u: &Value) -> Value {
    json!({
        "id": user_urn(u),
        "name": u["username"],
        "fullName": u["full_name"],
        "artwork": big_art(u["avatar_url"].as_str()),
        "followers": u["followers_count"],
        "tracks": u["track_count"],
        "city": u["city"],
        "description": u["description"],
        "link": u["permalink_url"],
    })
}

/// A playlist/album card for artist pages. `id` is always a playlist urn.
pub(crate) fn playlist_card(p: &Value) -> Option<Value> {
    let id = match (p["urn"].as_str(), p["id"].as_u64()) {
        (Some(u), _) => u.to_string(),
        (None, Some(n)) => format!("soundcloud:playlists:{n}"),
        _ => return None,
    };
    let kind = p["playlist_type"].as_str().or(p["set_type"].as_str()).unwrap_or("");
    let is_album = p["is_album"].as_bool().unwrap_or(false) || matches!(kind.to_ascii_lowercase().as_str(), "album" | "ep" | "single" | "compilation");
    Some(json!({
        "id": id,
        "name": p["title"],
        "artwork": big_art(p["artwork_url"].as_str()),
        "count": p["track_count"],
        "type": if is_album { "album" } else { "playlist" },
        "year": p["release_date"].as_str().or(p["created_at"].as_str()).unwrap_or_default().get(..4).unwrap_or_default(),
    }))
}

/// Adds songs to one of your playlists, skipping ones already in it. Returns how many were added.
/// SoundCloud saves a playlist's whole song list at once, so it's read first.
pub async fn playlist_add(st: &AppState, urn: &str, tracks: &[String]) -> Result<usize, String> {
    for t in tracks {
        check_urn(t)?;
    }
    // Website mode lists playlists by number; it checks its own ids.
    if crate::scweb::active(st) {
        return crate::scweb::playlist_add(st, urn, tracks).await;
    }
    check_urn(urn)?;
    if st.tokens.get("soundcloud").is_none() {
        return Err("Sign in to your SoundCloud account (Settings → SoundCloud) to add to playlists.".into());
    }
    let v = get(st, &format!("/playlists/{urn}"), &[("show_tracks", "true".into())]).await?;
    let me = get(st, "/me", &[]).await?;
    if user_urn(&v["user"]) != user_urn(&me) {
        return Err("That's someone else's playlist: Tempo can only add to your own.".into());
    }
    let mut all: Vec<String> = v["tracks"].as_array().into_iter().flatten().map(urn_of).filter(|u| !u.is_empty() && !u.ends_with(":null")).collect();
    // Saving replaces the whole list, so never save one that came back short.
    if v["track_count"].as_u64().is_some_and(|n| (all.len() as u64) < n) {
        return Err("SoundCloud didn't send this playlist's whole song list, so Tempo left it alone. Try again in a moment.".into());
    }
    let before = all.len();
    for t in tracks {
        if !all.iter().any(|x| x == t) {
            all.push(t.clone());
        }
    }
    let added = all.len() - before;
    if added == 0 {
        return Ok(0);
    }
    if all.len() > 500 {
        return Err("SoundCloud playlists hold up to 500 songs.".into());
    }
    let list: Vec<Value> = all.iter().map(|u| json!({ "urn": u })).collect();
    write_body(st, reqwest::Method::PUT, &format!("/playlists/{urn}"), Some(&json!({ "playlist": { "tracks": list } }))).await?;
    Ok(added)
}

/// The album a song is on (as an album card), when SoundCloud has one: looked for among its
/// artist's albums, which come with their songs in one request.
pub async fn album_of(st: &AppState, track: &str, artist: &str) -> Result<Option<Value>, String> {
    check_urn(track)?;
    check_urn(artist)?;
    if crate::scweb::active(st) {
        return crate::scweb::album_of(st, track, artist).await;
    }
    let lists = get(
        st,
        &format!("/users/{artist}/playlists"),
        &[("limit", "50".into()), ("linked_partitioning", "true".into()), ("show_tracks", "true".into())],
    )
    .await?;
    let has = |p: &Value| p["tracks"].as_array().into_iter().flatten().any(|t| urn_of(t) == track);
    Ok(lists["collection"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| has(p))
        .filter_map(playlist_card)
        .find(|c| c["type"] == "album"))
}

/// An artist's page: profile, plus their albums and playlists.
pub async fn artist(st: &AppState, urn: &str) -> Result<Value, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::artist(st, urn).await;
    }
    let u = get(st, &format!("/users/{urn}"), &[]).await?;
    let lists = get(
        st,
        &format!("/users/{urn}/playlists"),
        &[("limit", "50".into()), ("linked_partitioning", "true".into()), ("show_tracks", "false".into())],
    )
    .await
    .unwrap_or(Value::Null);
    let cards: Vec<Value> = lists["collection"].as_array().into_iter().flatten().filter_map(playlist_card).collect();
    Ok(json!({ "profile": profile(&u), "lists": cards, "popular": [] }))
}

/// An artist's uploads, newest first.
pub async fn artist_tracks(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::artist_tracks(st, urn, cursor).await;
    }
    paged(st, &format!("/users/{urn}/tracks"), cursor, &[("access", "playable,preview".into())]).await
}

/// Songs an artist liked, most recent first. Likes are public on SoundCloud.
pub async fn artist_likes(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::artist_likes(st, urn, cursor).await;
    }
    paged(st, &format!("/users/{urn}/likes/tracks"), cursor, &[("access", "playable,preview".into())]).await
}

/// Songs an artist reposted, most recent first. Reposts are public too.
pub async fn artist_reposts(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::artist_reposts(st, urn, cursor).await;
    }
    paged(st, &format!("/users/{urn}/reposts/tracks"), cursor, &[("access", "playable,preview".into())]).await
}

/// Songs SoundCloud considers similar (used for autoplay when the queue runs out).
pub async fn related(st: &AppState, urn: &str) -> Result<Vec<Track>, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::related(st, urn).await;
    }
    let v = get(st, &format!("/tracks/{urn}/related"), &[("limit", "20".into()), ("access", "playable".into())]).await?;
    Ok(page(v).tracks)
}

fn page(v: Value) -> Page {
    let items: Vec<Value> = if v.is_array() {
        v.as_array().cloned().unwrap_or_default()
    } else {
        v["collection"].as_array().cloned().unwrap_or_default()
    };
    Page {
        tracks: items.iter().filter_map(|i| norm_track(if i["track"].is_object() { &i["track"] } else { i })).collect(),
        next: v["next_href"].as_str().map(|s| json!(s)),
    }
}

pub async fn status(st: &AppState) -> Value {
    if crate::scweb::active(st) {
        return crate::scweb::status(st).await;
    }
    if st.tokens.get("soundcloud").is_none() {
        let s = st.settings();
        return json!({
            "connected": false,
            // can search & play via an invite, and sign in without keys
            "invite": !s.soundcloud_relay_key.is_empty() && !s.soundcloud_relay_url.is_empty(),
            "canSignIn": creds(st).is_ok(),
        });
    }
    match get(st, "/me", &[]).await {
        Ok(me) => json!({ "connected": true, "name": me["username"] }),
        Err(e) => json!({ "connected": false, "error": e }),
    }
}

async fn paged(st: &AppState, path: &str, cursor: Option<Value>, extra: &[(&str, String)]) -> Result<Page, String> {
    match cursor.as_ref().and_then(|c| c.as_str()) {
        Some(next) => Ok(page(get(st, next, &[]).await?)),
        None => {
            let mut q = vec![("limit", "50".to_string()), ("linked_partitioning", "true".to_string())];
            q.extend(extra.iter().map(|(k, v)| (*k, v.clone())));
            Ok(page(get(st, path, &q).await?))
        }
    }
}

pub async fn likes(st: &AppState, cursor: Option<Value>) -> Result<Page, String> {
    if crate::scweb::active(st) {
        return crate::scweb::likes(st, cursor).await;
    }
    paged(st, "/me/likes/tracks", cursor, &[]).await
}
pub async fn mine(st: &AppState, cursor: Option<Value>) -> Result<Page, String> {
    if crate::scweb::active(st) {
        return crate::scweb::mine(st, cursor).await;
    }
    paged(st, "/me/tracks", cursor, &[]).await
}
pub async fn playlist(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    if !urn.chars().all(|c| c.is_ascii_digit()) {
        check_urn(urn)?;
    }
    if crate::scweb::active(st) {
        return crate::scweb::playlist(st, urn, cursor).await;
    }
    paged(st, &format!("/playlists/{urn}/tracks"), cursor, &[("access", "playable,preview".into())]).await
}
pub async fn search(st: &AppState, q: &str, cursor: Option<Value>) -> Result<Page, String> {
    if crate::scweb::active(st) {
        return crate::scweb::search(st, q, cursor).await;
    }
    paged(st, "/tracks", cursor, &[("q", q.to_string()), ("access", "playable".into())]).await
}

pub async fn playlists(st: &AppState) -> Result<Value, String> {
    if crate::scweb::active(st) {
        return crate::scweb::playlists(st).await;
    }
    let me = get(st, "/me", &[]).await.ok().map(|v| user_urn(&v));
    let mut out = vec![];
    let mut next: Option<String> = None;
    loop {
        let v = match &next {
            Some(n) => get(st, n, &[]).await?,
            None => {
                get(
                    st,
                    "/me/playlists",
                    &[("limit", "50".into()), ("linked_partitioning", "true".into()), ("show_tracks", "false".into())],
                )
                .await?
            }
        };
        for p in v["collection"].as_array().into_iter().flatten() {
            out.push(json!({
                "id": p["urn"].as_str().map(String::from).unwrap_or_else(|| format!("soundcloud:playlists:{}", p["id"])),
                "name": p["title"],
                "count": p["track_count"],
                "artwork": p["artwork_url"].as_str().unwrap_or_default().replace("-large", "-t500x500"),
                // Yours to add songs to (albums aren't offered).
                "mine": me.as_deref().is_none_or(|m| user_urn(&p["user"]) == m) && playlist_card(p).is_some_and(|c| c["type"] == "playlist"),
            }));
        }
        next = v["next_href"].as_str().map(String::from);
        if next.is_none() {
            break;
        }
    }
    Ok(json!(out))
}

// ---------- playback sources ----------

/// The artist's original upload (only when downloads are enabled). Returns a signed URL.
pub async fn original_url(st: &AppState, urn: &str) -> Result<String, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        return crate::scweb::original_url(st, urn).await;
    }
    if let Some(r) = relay(st) {
        let v = relay_get(st, &r, &format!("/tracks/{urn}/download"), &[]).await?;
        return v["redirectUri"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(String::from)
            .ok_or_else(|| "The artist's original file isn't available.".to_string());
    }
    check_backoff()?;
    let res = st
        .http_noredirect
        .get(format!("{API}/tracks/{urn}/download"))
        .header("Authorization", format!("OAuth {}", access_token(st).await?))
        .header("accept", "application/json; charset=utf-8")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status().as_u16() == 429 {
        return Err(hit_limit(res.headers()));
    }
    if res.status().is_redirection() {
        if let Some(loc) = res.headers().get("location").and_then(|l| l.to_str().ok()) {
            return Ok(loc.to_string());
        }
    }
    if res.status().is_success() {
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if let Some(u) = v["redirectUri"].as_str() {
            return Ok(u.to_string());
        }
    }
    Err("The artist hasn't made the original file available.".into())
}

/// Downloads the original into `dir`, reporting progress, and returns the file path.
pub async fn download_original(
    app: &AppHandle,
    st: &AppState,
    urn: &str,
    track_id: &str,
    original_format: &str,
    dir: PathBuf,
    file_stem: &str,
) -> Result<PathBuf, String> {
    let url = original_url(st, urn).await?;
    let res =
        st.http.get(&url).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?;
    // The format becomes the file extension, so only a short plain one is used (never a path).
    let format = original_format.to_ascii_lowercase();
    let ext = if !format.is_empty() && format.len() <= 5 && format.bytes().all(|b| b.is_ascii_alphanumeric()) {
        format
    } else {
        let ct = res.headers().get("content-type").and_then(|c| c.to_str().ok()).unwrap_or("").to_string();
        if ct.contains("flac") {
            "flac"
        } else if ct.contains("wav") {
            "wav"
        } else if ct.contains("aiff") {
            "aiff"
        } else {
            "mp3"
        }
        .into()
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(format!("{}.{}", safe_filename(file_stem), ext));
    let tmp = target.with_extension(format!("{ext}.part"));
    let total = res.content_length().unwrap_or(0);
    let mut got = 0u64;
    let mut file = tokio::fs::File::create(&tmp).await.map_err(|e| e.to_string())?;
    let mut body = res.bytes_stream();
    let mut last_emit = 0u64;
    let copied: Result<(), String> = async {
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|e| e.to_string())?;
            tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await.map_err(|e| e.to_string())?;
            got += chunk.len() as u64;
            if total > 0 && got - last_emit > total / 50 {
                last_emit = got;
                let _ = app.emit("download://progress", json!({ "id": track_id, "progress": got as f64 / total as f64 }));
            }
        }
        tokio::io::AsyncWriteExt::flush(&mut file).await.map_err(|e| e.to_string())
    }
    .await;
    drop(file);
    if let Err(e) = copied {
        let _ = tokio::fs::remove_file(&tmp).await; // no half-downloaded files left behind
        return Err(e);
    }
    tokio::fs::rename(&tmp, &target).await.map_err(|e| e.to_string())?;
    Ok(target)
}

pub struct Stream {
    pub data: Vec<u8>,
    /// Container hint for the decoder: "mp4", "aac" (ADTS) or "mp3"
    pub ext: &'static str,
    pub label: String,
}

/// Resolves the best transcoding and downloads it fully (a few MB) for gap-free, seekable playback.
pub async fn fetch_stream(app: &AppHandle, st: &AppState, track_id: &str, urn: &str) -> Result<Stream, String> {
    check_urn(urn)?;
    if crate::scweb::active(st) {
        let (url, label) = crate::scweb::stream_url(st, urn).await?;
        return download_stream(app, st, track_id, url, label).await;
    }
    let s = get(st, &format!("/tracks/{urn}/streams"), &[]).await?;
    let candidates = [
        ("hls_aac_160_url", "AAC 160 kbps"),
        ("hls_aac_96_url", "AAC 96 kbps"),
        ("http_mp3_128_url", "MP3 128 kbps"),
        ("hls_mp3_128_url", "MP3 128 kbps"),
    ];
    let (url, label) = candidates
        .iter()
        .find_map(|(k, l)| s[*k].as_str().map(|u| (u.to_string(), l.to_string())))
        .ok_or("SoundCloud returned no playable stream for this track.")?;
    download_stream(app, st, track_id, url, label).await
}

/// Downloads a resolved stream link (HLS playlist or MP3 file) into one decodable buffer.
async fn download_stream(app: &AppHandle, st: &AppState, track_id: &str, url: String, label: String) -> Result<Stream, String> {
    if !url.contains(".m3u8") && !label.starts_with("AAC") && url.contains("mp3") {
        let data =
            st.http.get(&url).send().await.map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
        return Ok(Stream { data: data.to_vec(), ext: "mp3", label });
    }

    let mut playlist_url = url;
    let media = loop {
        let text = st
            .http
            .get(&playlist_url)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?;
        match hls::parse(&text, &playlist_url)? {
            Playlist::Master(variants) => playlist_url = variants[0].1.clone(),
            Playlist::Media(m) => break m,
        }
    };
    if media.encrypted {
        return Err("This SoundCloud stream is encrypted and can't be played outside SoundCloud.".into());
    }

    let total = media.segments.len() + media.init.is_some() as usize;
    let mut urls: Vec<String> = media.init.iter().cloned().collect();
    urls.extend(media.segments.iter().cloned());
    let http = st.http.clone();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let parts: Vec<Vec<u8>> = stream::iter(urls.into_iter().map(|u| {
        let http = http.clone();
        async move {
            let r =
                http.get(&u).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?;
            r.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
        }
    }))
    .buffered(6)
    .inspect_ok(|_| {
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n % 4 == 0 || n == total {
            let _ = app.emit("player://buffering", json!({ "id": track_id, "progress": n as f64 / total as f64 }));
        }
    })
    .try_collect()
    .await?;

    let mut packaging = media.packaging();
    if let Some(first_seg) = parts.get(media.init.is_some() as usize) {
        if let Some(p) = hls::detect(first_seg) {
            packaging = p;
        }
    }
    let mut data = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    let ext = match packaging {
        Packaging::Ts => {
            let mut ts = TsState::default();
            for p in &parts {
                data.extend(hls::ts_extract_audio(p, &mut ts));
            }
            if label.starts_with("MP3") {
                "mp3"
            } else {
                "aac"
            }
        }
        Packaging::Fmp4 => {
            for p in parts {
                data.extend(p);
            }
            "mp4"
        }
        Packaging::Adts => {
            for p in parts {
                data.extend(p);
            }
            "aac"
        }
        Packaging::Mp3 => {
            for p in parts {
                data.extend(p);
            }
            "mp3"
        }
    };
    Ok(Stream { data, ext, label })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isrc_is_checked_and_tidied() {
        assert_eq!(isrc_of(Some("us-um7-23-01234")), "USUM72301234");
        assert_eq!(isrc_of(Some("GBAYE0601498")), "GBAYE0601498");
        assert_eq!(isrc_of(Some("GBAYE06014")), "");
        assert_eq!(isrc_of(Some("12AYE0601498")), "");
        assert_eq!(isrc_of(Some("GBAYE06014X8")), "");
        assert_eq!(isrc_of(None), "");
    }

    #[test]
    fn picks_the_artist_over_fan_pages() {
        let users = vec![
            serde_json::json!({ "username": "deadmau5 fans", "followers_count": 900 }),
            serde_json::json!({ "username": "deadmau5", "followers_count": 4_000_000, "id": 1 }),
            serde_json::json!({ "username": "Deadmau5 ", "followers_count": 12, "id": 2 }),
        ];
        assert_eq!(best_user(&users, "deadmau5").unwrap()["id"], 1);
        assert!(best_user(&users, "Fred again..").is_none());
    }

    #[test]
    fn tracks_carry_release_metadata() {
        let t = norm_track(&serde_json::json!({
            "kind": "track", "id": 5, "title": "Song", "duration": 1000, "user": { "username": "Label", "id": 9 },
            "publisher_metadata": { "isrc": "USUM72301234", "artist": "Real Artist" }
        }))
        .unwrap();
        assert_eq!(t.isrc, "USUM72301234");
        assert_eq!(t.pub_artist, "Real Artist");
    }
}
