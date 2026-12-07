//! Settings (JSON in the app config dir) and OAuth tokens (OS keychain, file fallback).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub spotify_client_id: String,
    pub soundcloud_client_id: String,
    pub soundcloud_client_secret: String,
    pub library_dir: String,
    pub watched_folders: Vec<String>,
    pub prefer_soundcloud_originals: bool,
    pub spotify_device_id: String,
    pub volume: f32,
    /// None = system default output
    pub output_device: Option<String>,
    /// Exclusive / native-sample-rate output with no software processing.
    pub bit_perfect: bool,
    /// Name shown to others in a group listening session.
    pub group_name: String,
    /// Profile picture in Listen together: a small JPEG as a data: URL (empty = initials).
    pub group_avatar: String,
    /// Group listening relay server (e.g. https://tempo-relay.onrender.com).
    pub relay_url: String,
    /// Whether people listening along may add songs to the host's queue.
    pub group_allow_suggestions: bool,
    /// Listeners may skip, go back and seek (when hosting).
    pub group_allow_control: bool,
    /// Listeners may drag songs in the queue to reorder them (when hosting).
    pub group_allow_reorder: bool,
    /// "app": Spotify plays in the Spotify app (or another Connect device), lossless capable.
    /// "tempo": Spotify plays inside Tempo through the Web Playback SDK (no Spotify app needed).
    pub spotify_playback: String,
    /// Sidebar sections the user has collapsed ("mixes", "local", "spotify", "soundcloud").
    pub nav_collapsed: Vec<String>,
    /// SoundCloud through a friend's relay: its address and your personal invite key.
    pub soundcloud_relay_url: String,
    pub soundcloud_relay_key: String,
    /// Your own relay's ADMIN_KEY, for creating SoundCloud invites (relay owners only).
    pub relay_admin_key: String,
    /// "official" (API keys / invite) or "web" (website mode: unofficial, see scweb.rs).
    pub soundcloud_mode: String,
    /// The website's public Client ID, cached between runs (website mode).
    pub soundcloud_web_client_id: String,
    /// Keep playing similar songs when the queue runs out.
    pub autoplay: bool,
    /// SoundCloud volume normalization, matching Spotify's levels: "off", "quiet", "normal", "loud".
    pub soundcloud_loudness: String,
    /// Fine-tune for that level, in dB (−6 to +6).
    pub soundcloud_loudness_trim: f64,
    /// When a song won't play, play the exact same recording from your other service instead.
    pub same_song_fallback: bool,
    /// Play SoundCloud songs from Spotify when Spotify has the exact same recording (higher quality).
    pub prefer_spotify_copy: bool,
    /// Show what's playing as your Discord status.
    pub discord_status: bool,
    /// The status line: "song" (the song's title) or "app" ("Listening to Tempo").
    pub discord_status_line: String,
    /// Leave Spotify songs to Spotify's own Discord status.
    pub discord_skip_spotify: bool,
    /// Don't show your own files.
    pub discord_hide_local: bool,
    /// Your total listening time, when hovering the Tempo logo.
    pub discord_listening_time: bool,
    /// A "Listen along" button on your Discord status while you're in a Listen together session.
    pub discord_join_button: bool,
    /// Release Radar also shows songs where the artists you follow are featured, and compilations.
    pub radar_features: bool,
    /// Release Radar asks Spotify about each artist you follow by itself, in the background. Off:
    /// it shows what ListenBrainz knows, and asks Spotify only when you press "Check Spotify".
    pub radar_spotify_auto: bool,
    /// Look for a new version of Tempo at launch and every few hours.
    pub auto_update_check: bool,
    /// Colour theme: "ember-dark", "ember-light", "blossom-light", "blossom-dark", "liquid-glass" or "liquid-glass-light".
    pub theme: String,
    /// Use the system's title bar instead of Tempo's own (takes effect at the next launch).
    pub system_title_bar: bool,
    /// How big everything is drawn: 1.0 = normal (0.8 to 1.5).
    pub ui_scale: f64,
    /// Take the media keys for Tempo, so they control it whatever else is open.
    pub media_keys_global: bool,
    /// Width of the left sidebar in CSS pixels, as dragged (0 = the usual 248).
    pub sidebar_width: u32,
    /// Width of the queue, history and Listen together panels (0 = the usual 340).
    pub panel_width: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            spotify_client_id: String::new(),
            soundcloud_client_id: String::new(),
            soundcloud_client_secret: String::new(),
            library_dir: String::new(),
            watched_folders: vec![],
            prefer_soundcloud_originals: true,
            spotify_device_id: String::new(),
            volume: 1.0,
            output_device: None,
            bit_perfect: true,
            group_name: String::new(),
            group_avatar: String::new(),
            relay_url: String::new(),
            group_allow_suggestions: true,
            group_allow_control: false,
            group_allow_reorder: true,
            spotify_playback: "app".into(),
            nav_collapsed: vec![],
            soundcloud_relay_url: String::new(),
            soundcloud_relay_key: String::new(),
            relay_admin_key: String::new(),
            soundcloud_mode: "official".into(),
            soundcloud_web_client_id: String::new(),
            autoplay: true,
            soundcloud_loudness: "normal".into(),
            soundcloud_loudness_trim: 0.0,
            same_song_fallback: true,
            prefer_spotify_copy: false,
            discord_status: true,
            discord_status_line: "song".into(),
            discord_skip_spotify: false,
            discord_hide_local: false,
            discord_listening_time: true,
            discord_join_button: true,
            radar_features: false,
            radar_spotify_auto: false,
            auto_update_check: true,
            theme: "ember-dark".into(),
            system_title_bar: false,
            ui_scale: 1.0,
            media_keys_global: false,
            sidebar_width: 0,
            panel_width: 0,
        }
    }
}

