//! SoundCloud "website mode" (opt-in, unofficial).
//!
//! Instead of SoundCloud's official API (whose keys only Artist Pro accounts can get), this talks to
//! the API that soundcloud.com itself uses (`api-v2.soundcloud.com`), the same way the website does:
//! - with the website's own public Client ID, read from soundcloud.com's script files and re-read
//!   whenever SoundCloud changes it;
//! - signed in with the user's own SoundCloud login, captured from SoundCloud's normal sign-in page
//!   (opened in a Tempo window; the user types their password into SoundCloud, never into Tempo).
//!
//! This is against SoundCloud's API terms, can break whenever the website changes, and SoundCloud
//! could act on accounts that use it. Users turn it on knowingly (Settings → SoundCloud).
//! Approach informed by Cumulus (MIT, github.com/Pvff13/cumulus).
use crate::settings::{now_ms, Token};
use crate::soundcloud::{norm_track, Page, Track};
use crate::state::AppState;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const API: &str = "https://api-v2.soundcloud.com";
const HOME: &str = "https://soundcloud.com/";
const ASSETS: &str = "https://a-v2.sndcdn.com/assets/";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const TOKEN_KEY: &str = "soundcloud-web";
const WINDOW: &str = "soundcloud-signin";
pub const DRM_NOTE: &str = "DRM-protected: only plays on soundcloud.com";

static APP: OnceLock<AppHandle> = OnceLock::new();
static CLIENT_ID: Mutex<Option<String>> = Mutex::new(None);
static ME: Mutex<Option<u64>> = Mutex::new(None);
/// A 403 can mean a changed website key or just a blocked track; only re-check the key this often
/// on 403s (each check downloads soundcloud.com's script files).
static LAST_403_CHECK: Mutex<Option<Instant>> = Mutex::new(None);
/// Your liked track ids, fetched once and kept up to date as you like and unlike in Tempo.
static LIKED: Mutex<Option<(Instant, std::collections::HashSet<u64>)>> = Mutex::new(None);
/// The ids of the people you follow, like LIKED.
static FOLLOWING: Mutex<Option<(Instant, std::collections::HashSet<u64>)>> = Mutex::new(None);
const LIKED_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const RECHECK_403: Duration = Duration::from_secs(10 * 60);
static RENEW: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

/// Lets background calls open the hidden renewal window.
pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

pub fn active(st: &AppState) -> bool {
    st.settings().soundcloud_mode == "web"
}

fn token(st: &AppState) -> Option<String> {
    st.tokens.get(TOKEN_KEY).map(|t| t.access_token).filter(|t| !t.is_empty())
}

fn save_token(st: &AppState, value: &str) {
    st.tokens.set(
        TOKEN_KEY,
        Some(&Token {
            access_token: value.to_string(),
            refresh_token: None,
            // The website's login lasts a long time; we renew when SoundCloud refuses it.
            expires_at: now_ms() + 365 * 86_400_000,
            scope: None,
        }),
    );
    *ME.lock().unwrap() = None;
    *LIKED.lock().unwrap() = None;
    *FOLLOWING.lock().unwrap() = None;
}

// ---------------------------------------------------------------- client id

fn script_urls(html: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut rest = html;
    while let Some(i) = rest.find(ASSETS) {
        let tail = &rest[i..];
        let end = tail.find(|c| c == '"' || c == '\'' || c == ' ' || c == '>').unwrap_or(tail.len());
        let url = &tail[..end];
        if url.ends_with(".js") && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
        rest = &tail[end..];
    }
    out
}

fn client_id_in(js: &str) -> Option<String> {
    for marker in ["client_id:\"", "client_id=\"", "\"client_id\":\"", "client_id="] {
        for (i, _) in js.match_indices(marker) {
            let id: String = js[i + marker.len()..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if id.len() == 32 {
                return Some(id);
            }
        }
    }
    None
}

async fn get_text(st: &AppState, url: &str) -> Result<String, String> {
    st.http
        .get(url)
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach SoundCloud: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())
}

async fn discover_client_id(st: &AppState) -> Result<String, String> {
    let html = get_text(st, HOME).await?;
    // The id has always been in one of the last bundles, so look there first.
    for url in script_urls(&html).iter().rev() {
        if let Ok(js) = get_text(st, url).await {
            if let Some(id) = client_id_in(&js) {
                *CLIENT_ID.lock().unwrap() = Some(id.clone());
                let _ = st.update_settings(|s| s.soundcloud_web_client_id = id.clone());
                return Ok(id);
            }
        }
    }
    Err("Couldn't find SoundCloud's website key. The website may have changed; website mode may need an update.".into())
}

async fn client_id(st: &AppState) -> Result<String, String> {
    if let Some(id) = CLIENT_ID.lock().unwrap().clone() {
        return Ok(id);
    }
    let saved = st.settings().soundcloud_web_client_id;
    if saved.len() == 32 {
        *CLIENT_ID.lock().unwrap() = Some(saved.clone());
        return Ok(saved);
    }
    discover_client_id(st).await
}

fn with_client_id(path_or_url: &str, id: &str) -> Result<String, String> {
    let full = if path_or_url.starts_with("http") { path_or_url.to_string() } else { format!("{API}{path_or_url}") };
    let mut url = url::Url::parse(&full).map_err(|e| e.to_string())?;
    // Paging links come back through the UI; the sign-in token only ever goes to SoundCloud.
    if url.scheme() != "https" || url.host_str() != Some("api-v2.soundcloud.com") {
        return Err("Not a SoundCloud link".into());
    }
    let pairs: Vec<(String, String)> =
        url.query_pairs().filter(|(k, _)| k != "client_id").map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    url.query_pairs_mut().clear().extend_pairs(pairs).append_pair("client_id", id);
    Ok(url.to_string())
}

