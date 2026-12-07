//! Everything the UI can call. All commands return `Result<_, String>` so the UI gets readable errors.
use crate::audio::Source;
use crate::library::LocalTrack;
use crate::oauth::redirect_uri;
use crate::state::AppState;
use crate::util::hex;
use crate::{soundcloud, spotify};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

type R<T> = Result<T, String>;

const SECRET_MASK: &str = "••••••••";

// ---------------- settings ----------------

#[tauri::command]
pub fn settings_get(app: AppHandle, state: State<'_, AppState>) -> Value {
    let s = state.settings();
    let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
    v["appVersion"] = json!(app.package_info().version.to_string());
    if !s.soundcloud_client_secret.is_empty() {
        v["soundcloudClientSecret"] = json!(SECRET_MASK);
    }
    if !s.relay_admin_key.is_empty() {
        v["relayAdminKey"] = json!(SECRET_MASK);
    }
    // The invite key is personal; the UI only needs to know there is one.
    v["soundcloudRelayKey"] = json!(!s.soundcloud_relay_key.is_empty());
    v["redirects"] = json!({
        "spotify": redirect_uri(spotify::CALLBACK),
        "soundcloud": redirect_uri(soundcloud::CALLBACK),
    });
    v["platform"] = json!(std::env::consts::OS);
    v["portable"] = json!(crate::portable::root().is_some());
    v
}

#[tauri::command]
pub async fn settings_set(app: AppHandle, state: State<'_, AppState>, patch: Value) -> R<()> {
    const ALLOWED: &[&str] = &[
        "spotifyClientId",
        "soundcloudClientId",
        "soundcloudClientSecret",
        "preferSoundcloudOriginals",
        "spotifyDeviceId",
        "volume",
        "outputDevice",
        "bitPerfect",
        "groupName",
        "groupAvatar",
        "relayUrl",
        "groupAllowSuggestions",
        "groupAllowControl",
        "groupAllowReorder",
        "spotifyPlayback",
        "navCollapsed",
        "relayAdminKey",
        "soundcloudMode",
        "autoplay",
        "soundcloudLoudness",
        "soundcloudLoudnessTrim",
        "sameSongFallback",
        "preferSpotifyCopy",
        "discordStatus",
        "discordStatusLine",
        "discordSkipSpotify",
        "discordHideLocal",
        "discordListeningTime",
        "discordJoinButton",
        "radarFeatures",
        "radarSpotifyAuto",
        "autoUpdateCheck",
        "theme",
        "systemTitleBar",
        "uiScale",
        "mediaKeysGlobal",
    ];
    let before = state.settings();
    let mut current = serde_json::to_value(&before).map_err(|e| e.to_string())?;
    for key in ALLOWED {
        if let Some(v) = patch.get(*key) {
            if (*key == "soundcloudClientSecret" || *key == "relayAdminKey") && v.as_str() == Some(SECRET_MASK) {
                continue;
            }
            let v = match v.as_str() {
                Some(s) if key.ends_with("Id") || key.ends_with("Secret") || key.ends_with("Key") => json!(s.trim()),
                _ => v.clone(),
            };
            current[*key] = v;
        }
    }
    let mut next: crate::settings::Settings = serde_json::from_value(current).map_err(|e| e.to_string())?;
    if !["off", "quiet", "normal", "loud"].contains(&next.soundcloud_loudness.as_str()) {
        next.soundcloud_loudness = before.soundcloud_loudness.clone();
    }
    next.soundcloud_loudness_trim = if next.soundcloud_loudness_trim.is_finite() {
        next.soundcloud_loudness_trim.clamp(-6.0, 6.0).round()
    } else {
        0.0
    };
    if !["ember-dark", "ember-light", "blossom-light", "blossom-dark", "liquid-glass", "liquid-glass-light"].contains(&next.theme.as_str()) {
        next.theme = "ember-dark".into();
    }
    next.ui_scale = clamp_scale(next.ui_scale);
    if next.sidebar_width != 0 {
        next.sidebar_width = next.sidebar_width.clamp(180, 440);
    }
    if next.panel_width != 0 {
        next.panel_width = next.panel_width.clamp(260, 640);
    }
    // A small picture made by Tempo itself (see ui/app.js); anything else is dropped.
    let a = next.group_avatar.as_str();
    let b64 = a.strip_prefix("data:image/jpeg;base64,");
    if !(a.is_empty() || (a.len() <= 16 * 1024 && b64.is_some_and(|b| b.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))))) {
        next.group_avatar = String::new();
    }
    if !["song", "app"].contains(&next.discord_status_line.as_str()) {
        next.discord_status_line = "song".into();
    }
    if next.media_keys_global != before.media_keys_global {
        crate::media::set_global_keys(&app, next.media_keys_global)?;
    }
    let saved = state.update_settings(|s| *s = next)?;
    if saved.output_device != before.output_device || saved.bit_perfect != before.bit_perfect {
        state.engine.set_output(saved.output_device.clone(), saved.bit_perfect);
    }
    if saved.soundcloud_loudness != before.soundcloud_loudness || saved.soundcloud_loudness_trim != before.soundcloud_loudness_trim {
        state.engine.set_loudness_target(crate::audio::loudness::level_for(
            &saved.soundcloud_loudness,
            saved.soundcloud_loudness_trim,
        ));
    }
    if saved.radar_features != before.radar_features || saved.radar_spotify_auto != before.radar_spotify_auto {
        crate::radar::start(&app);
    }
    let _ = app.emit("settings://changed", ());
    Ok(())
}

