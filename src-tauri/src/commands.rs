//! Tauri IPC command handlers and shared popup window positioning helpers.

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, State};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::clipboard_monitor::{self, MonitorHandle};
use crate::config::AppConfig;
use crate::hotkey_winv::{self, WinVHookHandle};
use crate::models::{AppStateSnapshot, CategoryItem, ClipItem, ClipKind, ClipQuery, MigrationReport};
use crate::ms_migration;
use crate::paste_engine;
use crate::storage::Storage;

const POPUP_EDGE_MARGIN_PX: i32 = 8;
const POPUP_CURSOR_OFFSET_PX: i32 = 6;
const DEFAULT_POPUP_WIDTH: f64 = 540.0;
const DEFAULT_POPUP_HEIGHT: f64 = 410.0;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub config: AppConfig,
    pub storage: Storage,
    pub monitor: Mutex<Option<MonitorHandle>>,
    pub hook: Mutex<Option<WinVHookHandle>>,
}

impl AppState {
    /// Cleanly stops background monitor and Win+V hook threads.
    pub fn stop_background_services(&self) {
        if let Ok(mut guard) = self.hook.lock() {
            if let Some(handle) = guard.take() {
                handle.stop();
            }
        }
        if let Ok(mut guard) = self.monitor.lock() {
            if let Some(handle) = guard.take() {
                handle.stop();
            }
        }
    }
}

/// Captures the external foreground window, positions the main popup near the cursor
/// clamped within the active monitor's work area, shows/focuses it, and emits `"popup-shown"`.
pub fn position_and_show_near_cursor(app: &AppHandle) {
    // Capture the active external target window BEFORE focusing our own overlay.
    paste_engine::capture_current_external_foreground();

    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    let mut pt = POINT::default();
    let has_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();

    let (default_w, default_h) = app
        .try_state::<AppState>()
        .map(|s| (s.config.window_width as f64, s.config.window_height as f64))
        .unwrap_or((DEFAULT_POPUP_WIDTH, DEFAULT_POPUP_HEIGHT));

    let monitors = window.available_monitors().unwrap_or_default();
    let active_monitor = if has_cursor {
        find_monitor_containing_point(&monitors, pt.x, pt.y)
            .or_else(|| window.current_monitor().ok().flatten())
            .or_else(|| window.primary_monitor().ok().flatten())
    } else {
        window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| window.primary_monitor().ok().flatten())
    };

    if let Some(monitor) = active_monitor {
        let scale = monitor.scale_factor();
        let (win_w, win_h) = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => (size.width as i32, size.height as i32),
            _ => ((default_w * scale).round() as i32, (default_h * scale).round() as i32),
        };

        let wa = monitor.work_area();
        let wa_left = wa.position.x;
        let wa_top = wa.position.y;
        let wa_right = wa_left + wa.size.width as i32;
        let wa_bottom = wa_top + wa.size.height as i32;

        let margin = (POPUP_EDGE_MARGIN_PX as f64 * scale).round() as i32;
        let offset = (POPUP_CURSOR_OFFSET_PX as f64 * scale).round() as i32;

        let (desired_x, desired_y) = if has_cursor {
            (pt.x + offset, pt.y + offset)
        } else {
            (
                wa_left + (wa.size.width as i32 - win_w) / 2,
                wa_top + (wa.size.height as i32 - win_h) / 2,
            )
        };

        let min_x = wa_left + margin;
        let min_y = wa_top + margin;
        let max_x = (wa_right - win_w - margin).max(min_x);
        let max_y = (wa_bottom - win_h - margin).max(min_y);

        let clamped_x = desired_x.clamp(min_x, max_x);
        let clamped_y = desired_y.clamp(min_y, max_y);

        let _ = window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
    }

    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("popup-shown", ());
}

/// Hides the main popup window and emits `"popup-hidden"`.
pub fn hide_popup(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
        let _ = window.emit("popup-hidden", ());
    }
}

fn find_monitor_containing_point(monitors: &[Monitor], x: i32, y: i32) -> Option<Monitor> {
    monitors
        .iter()
        .find(|m| {
            let pos = m.position();
            let size = m.size();
            x >= pos.x
                && x < pos.x + size.width as i32
                && y >= pos.y
                && y < pos.y + size.height as i32
        })
        .cloned()
}

fn emit_clipboard_updated(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.emit("clipboard-updated", ());
    } else {
        let _ = app.emit("clipboard-updated", ());
    }
}