// ---------------------------------------------------------------- requests

enum Fail {
    Status(u16),
    Other(String),
}

async fn fetch(st: &AppState, method: &reqwest::Method, url: &str, oauth: Option<&str>, body: Option<&Value>) -> Result<Value, Fail> {
    let mut req = st
        .http
        .request(method.clone(), url)
        .header("User-Agent", UA)
        .header("Accept", "application/json, text/javascript, */*; q=0.1")
        .header("Origin", "https://soundcloud.com")
        .header("Referer", "https://soundcloud.com/");
    if let Some(t) = oauth {
        req = req.header("Authorization", format!("OAuth {t}"));
    }
    if let Some(b) = body {
        req = req.json(b);
    } else if method != reqwest::Method::GET {
        req = req.header("Content-Length", "0");
    }
    let res = req.send().await.map_err(|e| Fail::Other(format!("Couldn't reach SoundCloud: {e}")))?;
    let code = res.status().as_u16();
    if code == 429 {
        return Err(Fail::Other(crate::soundcloud::hit_limit(res.headers())));
    }
    if !(200..300).contains(&code) {
        return Err(Fail::Status(code));
    }
    if method != reqwest::Method::GET {
        // Likes answer with an empty body or a small object; either way it worked.
        return Ok(res.json().await.unwrap_or(Value::Null));
    }
    res.json().await.map_err(|e| Fail::Other(e.to_string()))
}

/// GET against the website API, handling a changed client id and an expired login.
async fn get(st: &AppState, path_or_url: &str) -> Result<Value, String> {
    send(st, reqwest::Method::GET, path_or_url).await
}

async fn send(st: &AppState, method: reqwest::Method, path_or_url: &str) -> Result<Value, String> {
    send_body(st, method, path_or_url, None).await
}

async fn send_body(st: &AppState, method: reqwest::Method, path_or_url: &str, body: Option<&Value>) -> Result<Value, String> {
    crate::soundcloud::check_backoff()?;
    let mut id = client_id(st).await?;
    let mut renewed = false;
    let mut rediscovered = false;
    loop {
        let url = with_client_id(path_or_url, &id)?;
        let tok = token(st);
        match fetch(st, &method, &url, tok.as_deref(), body).await {
            Ok(v) => return Ok(v),
            Err(Fail::Other(e)) => return Err(e),
            Err(Fail::Status(code @ (401 | 403))) => {
                // A changed website key shows up as 401 (or 403 on stream links).
                let may_recheck = code == 401 || {
                    let mut last = LAST_403_CHECK.lock().unwrap();
                    let due = last.is_none_or(|t| t.elapsed() > RECHECK_403);
                    if due {
                        *last = Some(Instant::now());
                    }
                    due
                };
                if !rediscovered && may_recheck {
                    rediscovered = true;
                    let new = discover_client_id(st).await?;
                    if new != id || code == 401 {
                        id = new;
                        continue;
                    }
                }
                if code == 401 && tok.is_some() && !renewed {
                    renewed = true;
                    if renew(st).await.is_ok() {
                        continue;
                    }
                    return Err("Your SoundCloud sign-in expired. Sign in again in Settings → SoundCloud.".into());
                }
                return Err(if code == 403 && method != reqwest::Method::GET {
                    "SoundCloud refused that request.".into()
                } else if code == 403 {
                    "SoundCloud won't play this track here.".into()
                } else {
                    "SoundCloud refused the request. Sign in again in Settings → SoundCloud.".into()
                });
            }
            Err(Fail::Status(404)) => return Err("Not found on SoundCloud.".into()),
            Err(Fail::Status(code)) => return Err(format!("SoundCloud error {code}")),
        }
    }
}

async fn me_id(st: &AppState) -> Result<u64, String> {
    if let Some(id) = *ME.lock().unwrap() {
        return Ok(id);
    }
    let me = get(st, "/me").await?;
    let id = me["id"].as_u64().ok_or("SoundCloud didn't say who you are. Sign in again.")?;
    *ME.lock().unwrap() = Some(id);
    Ok(id)
}

// ---------------------------------------------------------------- requests from a real browser

const ACTION_WINDOW: &str = "soundcloud-action";