/// What's playing, for the system's media controls and media keys.
#[tauri::command]
pub fn media_update(app: AppHandle, now: crate::media::NowPlaying) {
    crate::media::update(&app, now);
}

#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> R<()> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("spotify:")) {
        return Err("Refusing to open that link".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal(path: String) -> R<()> {
    tauri_plugin_opener::reveal_item_in_dir(PathBuf::from(path)).map_err(|e| e.to_string())
}

// ---------------- local library ----------------

fn progress_emitter(app: &AppHandle) -> impl Fn(usize, usize) + '_ {
    move |done, total| {
        let _ = app.emit("library://progress", json!({ "done": done, "total": total }));
    }
}

#[tauri::command]
pub fn library_list(state: State<'_, AppState>) -> Vec<LocalTrack> {
    state.library.list()
}

async fn blocking<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(AppHandle) -> R<T> + Send + 'static) -> R<T> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(app)).await.map_err(|e| e.to_string())?
}

fn import_paths(app: &AppHandle, paths: Vec<PathBuf>) -> R<usize> {
    let st = app.state::<AppState>();
    let dir = PathBuf::from(st.settings().library_dir);
    let n = st.library.import(&paths, &dir, &progress_emitter(app))?;
    let _ = app.emit("library://changed", ());
    Ok(n)
}

#[tauri::command]
pub async fn library_import_dialog(app: AppHandle) -> R<usize> {
    blocking(&app, |app| {
        let picked = app
            .dialog()
            .file()
            .set_title("Import music")
            .add_filter("Audio", crate::library::AUDIO_EXT)
            .blocking_pick_files();
        let Some(files) = picked else { return Ok(0) };
        let paths: Vec<PathBuf> = files.into_iter().filter_map(|f| f.into_path().ok()).collect();
        import_paths(&app, paths)
    })
    .await
}

#[tauri::command]
pub async fn library_import(app: AppHandle, paths: Vec<String>) -> R<usize> {
    blocking(&app, move |app| import_paths(&app, paths.into_iter().map(PathBuf::from).collect())).await
}

#[tauri::command]
pub async fn library_add_folder(app: AppHandle) -> R<Option<String>> {
    blocking(&app, |app| {
        let Some(dir) = app.dialog().file().set_title("Add a music folder").blocking_pick_folder() else {
            return Ok(None);
        };
        let dir = dir.into_path().map_err(|e| e.to_string())?;
        let st = app.state::<AppState>();
        let d = dir.to_string_lossy().into_owned();
        st.update_settings(|s| {
            if !s.watched_folders.contains(&d) {
                s.watched_folders.push(d.clone());
            }
        })?;
        st.library.index(&crate::library::walk(&dir), &progress_emitter(&app));
        let _ = app.emit("library://changed", ());
        Ok(Some(d))
    })
    .await
}

#[tauri::command]
pub async fn library_remove_folder(app: AppHandle, dir: String) -> R<()> {
    let st = app.state::<AppState>();
    st.update_settings(|s| s.watched_folders.retain(|d| d != &dir))?;
    st.library.remove_under(&PathBuf::from(&dir));
    let _ = app.emit("library://changed", ());
    Ok(())
}

#[tauri::command]
pub fn library_remove(app: AppHandle, state: State<'_, AppState>, id: String) {
    state.library.remove(&id);
    let _ = app.emit("library://changed", ());
}

fn roots(st: &AppState) -> Vec<PathBuf> {
    let s = st.settings();
    std::iter::once(PathBuf::from(s.library_dir)).chain(s.watched_folders.into_iter().map(PathBuf::from)).collect()
}

#[tauri::command]
pub async fn library_rescan(app: AppHandle) -> R<usize> {
    blocking(&app, |app| {
        let st = app.state::<AppState>();
        let n = st.library.rescan(&roots(&st), &progress_emitter(&app));
        let _ = app.emit("library://changed", ());
        Ok(n)
    })
    .await
}

