//! Portable mode (Windows): when a file named `portable` sits next to the executable, Tempo keeps everything
//! in a `TempoData` folder beside it instead of in the user profile:
//!
//! ```text
//! TempoPlayer.exe
//! portable
//! TempoData/
//!   data/      settings, library list, mixes, cover art, logins (encrypted)
//!   cache/     downloaded artwork etc.
//!   webview/   the embedded browser's profile (Spotify in-app player, SoundCloud sign-in)
//!   Library/   default folder for imported music
//! ```
//!
//! Logins are encrypted with Windows' DPAPI, which ties them to the Windows account that saved
//! them: carried to another PC (or another user), they can't be read, and you simply sign in again.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MARKER: &str = "portable";
pub const FOLDER: &str = "TempoData";

static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The portable data folder, if Tempo is running in portable mode.
pub fn root() -> Option<&'static Path> {
    ROOT.get_or_init(detect).as_deref()
}

fn detect() -> Option<PathBuf> {
    // Windows only: logins are protected with DPAPI there. macOS apps live in signed bundles and
    // Linux has AppImage for running without installing.
    if !cfg!(windows) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if !dir.join(MARKER).is_file() {
        return None;
    }
    let root = dir.join(FOLDER);
    std::fs::create_dir_all(&root).ok()?;
    Some(root)
}

/// Must run before the first window is created.
pub fn init() {
    let Some(root) = root() else { return };
    for sub in ["data", "cache", "webview", "Library"] {
        let _ = std::fs::create_dir_all(root.join(sub));
    }
    // WebView2 reads this when its environment is created; it takes precedence over the folder
    // Tauri would otherwise choose in %LOCALAPPDATA%.
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", root.join("webview"));
}

pub fn data_dir() -> Option<PathBuf> {
    root().map(|r| r.join("data"))
}
pub fn cache_dir() -> Option<PathBuf> {
    root().map(|r| r.join("cache"))
}
pub fn library_dir() -> Option<PathBuf> {
    root().map(|r| r.join("Library"))
}

/// The folder holding TempoPlayer.exe in portable mode.
fn base() -> Option<&'static Path> {
    root().and_then(Path::parent)
}

/// For a file inside the portable folder, its path relative to that folder (with `/` separators),
/// so a track keeps the same identity when the drive letter or folder changes.
pub fn relative(path: &Path) -> Option<String> {
    let (path, base) = (path.to_string_lossy(), base()?.to_string_lossy());
    let rest = strip_base(&path, &base)?;
    Some(rest.trim_start_matches(['\\', '/']).replace('\\', "/"))
}

/// If `s` is `base` or a path under it, returns the remainder (starting with a separator, or empty).
fn strip_base<'a>(s: &'a str, base: &str) -> Option<&'a str> {
    let base = base.trim_end_matches(['\\', '/']);
    if base.is_empty() || s.len() < base.len() || !s.is_char_boundary(base.len()) {
        return None;
    }
    let (head, rest) = s.split_at(base.len());
    let same = if cfg!(windows) { head.eq_ignore_ascii_case(base) } else { head == base };
    (same && (rest.is_empty() || rest.starts_with(['\\', '/']))).then_some(rest)
}

/// Replaces `old` with `new` at the start of every path-like string in a JSON document.
fn rebase_json(v: &mut serde_json::Value, old: &str, new: &str) -> bool {
    use serde_json::Value;
    match v {
        Value::String(s) => {
            let Some(rest) = strip_base(s, old).map(str::to_owned) else { return false };
            *s = format!("{}{rest}", new.trim_end_matches(['\\', '/']));
            true
        }
        Value::Array(a) => a.iter_mut().fold(false, |acc, x| rebase_json(x, old, new) | acc),
        Value::Object(o) => o.values_mut().fold(false, |acc, x| rebase_json(x, old, new) | acc),
        _ => false,
    }
}

