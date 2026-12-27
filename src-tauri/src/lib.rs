pub mod clipboard_monitor;
pub mod commands;
pub mod config;
pub mod hotkey_winv;
pub mod models;
pub mod ms_migration;
pub mod paste_engine;
pub mod storage;
pub mod tray;

use std::sync::Mutex;

use tauri::{Emitter, Manager, RunEvent, WebviewWindow, WindowEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};

use crate::commands::AppState;
use crate::config::AppConfig;
use crate::storage::Storage;

fn apply_native_backdrop_and_corners(window: &WebviewWindow) {
    // Prefer Windows 11 light Mica; fall back cleanly to frosted light Acrylic on older builds.
    if window_vibrancy::apply_mica(window, Some(false)).is_err() {
        let _ = window_vibrancy::apply_acrylic(window, Some((244, 247, 252, 180)));
    }

    // Request native DWM rounded corners (Windows 11); ignore gracefully on older Windows.
    if let Ok(tauri_hwnd) = window.hwnd() {
        let hwnd = HWND(tauri_hwnd.0 as *mut core::ffi::c_void);
        let preference = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&preference) as u32,
            );
        }
    }
}

pub fn run() {
    let config = AppConfig::load_or_default();
    let storage = Storage::open(&config.db_path()).expect("failed to open clipboard SQLite database");

    // Run one-time MS Clipboard History backup, import, and registry disable BEFORE starting monitor.
    let backup_path = config.ms_backup_path();
    let storage_for_exists = storage.clone();
    let storage_for_import = storage.clone();
    let storage_for_save = storage.clone();
    let _migration_report = ms_migration::run_one_time_migration(
        &backup_path,
        move || {
            storage_for_exists
                .load_migration_report()
                .ok()
                .flatten()
                .is_some()
        },
        move |items| storage_for_import.insert_many_migration(items),
        move |report| storage_for_save.save_migration_report(report),
    );

    let app_state = AppState {
        config,
        storage,
        monitor: Mutex::new(None),
        hook: Mutex::new(None),
    };

    let app = tauri::Builder::default()
        .manage(app_state)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    commands::hide_popup(window.app_handle());
                }
            }
        })
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                apply_native_backdrop_and_corners(&window);
            }

            let state = app.state::<AppState>();
            let max_history_items = state.config.max_history_items;
            let thumb_max_w = state.config.thumb_max_width;
            let thumb_max_h = state.config.thumb_max_height;
            let max_image_bytes = state.config.max_image_bytes;

            // Start zero-polling Win32 clipboard listener.
            let storage_for_monitor = state.storage.clone();
            let app_for_monitor = app.handle().clone();
            match clipboard_monitor::start_clipboard_monitor(
                thumb_max_w,
                thumb_max_h,
                max_image_bytes,
                move |input| {
                    if storage_for_monitor.insert_or_bump(input).is_ok() {
                        let _ = storage_for_monitor.prune_unpinned(max_history_items);
                        if let Some(window) = app_for_monitor.get_webview_window("main") {
                            let _ = window.emit("clipboard-updated", ());
                        } else {
                            let _ = app_for_monitor.emit("clipboard-updated", ());
                        }
                    }
                },
            ) {
                Ok(handle) => {
                    if let Ok(mut guard) = state.monitor.lock() {
                        *guard = Some(handle);
                    }
                }
                Err(err) => {
                    eprintln!("Clipboard monitor failed to start: {err}");
                }
            }

            // Start permanent Win+V low-level keyboard hook.
            let app_for_hook = app.handle().clone();
            match hotkey_winv::start_winv_hook(move || {
                let handle = app_for_hook.clone();
                let _ = app_for_hook.run_on_main_thread(move || {
                    let is_visible = handle
                        .get_webview_window("main")
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false);
                    if is_visible {
                        commands::hide_popup(&handle);
                    } else {
                        commands::position_and_show_near_cursor(&handle);
                    }
                });
            }) {
                Ok(handle) => {
                    if let Ok(mut guard) = state.hook.lock() {
                        *guard = Some(handle);
                    }
                }
                Err(err) => {
                    eprintln!("Win+V hook failed to start: {err}");
                }
            }

            tray::build_tray(app)?;

            if std::env::args().any(|arg| arg == "--show") {
                let handle = app.handle().clone();
                let _ = app.handle().run_on_main_thread(move || {
                    commands::position_and_show_near_cursor(&handle);
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_clips,
            commands::list_pinned,
            commands::list_categories,
            commands::get_state_snapshot,
            commands::paste_clip,
            commands::copy_clip,
            commands::toggle_pin,
            commands::update_pin_label,
            commands::set_clip_category,
            commands::delete_clip,
            commands::delete_unpinned,
            commands::delete_all,
            commands::create_category,
            commands::delete_category,
            commands::hide_window,
            commands::show_window_near_cursor,
            commands::get_clip_full_image,
            commands::get_migration_status,
            commands::restore_ms_clipboard,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Clipboard for Windows");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.stop_background_services();
            }
        }
    });
}