#[tauri::command]
pub async fn library_choose_dir(app: AppHandle) -> R<Option<String>> {
    blocking(&app, |app| {
        let Some(dir) = app.dialog().file().set_title("Library folder").blocking_pick_folder() else { return Ok(None) };
        let dir = dir.into_path().map_err(|e| e.to_string())?;
        let st = app.state::<AppState>();
        let d = dir.to_string_lossy().into_owned();
        st.update_settings(|s| s.library_dir = d.clone())?;
        st.library.rescan(&roots(&st), &progress_emitter(&app));
        let _ = app.emit("library://changed", ());
        Ok(Some(d))
    })
    .await
}

// ---------------- Spotify ----------------

#[tauri::command]
pub async fn sp_status(state: State<'_, AppState>) -> R<spotify::Status> {
    Ok(spotify::status(&state).await)
}
/// How many requests Tempo made to Spotify in the last 24 hours (Settings).
#[tauri::command]
pub fn sp_usage() -> Value {
    spotify::usage()
}
#[tauri::command]
pub async fn sp_login(app: AppHandle, state: State<'_, AppState>) -> R<spotify::Status> {
    spotify::login(&app, &state).await
}
#[tauri::command]
pub fn sp_logout(state: State<'_, AppState>) {
    spotify::logout(&state)
}
/// More of an artist's releases of one kind ("album", "single" or "compilation") for their page.
#[tauri::command]
pub async fn sp_artist_releases(state: State<'_, AppState>, id: String, group: String, offset: u64) -> R<Value> {
    let (albums, next) = spotify::artist_group(&state, &id, &group, offset).await?;
    Ok(json!({ "albums": albums, "next": next }))
}
#[tauri::command]
pub async fn sp_saved(state: State<'_, AppState>, cursor: Option<Value>) -> R<spotify::Page<spotify::Track>> {
    spotify::saved(&state, cursor).await
}
#[tauri::command]
pub async fn sp_playlists(state: State<'_, AppState>) -> R<Vec<spotify::Playlist>> {
    spotify::playlists(&state).await
}
#[tauri::command]
pub async fn sp_playlist(
    state: State<'_, AppState>,
    id: String,
    cursor: Option<Value>,
) -> R<spotify::Page<spotify::Track>> {
    spotify::playlist(&state, &id, cursor).await
}
#[tauri::command]
pub async fn sp_search(
    state: State<'_, AppState>,
    q: String,
    cursor: Option<Value>,
) -> R<spotify::Page<spotify::Track>> {
    spotify::search(&state, &q, cursor).await
}
#[tauri::command]
pub async fn sp_devices(state: State<'_, AppState>) -> R<Value> {
    spotify::devices(&state).await
}
#[tauri::command]
pub async fn sp_play(
    state: State<'_, AppState>,
    device_id: Option<String>,
    uris: Vec<String>,
    position_ms: Option<u64>,
) -> R<()> {
    spotify::play(&state, device_id, uris, position_ms).await
}
#[tauri::command]
pub async fn sp_artist(state: State<'_, AppState>, id: String) -> R<Value> {
    spotify::artist(&state, &id).await
}
#[tauri::command]
pub async fn sp_album(state: State<'_, AppState>, id: String, cursor: Option<Value>) -> R<Value> {
    spotify::album(&state, &id, cursor).await
}
#[tauri::command]
pub async fn sp_more_like(state: State<'_, AppState>, artist_ids: Vec<String>) -> R<Vec<spotify::Track>> {
    spotify::more_like(&state, artist_ids).await
}
#[tauri::command]
pub async fn sc_related(state: State<'_, AppState>, urn: String) -> R<Vec<soundcloud::Track>> {
    soundcloud::related(&state, &urn).await
}
#[tauri::command]
pub async fn sc_artist(state: State<'_, AppState>, urn: String) -> R<Value> {
    soundcloud::artist(&state, &urn).await
}
/// The SoundCloud album a song is on, if any (an album card).
#[tauri::command]
pub async fn sc_album_of(state: State<'_, AppState>, urn: String, artist: String) -> R<Option<Value>> {
    soundcloud::album_of(&state, &urn, &artist).await
}
#[tauri::command]
pub async fn sc_artist_likes(state: State<'_, AppState>, urn: String, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::artist_likes(&state, &urn, cursor).await
}
#[tauri::command]
pub async fn sc_artist_reposts(state: State<'_, AppState>, urn: String, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::artist_reposts(&state, &urn, cursor).await
}
#[tauri::command]
pub async fn sc_artist_tracks(state: State<'_, AppState>, urn: String, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::artist_tracks(&state, &urn, cursor).await
}
#[tauri::command]
pub async fn sp_play_context(
    state: State<'_, AppState>,
    device_id: Option<String>,
    context_uri: String,
    shuffle: bool,
    offset: Option<u64>,
) -> R<()> {
    spotify::play_context(&state, device_id, context_uri, shuffle, offset).await
}
#[tauri::command]
pub async fn sp_skip(state: State<'_, AppState>, forward: bool, device_id: Option<String>) -> R<()> {
    spotify::skip(&state, forward, device_id).await
}
#[tauri::command]
pub async fn sp_resume(state: State<'_, AppState>, device_id: Option<String>) -> R<()> {
    spotify::resume(&state, device_id).await
}
#[tauri::command]
pub async fn sp_pause(state: State<'_, AppState>, device_id: Option<String>) -> R<()> {
    spotify::pause(&state, device_id).await
}
#[tauri::command]
pub fn sp_playing_here(playing: bool, device_id: Option<String>) {
    spotify::set_playing_here(playing, device_id)
}
#[tauri::command]
pub async fn sp_seek(state: State<'_, AppState>, ms: u64, device_id: Option<String>) -> R<()> {
    spotify::seek(&state, ms, device_id).await
}
#[tauri::command]
pub async fn sp_volume(state: State<'_, AppState>, percent: u8, device_id: Option<String>) -> R<()> {
    spotify::volume(&state, percent, device_id).await
}
#[tauri::command]
pub async fn sp_token(state: State<'_, AppState>) -> R<String> {
    spotify::sdk_token(&state).await
}
#[tauri::command]
pub fn oauth_cancel() {
    crate::oauth::cancel()
}
#[tauri::command]
pub async fn sp_state(state: State<'_, AppState>) -> R<Value> {
    spotify::state(&state).await
}

