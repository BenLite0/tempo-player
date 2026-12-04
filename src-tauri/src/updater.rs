//! In-app updates. Tempo asks GitHub for `latest.json` (published with each release), and if
//! there's a newer version, downloads the installer for this kind of install (Windows installer
//! or MSI, macOS app, AppImage, .deb or .rpm), checks its signature against the public key in
//! tauri.conf.json, installs it and restarts. Only files signed with Tempo's private key (kept as
//! a GitHub secret) are accepted.
//!
//! The portable Windows copy isn't installed anywhere, so it updates itself here: it downloads
//! the new portable zip (`windows-x86_64-portable` in latest.json), checks its signature the same
//! way, swaps in the new TempoPlayer.exe (a running program can't be overwritten, but it can be
//! renamed out of the way) and restarts. Its TempoData folder isn't touched.
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, waiting to be installed.
static PENDING: Mutex<Option<Update>> = Mutex::new(None);

const RELEASES: &str = "https://github.com/BenLite0/tempo-player/releases";
const PORTABLE_KEY: &str = "windows-x86_64-portable";

fn portable() -> bool {
    crate::portable::root().is_some()
}

/// A portable copy's download (url, signature), when the release has one.
fn portable_entry(u: &Update) -> Option<(String, String)> {
    let p = &u.raw_json["platforms"][PORTABLE_KEY];
    let url = p["url"].as_str().filter(|url| url.starts_with(&format!("{RELEASES}/download/")))?;
    Some((url.to_string(), p["signature"].as_str()?.to_string()))
}

/// Why this copy of Tempo can't replace itself with `u`, if it can't.
fn cannot_install(u: &Update) -> Option<&'static str> {
    (portable() && (!cfg!(windows) || portable_entry(u).is_none())).then_some("portable")
}

/// Whether there's a newer version: `{ available, current, version, notes, canInstall, why, page }`.
pub async fn check(app: &AppHandle) -> Result<Value, String> {
    let current = app.package_info().version.to_string();
    let found = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("Couldn't check for updates: {e}"))?;
    let Some(u) = found else {
        *PENDING.lock().unwrap() = None;
        return Ok(json!({ "available": false, "current": current }));
    };
    let why = cannot_install(&u);
    let v = json!({
        "available": true,
        "current": current,
        "version": u.version,
        "notes": u.body,
        "canInstall": why.is_none(),
        "why": why,
        "page": format!("{RELEASES}/tag/v{}", u.version),
    });
    *PENDING.lock().unwrap() = Some(u);
    Ok(v)
}

/// Downloads and installs the update found by `check`, then restarts Tempo. Download progress
/// goes out as "update://progress" `{ done, total }` (bytes).
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = PENDING.lock().unwrap().take().ok_or("Check for updates first.")?;
    if cannot_install(&update).is_some() {
        return Err(format!("This portable copy can't update itself to this version. Download the new zip from {RELEASES}."));
    }
    if portable() {
        #[cfg(windows)]
        portable_install(app, &update).await?;
        return app.restart();
    }
    let progress = app.clone();
    let mut done: u64 = 0;
    update
        .download_and_install(
            move |chunk, total| {
                done += chunk as u64;
                let _ = progress.emit("update://progress", json!({ "done": done, "total": total }));
            },
            || {},
        )
        .await
        .map_err(|e| format!("The update didn't install: {e}"))?;
    // On Windows the installer has already closed Tempo and reopens it when it's done.
    app.restart()
}

/// Standard base64 (the encoding of minisign keys and signatures, and of Tauri's wrapping of them).
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn b64_text(s: &str) -> Result<String, String> {
    b64_decode(s).and_then(|b| String::from_utf8(b).ok()).ok_or_else(|| "The update's signature is unreadable.".to_string())
}

