//! System tray icon with playback controls.

use musictify_audio::{Command, PlaybackStatus, PlayerState};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::state::{show_main_window, AppState};

const TRAY_ID: &str = "musictify-tray";

pub struct TrayItems {
    play_pause: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let play_pause = MenuItem::with_id(app, "toggle", "Play", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "next", "Next", true, None::<&str>)?;
    let prev = MenuItem::with_id(app, "previous", "Previous", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Show Musictify", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&play_pause, &prev, &next, &sep, &show, &sep2, &quit])?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().ok_or_else(|| tauri::Error::AssetNotFound("icon".into()))?)
        .tooltip("Musictify")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let state = app.state::<AppState>();
            match event.id().as_ref() {
                "toggle" => state.engine.send(Command::TogglePlay),
                "next" => state.engine.send(Command::Next),
                "previous" => state.engine.send(Command::Previous),
                "show" => show_main_window(app),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(TrayItems { play_pause });
    Ok(())
}

pub fn update(app: &AppHandle, s: &PlayerState) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let label = if s.status == PlaybackStatus::Playing { "Pause" } else { "Play" };
        let _ = items.play_pause.set_text(label);
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tip = match &s.current {
            Some(_) if s.status != PlaybackStatus::Stopped => "Musictify — playing".to_string(),
            _ => "Musictify".to_string(),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}