// ---------------- SoundCloud ----------------

#[tauri::command]
pub async fn sc_status(state: State<'_, AppState>) -> R<Value> {
    Ok(soundcloud::status(&state).await)
}
#[tauri::command]
pub async fn sc_login(app: AppHandle, state: State<'_, AppState>) -> R<Value> {
    if crate::scweb::active(&state) {
        return crate::scweb::login(&app, &state).await;
    }
    soundcloud::login(&app, &state).await
}
/// Uses a SoundCloud invite from someone's relay (checked before saving).
#[tauri::command]
pub async fn sc_relay_set(app: AppHandle, state: State<'_, AppState>, relay: String, key: String) -> R<()> {
    soundcloud::relay_check(&state, &relay, &key).await?;
    let relay = relay.trim().trim_end_matches('/').to_string();
    state.update_settings(|s| {
        s.soundcloud_relay_url = relay;
        s.soundcloud_relay_key = key.trim().to_string();
    })?;
    let _ = app.emit("settings://changed", ());
    Ok(())
}
#[tauri::command]
pub fn sc_relay_clear(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    if state.settings().soundcloud_client_secret.is_empty() {
        soundcloud::logout(&state); // a sign-in made through the relay can't refresh without it
    }
    state.update_settings(|s| {
        s.soundcloud_relay_url.clear();
        s.soundcloud_relay_key.clear();
    })?;
    let _ = app.emit("settings://changed", ());
    Ok(())
}
/// Relay owners: creates a personal SoundCloud invite link for a friend.
#[tauri::command]
pub async fn sc_create_invite(state: State<'_, AppState>, name: String) -> R<Value> {
    soundcloud::create_invite(&state, &name).await
}
#[tauri::command]
pub async fn sc_logout(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    if crate::scweb::active(&state) {
        crate::scweb::logout(&app, &state).await;
    } else {
        soundcloud::logout(&state);
    }
    Ok(())
}
/// Website mode fallback: the value of soundcloud.com's `oauth_token` cookie, pasted by the user.
#[tauri::command]
pub async fn sc_web_token(state: State<'_, AppState>, token: String) -> R<Value> {
    crate::scweb::use_token(&state, &token).await
}
#[tauri::command]
pub async fn sc_likes(state: State<'_, AppState>, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::likes(&state, cursor).await
}
#[tauri::command]
pub async fn sc_mine(state: State<'_, AppState>, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::mine(&state, cursor).await
}
#[tauri::command]
pub async fn sc_playlists(state: State<'_, AppState>) -> R<Value> {
    soundcloud::playlists(&state).await
}
#[tauri::command]
pub async fn sc_playlist(state: State<'_, AppState>, urn: String, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::playlist(&state, &urn, cursor).await
}
#[tauri::command]
pub async fn sc_search(state: State<'_, AppState>, q: String, cursor: Option<Value>) -> R<soundcloud::Page> {
    soundcloud::search(&state, &q, cursor).await
}