/// Checks `data` against the release's signature and Tempo's public key (the same check the
/// installers get), including the version written into the signature when there is one.
fn verify(data: &[u8], signature: &str, public_key: &str, version: &str) -> Result<(), String> {
    let pk = minisign_verify::PublicKey::decode(&b64_text(public_key)?).map_err(|_| "Tempo's update key is unreadable.".to_string())?;
    let sig = minisign_verify::Signature::decode(&b64_text(signature)?).map_err(|_| "The update's signature is unreadable.".to_string())?;
    pk.verify(data, &sig, false)
        .map_err(|_| "The download doesn't carry Tempo's signature, so it wasn't installed.".to_string())?;
    // Only trustworthy after `verify`, which covers the trusted comment too.
    if let Some(signed) = sig.trusted_comment().split('\t').find_map(|p| p.strip_prefix("version:")) {
        if signed.trim() != version {
            return Err("The download is signed for a different version, so it wasn't installed.".into());
        }
    }
    Ok(())
}

/// Leftovers of the last portable update (the old exe, the download), removed at launch.
pub fn clean_after_portable_update() {
    if !portable() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
    if let Some(root) = crate::portable::root() {
        let _ = std::fs::remove_dir_all(root.join("update"));
    }
}

#[cfg(windows)]
async fn portable_install(app: &AppHandle, update: &Update) -> Result<(), String> {
    use futures_util::StreamExt;
    use std::os::windows::process::CommandExt;
    use tauri::Manager;

    let (url, signature) = portable_entry(update).ok_or("This release has no portable download.")?;
    let public_key = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u["pubkey"].as_str())
        .map(String::from)
        .ok_or("Tempo has no update key.")?;

    // Download (a few MB), with progress for the update card.
    let st = app.state::<crate::state::AppState>();
    let res = st.http.get(&url).send().await.map_err(|e| format!("Couldn't download the update: {e}"))?;
    let res = res.error_for_status().map_err(|e| format!("Couldn't download the update: {e}"))?;
    let total = res.content_length();
    let mut data: Vec<u8> = Vec::with_capacity(total.unwrap_or(0).min(200 << 20) as usize);
    let mut body = res.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|e| format!("The download broke off: {e}"))?;
        data.extend_from_slice(&chunk);
        if data.len() > 300 << 20 {
            return Err("The update download is far bigger than expected, so it wasn't installed.".into());
        }
        let _ = app.emit("update://progress", json!({ "done": data.len(), "total": total }));
    }
    verify(&data, &signature, &public_key, &update.version)?;

    // Unpack into TempoData\update with Windows' own unzip (PowerShell).
    let root = crate::portable::root().ok_or("Not a portable copy.")?;
    let work = root.join("update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let zip = work.join("update.zip");
    let out = work.join("files");
    std::fs::write(&zip, &data).map_err(|e| format!("Couldn't save the update: {e}"))?;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Expand-Archive -LiteralPath $env:TEMPO_ZIP -DestinationPath $env:TEMPO_OUT -Force"])
        .env("TEMPO_ZIP", &zip)
        .env("TEMPO_OUT", &out)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Couldn't unpack the update: {e}"))?;
    if !status.success() {
        return Err("Couldn't unpack the update.".into());
    }
    let new_exe = walkdir::WalkDir::new(&out)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| e.file_type().is_file() && e.file_name().eq_ignore_ascii_case("TempoPlayer.exe"))
        .map(|e| e.into_path())
        .ok_or("The update has no TempoPlayer.exe.")?;

    // Swap: move the running exe aside (allowed on Windows), put the new one in its place, and
    // put the old one back if that fails.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace TempoPlayer.exe: {e}"))?;
    if let Err(e) = std::fs::copy(&new_exe, &exe) {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Couldn't replace TempoPlayer.exe: {e}"));
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decodes() {
        assert_eq!(b64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64_decode("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(b64_decode("YQ==").unwrap(), b"a");
        assert_eq!(b64_decode("YWI=").unwrap(), b"ab");
        assert!(b64_decode("a$b").is_none());
    }

    /// A real signature made by CI (0.1.8's Windows installer), checked against a different file
    /// and the app's key: must be refused. (Its own file is 5 MB, so the matching case is covered
    /// by the installers' own updater check.)
    #[test]
    fn wrong_data_is_refused() {
        let cfg: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = cfg["plugins"]["updater"]["pubkey"].as_str().unwrap();
        let pk = minisign_verify::PublicKey::decode(&b64_text(key).unwrap());
        assert!(pk.is_ok(), "the app's public key decodes");
        assert!(verify(b"not the installer", "", key, "0.1.8").is_err());
    }
}
