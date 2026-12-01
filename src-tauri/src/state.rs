use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use musictify_audio::AudioEngine;
use musictify_cloud::CloudService;
use musictify_library::Library;
use tauri::{AppHandle, Manager};

use crate::session::Session;

/// On-disk locations. Defaults to the platform app-data directory
/// (`%APPDATA%\app.musictify.desktop` on Windows).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPaths {
    pub root: PathBuf,
    pub database: PathBuf,
    pub artwork: PathBuf,
    pub lyrics: PathBuf,
    pub cache: PathBuf,
    pub downloads: PathBuf,
    pub backups: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> tauri::Result<Self> {
        // MUSICTIFY_DATA_DIR allows portable installs and isolated test profiles.
        let root = match std::env::var_os("MUSICTIFY_DATA_DIR") {
            Some(p) => PathBuf::from(p),
            None => app.path().app_data_dir()?,
        };
        let paths = Self {
            database: root.join("library.db"),
            artwork: root.join("artwork"),
            lyrics: root.join("lyrics"),
            cache: root.join("cache"),
            downloads: root.join("downloads"),
            backups: root.join("backups"),
            root,
        };
        for dir in [&paths.root, &paths.artwork, &paths.lyrics, &paths.cache, &paths.downloads, &paths.backups] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(paths)
    }
}

pub struct AppState {
    pub library: Arc<Library>,
    pub engine: Arc<AudioEngine>,
    pub cloud: CloudService,
    pub paths: AppPaths,
    pub scan_cancel: Arc<AtomicBool>,
    pub scan_running: Arc<AtomicBool>,
    pub session: Mutex<Session>,
}

impl AppState {
    pub fn new(library: Arc<Library>, engine: Arc<AudioEngine>, cloud: CloudService, paths: AppPaths) -> Self {
        Self {
            library,
            engine,
            cloud,
            paths,
            scan_cancel: Arc::new(AtomicBool::new(false)),
            scan_running: Arc::new(AtomicBool::new(false)),
            session: Mutex::new(Session::default()),
        }
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