fn write_clip_to_clipboard(storage: &Storage, id: i64) -> Result<(), String> {
    let clip = storage
        .get_clip(id)?
        .ok_or_else(|| format!("Clip {id} not found"))?;

    match clip.kind {
        ClipKind::Image => {
            let (bytes, _w, _h) = storage
                .get_clip_image_bytes(id)?
                .ok_or_else(|| format!("Image bytes missing for clip {id}"))?;
            paste_engine::write_image_png_to_clipboard(&bytes)
        }
        ClipKind::Text | ClipKind::Link | ClipKind::Code => {
            paste_engine::write_text_to_clipboard(&clip.content_text)
        }
    }
}

#[tauri::command]
pub fn list_clips(state: State<'_, AppState>, query: ClipQuery) -> Result<Vec<ClipItem>, String> {
    state.storage.list_clips(&query)
}

#[tauri::command]
pub fn list_pinned(state: State<'_, AppState>) -> Result<Vec<ClipItem>, String> {
    state.storage.list_pinned()
}

#[tauri::command]
pub fn list_categories(state: State<'_, AppState>) -> Result<Vec<CategoryItem>, String> {
    state.storage.list_categories()
}

#[tauri::command]
pub fn get_state_snapshot(
    state: State<'_, AppState>,
    query: ClipQuery,
) -> Result<AppStateSnapshot, String> {
    let clips = state.storage.list_clips(&query)?;
    let pinned = state.storage.list_pinned()?;
    let categories = state.storage.list_categories()?;
    let total_count = state.storage.total_count()?;
    let winv_active = hotkey_winv::is_hook_active() && hotkey_winv::is_hook_enabled();

    Ok(AppStateSnapshot {
        clips,
        pinned,
        categories,
        total_count,
        winv_active,
    })
}

#[tauri::command]
pub fn paste_clip(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    write_clip_to_clipboard(&state.storage, id)?;
    let target = clipboard_monitor::last_external_hwnd();
    hide_popup(&app);

    std::thread::Builder::new()
        .name("paste-ctrl-v".to_string())
        .spawn(move || {
            let _ = paste_engine::focus_hwnd_and_send_ctrl_v(target);
        })
        .map_err(|e| format!("Failed to spawn paste thread: {e}"))?;

    Ok(())
}

#[tauri::command]
pub fn copy_clip(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    write_clip_to_clipboard(&state.storage, id)
}

#[tauri::command]
pub fn toggle_pin(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    pin_label: Option<String>,
) -> Result<ClipItem, String> {
    let item = state.storage.toggle_pin(id, pin_label)?;
    emit_clipboard_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn update_pin_label(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    pin_label: Option<String>,
) -> Result<ClipItem, String> {
    let item = state.storage.update_pin_label(id, pin_label)?;
    emit_clipboard_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn set_clip_category(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    category: String,
) -> Result<ClipItem, String> {
    let item = state.storage.set_clip_category(id, &category)?;
    emit_clipboard_updated(&app);
    Ok(item)
}

#[tauri::command]
pub fn delete_clip(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.storage.delete_clip(id)?;
    emit_clipboard_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_unpinned(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    let count = state.storage.delete_unpinned()?;
    emit_clipboard_updated(&app);
    Ok(count)
}

#[tauri::command]
pub fn delete_all(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    let count = state.storage.delete_all()?;
    emit_clipboard_updated(&app);
    Ok(count)
}

#[tauri::command]
pub fn create_category(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Result<CategoryItem, String> {
    let category = state.storage.create_category(&name)?;
    emit_clipboard_updated(&app);
    Ok(category)
}

#[tauri::command]
pub fn delete_category(
    app: AppHandle,
    state: State<'_, AppState>,
    slug: String,
) -> Result<(), String> {
    state.storage.delete_category(&slug)?;
    emit_clipboard_updated(&app);
    Ok(())
}

#[tauri::command]
pub fn hide_window(app: AppHandle) -> Result<(), String> {
    hide_popup(&app);
    Ok(())
}

#[tauri::command]
pub fn show_window_near_cursor(app: AppHandle) -> Result<(), String> {
    position_and_show_near_cursor(&app);
    Ok(())
}

#[tauri::command]
pub fn get_clip_full_image(state: State<'_, AppState>, id: i64) -> Result<Option<String>, String> {
    state.storage.get_clip_full_image_data_url(id)
}

#[tauri::command]
pub fn get_migration_status(state: State<'_, AppState>) -> Result<Option<MigrationReport>, String> {
    state.storage.load_migration_report()
}

#[tauri::command]
pub fn restore_ms_clipboard() -> Result<(), String> {
    ms_migration::restore_ms_clipboard_history_registry()
}
