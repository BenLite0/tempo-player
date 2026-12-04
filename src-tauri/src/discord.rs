//! Discord status ("Listening to Tempo"): Rich Presence through the Discord desktop app on the
//! same computer. Tempo talks to it over Discord's local IPC (a named pipe on Windows, a Unix
//! socket elsewhere); nothing goes over the internet from Tempo, and there's no Discord login.
//!
//! The UI says what's playing; a background thread owns the connection, keeps only the latest
//! status when several arrive at once, spaces updates out (Discord allows about 5 per 20 s), and
//! reconnects when Discord starts later. Discord clears the status itself when Tempo exits.
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Tempo's application in Discord's developer portal. Its name is the "Tempo" in "Listening to
/// Tempo", and its Rich Presence art holds the `tempo` logo. Not a secret.
const CLIENT_ID: &str = "1578159356455686285";
const GAP: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(15);

static TX: OnceLock<Mutex<mpsc::Sender<Option<Value>>>> = OnceLock::new();

/// What happened the last time Tempo talked to Discord, for Settings → Discord:
/// (what, details, when in unix ms). `what`: "off" (nothing sent yet), "showing", "cleared",
/// "no-discord" (no Discord app found), "refused" (Discord answered with an error).
static STATUS: Mutex<(&str, String, u64)> = Mutex::new(("off", String::new(), 0));

fn note(what: &'static str, detail: impl Into<String>) {
    *STATUS.lock().unwrap() = (what, detail.into(), crate::settings::now_ms());
}

/// The last thing Discord said, for Settings.
pub fn status() -> Value {
    let (what, detail, at) = STATUS.lock().unwrap().clone();
    json!({ "what": what, "detail": detail, "at": at })
}

/// Shows `activity` as your Discord status, or clears it (None).
pub fn set(activity: Option<Value>) {
    let activity = activity.as_ref().and_then(clean);
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("discord".into()).spawn(move || run(rx)).ok();
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send(activity);
}

fn text(v: &Value, max: usize) -> Option<String> {
    let s: String = v.as_str()?.trim().chars().filter(|c| !c.is_control()).take(max).collect();
    if s.is_empty() {
        return None;
    }
    // Discord refuses texts shorter than 2 characters.
    Some(if s.chars().count() < 2 { format!("{s} ") } else { s })
}

fn image(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (s == "tempo" || (s.starts_with("https://") && s.len() <= 300 && !s.chars().any(char::is_whitespace))).then(|| s.to_string())
}

/// Builds the activity Discord gets from what the UI sent, keeping only known fields, within
/// Discord's limits.
pub(crate) fn clean(a: &Value) -> Option<Value> {
    let details = text(&a["details"], 128)?;
    let mut out = json!({ "type": 2, "details": details, "instance": false });
    if let Some(s) = text(&a["state"], 128) {
        out["state"] = json!(s);
    }
    // 0: "Listening to Tempo"; 2: the song title in the status line.
    out["status_display_type"] = json!(if a["statusDisplay"] == "song" { 2 } else { 0 });
    let (start, end) = (a["start"].as_u64(), a["end"].as_u64());
    if let Some(start) = start {
        let mut ts = json!({ "start": start });
        if let Some(end) = end.filter(|e| *e > start) {
            ts["end"] = json!(end);
        }
        out["timestamps"] = ts;
    }
    let mut assets = serde_json::Map::new();
    if let Some(img) = image(&a["largeImage"]) {
        assets.insert("large_image".into(), json!(img));
        if let Some(t) = text(&a["largeText"], 128) {
            assets.insert("large_text".into(), json!(t));
        }
    }
    if let Some(img) = image(&a["smallImage"]) {
        assets.insert("small_image".into(), json!(img));
        if let Some(t) = text(&a["smallText"], 128) {
            assets.insert("small_text".into(), json!(t));
        }
    }
    if !assets.is_empty() {
        out["assets"] = Value::Object(assets);
    }
    let buttons: Vec<Value> = a["buttons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let label = text(&b["label"], 32)?;
            let url = b["url"].as_str().filter(|u| u.starts_with("https://") && u.len() <= 512)?;
            Some(json!({ "label": label, "url": url }))
        })
        .take(2)
        .collect();
    if !buttons.is_empty() {
        out["buttons"] = json!(buttons);
    }
    Some(out)
}

