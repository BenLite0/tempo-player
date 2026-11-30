//! Tempo group-listening relay.
//!
//! One small server that every listener in a session connects to over a WebSocket. It can run
//! standalone (see `main.rs`, Dockerfile) or inside the Tempo app itself ("Host on this computer").
//!
//! Routes:
//! - `GET /`                 – status page
//! - `GET /health`           – "ok"
//! - `GET /join/{code}`      – the page an invite link opens; it hands off to the app via `tempo://`
//! - `GET /api/room/{code}`  – whether a session exists and its host is online
//! - `GET /ws/{code}?role=host|guest&id=&name=&secret=` – the WebSocket
pub mod hub;
pub mod keys;
pub mod soundcloud;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use hub::{Hub, JoinRequest, Role};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct Config {
    /// The public base URL (e.g. `https://tempo-relay.onrender.com`). When unset it's worked out
    /// from each request's Host / X-Forwarded-* headers.
    pub public_url: Option<String>,
    /// Where the join page sends people who don't have Tempo yet.
    pub download_url: String,
    /// SoundCloud app credentials (Client ID, Client Secret). When set, people in a session can
    /// search and play SoundCloud through the relay without keys of their own.
    pub soundcloud: Option<(String, String)>,
    /// Signs friends' access keys (`ADMIN_KEY`); keys are disabled without it.
    pub admin_key: Option<String>,
    /// Key ids to reject (`REVOKED_KEYS`, comma-separated).
    pub revoked_keys: String,
    /// SoundCloud plays per access key per day (`KEY_DAILY_LIMIT`).
    pub key_daily_limit: u32,
}

#[derive(Clone)]
struct AppState {
    hub: Arc<Hub>,
    cfg: Arc<Config>,
    soundcloud: bool,
}

pub fn router(cfg: Config) -> Router {
    let hub = Arc::new(Hub::new());
    let sweeper = hub.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            sweeper.sweep();
        }
    });
    let broker = cfg.soundcloud.clone().map(|(id, secret)| Arc::new(soundcloud::Broker::new(id, secret)));
    let keys = cfg
        .admin_key
        .clone()
        .filter(|k| k.len() >= 16)
        .map(|k| Arc::new(keys::Keys::new(k, &cfg.revoked_keys, cfg.key_daily_limit.max(1))));
    let sc = Router::new()
        .route("/sc/{*path}", get(soundcloud::proxy))
        .route("/soundcloud/config", get(soundcloud::config))
        .route("/soundcloud/token", axum::routing::post(soundcloud::token))
        .route("/soundcloud/keys", axum::routing::post(soundcloud::create_key))
        .with_state(soundcloud::ScState { hub: hub.clone(), broker: broker.clone(), keys });
    let state = AppState { hub, cfg: Arc::new(cfg), soundcloud: broker.is_some() };
    Router::new()
        .route("/", get(index))
        .route("/health", get(|| async { "ok" }))
        .route("/join/{code}", get(join_page))
        .route("/api/room/{code}", get(room_info))
        .route("/connect/{key}", get(connect_page))
        .route("/ws/{code}", get(ws_upgrade))
        .with_state(state)
        .merge(sc)
}

/// Serves until the listener fails. Used by both the standalone binary and the app.
pub async fn serve(listener: tokio::net::TcpListener, cfg: Config) -> std::io::Result<()> {
    axum::serve(listener, router(cfg)).await
}

fn base_url(cfg: &Config, headers: &HeaderMap) -> String {
    if let Some(u) = &cfg.public_url {
        return u.trim_end_matches('/').to_string();
    }
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(|s| s.split(',').next().unwrap_or("").trim());
    let host = h("x-forwarded-host").or(h("host")).unwrap_or("localhost");
    let proto = h("x-forwarded-proto").unwrap_or("http");
    let proto = if proto == "https" { "https" } else { "http" };
    format!("{proto}://{host}")
}

async fn index(State(st): State<AppState>) -> Html<String> {
    Html(format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><title>Tempo relay</title>\
         <body style=\"{BODY}\"><div style=text-align:center><h2 style=margin:0>Tempo relay</h2>\
         <p style=color:#ccc5b9>Running · {} active session(s) · SoundCloud {}</p></div>",
        st.hub.room_count(),
        if st.soundcloud { "on" } else { "off" }
    ))
}

async fn room_info(State(st): State<AppState>, Path(code): Path<String>) -> Response {
    match st.hub.room_info(&code) {
        Some(v) => Json(v).into_response(),
        None => (StatusCode::NOT_FOUND, Json(serde_json::json!({ "error": "no-room" }))).into_response(),
    }
}

