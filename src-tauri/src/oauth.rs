//! OAuth 2 Authorization Code + PKCE with a loopback redirect (http://127.0.0.1:43117/...).
//! Sign-in happens in the user's normal browser; Tempo only ever sees the authorization code.
use crate::util::{b64url, parse_target, query_get};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

pub const PORT: u16 = 43117;

/// Set by `cancel()` to stop waiting for a browser sign-in (e.g. the user hit a wrong-redirect error).
static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub fn redirect_uri(callback_path: &str) -> String {
    format!("http://127.0.0.1:{PORT}{callback_path}")
}

pub struct AuthCode {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
}

fn random_b64(n: usize) -> String {
    let mut buf = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut buf);
    b64url(&buf)
}

pub async fn authorize(
    app: &AppHandle,
    authorize_url: &str,
    params: &[(&str, &str)],
    callback_path: &str,
) -> Result<AuthCode, String> {
    let verifier = random_b64(48);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let state = random_b64(16);
    let redirect = redirect_uri(callback_path);

    let mut url = url::Url::parse(authorize_url).map_err(|e| e.to_string())?;
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in params {
            q.append_pair(k, v);
        }
        q.append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge)
            .append_pair("state", &state);
    }

    CANCEL.store(false, Ordering::SeqCst);
    let listener = TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            format!("Port {PORT} is busy (another sign-in in progress?). Try again in a moment.")
        } else {
            e.to_string()
        }
    })?;

    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| format!("Couldn't open the browser: {e}"))?;

    let path = callback_path.to_string();
    let code = tokio::task::spawn_blocking(move || wait_for_code(listener, &path, &state, Duration::from_secs(300)))
        .await
        .map_err(|e| e.to_string())??;

    Ok(AuthCode { code, verifier, redirect_uri: redirect })
}

fn wait_for_code(listener: TcpListener, path: &str, state: &str, timeout: Duration) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        if Instant::now() > deadline {
            return Err("Sign-in timed out".into());
        }
        if CANCEL.swap(false, Ordering::SeqCst) {
            return Err("Sign-in cancelled".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = handle(stream, path, state) {
                    return result;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Returns Some(result) when the request was our callback; None for unrelated requests (favicon etc).
fn handle(mut stream: TcpStream, path: &str, state: &str) -> Option<Result<String, String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let target = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
    let (p, query) = parse_target(target);
    if p != path {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    }
    // Only the browser that went through the sign-in knows `state`: anything else (another web
    // page poking this port) is answered and ignored, so it can't end or fake the sign-in.
    if query_get(&query, "state") != Some(state) {
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    }
    let result = if let Some(err) = query_get(&query, "error") {
        Err(format!("Sign-in failed: {err}"))
    } else if let Some(code) = query_get(&query, "code") {
        Ok(code.to_string())
    } else {
        Err("Sign-in failed: no code returned".to_string())
    };
    let (title, body) = match &result {
        Ok(_) => ("Connected ✓", "You can close this tab and return to Tempo.".to_string()),
        Err(e) => ("Sign-in failed", e.chars().take(300).collect::<String>()),
    };
    let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title><body style=\"font-family:system-ui;background:#252422;color:#fffcf2;display:grid;place-items:center;height:100vh;margin:0\"><div style=text-align:center><h2>{title}</h2><p>{body}</p></div>"
    );
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(resp.as_bytes());
    Some(result)
}
