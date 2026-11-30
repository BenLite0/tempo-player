//! Group listening, app side.
//!
//! The session logic (clock sync, following the host) lives in the UI (`ui/group.js`); this module
//! covers what needs Rust:
//! - `tempo://join?...` invite links, delivered whether Tempo was closed or already running
//! - running the relay inside Tempo ("Host on this computer") for LAN / port-forwarded sessions
use std::net::{IpAddr, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const LOCAL_RELAY_PORT: u16 = 43118;

/// The session this app is in, used to reach the relay's SoundCloud service.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayContext {
    pub relay: String,
    pub room: String,
    pub client_id: String,
}

#[derive(Default)]
pub struct GroupState {
    /// Set while in a session whose relay offers SoundCloud.
    pub sc_relay: Mutex<Option<RelayContext>>,
    /// An invite link that arrived before the UI was ready to receive it.
    pending: Mutex<Option<String>>,
    /// Port of the in-app relay, once started.
    local_port: Mutex<Option<u16>>,
    /// The same link can arrive twice (single-instance args and the deep-link plugin).
    last: Mutex<Option<(String, Instant)>>,
}

/// Called for every deep link (at launch and while running).
pub fn handle_link(app: &AppHandle, url: &str) {
    if !url.starts_with("tempo://") {
        return;
    }
    if let Some(st) = app.try_state::<crate::state::AppState>() {
        let gs = &st.group;
        let mut last = gs.last.lock().unwrap();
        if last.as_ref().is_some_and(|(u, at)| u == url && at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        *last = Some((url.to_string(), Instant::now()));
        *gs.pending.lock().unwrap() = Some(url.to_string());
    }
    let _ = app.emit("group://link", url.to_string());
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The UI calls this once at startup, and after every `group://link` event, to collect the link.
pub fn take_link(gs: &GroupState) -> Option<String> {
    gs.pending.lock().unwrap().take()
}

/// This computer's address on the local network (no packets are sent; this only asks the OS
/// which interface it would route through).
pub fn lan_ip() -> Option<IpAddr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub async fn start_local_relay(
    gs: &GroupState,
    port: u16,
    soundcloud: Option<(String, String)>,
) -> Result<serde_json::Value, String> {
    let running = *gs.local_port.lock().unwrap();
    let port = match running {
        Some(p) => p,
        None => {
            let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::AddrInUse {
                    format!("Port {port} is already in use on this computer.")
                } else {
                    format!("Couldn't start the session server: {e}")
                }
            })?;
            let cfg = tempo_relay::Config {
                public_url: None,
                download_url: "https://github.com/BenLite0/tempo-player/releases/latest".into(),
                // Hosting from this computer: lend guests your own SoundCloud app, if you have one.
                soundcloud,
                ..Default::default()
            };
            tauri::async_runtime::spawn(async move {
                if let Err(e) = tempo_relay::serve(listener, cfg).await {
                    log::error!("local relay stopped: {e}");
                }
            });
            *gs.local_port.lock().unwrap() = Some(port);
            port
        }
    };
    Ok(serde_json::json!({
        "port": port,
        "localUrl": format!("http://127.0.0.1:{port}"),
        "lanUrl": lan_ip().map(|ip| format!("http://{ip}:{port}")),
    }))
}