/// Sends one API request from a hidden soundcloud.com page and returns the HTTP status. Used for
/// writes (likes, follows, playlist changes) that SoundCloud refuses from anything but a browser.
/// The page shares the sign-in window's browser profile, so it carries the same cookies as the
/// website. `body` goes as JSON.
async fn browser_write(app: &AppHandle, method: &reqwest::Method, url: &str, token: &str, body: Option<&Value>) -> Result<u16, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    // Only an API URL and a plain token go into the page.
    if !url.starts_with(API) || !token.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err("Couldn't send that to SoundCloud.".into());
    }
    let _busy = ACTION.get_or_init(Default::default).lock().await; // one at a time
    if let Some(w) = app.get_webview_window(ACTION_WINDOW) {
        let _ = w.close();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let loaded = Arc::new(AtomicBool::new(false));
    let flag = loaded.clone();
    let w = tauri::WebviewWindowBuilder::new(app, ACTION_WINDOW, tauri::WebviewUrl::External(HOME.parse().map_err(|_| "bad url")?))
        .title("SoundCloud")
        .visible(false)
        .focused(false)
        .on_page_load(move |_w, p| {
            if matches!(p.event(), tauri::webview::PageLoadEvent::Finished) {
                flag.store(true, Ordering::SeqCst);
            }
        })
        .build()
        .map_err(|e| format!("Couldn't reach SoundCloud: {e}"))?;
    let result = async {
        let deadline = Instant::now() + Duration::from_secs(25);
        while !loaded.load(Ordering::SeqCst) {
            if Instant::now() > deadline {
                return Err("SoundCloud took too long to load.".to_string());
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let tag = format!("tempo-{}", now_ms());
        let js = format!(
            r#"(async () => {{
  let s = 'x';
  for (const credentials of ['include', 'omit']) {{
    try {{
      const body = {body};
      const headers = {{ Authorization: {auth} }};
      if (body !== null) headers['Content-Type'] = 'application/json';
      const r = await fetch({url}, {{ method: {method}, headers, body: body === null ? undefined : JSON.stringify(body), credentials }});
      s = r.status;
      break;
    }} catch (e) {{}}
  }}
  location.hash = {tag} + '-' + s;
}})();"#,
            url = json!(url),
            method = json!(method.as_str()),
            auth = json!(format!("OAuth {token}")),
            body = body.cloned().unwrap_or(Value::Null),
            tag = json!(tag),
        );
        w.eval(&js).map_err(|e| e.to_string())?;
        let prefix = format!("{tag}-");
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let frag = w.url().ok().and_then(|u| u.fragment().map(String::from));
            if let Some(rest) = frag.as_deref().and_then(|f| f.strip_prefix(&prefix)) {
                return rest.parse::<u16>().map_err(|_| "Couldn't reach SoundCloud.".to_string());
            }
        }
        Err("SoundCloud didn't answer.".to_string())
    }
    .await;
    let _ = w.close();
    result
}

static ACTION: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

// ---------------------------------------------------------------- sign-in

/// Opens soundcloud.com in a Tempo window and waits for the site's login cookie.
/// `hidden`: renew quietly using the window's remembered SoundCloud session.
async fn cookie_window(app: &AppHandle, hidden: bool, refuse: Option<String>) -> Result<String, String> {
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.close();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let start = if hidden { HOME } else { "https://soundcloud.com/signin" };
    tauri::WebviewWindowBuilder::new(app, WINDOW, tauri::WebviewUrl::External(start.parse().map_err(|_| "bad url")?))
        .title("Sign in to SoundCloud")
        .inner_size(480.0, 760.0)
        .visible(!hidden)
        .focused(!hidden)
        // "Continue with Google / Apple / Facebook" opens a popup that reports back to this page,
        // so let the platform open it as a real child window.
        .on_new_window(|_url, _features| tauri::webview::NewWindowResponse::Allow)
        .build()
        .map_err(|e| format!("Couldn't open the sign-in window: {e}"))?;
    let cookie_url: tauri::Url = HOME.parse().map_err(|_| "bad url")?;
    let deadline = Instant::now() + if hidden { Duration::from_secs(20) } else { Duration::from_secs(15 * 60) };
    loop {
        tokio::time::sleep(Duration::from_millis(750)).await;
        let Some(w) = app.get_webview_window(WINDOW) else {
            return Err("Sign-in cancelled".into());
        };
        if let Ok(cookies) = w.cookies_for_url(cookie_url.clone()) {
            let found = cookies
                .iter()
                .find(|c| c.name() == "oauth_token" && !c.value().is_empty() && Some(c.value()) != refuse.as_deref())
                .map(|c| c.value().to_string());
            if let Some(v) = found {
                let _ = w.close();
                return Ok(v);
            }
        }
        if Instant::now() > deadline {
            let _ = w.close();
            return Err(if hidden { "Couldn't renew the SoundCloud sign-in." } else { "Sign-in timed out." }.into());
        }
    }
}

pub async fn login(app: &AppHandle, st: &AppState) -> Result<Value, String> {
    let v = cookie_window(app, false, None).await?;
    save_token(st, &v);
    Ok(status(st).await)
}

/// Renews an expired login with the sign-in window's remembered session, without showing it.
async fn renew(st: &AppState) -> Result<(), String> {
    let _guard = RENEW.get_or_init(Default::default).lock().await;
    let app = APP.get().ok_or("not ready")?;
    let old = token(st);
    let v = cookie_window(app, true, old).await?;
    save_token(st, &v);
    Ok(())
}

/// Fallback: the value of soundcloud.com's `oauth_token` cookie, pasted by the user.
pub async fn use_token(st: &AppState, value: &str) -> Result<Value, String> {
    let v = value.trim().trim_matches('"').trim_start_matches("OAuth ").trim();
    if v.len() < 20 || v.contains(char::is_whitespace) {
        return Err("That doesn't look like a SoundCloud oauth_token.".into());
    }
    let previous = token(st);
    save_token(st, v);
    let s = status(st).await;
    if s["connected"] != true {
        match previous {
            Some(p) => save_token(st, &p),
            None => st.tokens.set(TOKEN_KEY, None),
        }
        return Err("SoundCloud didn't accept that token.".into());
    }
    Ok(s)
}

pub async fn logout(app: &AppHandle, st: &AppState) {
    st.tokens.set(TOKEN_KEY, None);
    *ME.lock().unwrap() = None;
    *LIKED.lock().unwrap() = None;
    *FOLLOWING.lock().unwrap() = None;
    // Forget the sign-in window's SoundCloud session too, so the next sign-in starts fresh.
    // (Tempo's own pages keep nothing in browser storage that matters.)
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.clear_all_browsing_data();
    }
}