/// Saves an artist-provided original into `<library>/SoundCloud/<artist>/` and adds it to the library.
#[tauri::command]
pub async fn sc_save_original(
    app: AppHandle,
    state: State<'_, AppState>,
    track: soundcloud::Track,
) -> R<Option<LocalTrack>> {
    let dir =
        PathBuf::from(state.settings().library_dir).join("SoundCloud").join(crate::util::safe_filename(&track.artist));
    let path =
        soundcloud::download_original(&app, &state, &track.urn, &track.id, &track.original_format, dir, &track.title)
            .await?;
    let p = path.clone();
    blocking(&app, move |app| {
        let st = app.state::<AppState>();
        st.library.index(&[p.clone()], &|_: usize, _: usize| {});
        let _ = app.emit("library://changed", ());
        Ok(st.library.get(&crate::library::track_id(&p)))
    })
    .await
}

// ---------------- audio engine ----------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayRequest {
    pub id: String,
    pub source: String,
    pub path: Option<String>,
    pub urn: Option<String>,
    #[serde(default)]
    pub original_format: String,
    #[serde(default)]
    pub original_playable: bool,
    #[serde(default)]
    pub original_lossless: bool,
}

#[tauri::command]
pub async fn engine_play(app: AppHandle, state: State<'_, AppState>, req: PlayRequest) -> R<()> {
    let gen = state.engine.begin_load(&req.id, &app);
    let (source, label, loudness_key) = match req.source.as_str() {
        "local" => {
            let path = req.path.clone().ok_or("Missing file path")?;
            if !state.library.contains_path(&path) {
                return Err("That file isn't in your library.".into());
            }
            let label = state.library.get(&req.id).map(|t| t.quality).unwrap_or_default();
            (Source::File(PathBuf::from(path)), label, None)
        }
        "soundcloud" => resolve_soundcloud(&app, &state, &req).await?,
        other => return Err(format!("'{other}' tracks aren't played by the local engine")),
    };
    if !state.engine.is_current(gen) {
        return Ok(()); // user already picked something else
    }
    let id = req.id.clone();
    blocking(&app, move |app| app.state::<AppState>().engine.load(gen, id, source, label, loudness_key)).await
}

/// The audio for a SoundCloud track, a label for it, and its key in the loudness cache.
async fn resolve_soundcloud(app: &AppHandle, state: &AppState, req: &PlayRequest) -> R<(Source, String, Option<String>)> {
    let urn = req.urn.clone().ok_or("Missing SoundCloud URN")?;
    if state.settings().prefer_soundcloud_originals && req.original_playable {
        let dir = state.cache_dir.join("originals");
        let stem = hex(&Sha256::digest(urn.as_bytes()))[..20].to_string();
        let cached = std::fs::read_dir(&dir).ok().and_then(|rd| {
            rd.filter_map(Result::ok).map(|e| e.path()).find(|p| {
                p.file_stem().map(|s| s.to_string_lossy() == stem.as_str()).unwrap_or(false)
                    && p.extension().map(|e| e != "part").unwrap_or(false)
            })
        });
        let path = match cached {
            Some(p) => Ok(p),
            None => soundcloud::download_original(app, state, &urn, &req.id, &req.original_format, dir, &stem).await,
        };
        match path {
            Ok(p) => {
                let fmt = if req.original_format.is_empty() {
                    "file".to_string()
                } else {
                    req.original_format.to_uppercase()
                };
                let label = if req.original_lossless {
                    format!("Original {fmt} · lossless")
                } else {
                    format!("Original {fmt}")
                };
                return Ok((Source::File(p), label, Some(format!("{urn}|original"))));
            }
            Err(e) => log::warn!("original unavailable, using stream: {e}"),
        }
    }
    let s = soundcloud::fetch_stream(app, state, &req.id, &urn).await?;
    Ok((Source::Memory { data: s.data, ext: s.ext.to_string() }, s.label, Some(format!("{urn}|stream"))))
}

