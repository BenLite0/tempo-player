//! In-app updates. Tempo asks GitHub for `latest.json` (published with each release), and if
//! there's a newer version, downloads the installer for this kind of install (Windows installer
//! or MSI, macOS app, AppImage, .deb or .rpm), checks its signature against the public key in
//! tauri.conf.json, installs it and restarts. Only files signed with Tempo's private key (kept as
//! a GitHub secret) are accepted.
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, waiting to be installed.
static PENDING: Mutex<Option<Update>> = Mutex::new(None);

/// Why this copy of Tempo can't replace itself, if it can't.
fn cannot_install() -> Option<&'static str> {
    // A portable copy isn't installed anywhere: its new version is a new zip.
    crate::portable::root().is_some().then_some("portable")
}

const RELEASES: &str = "https://github.com/BenLite0/tempo-player/releases";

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
    let why = cannot_install();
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
    if cannot_install().is_some() {
        return Err(format!("This portable copy doesn't update itself. Download the new zip from {RELEASES}."));
    }
    let update = PENDING.lock().unwrap().take().ok_or("Check for updates first.")?;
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