pub async fn status(st: &AppState) -> Value {
    if token(st).is_none() {
        return json!({ "connected": false, "web": true, "canSignIn": true });
    }
    match get(st, "/me").await {
        Ok(me) => {
            if let Some(id) = me["id"].as_u64() {
                *ME.lock().unwrap() = Some(id);
            }
            json!({ "connected": true, "web": true, "name": me["username"] })
        }
        Err(e) => json!({ "connected": false, "web": true, "canSignIn": true, "error": e }),
    }
}

// ---------------------------------------------------------------- tracks & lists

fn transcodings(t: &Value) -> Vec<Value> {
    t["media"]["transcodings"].as_array().cloned().unwrap_or_default()
}

/// Every full-length stream is encrypted (label releases): only SoundCloud's own players can play it.
fn drm_only(t: &Value) -> bool {
    let full: Vec<Value> = transcodings(t).into_iter().filter(|x| x["snipped"] != true).collect();
    let proto = |x: &Value| x["format"]["protocol"].as_str().unwrap_or("").to_string();
    full.iter().any(|x| proto(x).contains("encrypted")) && !full.iter().any(|x| matches!(proto(x).as_str(), "hls" | "progressive"))
}

/// The website's track objects, in the shape the rest of Tempo uses for SoundCloud.
pub fn norm(t: &Value) -> Option<Track> {
    let mut tr = norm_track(t)?;
    let policy = t["policy"].as_str().unwrap_or("ALLOW");
    tr.access = if policy == "BLOCK" || t["streamable"] == false || drm_only(t) {
        "blocked".into()
    } else if policy == "SNIP" {
        "preview".into()
    } else {
        "playable".into()
    };
    let has = |preset: &str| transcodings(t).iter().any(|x| x["preset"].as_str().is_some_and(|p| p.starts_with(preset)));
    tr.quality = if drm_only(t) {
        DRM_NOTE.into()
    } else if has("aac_160") {
        "AAC 160 kbps".into()
    } else if has("aac") {
        "AAC 96 kbps".into()
    } else {
        "MP3 128 kbps".into()
    };
    // The website doesn't say what format an original download is, so Tempo streams these and
    // offers the original only as a download.
    tr.original = t["downloadable"].as_bool().unwrap_or(false) && t["has_downloads_left"].as_bool().unwrap_or(true);
    tr.original_playable = false;
    tr.original_lossless = false;
    tr.original_format = String::new();
    Some(tr)
}

fn page_of(v: &Value, next: Option<Value>) -> Page {
    let items = v["collection"].as_array().cloned().unwrap_or_default();
    Page {
        tracks: items
            .iter()
            .filter_map(|i| norm(if i["track"].is_object() { &i["track"] } else { i }))
            .collect(),
        next,
    }
}

async fn paged(st: &AppState, first: String, cursor: Option<Value>) -> Result<Page, String> {
    let url = cursor.as_ref().and_then(|c| c.as_str()).map(String::from).unwrap_or(first);
    let v = get(st, &url).await?;
    let next = v["next_href"].as_str().map(|s| json!(s));
    Ok(page_of(&v, next))
}

pub async fn likes(st: &AppState, cursor: Option<Value>) -> Result<Page, String> {
    let me = me_id(st).await?;
    let url = cursor.as_ref().and_then(|c| c.as_str()).map(String::from).unwrap_or(format!("/users/{me}/track_likes?limit=50"));
    let v = get(st, &url).await?;
    let next = v["next_href"].as_str().map(|s| json!(s));
    // Each like says when it was made (for All likes, which mixes in Spotify's by date).
    let tracks = v["collection"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let mut t = norm(&i["track"])?;
            t.liked_at = i["created_at"].as_str().unwrap_or_default().to_string();
            Some(t)
        })
        .collect();
    Ok(Page { tracks, next })
}

pub async fn mine(st: &AppState, cursor: Option<Value>) -> Result<Page, String> {
    let me = me_id(st).await?;
    paged(st, format!("/users/{me}/tracks?limit=50"), cursor).await
}