#[tauri::command]
pub fn engine_pause(state: State<'_, AppState>) {
    state.engine.pause()
}
#[tauri::command]
pub fn engine_resume(state: State<'_, AppState>) {
    state.engine.resume()
}
#[tauri::command]
pub fn engine_stop(state: State<'_, AppState>) {
    state.engine.stop()
}
#[tauri::command]
pub fn engine_seek(state: State<'_, AppState>, secs: f64) {
    state.engine.seek(secs)
}
#[tauri::command]
pub fn engine_volume(state: State<'_, AppState>, volume: f32) -> R<()> {
    state.engine.set_volume(volume);
    state.update_settings(|s| s.volume = volume.clamp(0.0, 1.0)).map(|_| ())
}
#[tauri::command]
pub fn engine_status(state: State<'_, AppState>) -> crate::audio::Status {
    state.engine.status()
}
#[tauri::command]
pub async fn engine_devices() -> R<Value> {
    let list =
        tauri::async_runtime::spawn_blocking(crate::audio::output::list_devices).await.map_err(|e| e.to_string())?;
    Ok(json!(list.into_iter().map(|d| json!({ "name": d.name, "isDefault": d.is_default })).collect::<Vec<_>>()))
}

// ---------------- Mixes (cross-service playlists) ----------------

#[tauri::command]
pub fn mix_list(state: State<'_, AppState>) -> Vec<crate::mixes::MixSummary> {
    state.mixes.list()
}
#[tauri::command]
pub fn mix_get(state: State<'_, AppState>, id: String) -> R<crate::mixes::Mix> {
    state.mixes.get(&id).ok_or_else(|| "Mix not found".to_string())
}
#[tauri::command]
pub fn mix_create(app: AppHandle, state: State<'_, AppState>, name: String) -> R<crate::mixes::MixSummary> {
    let m = state.mixes.create(&name)?;
    let _ = app.emit("mixes://changed", ());
    Ok(m)
}
#[tauri::command]
pub fn mix_rename(app: AppHandle, state: State<'_, AppState>, id: String, name: String) -> R<()> {
    state.mixes.rename(&id, &name)?;
    let _ = app.emit("mixes://changed", ());
    Ok(())
}
#[tauri::command]
pub fn mix_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> R<()> {
    state.mixes.delete(&id)?;
    let _ = app.emit("mixes://changed", ());
    Ok(())
}
#[tauri::command]
pub fn mix_add(app: AppHandle, state: State<'_, AppState>, id: String, tracks: Vec<Value>) -> R<usize> {
    let n = state.mixes.add(&id, tracks)?;
    let _ = app.emit("mixes://changed", ());
    Ok(n)
}
#[tauri::command]
pub fn mix_remove(app: AppHandle, state: State<'_, AppState>, id: String, track_ids: Vec<String>) -> R<()> {
    state.mixes.remove(&id, &track_ids)?;
    let _ = app.emit("mixes://changed", ());
    Ok(())
}
#[tauri::command]
pub fn mix_move(state: State<'_, AppState>, id: String, from: usize, to: usize) -> R<()> {
    state.mixes.move_track(&id, from, to)
}

// ---------------- Listening history ----------------

#[tauri::command]
pub fn history_list(state: State<'_, AppState>) -> Vec<crate::history::Entry> {
    state.history.list()
}
#[tauri::command]
pub fn history_add(app: AppHandle, state: State<'_, AppState>, track: Value) -> R<()> {
    state.history.add(track)?;
    let _ = app.emit("history://changed", ());
    Ok(())
}
#[tauri::command]
pub fn history_remove(app: AppHandle, state: State<'_, AppState>, played_at: u64) -> R<()> {
    state.history.remove(played_at)?;
    let _ = app.emit("history://changed", ());
    Ok(())
}
#[tauri::command]
pub fn history_clear(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    state.history.clear()?;
    let _ = app.emit("history://changed", ());
    Ok(())
}

// ---------------- Listening time ----------------

#[tauri::command]
pub fn stats_get(state: State<'_, AppState>) -> crate::stats::Stats {
    state.stats.get()
}
#[tauri::command]
pub fn stats_add(state: State<'_, AppState>, source: String, secs: f64) -> R<()> {
    state.stats.add(&source, secs)
}
#[tauri::command]
pub fn stats_reset(state: State<'_, AppState>) -> R<()> {
    state.stats.reset()
}

// ---------------- Discord status ----------------
#[tauri::command]
pub fn discord_set(activity: Option<Value>) {
    crate::discord::set(activity)
}
#[tauri::command]
pub fn discord_status() -> Value {
    crate::discord::status()
}

// ---------------- Genres (MusicBrainz tags, ListenBrainz listeners) ----------------
#[tauri::command]
pub async fn genres_artist_tags(state: State<'_, AppState>, source: String, id: String, name: String, link: Option<String>) -> R<Value> {
    state.genres.artist_tags(&state, &source, &id, &name, link.as_deref()).await
}
#[tauri::command]
pub async fn genres_tag_artists(app: AppHandle, state: State<'_, AppState>, tag: String) -> R<Vec<crate::genres::TagArtist>> {
    state.genres.tag_artists(&app, &state, &tag).await
}
#[tauri::command]
pub async fn genres_open(state: State<'_, AppState>, mbid: String, name: String) -> R<Value> {
    state.genres.locate(&state, &mbid, &name).await
}

