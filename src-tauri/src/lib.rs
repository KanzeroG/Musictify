//! Musictify desktop application shell.
//!
//! Wires the audio engine and the library to the webview:
//! * IPC commands in [`commands`] (the UI never passes file paths to the player — only track
//!   ids, which are resolved here),
//! * engine events forwarded to the UI as `player://*` events,
//! * an `artwork://` protocol serving cached cover art by content hash only,
//! * system tray, OS media controls and playback-session persistence.

mod cloud_commands;
mod commands;
mod error;
mod media;
mod session;
mod state;
mod tray;

use std::sync::Arc;

use musictify_audio::{AudioEngine, EngineEvent, QueueItem};
use musictify_cloud::{CloudEvent, CloudPaths, CloudService, KeyringStore};
use musictify_library::Library;
use tauri::{Emitter, Manager, RunEvent};

use crate::state::{AppPaths, AppState};

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,symphonia=warn")).init();

    let app = tauri::Builder::default()
        // Must be registered first: a second launch focuses the running instance instead.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            state::show_main_window(app);
            // Files passed on the command line of the second instance (e.g. "Open with").
            let files: Vec<String> = args.into_iter().skip(1).filter(|a| !a.starts_with('-')).collect();
            if !files.is_empty() {
                let _ = app.emit("app://open-files", files);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_uri_scheme_protocol("artwork", |ctx, request| {
            let state = ctx.app_handle().state::<AppState>();
            commands::artwork_response(&state.library, request.uri().path())
        })
        .setup(|app| {
            let paths = AppPaths::resolve(app.handle())?;
            let library = Arc::new(Library::open(&paths.database, &paths.artwork)?);
            log::info!("library at {} (schema v{})", paths.database.display(), library.schema_version()?);

            let volume: f32 = library.setting("player.volume")?.unwrap_or(0.7);
            let device: Option<String> = library.setting("player.outputDevice")?.flatten();

            let cloud_handle = app.handle().clone();
            let cloud = CloudService::new(
                library.clone(),
                Arc::new(KeyringStore),
                CloudPaths {
                    downloads: paths.downloads.clone(),
                    cache: paths.cache.join("audio"),
                    temp: paths.cache.join("tmp"),
                },
                move |event| on_cloud_event(&cloud_handle, event),
            );
            cloud.start_workers(2);

            // Cloud-only tracks are fetched into the cache right before they are decoded.
            let resolver_cloud = cloud.clone();
            let resolver: musictify_audio::Resolver = Arc::new(move |item: &QueueItem| {
                resolver_cloud.ensure_local(&item.track_id, &item.path.to_string_lossy())
            });

            let handle = app.handle().clone();
            let lib_for_events = library.clone();
            let engine = Arc::new(AudioEngine::spawn_with_resolver(volume, device, Some(resolver), move |event| {
                on_engine_event(&handle, &lib_for_events, event);
            }));

            app.manage(AppState::new(library, engine, cloud, paths));
            tray::create(app.handle())?;
            media::init(app.handle());
            session::restore(app.handle());
            session::start_autosave(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    let state = window.state::<AppState>();
                    let to_tray = state.library.setting::<bool>("app.closeToTray").ok().flatten().unwrap_or(false);
                    if to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while building Musictify");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            session::save(handle);
        }
    });
}

fn on_cloud_event(app: &tauri::AppHandle, event: CloudEvent) {
    if matches!(event, CloudEvent::LibraryChanged) {
        let _ = app.emit("library://changed", ());
    }
    let _ = app.emit("cloud://event", &event);
}

fn on_engine_event(app: &tauri::AppHandle, library: &Arc<Library>, event: EngineEvent) {
    match &event {
        EngineEvent::State(s) => {
            if let Some(state) = app.try_state::<AppState>() {
                state.session.lock().unwrap_or_else(|e| e.into_inner()).update_from(s);
            }
            if let Some(state) = app.try_state::<AppState>() {
                // Prefetch the next few cloud-only songs so they start without a pause.
                let upcoming: Vec<String> =
                    s.up_next.iter().chain(&s.context_upcoming).take(3).map(|i| i.track_id.clone()).collect();
                state.cloud.prefetch(&upcoming);
            }
            media::update_state(app, s);
            tray::update(app, s);
            let _ = app.emit("player://state", s);
        }
        EngineEvent::Position { position_ms, duration_ms } => {
            if let Some(state) = app.try_state::<AppState>() {
                state.session.lock().unwrap_or_else(|e| e.into_inner()).position_ms = *position_ms;
            }
            media::update_position(app, *position_ms);
            let _ = app
                .emit("player://position", serde_json::json!({ "positionMs": position_ms, "durationMs": duration_ms }));
        }
        EngineEvent::TrackStarted { track_id } => {
            media::update_track(app, library, track_id);
            let _ = app.emit("player://track-started", track_id);
        }
        EngineEvent::TrackEnded { track_id, listened_ms, completed } => {
            let (lib, id, ms, done, app) = (library.clone(), track_id.clone(), *listened_ms, *completed, app.clone());
            // History writes go to a blocking worker so the audio thread never waits on SQLite.
            tauri::async_runtime::spawn_blocking(move || match lib.record_play(&id, ms, done) {
                Ok(true) => {
                    let _ = app.emit("library://history-changed", &id);
                }
                Ok(false) => {}
                Err(e) => log::warn!("failed to record play: {e}"),
            });
        }
        EngineEvent::Error { .. } => {
            let _ = app.emit("player://error", &event);
        }
    }
}