const BODY: &str = "font-family:system-ui,-apple-system,Segoe UI,sans-serif;background:#252422;color:#fffcf2;\
                    display:grid;place-items:center;min-height:100vh;margin:0;padding:24px;box-sizing:border-box";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn join_page(State(st): State<AppState>, Path(code): Path<String>, headers: HeaderMap) -> Response {
    let code = code.to_ascii_uppercase();
    if !hub::valid_room_code(&code) {
        return (StatusCode::NOT_FOUND, "Not a Tempo session link").into_response();
    }
    let base = base_url(&st.cfg, &headers);
    let deep = format!("tempo://join?relay={}&room={}", pct(&base), pct(&code));
    let live = st.hub.room_info(&code).is_some();
    let status = if live {
        "Opening Tempo…"
    } else {
        "This session isn't running right now. It may have ended, or the host hasn't started it yet."
    };
    let html = format!(
        r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width">
<title>Join a Tempo session</title>
<body style="{BODY}"><div style="text-align:center;max-width:440px">
<div style="width:56px;height:56px;border-radius:50%;background:#eb5e28;margin:0 auto 18px;display:grid;place-items:center;font-weight:800;font-size:26px;color:#252422">T</div>
<h2 style="margin:0 0 6px">You're invited to listen together</h2>
<p style="color:#ccc5b9;margin:0 0 22px">{status}</p>
<a href="{deep_e}" style="display:inline-block;background:#eb5e28;color:#252422;font-weight:700;padding:12px 22px;border-radius:999px;text-decoration:none">Open in Tempo</a>
<p style="color:#ccc5b9;font-size:14px;margin-top:26px">Session code <b style="color:#fffcf2;letter-spacing:2px">{code}</b></p>
<p style="color:#ccc5b9;font-size:14px">Don't have Tempo? <a style="color:#eb5e28" href="{dl}">Download it</a>, then open this link again.</p>
</div>
<script>{auto}</script>"#,
        deep_e = esc(&deep),
        code = esc(&code),
        dl = esc(&st.cfg.download_url),
        auto = if live { format!("setTimeout(function(){{location.href={}}},300)", serde_json::to_string(&deep).unwrap()) } else { String::new() },
    );
    ([(header::CACHE_CONTROL, "no-store")], Html(html)).into_response()
}

/// The page an access-key invite opens: hands the key to Tempo via `tempo://soundcloud?...`.
async fn connect_page(State(st): State<AppState>, Path(key): Path<String>, headers: HeaderMap) -> Response {
    if !key.starts_with("tk1.") || key.len() > 200 {
        return (StatusCode::NOT_FOUND, "Not a Tempo invite").into_response();
    }
    let base = base_url(&st.cfg, &headers);
    let deep = format!("tempo://soundcloud?relay={}&key={}", pct(&base), pct(&key));
    let html = format!(
        r#"<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width">
<meta name=robots content=noindex><title>SoundCloud in Tempo</title>
<body style="{BODY}"><div style="text-align:center;max-width:440px">
<div style="width:56px;height:56px;border-radius:50%;background:#eb5e28;margin:0 auto 18px;display:grid;place-items:center;font-weight:800;font-size:26px;color:#252422">T</div>
<h2 style="margin:0 0 6px">You've been given SoundCloud in Tempo</h2>
<p style="color:#ccc5b9;margin:0 0 22px">Search and play SoundCloud, and sign in to see your own likes and playlists. No API keys needed.</p>
<a href="{deep_e}" style="display:inline-block;background:#eb5e28;color:#252422;font-weight:700;padding:12px 22px;border-radius:999px;text-decoration:none">Open in Tempo</a>
<p style="color:#ccc5b9;font-size:14px;margin-top:26px">Don't have Tempo? <a style="color:#eb5e28" href="{dl}">Download it</a>, then open this link again.</p>
<p style="color:#8f887d;font-size:12px">Keep this link to yourself: it's your personal invite.</p></div>
<script>setTimeout(function(){{location.href={deep_js}}},300)</script>"#,
        deep_e = esc(&deep),
        dl = esc(&st.cfg.download_url),
        deep_js = serde_json::to_string(&deep).unwrap(),
    );
    ([(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer")], Html(html)).into_response()
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    State(st): State<AppState>,
    Path(code): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let get = |k: &str| q.get(k).cloned().unwrap_or_default();
    let req = JoinRequest {
        room: code,
        role: if get("role") == "host" { Role::Host } else { Role::Guest },
        id: get("id"),
        name: get("name"),
        secret: get("secret"),
    };
    let sc = st.soundcloud;
    ws.max_message_size(hub::MAX_MESSAGE).on_upgrade(move |socket| session(socket, st.hub, req, sc))
}

async fn session(socket: WebSocket, hub: Arc<Hub>, req: JoinRequest, soundcloud: bool) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if sink.send(Message::Text(frame.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let room = req.room.clone();
    let conn = match hub.join_with(req, Box::new(tx.clone()), soundcloud) {
        Ok(c) => c,
        Err(frame) => {
            let _ = tx.send(frame);
            drop(tx);
            let _ = writer.await;
            return;
        }
    };
    drop(tx); // the hub holds the only sender now, so a replaced connection's writer ends

    // Drop connections that go silent (clients ping every few seconds).
    loop {
        match tokio::time::timeout(Duration::from_secs(75), stream.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => hub.message(&room, conn, t.as_str()),
            Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) | Err(_) => break,
            Ok(Some(Ok(_))) => {} // binary, ping, pong
        }
    }
    hub.leave(&room, conn);
    writer.abort();
}
