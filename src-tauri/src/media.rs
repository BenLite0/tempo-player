//! Media keys and the system's media controls.
//!
//! Tempo plays through its own audio engine, not through the web page, so the system never saw it
//! as a media app and sent the play/pause key to whatever else it knew about. Here Tempo registers
//! itself directly: Windows' media controls (the volume pop-up, and the keys), macOS's Now Playing,
//! Linux's MPRIS. The page reports what's playing (`update`); presses come back to the page as
//! `media://control` events.
//!
//! Optionally (Settings → Playback), Tempo also takes the media keys for itself, so they always
//! control Tempo whatever else is open (Windows).

use std::cell::RefCell;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

thread_local! {
    // Created and used on the main thread only (some systems need that).
    static CONTROLS: RefCell<Option<MediaControls>> = const { RefCell::new(None) };
    // What the system was last told about the song, so artwork isn't reloaded on every update.
    static SHOWN: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Registers Tempo with the system's media controls. Called once the main window exists.
pub fn start(app: &AppHandle, window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    let hwnd = match window.hwnd() {
        Ok(h) => Some(h.0 as *mut std::ffi::c_void),
        Err(e) => {
            log::warn!("media controls: no window handle: {e}");
            return;
        }
    };
    #[cfg(not(windows))]
    let hwnd = {
        let _ = window;
        None
    };
    let config = PlatformConfig { display_name: "Tempo", dbus_name: "tempo_player", hwnd };
    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("media controls unavailable: {e:?}");
            return;
        }
    };
    let handle = app.clone();
    let attached = controls.attach(move |ev: MediaControlEvent| {
        if matches!(ev, MediaControlEvent::Raise) {
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            return;
        }
        if let Some(a) = action(ev) {
            let _ = handle.emit("media://control", a);
        }
    });
    if let Err(e) = attached {
        log::warn!("media controls: couldn't listen for keys: {e:?}");
        return;
    }
    CONTROLS.with(|c| *c.borrow_mut() = Some(controls));
}

fn action(ev: MediaControlEvent) -> Option<Value> {
    let step = |dir: SeekDirection, by: f64| if matches!(dir, SeekDirection::Forward) { by } else { -by };
    Some(match ev {
        MediaControlEvent::Play => json!({ "action": "play" }),
        MediaControlEvent::Pause => json!({ "action": "pause" }),
        MediaControlEvent::Toggle => json!({ "action": "toggle" }),
        MediaControlEvent::Next => json!({ "action": "next" }),
        MediaControlEvent::Previous => json!({ "action": "previous" }),
        MediaControlEvent::Stop => json!({ "action": "pause" }),
        MediaControlEvent::SetPosition(MediaPosition(at)) => json!({ "action": "seekTo", "secs": at.as_secs_f64() }),
        MediaControlEvent::Seek(dir) => json!({ "action": "seekBy", "secs": step(dir, 10.0) }),
        MediaControlEvent::SeekBy(dir, by) => json!({ "action": "seekBy", "secs": step(dir, by.as_secs_f64()) }),
        _ => return None,
    })
}

/// What's playing, as the page reports it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    artwork: String,
    #[serde(default)]
    duration_ms: u64,
    /// "playing", "paused" or "stopped" (nothing loaded).
    state: String,
    #[serde(default)]
    position_ms: u64,
}

pub fn update(app: &AppHandle, np: NowPlaying) {
    let _ = app.run_on_main_thread(move || {
        CONTROLS.with(|c| {
            let mut c = c.borrow_mut();
            let Some(controls) = c.as_mut() else { return };
            let text = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
            let (title, artist, album) = (text(&np.title), text(&np.artist), text(&np.album));
            // Only web pictures: the system fetches them itself.
            let cover = (np.artwork.starts_with("https://") || np.artwork.starts_with("http://")).then(|| np.artwork.clone());
            let key = format!("{:?}|{:?}|{:?}|{:?}|{}", title, artist, album, cover, np.duration_ms);
            let changed = SHOWN.with(|s| {
                let mut s = s.borrow_mut();
                let changed = *s != key;
                *s = key;
                changed
            });
            if changed {
                let _ = controls.set_metadata(MediaMetadata {
                    title: title.as_deref(),
                    artist: artist.as_deref(),
                    album: album.as_deref(),
                    cover_url: cover.as_deref(),
                    duration: (np.duration_ms > 0).then(|| Duration::from_millis(np.duration_ms)),
                });
            }
            let progress = Some(MediaPosition(Duration::from_millis(np.position_ms)));
            let _ = controls.set_playback(match np.state.as_str() {
                "playing" => MediaPlayback::Playing { progress },
                "paused" => MediaPlayback::Paused { progress },
                _ => MediaPlayback::Stopped,
            });
        });
    });
}

// ---------------------------------------------------------------- taking the keys for Tempo

const KEYS: [Code; 4] = [Code::MediaPlayPause, Code::MediaTrackNext, Code::MediaTrackPrevious, Code::MediaStop];

/// Takes the media keys for Tempo (so no other app gets them), or gives them back.
pub fn set_global_keys(app: &AppHandle, on: bool) -> Result<(), String> {
    let gs = app.global_shortcut();
    for code in KEYS {
        let taken = gs.is_registered(Shortcut::new(None, code));
        if on && !taken {
            if let Err(e) = gs.register(Shortcut::new(None, code)) {
                let _ = set_global_keys(app, false);
                return Err(format!("Couldn't take the media keys: {e}"));
            }
        } else if !on && taken {
            let _ = gs.unregister(Shortcut::new(None, code));
        }
    }
    Ok(())
}

/// A media key Tempo took was pressed.
pub fn on_key(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let action = if *shortcut == Shortcut::new(None, Code::MediaPlayPause) {
        "toggle"
    } else if *shortcut == Shortcut::new(None, Code::MediaTrackNext) {
        "next"
    } else if *shortcut == Shortcut::new(None, Code::MediaTrackPrevious) {
        "previous"
    } else if *shortcut == Shortcut::new(None, Code::MediaStop) {
        "pause"
    } else {
        return;
    };
    let _ = app.emit("media://control", json!({ "action": action }));
}