fn run(rx: mpsc::Receiver<Option<Value>>) {
    let mut conn: Option<Conn> = None;
    let mut want: Option<Value> = None;
    let mut dirty = false;
    let mut last_sent: Option<Instant> = None;
    let mut nonce: u64 = 0;
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(a) => {
                want = a;
                dirty = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(a) = rx.try_recv() {
            want = a;
            dirty = true;
        }
        if !dirty {
            continue;
        }
        if conn.is_none() {
            if want.is_none() {
                dirty = false; // not connected, so nothing is showing to clear
                continue;
            }
            conn = match Conn::open() {
                Ok(c) => Some(c),
                Err(why) => {
                    note(if why.is_empty() { "no-discord" } else { "refused" }, why);
                    continue; // Discord isn't running (or said no): try again in a while
                }
            };
        }
        if let Some(t) = last_sent {
            if t.elapsed() < GAP {
                std::thread::sleep(GAP - t.elapsed());
                while let Ok(a) = rx.try_recv() {
                    want = a;
                }
            }
        }
        nonce += 1;
        let msg = json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": want }, "nonce": nonce.to_string() });
        let c = conn.as_mut().expect("connected above");
        match c.send(1, &msg).and_then(|_| c.recv()) {
            Ok(reply) => {
                if reply["evt"] == "ERROR" {
                    let why = reply["data"]["message"].as_str().unwrap_or("no reason given").to_string();
                    log::warn!("Discord refused the status: {why}");
                    note("refused", why);
                } else if let Some(a) = &want {
                    note("showing", a["details"].as_str().unwrap_or_default());
                } else {
                    note("cleared", "");
                }
                last_sent = Some(Instant::now());
                dirty = false;
            }
            Err(e) => {
                log::info!("Discord connection closed ({e}); will reconnect");
                conn = None; // Discord quit or restarted: reconnect on the next try
            }
        }
    }
}

#[cfg(windows)]
type Stream = std::fs::File;
#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;

struct Conn {
    s: Stream,
}

/// Where the Discord app listens (Discord, its Canary/PTB builds and Flatpak/Snap installs).
fn candidates() -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    #[cfg(windows)]
    for i in 0..10 {
        out.push(std::path::PathBuf::from(format!(r"\\.\pipe\discord-ipc-{i}")));
    }
    #[cfg(unix)]
    {
        let mut bases: Vec<std::path::PathBuf> =
            ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(|k| std::env::var_os(k)).map(Into::into).collect();
        bases.push("/tmp".into());
        for base in bases {
            for sub in ["", "app/com.discordapp.Discord", "snap.discord", ".flatpak/dev.vencord.Vesktop/xdg-run"] {
                for i in 0..10 {
                    out.push(base.join(sub).join(format!("discord-ipc-{i}")));
                }
            }
        }
    }
    out
}

impl Conn {
    /// Connects to the Discord app. Err("") when none is running; Err(reason) when one answered
    /// but wouldn't take Tempo.
    fn open() -> Result<Conn, String> {
        let mut why = String::new();
        for path in candidates() {
            #[cfg(windows)]
            let s = std::fs::OpenOptions::new().read(true).write(true).open(&path);
            #[cfg(unix)]
            let s = std::os::unix::net::UnixStream::connect(&path);
            let Ok(s) = s else { continue };
            #[cfg(unix)]
            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
            let mut c = Conn { s };
            // Handshake; Discord answers with READY (or closes if something is wrong).
            if let Err(e) = c.send(0, &json!({ "v": 1, "client_id": CLIENT_ID })) {
                why = format!("Couldn't talk to Discord: {e}");
                continue;
            }
            match c.recv() {
                Ok(r) if r["evt"] == "READY" => return Ok(c),
                Ok(r) => {
                    log::warn!("Discord said no: {r}");
                    why = format!("Discord didn't accept Tempo: {}", r["data"]["message"].as_str().unwrap_or("no reason given"));
                }
                Err(e) => why = e.to_string(),
            }
        }
        Err(why)
    }

    fn send(&mut self, op: u32, v: &Value) -> std::io::Result<()> {
        let body = serde_json::to_vec(v)?;
        let mut buf = Vec::with_capacity(8 + body.len());
        buf.extend_from_slice(&op.to_le_bytes());
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(&body);
        self.s.write_all(&buf)?;
        self.s.flush()
    }

    /// One message from Discord. (Replies come right after each request, so reading here never
    /// waits long; a closed connection is an error.)
    fn recv(&mut self) -> std::io::Result<Value> {
        let mut head = [0u8; 8];
        self.s.read_exact(&mut head)?;
        let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > 1 << 20 {
            return Err(std::io::Error::other("Discord sent an oversized message"));
        }
        let mut body = vec![0u8; len];
        self.s.read_exact(&mut body)?;
        if op == 2 {
            return Err(std::io::Error::other(format!("Discord closed the connection: {}", String::from_utf8_lossy(&body))));
        }
        serde_json::from_slice(&body).map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_is_cleaned() {
        let a = clean(&json!({
            "details": "N", "state": "Frank Ocean", "statusDisplay": "song",
            "start": 1000, "end": 500,
            "largeImage": "javascript:alert(1)", "largeText": "x",
            "smallImage": "tempo", "smallText": "41 h listened on Tempo",
            "buttons": [{ "label": "Open on Spotify", "url": "https://open.spotify.com/track/x" }, { "label": "bad", "url": "http://x" }, { "label": "3", "url": "https://c" }],
            "extra": "dropped"
        }))
        .unwrap();
        assert_eq!(a["details"], "N ");
        assert_eq!(a["type"], 2);
        assert_eq!(a["status_display_type"], 2);
        assert_eq!(a["timestamps"], json!({ "start": 1000 }));
        assert!(a["assets"].get("large_image").is_none());
        assert_eq!(a["assets"]["small_image"], "tempo");
        assert_eq!(a["buttons"].as_array().unwrap().len(), 2);
        assert!(a.get("extra").is_none());
        assert!(clean(&json!({ "state": "no title" })).is_none());
    }
}
