mod audio;
mod commands;
mod group;
mod history;
mod discord;
mod genres;
mod radar;
mod updater;
mod resume;
mod stats;
mod hls;
mod library;
mod media;
mod mixes;
mod scweb;
mod oauth;
mod portable;
mod settings;
mod soundcloud;
mod spotify;
mod state;
mod util;

use std::borrow::Cow;
use tauri::http::{Request, Response};
use tauri::{Manager, Runtime, UriSchemeContext};
use tauri_plugin_deep_link::DeepLinkExt;

/// Serves extracted cover art: `cover://localhost/<file>` (http://cover.localhost/<file> on Windows).
fn cover_protocol<R: Runtime>(ctx: UriSchemeContext<'_, R>, req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let not_found = || Response::builder().status(404).body(Cow::Borrowed(&[][..])).unwrap();
    let Ok(dir) = data_dir(ctx.app_handle()) else { return not_found() };
    let name = util::percent_decode(req.uri().path().trim_start_matches('/'));
    // basename only: no path traversal
    let Some(file) = std::path::Path::new(&name).file_name() else { return not_found() };
    let path = dir.join("covers").join(file);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let mime = if name.ends_with(".png") { "image/png" } else { "image/jpeg" };
            Response::builder()
                .header("Content-Type", mime)
                .header("Cache-Control", "max-age=31536000, immutable")
                .body(Cow::Owned(bytes))
                .unwrap()
        }
        Err(_) => not_found(),
    }
}

/// Where settings, the library list, mixes and cover art live: beside the exe in portable mode.
fn data_dir<R: Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<std::path::PathBuf> {
    match portable::data_dir() {
        Some(d) => Ok(d),
        None => app.path().app_data_dir(),
    }
}

/// WebKitGTK's DMA-BUF renderer shows a blank window on many NVIDIA setups; the fallback renderer
/// works everywhere. Only applied on NVIDIA and only if the user hasn't chosen a value.
#[cfg(target_os = "linux")]
fn linux_webkit_workarounds() {
    const VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if std::env::var_os(VAR).is_none() && std::path::Path::new("/proc/driver/nvidia").exists() {
        std::env::set_var(VAR, "1");
    }
}

