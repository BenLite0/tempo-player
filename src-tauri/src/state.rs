use crate::audio::Engine;
use crate::group::GroupState;
use crate::history::History;
use crate::resume::ResumeStore;
use crate::stats::StatsStore;
use crate::library::Library;
use crate::mixes::Mixes;
use crate::settings::{Settings, TokenStore};
use std::path::PathBuf;
use std::sync::Mutex;

pub struct AppState {
    pub http: reqwest::Client,
    /// Used where we need to read a redirect's Location instead of following it.
    pub http_noredirect: reqwest::Client,
    settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub tokens: TokenStore,
    pub library: Library,
    pub mixes: Mixes,
    pub history: History,
    pub stats: StatsStore,
    pub resume: ResumeStore,
    pub genres: crate::genres::Genres,
    pub radar: crate::radar::Radar,
    pub group: GroupState,
    pub engine: Engine,
    pub cache_dir: PathBuf,
    pub sp_refresh: tokio::sync::Mutex<()>,
    pub sc_refresh: tokio::sync::Mutex<()>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        http: reqwest::Client,
        http_noredirect: reqwest::Client,
        settings: Settings,
        settings_path: PathBuf,
        tokens: TokenStore,
        library: Library,
        mixes: Mixes,
        history: History,
        stats: StatsStore,
        resume: ResumeStore,
        genres: crate::genres::Genres,
        radar: crate::radar::Radar,
        engine: Engine,
        cache_dir: PathBuf,
    ) -> Self {
        Self {
            http,
            http_noredirect,
            settings: Mutex::new(settings),
            settings_path,
            tokens,
            library,
            mixes,
            history,
            stats,
            resume,
            genres,
            radar,
            group: GroupState::default(),
            engine,
            cache_dir,
            sp_refresh: Default::default(),
            sc_refresh: Default::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let mut s = self.settings.lock().unwrap();
        f(&mut s);
        s.save(&self.settings_path)?;
        Ok(s.clone())
    }
}