pub async fn search(st: &AppState, q: &str, cursor: Option<Value>) -> Result<Page, String> {
    let first = format!("/search/tracks?q={}&limit=30", urlencode(q));
    paged(st, first, cursor).await
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Your playlists, albums and the ones you liked, plus SoundCloud's mixes made for you.
pub async fn playlists(st: &AppState) -> Result<Value, String> {
    let me = me_id(st).await.ok();
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut next = Some("/me/library/all?limit=50".to_string());
    let mut pages = 0;
    while let Some(url) = next.take() {
        let v = get(st, &url).await?;
        for item in v["collection"].as_array().into_iter().flatten() {
            let p = if item["playlist"].is_object() { &item["playlist"] } else { &item["system_playlist"] };
            let Some(title) = p["title"].as_str() else { continue };
            // Numeric id for normal playlists; the urn for SoundCloud's own ("system") mixes.
            let id = match p["id"].as_u64() {
                Some(n) if item["playlist"].is_object() => n.to_string(),
                _ => p["urn"].as_str().unwrap_or_default().to_string(),
            };
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let art = p["artwork_url"].as_str().or(p["calculated_artwork_url"].as_str()).unwrap_or_default();
            out.push(json!({
                "id": id,
                "name": title,
                "count": p["track_count"].as_u64().or_else(|| p["tracks"].as_array().map(|a| a.len() as u64)),
                "artwork": art.replace("-large", "-t500x500"),
                // Yours to add songs to (not one you liked, an album, or one of SoundCloud's mixes).
                "mine": item["playlist"].is_object() && me.is_some() && (p["user_id"].as_u64() == me || p["user"]["id"].as_u64() == me)
                    && !p["is_album"].as_bool().unwrap_or(false),
            }));
        }
        pages += 1;
        next = v["next_href"].as_str().filter(|_| pages < 10).map(String::from);
    }
    Ok(json!(out))
}

/// A playlist's tracks. The website sends the first few in full and the rest as bare ids, which
/// are fetched 50 at a time as the list is scrolled (the cursor carries the remaining ids).
pub async fn playlist(st: &AppState, id: &str, cursor: Option<Value>) -> Result<Page, String> {
    let (full, ids): (Vec<Track>, Vec<u64>) = match cursor {
        Some(c) => (vec![], c["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect()),
        None => {
            let path = if id.starts_with("soundcloud:system-playlists:") {
                format!("/system-playlists/{id}")
            } else {
                format!("/playlists/{}", id.trim_start_matches("soundcloud:playlists:"))
            };
            let v = get(st, &path).await?;
            let mut full = vec![];
            let mut ids = vec![];
            for t in v["tracks"].as_array().into_iter().flatten() {
                if t["title"].is_string() {
                    full.extend(norm(t));
                } else if let Some(n) = t["id"].as_u64() {
                    ids.push(n);
                }
            }
            (full, ids)
        }
    };
    let (batch, rest) = ids.split_at(ids.len().min(50));
    let mut tracks = full;
    if !batch.is_empty() {
        let list = batch.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let v = get(st, &format!("/tracks?ids={list}")).await?;
        // keep the playlist's order
        let by_id: std::collections::HashMap<u64, Value> =
            v.as_array().into_iter().flatten().filter_map(|t| t["id"].as_u64().map(|i| (i, t.clone()))).collect();
        tracks.extend(batch.iter().filter_map(|i| by_id.get(i)).filter_map(norm));
    }
    let next = (!rest.is_empty()).then(|| json!({ "ids": rest }));
    Ok(Page { tracks, next })
}

pub async fn artist(st: &AppState, urn: &str) -> Result<Value, String> {
    let id = numeric_id(urn)?;
    let u = get(st, &format!("/users/{id}")).await?;
    let mut lists = vec![];
    for path in [format!("/users/{id}/albums?limit=50"), format!("/users/{id}/playlists_without_albums?limit=50")] {
        if let Ok(v) = get(st, &path).await {
            lists.extend(v["collection"].as_array().into_iter().flatten().filter_map(crate::soundcloud::playlist_card));
        }
    }
    let popular: Vec<Track> = get(st, &format!("/users/{id}/toptracks?limit=10"))
        .await
        .map(|v| page_of(&v, None).tracks)
        .unwrap_or_default();
    Ok(json!({ "profile": crate::soundcloud::profile(&u), "lists": lists, "popular": popular }))
}

pub async fn related(st: &AppState, urn: &str) -> Result<Vec<Track>, String> {
    let v = get(st, &format!("/tracks/{}/related?limit=20", numeric_id(urn)?)).await?;
    Ok(page_of(&v, None).tracks)
}

pub async fn artist_tracks(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    let id = numeric_id(urn)?;
    paged(st, format!("/users/{id}/tracks?limit=50"), cursor).await
}

pub async fn artist_likes(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    let id = numeric_id(urn)?;
    paged(st, format!("/users/{id}/track_likes?limit=50"), cursor).await
}

/// Reposted songs only: reposted playlists and albums are left out.
pub async fn artist_reposts(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    let id = numeric_id(urn)?;
    let url = cursor.as_ref().and_then(|c| c.as_str()).map(String::from).unwrap_or_else(|| format!("/stream/users/{id}/reposts?limit=50"));
    let mut v = get(st, &url).await?;
    let next = v["next_href"].as_str().map(|s| json!(s));
    if let Some(items) = v["collection"].as_array_mut() {
        items.retain(|i| i["track"].is_object());
    }
    Ok(page_of(&v, next))
}

/// The album a song is on, as an album card: SoundCloud's own "In albums" list for the song, or
/// else the artist's albums that include it.
pub async fn album_of(st: &AppState, track: &str, artist: &str) -> Result<Option<Value>, String> {
    let id = numeric_id(track)?;
    if let Ok(v) = get(st, &format!("/tracks/{id}/albums?representation=mini&limit=5")).await {
        if let Some(card) = v["collection"].as_array().into_iter().flatten().filter_map(crate::soundcloud::playlist_card).next() {
            return Ok(Some(card));
        }
    }
    let who = numeric_id(artist)?;
    let v = get(st, &format!("/users/{who}/albums?limit=50")).await?;
    let has = |p: &Value| p["tracks"].as_array().into_iter().flatten().any(|t| t["id"].as_u64() == Some(id));
    Ok(v["collection"].as_array().into_iter().flatten().filter(|p| has(p)).filter_map(crate::soundcloud::playlist_card).next())
}

/// Adds songs to one of your playlists (skipping ones already in it). Returns how many were added.
/// The website saves a playlist's whole song list at once, so it's read first.
pub async fn playlist_add(st: &AppState, id: &str, tracks: &[String]) -> Result<usize, String> {
    let pid = id.trim_start_matches("soundcloud:playlists:");
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Tempo can only add to your own SoundCloud playlists.".into());
    }
    let v = get(st, &format!("/playlists/{pid}")).await?;
    let me = me_id(st).await?;
    if v["user_id"].as_u64() != Some(me) && v["user"]["id"].as_u64() != Some(me) {
        return Err("That's someone else's playlist: Tempo can only add to your own.".into());
    }
    let mut ids: Vec<u64> = v["tracks"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_u64()).collect();
    // Saving replaces the whole list, so never save one that came back short.
    if v["track_count"].as_u64().is_some_and(|n| (ids.len() as u64) < n) {
        return Err("SoundCloud didn't send this playlist's whole song list, so Tempo left it alone. Try again in a moment.".into());
    }
    let before = ids.len();
    for t in tracks {
        let n = numeric_id(t)?;
        if !ids.contains(&n) {
            ids.push(n);
        }
    }
    let added = ids.len() - before;
    if added == 0 {
        return Ok(0);
    }
    if ids.len() > 500 {
        return Err("SoundCloud playlists hold up to 500 songs.".into());
    }
    let body = json!({ "playlist": { "tracks": ids } });
    let path = format!("/playlists/{pid}");
    let tok = token(st).ok_or("Sign in to SoundCloud (Settings → SoundCloud) to add songs to your playlists.")?;
    let url = with_client_id(&path, &client_id(st).await?)?;
    match fetch(st, &reqwest::Method::PUT, &url, Some(&tok), Some(&body)).await {
        Ok(_) => {}
        // SoundCloud's bot protection turns away changes that don't come from a browser (as with
        // likes), so send it from a hidden soundcloud.com page, the way the website does.
        Err(Fail::Status(403)) => {
            let app = APP.get().ok_or("not ready")?;
            let code = browser_write(app, &reqwest::Method::PUT, &url, &tok, Some(&body)).await?;
            if !(200..300).contains(&code) {
                return Err(format!("SoundCloud didn't accept the change to that playlist (error {code})."));
            }
        }
        // Anything else (e.g. an expired sign-in): the usual path, which renews and retries.
        Err(_) => {
            send_body(st, reqwest::Method::PUT, &path, Some(&body)).await?;
        }
    }
    Ok(added)
}

fn numeric_id(urn: &str) -> Result<u64, String> {
    urn.rsplit(':').next().and_then(|s| s.parse().ok()).ok_or_else(|| "Unknown SoundCloud track".to_string())
}

// ---------------------------------------------------------------- likes

/// Whether a track is in your likes; None if that can't be told right now.
pub async fn is_liked(st: &AppState, urn: &str) -> Result<Option<bool>, String> {
    if token(st).is_none() {
        return Ok(None);
    }
    let id = numeric_id(urn)?;
    {
        let cache = LIKED.lock().unwrap();
        if let Some((at, ids)) = cache.as_ref() {
            if at.elapsed() < LIKED_TTL {
                return Ok(Some(ids.contains(&id)));
            }
        }
    }
    // The website loads the ids of everything you've liked in one request.
    let Ok(v) = get(st, "/me/track_likes/ids?limit=5000&linked_partitioning=1").await else { return Ok(None) };
    let Some(list) = v["collection"].as_array() else { return Ok(None) };
    let ids: std::collections::HashSet<u64> = list.iter().filter_map(Value::as_u64).collect();
    let liked = ids.contains(&id);
    *LIKED.lock().unwrap() = Some((Instant::now(), ids));
    Ok(Some(liked))
}

pub async fn set_liked(st: &AppState, urn: &str, liked: bool) -> Result<(), String> {
    let Some(tok) = token(st) else {
        return Err("Sign in to SoundCloud (Settings → SoundCloud) to like songs.".into());
    };
    let id = numeric_id(urn)?;
    let me = me_id(st).await?;
    let method = if liked { reqwest::Method::PUT } else { reqwest::Method::DELETE };
    let path = format!("/users/{me}/track_likes/{id}");
    let url = with_client_id(&path, &client_id(st).await?)?;
    let done = |code: u16| (200..300).contains(&code) || (code == 404 && !liked); // 404: already not liked
    match fetch(st, &method, &url, Some(&tok), None).await {
        Ok(_) => {}
        Err(Fail::Status(404)) if !liked => {}
        // SoundCloud's bot protection turns away likes that don't come from a browser, so send it
        // from one: a hidden soundcloud.com page, the way the website itself does it.
        Err(Fail::Status(403)) => {
            let app = APP.get().ok_or("not ready")?;
            let code = browser_write(app, &method, &url, &tok, None).await?;
            if !done(code) {
                return Err(format!("SoundCloud didn't accept the {} (error {code}).", if liked { "like" } else { "unlike" }));
            }
        }
        // Anything else (e.g. an expired sign-in): the usual path, which renews and retries.
        Err(_) => match send(st, method, &path).await {
            Ok(_) => {}
            Err(e) if !liked && e.starts_with("Not found") => {}
            Err(e) => return Err(e),
        },
    }
    if let Some((_, ids)) = LIKED.lock().unwrap().as_mut() {
        if liked {
            ids.insert(id);
        } else {
            ids.remove(&id);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- finding artists

/// The profile behind a soundcloud.com link, if it is a user's page.
pub async fn resolve_user(st: &AppState, url: &str) -> Result<Option<Value>, String> {
    match get(st, &format!("/resolve?url={}", urlencode(url))).await {
        Ok(v) if v["kind"] == "user" => Ok(Some(crate::soundcloud::profile(&v))),
        _ => Ok(None),
    }
}

pub async fn search_users(st: &AppState, name: &str) -> Result<Vec<Value>, String> {
    let v = get(st, &format!("/search/users?q={}&limit=10", urlencode(name))).await?;
    Ok(v["collection"].as_array().cloned().unwrap_or_default())
}

// ---------------------------------------------------------------- following

/// Whether you follow a SoundCloud user; None if that can't be told right now.
pub async fn is_following(st: &AppState, urn: &str) -> Result<Option<bool>, String> {
    if token(st).is_none() {
        return Ok(None);
    }
    let id = numeric_id(urn)?;
    {
        let cache = FOLLOWING.lock().unwrap();
        if let Some((at, ids)) = cache.as_ref() {
            if at.elapsed() < LIKED_TTL {
                return Ok(Some(ids.contains(&id)));
            }
        }
    }
    // Like likes: the website loads the ids of everyone you follow in one request.
    let Ok(v) = get(st, "/me/followings/ids?limit=5000&linked_partitioning=1").await else { return Ok(None) };
    let Some(list) = v["collection"].as_array() else { return Ok(None) };
    let ids: std::collections::HashSet<u64> = list.iter().filter_map(Value::as_u64).collect();
    let following = ids.contains(&id);
    *FOLLOWING.lock().unwrap() = Some((Instant::now(), ids));
    Ok(Some(following))
}

pub async fn set_following(st: &AppState, urn: &str, follow: bool) -> Result<(), String> {
    let Some(tok) = token(st) else {
        return Err("Sign in to SoundCloud (Settings → SoundCloud) to follow artists.".into());
    };
    let id = numeric_id(urn)?;
    let path = format!("/me/followings/{id}");
    let url = with_client_id(&path, &client_id(st).await?)?;
    let done = |code: u16| (200..300).contains(&code) || (code == 404 && !follow);
    // The website follows with POST; PUT is tried too in case that changes.
    let methods = if follow { vec![reqwest::Method::POST, reqwest::Method::PUT] } else { vec![reqwest::Method::DELETE] };
    let mut result = Err("SoundCloud didn't accept the follow.".to_string());
    for method in methods {
        result = match fetch(st, &method, &url, Some(&tok), None).await {
            Ok(_) => Ok(()),
            Err(Fail::Status(404)) if !follow => Ok(()),
            Err(Fail::Status(405)) => continue,
            // Bot protection: send it from a hidden soundcloud.com page, as for likes.
            Err(Fail::Status(403)) => {
                let app = APP.get().ok_or("not ready")?;
                let code = browser_write(app, &method, &url, &tok, None).await?;
                if done(code) {
                    Ok(())
                } else {
                    Err(format!("SoundCloud didn't accept the {} (error {code}).", if follow { "follow" } else { "unfollow" }))
                }
            }
            Err(_) => match send(st, method.clone(), &path).await {
                Ok(_) => Ok(()),
                Err(e) if !follow && e.starts_with("Not found") => Ok(()),
                Err(e) => Err(e),
            },
        };
        break;
    }
    result?;
    if let Some((_, ids)) = FOLLOWING.lock().unwrap().as_mut() {
        if follow {
            ids.insert(id);
        } else {
            ids.remove(&id);
        }
    }
    Ok(())
}

/// The people you follow (up to 1,000), most recently followed first.
pub async fn followings(st: &AppState) -> Result<Vec<Value>, String> {
    let me = me_id(st).await?;
    let mut url = format!("/users/{me}/followings?limit=200&linked_partitioning=1");
    let mut out = vec![];
    for _ in 0..5 {
        let v = get(st, &url).await?;
        out.extend(v["collection"].as_array().into_iter().flatten().map(crate::soundcloud::profile));
        match v["next_href"].as_str() {
            Some(next) => url = next.to_string(),
            None => break,
        }
    }
    Ok(out)
}

/// New uploads (songs, albums and EPs) from the people you follow, from your SoundCloud stream,
/// newest first, back to `since` (YYYY-MM-DD). Reposts are left out.
pub(crate) async fn followed_uploads(st: &AppState, since: &str) -> Result<Vec<Value>, String> {
    me_id(st).await?; // signed in
    let mut url = "/stream?limit=50&linked_partitioning=1".to_string();
    let mut out = vec![];
    for _ in 0..8 {
        let v = get(st, &url).await?;
        let items = v["collection"].as_array().cloned().unwrap_or_default();
        let mut older = false;
        for it in &items {
            let date = crate::soundcloud::upload_date(it["created_at"].as_str());
            if date.len() != 10 || date.as_str() < since {
                older = true;
                continue;
            }
            match it["type"].as_str() {
                Some("track") => {
                    if let Some(tr) = norm(&it["track"]) {
                        let u = &it["track"]["user"];
                        out.push(json!({ "date": date, "user": { "id": crate::soundcloud::user_urn(u), "name": u["username"] }, "track": tr }));
                    }
                }
                Some("playlist") => {
                    let p = &it["playlist"];
                    if let Some(card) = crate::soundcloud::playlist_card(p).filter(|c| c["type"] == "album") {
                        let u = &p["user"];
                        out.push(json!({ "date": date, "user": { "id": crate::soundcloud::user_urn(u), "name": u["username"] }, "set": card, "link": p["permalink_url"], "setType": p["set_type"] }));
                    }
                }
                _ => {} // reposts and anything else
            }
        }
        match v["next_href"].as_str() {
            Some(n) if !older && !items.is_empty() => url = n.to_string(),
            _ => break,
        }
    }
    Ok(out)
}

/// Picks the best plain (non-DRM, full-length) stream and resolves it to a playable URL.
/// Returns (url, quality label).
pub async fn stream_url(st: &AppState, urn: &str) -> Result<(String, String), String> {
    let t = get(st, &format!("/tracks/{}", numeric_id(urn)?)).await?;
    if t["policy"] == "BLOCK" {
        return Err("This track isn't available in your country.".into());
    }
    let all = transcodings(&t);
    let full: Vec<&Value> = all.iter().filter(|x| x["snipped"] != true).collect();
    let is = |x: &&Value, proto: &str, mime: &str| {
        x["format"]["protocol"] == proto && x["format"]["mime_type"].as_str().is_some_and(|m| m.starts_with(mime))
    };
    let preset = |x: &&Value| x["preset"].as_str().unwrap_or("").to_string();
    let pick = full
        .iter()
        .find(|x| is(x, "hls", "audio/mp4") && preset(x).starts_with("aac_160"))
        .map(|x| (*x, "AAC 160 kbps"))
        .or_else(|| full.iter().find(|x| is(x, "hls", "audio/mp4")).map(|x| (*x, "AAC 96 kbps")))
        .or_else(|| full.iter().find(|x| is(x, "progressive", "audio/mpeg")).map(|x| (*x, "MP3 128 kbps")))
        .or_else(|| full.iter().find(|x| is(x, "hls", "audio/mpeg")).map(|x| (*x, "MP3 128 kbps")));
    let Some((tc, label)) = pick else {
        if all.iter().any(|x| x["format"]["protocol"].as_str().is_some_and(|p| p.contains("encrypted"))) {
            return Err(format!("{DRM_NOTE}."));
        }
        if t["policy"] == "SNIP" || !all.is_empty() {
            return Err("Only a preview of this track is available (SoundCloud Go+).".into());
        }
        return Err("SoundCloud has no playable stream for this track.".into());
    };
    let auth = t["track_authorization"].as_str().unwrap_or_default();
    let base = tc["url"].as_str().ok_or("SoundCloud sent no stream link")?;
    let sep = if base.contains('?') { '&' } else { '?' };
    let v = get(st, &format!("{base}{sep}track_authorization={}", urlencode(auth))).await?;
    let url = v["url"].as_str().ok_or("SoundCloud sent no stream link")?.to_string();
    Ok((url, label.to_string()))
}

/// The artist's original file, when they allow downloads.
pub async fn original_url(st: &AppState, urn: &str) -> Result<String, String> {
    let v = get(st, &format!("/tracks/{}/download", numeric_id(urn)?)).await?;
    v["redirectUri"]
        .as_str()
        .filter(|u| !u.is_empty())
        .map(String::from)
        .ok_or_else(|| "The artist hasn't made the original file available.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_scripts_and_client_id() {
        let html = r#"<script crossorigin src="https://a-v2.sndcdn.com/assets/0-abc.js"></script>
            <script src="https://a-v2.sndcdn.com/assets/55-7f9.js"></script>
            <link href="https://a-v2.sndcdn.com/assets/x.css">
            <script src="https://a-v2.sndcdn.com/assets/0-abc.js"></script>"#;
        assert_eq!(script_urls(html), ["https://a-v2.sndcdn.com/assets/0-abc.js", "https://a-v2.sndcdn.com/assets/55-7f9.js"]);
        assert_eq!(
            client_id_in(r#"x({client_id:"AbCdEfGhIjKlMnOpQrStUvWxYz012345",env:"p"})"#).as_deref(),
            Some("AbCdEfGhIjKlMnOpQrStUvWxYz012345")
        );
        assert_eq!(client_id_in(r#"client_id:"tooshort""#), None);
    }

    #[test]
    fn client_id_param_is_replaced() {
        assert_eq!(with_client_id("/me", "X").unwrap(), "https://api-v2.soundcloud.com/me?client_id=X");
        assert_eq!(
            with_client_id("https://api-v2.soundcloud.com/a?offset=3&client_id=OLD&limit=2", "X").unwrap(),
            "https://api-v2.soundcloud.com/a?offset=3&limit=2&client_id=X"
        );
    }

    fn track(transcodings: Value, policy: &str) -> Value {
        json!({ "kind": "track", "id": 7, "title": "T", "user": { "username": "U" }, "duration": 1000,
                "policy": policy, "media": { "transcodings": transcodings } })
    }

    #[test]
    fn access_and_drm() {
        let plain = json!([{ "url": "u", "preset": "aac_160k", "snipped": false,
                             "format": { "protocol": "hls", "mime_type": "audio/mp4; codecs=\"mp4a.40.2\"" } }]);
        let drm = json!([{ "url": "u", "preset": "aac_160k", "snipped": false,
                           "format": { "protocol": "ctr-encrypted-hls", "mime_type": "audio/mp4" } }]);
        let t = norm(&track(plain, "ALLOW")).unwrap();
        assert_eq!((t.access.as_str(), t.quality.as_str()), ("playable", "AAC 160 kbps"));
        assert_eq!(t.urn, "soundcloud:tracks:7");
        let d = norm(&track(drm, "MONETIZE")).unwrap();
        assert_eq!((d.access.as_str(), d.quality.as_str()), ("blocked", DRM_NOTE));
        assert_eq!(norm(&track(json!([]), "SNIP")).unwrap().access, "preview");
        assert_eq!(norm(&track(json!([]), "BLOCK")).unwrap().access, "blocked");
    }
}