#[tauri::command]
pub async fn genres_tag_albums(state: State<'_, AppState>, tag: String) -> R<Vec<crate::genres::TagAlbum>> {
    state.genres.tag_albums(&state, &tag).await
}
#[tauri::command]
pub async fn genres_tag_songs(app: AppHandle, state: State<'_, AppState>, tag: String) -> R<Vec<crate::genres::TagSong>> {
    state.genres.tag_songs(&app, &state, &tag).await
}
#[tauri::command]
pub async fn genres_all(state: State<'_, AppState>) -> R<Vec<String>> {
    state.genres.genre_names(&state).await
}
/// The genres of the artists you follow.
#[tauri::command]
pub fn genres_mine(state: State<'_, AppState>) -> Value {
    state.genres.my_genres(&state.radar.followed())
}

// ---------------- Window ----------------
/// The app's size setting, within what still fits the window's minimum size.
pub fn clamp_scale(s: f64) -> f64 {
    if s.is_finite() {
        (s.clamp(0.8, 1.5) * 20.0).round() / 20.0
    } else {
        1.0
    }
}

/// Draws everything bigger or smaller (Settings → Appearance → Size), like a browser's zoom.
#[tauri::command]
pub fn window_zoom(window: tauri::WebviewWindow, scale: f64) -> R<()> {
    apply_zoom(&window, clamp_scale(scale))
}

/// Zooms the page, and grows the window's minimum size with it (960×600 at 100%), so a larger
/// size never squeezes the layout. The minimum never exceeds the screen.
pub fn apply_zoom(window: &tauri::WebviewWindow, scale: f64) -> R<()> {
    window.set_zoom(scale).map_err(|e| e.to_string())?;
    let (mut w, mut h) = (960.0 * scale, 600.0 * scale);
    if let Ok(Some(m)) = window.current_monitor() {
        let size = m.size().to_logical::<f64>(m.scale_factor());
        w = w.min(size.width * 0.95);
        h = h.min(size.height * 0.9);
    }
    let _ = window.set_min_size(Some(tauri::LogicalSize::new(w, h)));
    Ok(())
}

/// "#rrggbb" → (r, g, b).
fn hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().strip_prefix('#').filter(|h| h.len() == 6)?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Makes the window's title bar match the colour theme: light or dark everywhere, and on
/// Windows 11 the theme's own colours.
#[tauri::command]
pub fn window_theme(window: tauri::WebviewWindow, dark: bool, background: String, text: String) -> R<()> {
    let _ = window.set_theme(Some(if dark { tauri::Theme::Dark } else { tauri::Theme::Light }));
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as windows_sys::Win32::Foundation::HWND;
        let set = |attr: u32, value: u32| unsafe {
            // Older Windows versions don't know some of these; they just keep their default.
            DwmSetWindowAttribute(hwnd, attr as _, &value as *const u32 as *const _, std::mem::size_of::<u32>() as u32);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE as u32, dark as u32);
        // COLORREF is 0x00BBGGRR.
        let colorref = |(r, g, b): (u8, u8, u8)| u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16);
        if let Some(c) = hex_rgb(&background) {
            set(DWMWA_CAPTION_COLOR as u32, colorref(c));
        }
        if let Some(c) = hex_rgb(&text) {
            set(DWMWA_TEXT_COLOR as u32, colorref(c));
        }
    }
    #[cfg(not(windows))]
    let _ = (background, text);
    Ok(())
}

// ---------------- Updates ----------------
#[tauri::command]
pub async fn update_check(app: AppHandle) -> R<Value> {
    crate::updater::check(&app).await
}
#[tauri::command]
pub async fn update_install(app: AppHandle) -> R<()> {
    crate::updater::install(&app).await
}

// ---------------- Release Radar ----------------
/// What Release Radar shows; also starts a background check if one is due.
#[tauri::command]
pub fn radar_get(app: AppHandle, state: State<'_, AppState>, check: Option<bool>) -> Value {
    if check == Some(true) {
        crate::radar::start(&app);
    }
    let features = state.settings().radar_features;
    let mut v = state.radar.view(features);
    v["unseen"] = json!(state.radar.unseen(features));
    v["spotifyAuto"] = json!(state.settings().radar_spotify_auto);
    v["artistsWaitMin"] = crate::spotify::usage()["artistsWaitMin"].clone();
    v
}
/// Release Radar was opened: what's there now isn't new anymore.
#[tauri::command]
pub fn radar_seen(state: State<'_, AppState>) {
    state.radar.mark_seen();
}
/// Check everything again now.
#[tauri::command]
pub fn radar_refresh(app: AppHandle, state: State<'_, AppState>) {
    state.radar.reset();
    crate::radar::start(&app);
}
/// "Check Spotify": ask Spotify about the artists you follow, longest-unchecked first, within
/// Release Radar's share of Spotify's daily allowance.
#[tauri::command]
pub fn radar_check_spotify(app: AppHandle, state: State<'_, AppState>) {
    state.radar.want_spotify();
    crate::radar::start(&app);
}