/// When the portable folder has moved (another drive letter, another PC, a renamed folder),
/// points the saved library, watched folders and mixes at the new location. Call before loading them.
pub fn relocate(data_dir: &Path) {
    let Some(base) = base() else { return };
    let new = base.to_string_lossy().into_owned();
    let marker = data_dir.join("location.txt");
    let old = std::fs::read_to_string(&marker).unwrap_or_default().trim().to_string();
    if !old.is_empty() && strip_base(&new, &old) != Some("") {
        for file in ["settings.json", "library.json", "mixes.json"] {
            let path = data_dir.join(file);
            let Some(mut doc) =
                std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            else {
                continue;
            };
            if rebase_json(&mut doc, &old, &new) {
                if let Ok(bytes) = serde_json::to_vec(&doc) {
                    let _ = crate::settings::write_atomic(&path, bytes);
                }
            }
        }
    }
    if old != new {
        let _ = std::fs::write(&marker, &new);
    }
}

// ---------------------------------------------------------------- encrypted logins

/// Optional extra secret mixed into the encryption, so other programs running as the same user
/// can't decrypt Tempo's file just by calling DPAPI.
#[cfg(windows)]
const ENTROPY: &[u8] = b"Tempo Player portable logins v1";

#[cfg(windows)]
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    dpapi(plain, true)
}
#[cfg(windows)]
pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    dpapi(sealed, false)
}

#[cfg(windows)]
fn dpapi(input: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let data_in = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_ptr() as *mut u8 };
    let entropy = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: the input blobs point at live slices for the duration of the call; the output buffer
    // is allocated by Windows, copied out, and released with LocalFree.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &data_in,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data_in,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(bytes)
    }
}

// Portable mode is a Windows feature; elsewhere the file is only protected by file permissions.
#[cfg(not(windows))]
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    Some(plain.to_vec())
}
#[cfg(not(windows))]
pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    Some(sealed.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_round_trips() {
        let secret = br#"{"access_token":"abc","expires_at":1}"#;
        let sealed = protect(secret).expect("protect");
        if cfg!(windows) {
            assert_ne!(sealed.as_slice(), secret.as_slice(), "must not be stored in the clear");
        }
        assert_eq!(unprotect(&sealed).expect("unprotect"), secret);
    }

    #[test]
    fn strip_base_matches_whole_components() {
        let (base, sep) = if cfg!(windows) { (r"E:\Apps\Tempo", r"\") } else { ("/media/usb/Tempo", "/") };
        assert_eq!(strip_base(base, base), Some(""));
        assert_eq!(strip_base(&format!("{base}{sep}TempoData"), base), Some(&*format!("{sep}TempoData")));
        assert_eq!(strip_base(&format!("{base}Extra{sep}x"), base), None, "Tempo vs TempoExtra");
        assert_eq!(strip_base("x", base), None);
        assert_eq!(strip_base("", ""), None);
    }

    #[test]
    fn rebase_rewrites_paths_only_under_old_base() {
        let mut doc = serde_json::json!({
            "libraryDir": "E:\\Tempo\\TempoData\\Library",
            "watchedFolders": ["E:\\Tempo\\Music", "C:\\Users\\me\\Music"],
            "tracks": { "lf:1": { "path": "E:\\Tempo\\TempoData\\Library\\a.flac", "title": "Song" } },
            "other": "E:\\TempoX\\b.mp3",
            "n": 3
        });
        let (old, new) = if cfg!(windows) { ("E:\\Tempo", "F:\\Stick\\Tempo\\") } else { return };
        assert!(rebase_json(&mut doc, old, new));
        assert_eq!(doc["libraryDir"], "F:\\Stick\\Tempo\\TempoData\\Library");
        assert_eq!(doc["watchedFolders"][0], "F:\\Stick\\Tempo\\Music");
        assert_eq!(doc["watchedFolders"][1], "C:\\Users\\me\\Music");
        assert_eq!(doc["tracks"]["lf:1"]["path"], "F:\\Stick\\Tempo\\TempoData\\Library\\a.flac");
        assert_eq!(doc["other"], "E:\\TempoX\\b.mp3");
        assert_eq!(doc["n"], 3);
    }

    #[cfg(windows)]
    #[test]
    fn tampered_data_is_rejected() {
        let mut sealed = protect(b"hello").unwrap();
        let n = sealed.len();
        sealed[n - 5] ^= 0xff;
        assert!(unprotect(&sealed).is_none());
    }
}
