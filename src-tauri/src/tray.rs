//! System tray icon and menu integration.

use std::process::Command;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, Emitter, Manager};

use crate::commands::{self, AppState};
use crate::hotkey_winv;
use crate::ms_migration;

const MENU_SHOW: &str = "show";
const MENU_RESET_BOUNDS: &str = "reset_bounds";
const MENU_TOGGLE_WINV: &str = "toggle_winv";
const MENU_OPEN_DATA: &str = "open_data";
const MENU_RESTORE_MS: &str = "restore_ms";
const MENU_QUIT: &str = "quit";

const LABEL_PAUSE_WINV: &str = "Pause Win+V Override";
const LABEL_RESUME_WINV: &str = "Resume Win+V Override";

/// Builds and registers the system tray icon, context menu, and click handlers.
pub fn build_tray(app: &App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(
        app,
        MENU_SHOW,
        "Open Clipboard for Windows",
        true,
        None::<&str>,
    )?;
    let reset_bounds_item = MenuItem::with_id(
        app,
        MENU_RESET_BOUNDS,
        "Reset Window Size & Position",
        true,
        None::<&str>,
    )?;
    let initial_winv_label = if hotkey_winv::is_hook_enabled() {
        LABEL_PAUSE_WINV
    } else {
        LABEL_RESUME_WINV
    };
    let toggle_winv_item = MenuItem::with_id(
        app,
        MENU_TOGGLE_WINV,
        initial_winv_label,
        true,
        None::<&str>,
    )?;
    let open_data_item =
        MenuItem::with_id(app, MENU_OPEN_DATA, "Open Data Folder", true, None::<&str>)?;
    let restore_ms_item = MenuItem::with_id(
        app,
        MENU_RESTORE_MS,
        "Restore Microsoft Clipboard History",
        true,
        None::<&str>,
    )?;
    let separator_top = PredefinedMenuItem::separator(app)?;
    let separator_bottom = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &reset_bounds_item,
            &toggle_winv_item,
            &separator_top,
            &open_data_item,
            &restore_ms_item,
            &separator_bottom,
            &quit_item,
        ],
    )?;

    let toggle_item_handle = toggle_winv_item.clone();

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Clipboard for Windows")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            MENU_SHOW => {
                commands::position_and_show_near_cursor(app);
            }
            MENU_RESET_BOUNDS => {
                commands::reset_window_bounds_internal(app);
            }
            MENU_TOGGLE_WINV => {
                let next_enabled = !hotkey_winv::is_hook_enabled();
                hotkey_winv::set_hook_enabled(next_enabled);
                let next_label = if next_enabled {
                    LABEL_PAUSE_WINV
                } else {
                    LABEL_RESUME_WINV
                };
                let _ = toggle_item_handle.set_text(next_label);
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.emit("clipboard-updated", ());
                }
            }
            MENU_OPEN_DATA => {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(cfg) = state.config.lock() {
                        let data_dir = cfg.data_dir.clone();
                        let _ = std::fs::create_dir_all(&data_dir);
                        let _ = Command::new("explorer.exe").arg(data_dir).spawn();
                    }
                }
            }
            MENU_RESTORE_MS => {
                let _ = ms_migration::restore_ms_clipboard_history_registry();
            }
            MENU_QUIT => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.stop_background_services();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                let is_visible = app
                    .get_webview_window("main")
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if is_visible {
                    commands::hide_popup(app);
                } else {
                    commands::position_and_show_near_cursor(app);
                }
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _tray = builder.build(app)?;
    Ok(())
}