// ---------------- Where you left off ----------------
#[tauri::command]
pub fn resume_get(state: State<'_, AppState>) -> crate::resume::Resume {
    state.resume.get()
}
#[tauri::command]
pub fn resume_set(state: State<'_, AppState>, resume: crate::resume::Resume) -> R<()> {
    state.resume.set(resume)
}

// ---------------- Likes (Spotify Liked Songs, SoundCloud likes) ----------------

/// Whether a track is liked: true/false, or null when it can't be told (e.g. not signed in).
#[tauri::command]
pub async fn like_status(state: State<'_, AppState>, source: String, id: String) -> R<Option<bool>> {
    match source.as_str() {
        "spotify" => spotify::is_liked(&state, &id).await.map(Some),
        "soundcloud" => soundcloud::is_liked(&state, &id).await,
        _ => Ok(None),
    }
}
/// Adds songs to one of your Spotify or SoundCloud playlists. Returns how many were added.
#[tauri::command]
pub async fn playlist_add(state: State<'_, AppState>, source: String, id: String, tracks: Vec<String>) -> R<usize> {
    if tracks.is_empty() {
        return Ok(0);
    }
    match source.as_str() {
        "spotify" => spotify::playlist_add(&state, &id, &tracks).await,
        "soundcloud" => soundcloud::playlist_add(&state, &id, &tracks).await,
        _ => Err("Unknown playlist".into()),
    }
}

/// Whether several Spotify songs are in Liked Songs, in one request (the player checks the queue
/// ahead at once instead of a request per song).
#[tauri::command]
pub async fn sp_liked_many(state: State<'_, AppState>, ids: Vec<String>) -> R<Vec<bool>> {
    spotify::liked_many(&state, &ids).await
}
#[tauri::command]
pub async fn like_set(state: State<'_, AppState>, source: String, id: String, liked: bool) -> R<()> {
    match source.as_str() {
        "spotify" => spotify::set_liked(&state, &id, liked).await,
        "soundcloud" => soundcloud::set_liked(&state, &id, liked).await,
        _ => Err("Only Spotify and SoundCloud songs can be liked".into()),
    }
}

#[tauri::command]
pub async fn follow_status(state: State<'_, AppState>, source: String, id: String) -> R<Option<bool>> {
    match source.as_str() {
        "spotify" => spotify::is_following(&state, &id).await,
        "soundcloud" => soundcloud::is_following(&state, &id).await,
        _ => Ok(None),
    }
}
#[tauri::command]
pub async fn follow_set(state: State<'_, AppState>, source: String, id: String, follow: bool) -> R<()> {
    match source.as_str() {
        "spotify" => spotify::set_following(&state, &id, follow).await,
        "soundcloud" => soundcloud::set_following(&state, &id, follow).await,
        _ => Err("Only Spotify and SoundCloud artists can be followed".into()),
    }
}
#[tauri::command]
pub async fn followed_artists(state: State<'_, AppState>, source: String) -> R<Vec<Value>> {
    match source.as_str() {
        "spotify" => spotify::followed_artists(&state).await,
        "soundcloud" => soundcloud::followings(&state).await,
        _ => Ok(vec![]),
    }
}

// ---------------- Group listening ----------------

#[tauri::command]
pub fn group_take_link(state: State<'_, AppState>) -> Option<String> {
    crate::group::take_link(&state.group)
}
#[tauri::command]
pub async fn group_host_local(state: State<'_, AppState>, port: Option<u16>) -> R<Value> {
    let s = state.settings();
    let sc = (!s.soundcloud_client_id.is_empty() && !s.soundcloud_client_secret.is_empty())
        .then(|| (s.soundcloud_client_id.clone(), s.soundcloud_client_secret.clone()));
    crate::group::start_local_relay(&state.group, port.unwrap_or(crate::group::LOCAL_RELAY_PORT), sc).await
}
#[tauri::command]
pub fn group_set_context(state: State<'_, AppState>, ctx: Option<crate::group::RelayContext>) {
    *state.group.sc_relay.lock().unwrap() = ctx.filter(|c| c.relay.starts_with("http"));
}
