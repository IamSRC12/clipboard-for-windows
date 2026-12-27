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

use tauri::{Emitter, LogicalSize, Manager, RunEvent, WindowEvent};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

use crate::commands::AppState;
use crate::config::{AppConfig, DEFAULT_MAX_HISTORY_ITEMS};
use crate::storage::Storage;

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    unsafe {
        let handle = CreateMutexW(
            None,
            false,
            w!("Local\\ClipboardForWindows_SingleInstance_Mutex"),
        )
        .ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

pub fn run() {
    let Some(_instance_guard) = acquire_single_instance() else {
        eprintln!("Clipboard for Windows is already running. Press Win+V to open it.");
        return;
    };

    let config = AppConfig::load_or_default();
    let storage = Storage::open(&config.db_path()).expect("failed to open clipboard SQLite database");

    // One-time MS Clipboard History backup, import, and registry disable BEFORE starting monitor.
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

    let initial_width = config.window_width;
    let initial_height = config.window_height;
    let initial_theme = config.theme.clone();
    let initial_dark_mode = config.dark_mode;
    let initial_glass_blur = config.glass_blur;
    let initial_translucency = config.translucency;
    let initial_winv_enabled = config.winv_enabled;
    let thumb_max_w = config.thumb_max_width;
    let thumb_max_h = config.thumb_max_height;
    let max_image_bytes = config.max_image_bytes;

    let app_state = AppState {
        config: Mutex::new(config),
        storage,
        monitor: Mutex::new(None),
        hook: Mutex::new(None),
    };

    let app = tauri::Builder::default()
        .manage(app_state)
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    commands::hide_popup(window.app_handle());
                }
                WindowEvent::Resized(size) => {
                    if window.is_visible().unwrap_or(false) && size.width > 0 && size.height > 0 {
                        let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
                        let logical_w = (size.width as f64 / scale).round() as u32;
                        let logical_h = (size.height as f64 / scale).round() as u32;
                        commands::record_user_resize(window.app_handle(), logical_w, logical_h);
                    }
                }
                WindowEvent::Moved(pos) => {
                    if window.is_visible().unwrap_or(false) {
                        commands::record_user_move(window.app_handle(), pos.x, pos.y);
                    }
                }
                _ => {}
            }
        })
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_size(LogicalSize::new(
                    initial_width as f64,
                    initial_height as f64,
                ));
                commands::apply_backdrop_for_settings(
                    &window,
                    &initial_theme,
                    initial_dark_mode,
                    initial_glass_blur,
                    initial_translucency,
                );
            }
            hotkey_winv::set_hook_enabled(initial_winv_enabled);

            let state = app.state::<AppState>();

            // Start zero-polling Win32 clipboard listener.
            let storage_for_monitor = state.storage.clone();
            let app_for_monitor = app.handle().clone();
            match clipboard_monitor::start_clipboard_monitor(
                thumb_max_w,
                thumb_max_h,
                max_image_bytes,
                move |mut input| {
                    let mut live_max_history = DEFAULT_MAX_HISTORY_ITEMS;
                    if let Some(state) = app_for_monitor.try_state::<AppState>() {
                        if let Ok(cfg) = state.config.lock() {
                            live_max_history = cfg.max_history_items;
                            if let Some(matched) = commands::match_category_rule(
                                input.kind,
                                &input.content_text,
                                &cfg.category_rules,
                            ) {
                                input.category = Some(matched);
                            }
                        }
                    }
                    if storage_for_monitor.insert_or_bump(input).is_ok() {
                        let _ = storage_for_monitor.prune_unpinned(live_max_history);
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
                    if commands::is_popup_really_visible(&handle) {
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
            commands::reorder_pinned,
            commands::update_pin_label,
            commands::set_clip_category,
            commands::delete_clip,
            commands::delete_unpinned,
            commands::delete_all,
            commands::create_category,
            commands::delete_category,
            commands::restore_default_categories,
            commands::hide_window,
            commands::show_window_near_cursor,
            commands::reset_window_bounds,
            commands::get_clip_full_image,
            commands::get_migration_status,
            commands::restore_ms_clipboard,
            commands::get_settings,
            commands::update_settings,
            commands::open_data_folder,
            commands::apply_category_rules_now,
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