impl Settings {
    pub fn load(path: &Path, default_library: PathBuf) -> Self {
        let mut s: Settings =
            std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if s.library_dir.is_empty() {
            s.library_dir = default_library.to_string_lossy().into_owned();
        }
        s
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write_atomic(path, serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?)
    }
}

pub fn write_atomic(path: &Path, data: Vec<u8>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    // Settings can hold API secrets: owner-only on macOS/Linux (Windows profiles are per-user already).
    restrict_permissions(&tmp);
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Makes one of Tempo's own folders private to the user on macOS/Linux.
pub fn restrict_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Token {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// unix millis
    pub expires_at: u64,
    /// Space-separated scopes Spotify granted (absent in tokens saved by older versions).
    #[serde(default)]
    pub scope: Option<String>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Stores tokens in the OS credential store (Keychain / Credential Manager / Secret Service).
/// Falls back to a file in the app data dir if no credential store is available (e.g. headless Linux).
///
/// Tokens are read from the store once per run and then served from memory, and only written when
/// they change. Every API call needs a token, and on macOS each Keychain read by an app that isn't
/// notarized can raise an "allow access" prompt, so going to the Keychain each time meant a stream
/// of prompts.
pub struct TokenStore {
    fallback_dir: PathBuf,
    /// Portable mode: never touch the Windows Credential Manager; keep logins in encrypted files
    /// in the portable folder instead.
    sealed: bool,
    /// What the store holds, per service, once read (None = no login saved).
    cache: std::sync::Mutex<std::collections::HashMap<String, Option<Token>>>,
}

const KEYRING_SERVICE: &str = "app.tempo.player";

impl TokenStore {
    pub fn new(fallback_dir: PathBuf) -> Self {
        Self { fallback_dir, sealed: false, cache: Default::default() }
    }

    pub fn portable(dir: PathBuf) -> Self {
        Self { fallback_dir: dir, sealed: true, cache: Default::default() }
    }

    fn fallback_file(&self, service: &str) -> PathBuf {
        self.fallback_dir.join(format!("token-{service}.json"))
    }

    fn sealed_file(&self, service: &str) -> PathBuf {
        self.fallback_dir.join(format!("login-{service}.bin"))
    }

    pub fn get(&self, service: &str) -> Option<Token> {
        if let Some(t) = self.cache.lock().unwrap().get(service) {
            return t.clone();
        }
        let t = self.load(service);
        self.cache.lock().unwrap().insert(service.to_string(), t.clone());
        t
    }

    pub fn set(&self, service: &str, token: Option<&Token>) {
        {
            let mut cache = self.cache.lock().unwrap();
            let same = |a: Option<&Token>, b: Option<&Token>| match (a, b) {
                (None, None) => true,
                (Some(a), Some(b)) => serde_json::to_string(a).ok() == serde_json::to_string(b).ok(),
                _ => false,
            };
            if let Some(cur) = cache.get(service) {
                if same(cur.as_ref(), token) {
                    return; // unchanged: don't touch the store (and don't prompt)
                }
            }
            cache.insert(service.to_string(), token.cloned());
        }
        self.save(service, token);
    }

    fn load(&self, service: &str) -> Option<Token> {
        if self.sealed {
            // Unreadable (e.g. copied from another PC or Windows account) means signed out.
            let sealed = std::fs::read(self.sealed_file(service)).ok()?;
            let plain = crate::portable::unprotect(&sealed)?;
            return serde_json::from_slice(&plain).ok();
        }
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, service) {
            if let Ok(s) = entry.get_password() {
                if let Ok(t) = serde_json::from_str(&s) {
                    return Some(t);
                }
            }
        }
        std::fs::read_to_string(self.fallback_file(service)).ok().and_then(|s| serde_json::from_str(&s).ok())
    }

    fn save(&self, service: &str, token: Option<&Token>) {
        if self.sealed {
            let file = self.sealed_file(service);
            let sealed = token
                .and_then(|t| serde_json::to_vec(t).ok())
                .and_then(|json| crate::portable::protect(&json));
            match sealed {
                Some(bytes) => {
                    let _ = write_atomic(&file, bytes);
                    restrict_permissions(&file);
                }
                // Signing out, or encryption unavailable: never leave a login in the clear.
                None => {
                    let _ = std::fs::remove_file(&file);
                }
            }
            return;
        }
        let entry = keyring::Entry::new(KEYRING_SERVICE, service).ok();
        match token {
            Some(t) => {
                let json = serde_json::to_string(t).unwrap_or_default();
                let stored = entry.as_ref().map(|e| e.set_password(&json).is_ok()).unwrap_or(false);
                if stored {
                    let _ = std::fs::remove_file(self.fallback_file(service));
                } else {
                    let _ = write_atomic(&self.fallback_file(service), json.into_bytes());
                    restrict_permissions(&self.fallback_file(service));
                }
            }
            None => {
                if let Some(e) = entry {
                    let _ = e.delete_credential();
                }
                let _ = std::fs::remove_file(self.fallback_file(service));
            }
        }
    }
}

#[cfg(unix)]
fn restrict_permissions(p: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
}
#[cfg(not(unix))]
fn restrict_permissions(_p: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_token_store_round_trips_and_is_not_plaintext() {
        let dir = std::env::temp_dir().join(format!("tempo-tokens-{}-{}", std::process::id(), now_ms()));
        let store = TokenStore::portable(dir.clone());
        assert!(store.get("spotify").is_none());
        let t = Token {
            access_token: "secret-access".into(),
            refresh_token: Some("secret-refresh".into()),
            expires_at: 42,
            scope: Some("streaming".into()),
        };
        store.set("spotify", Some(&t));
        let raw = std::fs::read(dir.join("login-spotify.bin")).expect("file written");
        if cfg!(windows) {
            assert!(!String::from_utf8_lossy(&raw).contains("secret-refresh"));
        }
        let back = store.get("spotify").expect("read back");
        assert_eq!(back.access_token, "secret-access");
        assert_eq!(back.refresh_token.as_deref(), Some("secret-refresh"));
        assert_eq!(back.expires_at, 42);

        // A corrupt file reads as signed out (for a store that hasn't read it yet) rather than
        // erroring; a store that already read it keeps serving the login from memory.
        std::fs::write(dir.join("login-spotify.bin"), b"garbage").unwrap();
        if cfg!(windows) {
            assert!(TokenStore::portable(dir.clone()).get("spotify").is_none());
        }
        assert_eq!(store.get("spotify").unwrap().access_token, "secret-access");

        // Saving the same login again doesn't rewrite the store.
        std::fs::remove_file(dir.join("login-spotify.bin")).unwrap();
        store.set("spotify", Some(&t));
        assert!(!dir.join("login-spotify.bin").exists(), "unchanged token isn't written again");
        let t2 = Token { access_token: "new".into(), ..t.clone() };
        store.set("spotify", Some(&t2));
        assert!(dir.join("login-spotify.bin").exists());

        store.set("spotify", None);
        assert!(!dir.join("login-spotify.bin").exists());
        assert!(store.get("spotify").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
