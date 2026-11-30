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
}

#[derive(Serialize)]
pub struct Page {
    pub tracks: Vec<Track>,
    pub next: Option<Value>,
}

fn creds(st: &AppState) -> Result<(String, String), String> {
    let s = st.settings();
    if s.soundcloud_client_id.is_empty() || s.soundcloud_client_secret.is_empty() {
        return Err("Add your SoundCloud Client ID and Client Secret in Settings first.".into());
    }
    Ok((s.soundcloud_client_id, s.soundcloud_client_secret))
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
    let (id, secret) = creds(st)?;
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
    let (id, secret) = creds(st)?;
    let refresh = t.refresh_token.ok_or("SoundCloud session expired — reconnect in Settings.")?;
    let v = token_request(
        st,
        &[("grant_type", "refresh_token"), ("client_id", &id), ("client_secret", &secret), ("refresh_token", &refresh)],
    )
    .await?;
    Ok(save_token(st, &v).access_token)
}

fn expire(st: &AppState) {
    if let Some(mut t) = st.tokens.get("soundcloud") {
        t.expires_at = 0;
        st.tokens.set("soundcloud", Some(&t));
    }
}

/// When you haven't signed in to SoundCloud yourself but you're in a listening session whose relay
/// offers SoundCloud, requests go through the relay (which holds the app credentials).
fn relay(st: &AppState) -> Option<crate::group::RelayContext> {
    if st.tokens.get("soundcloud").is_some() {
        return None;
    }
    st.group.sc_relay.lock().unwrap().clone()
}

async fn relay_get(
    st: &AppState,
    r: &crate::group::RelayContext,
    url_or_path: &str,
    query: &[(&str, String)],
) -> Result<Value, String> {
    let path = url_or_path.strip_prefix(API).unwrap_or(url_or_path);
    let url = format!("{}/sc{}", r.relay.trim_end_matches('/'), path);
    let res = st
        .http
        .get(&url)
        .query(query)
        .header("x-tempo-room", &r.room)
        .header("x-tempo-client", &r.client_id)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach the session's relay: {e}"))?;
    let code = res.status().as_u16();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !(200..300).contains(&code) {
        return Err(format!(
            "SoundCloud (through the session): {}",
            v["error"].as_str().or(v["message"].as_str()).map(String::from).unwrap_or(code.to_string())
        ));
    }
    Ok(v)
}

async fn get(st: &AppState, url_or_path: &str, query: &[(&str, String)]) -> Result<Value, String> {
    if let Some(r) = relay(st) {
        return relay_get(st, &r, url_or_path, query).await;
    }
    let url = if url_or_path.starts_with("http") { url_or_path.to_string() } else { format!("{API}{url_or_path}") };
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

fn urn_of(t: &Value) -> String {
    t["urn"].as_str().map(String::from).unwrap_or_else(|| format!("soundcloud:tracks:{}", t["id"]))
}

fn norm_track(t: &Value) -> Option<Track> {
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
    })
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
    if st.tokens.get("soundcloud").is_none() {
        return json!({ "connected": false });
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
    paged(st, "/me/likes/tracks", cursor, &[]).await
}
pub async fn mine(st: &AppState, cursor: Option<Value>) -> Result<Page, String> {
    paged(st, "/me/tracks", cursor, &[]).await
}
pub async fn playlist(st: &AppState, urn: &str, cursor: Option<Value>) -> Result<Page, String> {
    paged(st, &format!("/playlists/{urn}/tracks"), cursor, &[("access", "playable,preview".into())]).await
}
pub async fn search(st: &AppState, q: &str, cursor: Option<Value>) -> Result<Page, String> {
    paged(st, "/tracks", cursor, &[("q", q.to_string()), ("access", "playable".into())]).await
}

pub async fn playlists(st: &AppState) -> Result<Value, String> {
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
    if let Some(r) = relay(st) {
        let v = relay_get(st, &r, &format!("/tracks/{urn}/download"), &[]).await?;
        return v["redirectUri"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(String::from)
            .ok_or_else(|| "The artist's original file isn't available.".to_string());
    }
    let res = st
        .http_noredirect
        .get(format!("{API}/tracks/{urn}/download"))
        .header("Authorization", format!("OAuth {}", access_token(st).await?))
        .header("accept", "application/json; charset=utf-8")
        .send()
        .await
        .map_err(|e| e.to_string())?;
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
    let ext = if !original_format.is_empty() {
        original_format.to_string()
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
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await.map_err(|e| e.to_string())?;
        got += chunk.len() as u64;
        if total > 0 && got - last_emit > total / 50 {
            last_emit = got;
            let _ = app.emit("download://progress", json!({ "id": track_id, "progress": got as f64 / total as f64 }));
        }
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await.map_err(|e| e.to_string())?;
    drop(file);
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