pub fn run() {
    // Before any window exists, so the embedded browser profile also goes into the portable folder.
    portable::init();
    #[cfg(target_os = "linux")]
    linux_webkit_workarounds();
    tauri::Builder::default()
        // Must be first: a second launch (e.g. clicking an invite link while Tempo is open)
        // forwards its arguments here and exits; the deep-link plugin picks the URL out of them.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            for arg in argv.iter().skip(1) {
                if arg.starts_with("tempo://") {
                    group::handle_link(app, arg);
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| media::on_key(app, shortcut, event))
                .build(),
        )
        .register_uri_scheme_protocol("cover", cover_protocol)
        .setup(|app| {
            let paths = app.path();
            let data_dir = data_dir(app.handle())?;
            let (config_dir, cache_dir) = match (portable::data_dir(), portable::cache_dir()) {
                (Some(d), Some(c)) => (d, c),
                _ => (paths.app_config_dir()?, paths.app_cache_dir()?),
            };
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(&cache_dir)?;
            spotify::load_backoff(&cache_dir);
            updater::clean_after_portable_update();
            std::fs::create_dir_all(&config_dir)?;
            for dir in [&data_dir, &cache_dir, &config_dir] {
                settings::restrict_dir(dir);
            }
            portable::relocate(&data_dir);
            let default_library = portable::library_dir().unwrap_or_else(|| {
                paths
                    .audio_dir()
                    .or_else(|_| paths.home_dir().map(|h| h.join("Music")))
                    .unwrap_or_else(|_| data_dir.clone())
                    .join("Tempo")
            });

            let settings_path = config_dir.join("settings.json");
            let settings = settings::Settings::load(&settings_path, default_library);
            let system_title_bar = settings.system_title_bar;
            let ui_scale = commands::clamp_scale(settings.ui_scale);
            let media_keys_global = settings.media_keys_global;
            let _ = std::fs::create_dir_all(&settings.library_dir);

            let engine = audio::Engine::new(
                app.handle().clone(),
                settings.output_device.clone(),
                settings.bit_perfect,
                settings.volume,
                audio::loudness::level_for(&settings.soundcloud_loudness, settings.soundcloud_loudness_trim),
                cache_dir.join("loudness.json"),
            );
            let http = reqwest::Client::builder().user_agent("Tempo/0.1").build()?;
            let http_noredirect = reqwest::Client::builder()
                .user_agent("Tempo/0.1")
                .redirect(reqwest::redirect::Policy::none())
                .build()?;

            app.manage(state::AppState::new(
                http,
                http_noredirect,
                settings,
                settings_path,
                if portable::root().is_some() {
                    settings::TokenStore::portable(data_dir.clone())
                } else {
                    settings::TokenStore::new(data_dir.clone())
                },
                library::Library::open(&data_dir),
                mixes::Mixes::open(&data_dir),
                history::History::open(&data_dir),
                stats::StatsStore::open(&data_dir),
                resume::ResumeStore::open(&data_dir),
                genres::Genres::open(&data_dir),
                radar::Radar::open(&data_dir),
                engine,
                cache_dir,
            ));

            // The main window: with Tempo's own title bar (drawn in ui/, see .titlebar) unless the
            // system's is asked for. macOS keeps its traffic-light buttons over Tempo's bar.
            let cfg = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or("no main window in tauri.conf.json")?;
            #[allow(unused_mut)]
            let mut window = tauri::WebviewWindowBuilder::from_config(app.handle(), &cfg)?;
            #[cfg(target_os = "macos")]
            {
                if !system_title_bar {
                    window = window.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                if !system_title_bar {
                    window = window.decorations(false);
                }
            }
            let window = window.build()?;
            if (ui_scale - 1.0).abs() > f64::EPSILON {
                let _ = commands::apply_zoom(&window, ui_scale);
            }
            media::start(app.handle(), &window);
            if media_keys_global {
                if let Err(e) = media::set_global_keys(app.handle(), true) {
                    log::warn!("{e}");
                }
            }

            scweb::init(app.handle());
            radar::schedule(app.handle());

            // tempo://join?... invite links
            #[cfg(any(windows, target_os = "linux"))]
            {
                // The installer registers the scheme; this also covers portable/dev builds (a portable
                // copy points tempo:// links at itself until the installed app runs again).
                let _ = app.deep_link().register_all();
            }
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    group::handle_link(&handle, url.as_str());
                }
            });
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                for url in urls {
                    group::handle_link(app.handle(), url.as_str());
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing Tempo while it plays through the Spotify app: pause it there too.
            if window.label() == "main" && matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                spotify::pause_on_exit(&window.app_handle().state::<state::AppState>());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings_get,
            commands::settings_set,
            commands::open_url,
            commands::reveal,
            commands::library_list,
            commands::library_import_dialog,
            commands::library_import,
            commands::library_add_folder,
            commands::library_remove_folder,
            commands::library_remove,
            commands::library_rescan,
            commands::library_choose_dir,
            commands::sp_status,
            commands::sp_usage,
            commands::sp_liked_many,
            commands::playlist_add,
            commands::sp_login,
            commands::sp_logout,
            commands::sp_saved,
            commands::sp_playlists,
            commands::sp_playlist,
            commands::sp_search,
            commands::sp_devices,
            commands::sp_play,
            commands::sp_resume,
            commands::sp_play_context,
            commands::sp_artist,
            commands::sc_artist,
            commands::sp_more_like,
            commands::sc_related,
            commands::sc_artist_tracks,
            commands::sc_artist_likes,
            commands::sc_album_of,
            commands::media_update,
            commands::sc_artist_reposts,
            commands::sp_album,
            commands::sp_skip,
            commands::sp_pause,
            commands::sp_playing_here,
            commands::sp_seek,
            commands::sp_volume,
            commands::sp_state,
            commands::sp_token,
            commands::oauth_cancel,
            commands::sc_status,
            commands::sc_login,
            commands::sc_logout,
            commands::sc_likes,
            commands::sc_mine,
            commands::sc_playlists,
            commands::sc_playlist,
            commands::sc_search,
            commands::sc_save_original,
            commands::engine_play,
            commands::engine_pause,
            commands::engine_resume,
            commands::engine_stop,
            commands::engine_seek,
            commands::engine_volume,
            commands::engine_status,
            commands::engine_devices,
            commands::mix_list,
            commands::mix_get,
            commands::mix_create,
            commands::mix_rename,
            commands::mix_delete,
            commands::mix_add,
            commands::mix_remove,
            commands::mix_move,
            commands::history_list,
            commands::history_add,
            commands::history_remove,
            commands::history_clear,
            commands::stats_get,
            commands::stats_add,
            commands::stats_reset,
            commands::discord_set,
            commands::discord_status,
            commands::genres_artist_tags,
            commands::genres_tag_artists,
            commands::genres_open,
            commands::genres_tag_albums,
            commands::genres_tag_songs,
            commands::genres_all,
            commands::genres_mine,
            commands::window_theme,
            commands::window_zoom,
            commands::update_check,
            commands::update_install,
            commands::radar_get,
            commands::radar_seen,
            commands::radar_refresh,
            commands::radar_check_spotify,
            commands::sp_artist_releases,
            commands::resume_get,
            commands::resume_set,
            commands::like_status,
            commands::like_set,
            commands::follow_status,
            commands::follow_set,
            commands::followed_artists,
            commands::group_take_link,
            commands::group_host_local,
            commands::group_set_context,
            commands::sc_relay_set,
            commands::sc_relay_clear,
            commands::sc_create_invite,
            commands::sc_web_token,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tempo");
}
