//! Tauri IPC command handlers and shared popup window positioning/sizing helpers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, LogicalSize, Manager, Monitor, PhysicalPosition, State};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, IsWindowVisible};
use windows_core::{w, PCWSTR};

use crate::clipboard_monitor::{self, MonitorHandle};
use crate::config::{
    AppConfig, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};
use crate::hotkey_winv::{self, WinVHookHandle};
use crate::models::{
    AppSettings, AppStateSnapshot, CategoryItem, CategoryRule, ClipItem, ClipKind, ClipQuery,
    MigrationReport,
};
use crate::ms_migration;
use crate::paste_engine;
use crate::storage::Storage;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE_NAME: PCWSTR = w!("ClipboardForWindows");
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);
const DWMWA_SYSTEMBACKDROP_TYPE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(38);
const DWMSBT_NONE: u32 = 1;
const DWMSBT_TRANSIENTWINDOW: u32 = 3;

const POPUP_EDGE_MARGIN_PX: i32 = 8;
const POPUP_CURSOR_OFFSET_PX: i32 = 6;

static PROGRAMMATIC_BOUNDS_UPDATE: AtomicBool = AtomicBool::new(false);
static POPUP_VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn is_popup_really_visible(app: &AppHandle) -> bool {
    if let Some(window) = app.get_webview_window("main") {
        if let Ok(hwnd) = window.hwnd() {
            let win_vis = unsafe { IsWindowVisible(HWND(hwnd.0)) }.as_bool();
            if win_vis {
                return true;
            }
        }
        if window.is_visible().unwrap_or(false) {
            return true;
        }
    }
    POPUP_VISIBLE.load(Ordering::SeqCst)
}

pub fn match_category_rule(kind: ClipKind, text: &str, rules: &[CategoryRule]) -> Option<String> {
    let char_len = text.chars().count();
    let lower = text.to_lowercase();
    for rule in rules {
        if !rule.enabled || rule.category_slug.trim().is_empty() {
            continue;
        }
        let kind_ok = match rule.match_kind.as_str() {
            "any" | "" => true,
            "text" => kind == ClipKind::Text,
            "link" => kind == ClipKind::Link,
            "code" => kind == ClipKind::Code,
            "image" => kind == ClipKind::Image,
            _ => true,
        };
        if !kind_ok {
            continue;
        }
        if let Some(min) = rule.min_chars {
            if rule.strict_bounds {
                if char_len <= min {
                    continue;
                }
            } else if char_len < min {
                continue;
            }
        }
        if let Some(max) = rule.max_chars {
            if rule.strict_bounds {
                if char_len >= max {
                    continue;
                }
            } else if char_len > max {
                continue;
            }
        }
        if let Some(sub) = rule.contains.as_deref() {
            let trimmed = sub.trim().to_lowercase();
            if !trimmed.is_empty() && !lower.contains(&trimmed) {
                continue;
            }
        }
        return Some(rule.category_slug.clone());
    }
    None
}

/// Applies true transparent glass (default) or native Windows 11 Acrylic backdrop.
///
/// Why this fixes opaque "translucent" mode:
/// Legacy `window_vibrancy::apply_acrylic` (`SetWindowCompositionAttribute`) paints a
/// solid opaque surface on many Windows 11 builds/drivers or when Transparency Effects
/// are disabled, and stacks an extra tint on top of CSS alpha. With `glass_blur == false`,
/// we clear DWM backdrop (`DWMSBT_NONE`) and set WebView2 background to `(0, 0, 0, 0)` so
/// CSS alpha renders with guaranteed true see-through transparency across all Windows 10/11 PCs.
pub fn apply_backdrop_for_settings(
    window: &tauri::WebviewWindow,
    theme: &str,
    dark_mode: bool,
    glass_blur: bool,
    translucency: u8,
) {
    let _ = window_vibrancy::clear_mica(window);
    let _ = window_vibrancy::clear_acrylic(window);

    let effective_dark = theme == "dark" || (theme == "translucent" && dark_mode);
    let t = translucency.clamp(8, 96);

    let hwnd_opt = window.hwnd().ok().map(|h| HWND(h.0));

    if theme == "translucent" {
        let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));

        if glass_blur {
            // Prefer native Windows 11 Acrylic (DWMSBT_TRANSIENTWINDOW); fall back to legacy Win10 Acrylic.
            let win11_ok = hwnd_opt
                .map(|hwnd| unsafe {
                    let backdrop = DWMSBT_TRANSIENTWINDOW;
                    DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        &backdrop as *const _ as *const core::ffi::c_void,
                        std::mem::size_of_val(&backdrop) as u32,
                    )
                    .is_ok()
                })
                .unwrap_or(false);

            if !win11_ok {
                let alpha = ((t as f32 / 100.0) * 110.0).round().clamp(10.0, 140.0) as u8;
                let tint = if effective_dark {
                    (18, 22, 32, alpha)
                } else {
                    (242, 246, 252, alpha)
                };
                let _ = window_vibrancy::apply_acrylic(window, Some(tint));
            }
        } else if let Some(hwnd) = hwnd_opt {
            // Pure see-through transparency: disable DWM backdrop tint so WebView2's alpha
            // composites directly over underlying windows at the exact slider opacity.
            let backdrop = DWMSBT_NONE;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&backdrop) as u32,
                );
            }
        }
    } else {
        if let Some(hwnd) = hwnd_opt {
            let backdrop = DWMSBT_NONE;
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&backdrop) as u32,
                );
            }
        }
        if effective_dark {
            let _ = window.set_background_color(Some(tauri::window::Color(20, 24, 33, 255)));
        } else {
            let _ = window.set_background_color(Some(tauri::window::Color(246, 248, 252, 255)));
        }
    }

    if let Some(hwnd) = hwnd_opt {
        let corner = DWMWCP_ROUND;
        let dark_val: u32 = if effective_dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&corner) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const core::ffi::c_void,
                std::mem::size_of_val(&dark_val) as u32,
            );
        }
    }
}

fn set_startup_registry(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if status != ERROR_SUCCESS {
            return Err(format!("Failed to open HKCU Run key ({:?})", status));
        }

        let res = if enabled {
            let exe =
                std::env::current_exe().map_err(|e| format!("Failed to locate executable: {e}"))?;
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let utf16: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = core::slice::from_raw_parts(utf16.as_ptr() as *const u8, utf16.len() * 2);
            let s = RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes));
            if s == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("Failed to write startup entry ({:?})", s))
            }
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        res
    }
}

pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub storage: Storage,
    pub monitor: Mutex<Option<MonitorHandle>>,
    pub hook: Mutex<Option<WinVHookHandle>>,
}

impl AppState {
    pub fn stop_background_services(&self) {
        if let Ok(cfg) = self.config.lock() {
            let _ = cfg.save();
        }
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

pub fn is_programmatic_bounds_update() -> bool {
    PROGRAMMATIC_BOUNDS_UPDATE.load(Ordering::SeqCst)
}

pub fn record_user_resize(app: &AppHandle, logical_w: u32, logical_h: u32) {
    if is_programmatic_bounds_update() {
        return;
    }
    if logical_w < MIN_WINDOW_WIDTH || logical_h < MIN_WINDOW_HEIGHT {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut cfg) = state.config.lock() {
            cfg.window_width = logical_w;
            cfg.window_height = logical_h;
        }
    }
}

pub fn record_user_move(app: &AppHandle, phys_x: i32, phys_y: i32) {
    if is_programmatic_bounds_update() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut cfg) = state.config.lock() {
            cfg.window_x = Some(phys_x);
            cfg.window_y = Some(phys_y);
        }
    }
}

pub fn position_and_show_near_cursor(app: &AppHandle) {
    paste_engine::capture_current_external_foreground();

    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    let (saved_w, saved_h, saved_pos) = app
        .try_state::<AppState>()
        .and_then(|s| {
            s.config.lock().ok().map(|c| {
                let pos = match (c.window_x, c.window_y) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => None,
                };
                (c.window_width, c.window_height, pos)
            })
        })
        .unwrap_or((DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT, None));

    PROGRAMMATIC_BOUNDS_UPDATE.store(true, Ordering::SeqCst);

    let _ = window.set_size(LogicalSize::new(saved_w as f64, saved_h as f64));

    let mut pt = POINT::default();
    let has_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();

    let monitors = window.available_monitors().unwrap_or_default();

    let active_monitor = if let Some((sx, sy)) = saved_pos {
        find_monitor_containing_point(&monitors, sx + 40, sy + 20)
            .or_else(|| {
                if has_cursor {
                    find_monitor_containing_point(&monitors, pt.x, pt.y)
                } else {
                    None
                }
            })
            .or_else(|| window.current_monitor().ok().flatten())
            .or_else(|| window.primary_monitor().ok().flatten())
    } else if has_cursor {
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
            Ok(size) if size.width > 0 && size.height > 0 => {
                (size.width as i32, size.height as i32)
            }
            _ => (
                (saved_w as f64 * scale).round() as i32,
                (saved_h as f64 * scale).round() as i32,
            ),
        };

        let wa = monitor.work_area();
        let wa_left = wa.position.x;
        let wa_top = wa.position.y;
        let wa_right = wa_left + wa.size.width as i32;
        let wa_bottom = wa_top + wa.size.height as i32;

        let margin = (POPUP_EDGE_MARGIN_PX as f64 * scale).round() as i32;
        let offset = (POPUP_CURSOR_OFFSET_PX as f64 * scale).round() as i32;

        let (desired_x, desired_y) = if let Some((sx, sy)) = saved_pos {
            (sx, sy)
        } else if has_cursor {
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

    PROGRAMMATIC_BOUNDS_UPDATE.store(false, Ordering::SeqCst);

    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    POPUP_VISIBLE.store(true, Ordering::SeqCst);
    let _ = window.emit("popup-shown", ());
}

pub fn reset_window_bounds_internal(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut cfg) = state.config.lock() {
            cfg.window_width = DEFAULT_WINDOW_WIDTH;
            cfg.window_height = DEFAULT_WINDOW_HEIGHT;
            cfg.window_x = None;
            cfg.window_y = None;
            let _ = cfg.save();
        }
    }
    if let Some(window) = app.get_webview_window("main") {
        PROGRAMMATIC_BOUNDS_UPDATE.store(true, Ordering::SeqCst);
        let _ = window.set_size(LogicalSize::new(
            DEFAULT_WINDOW_WIDTH as f64,
            DEFAULT_WINDOW_HEIGHT as f64,
        ));
        PROGRAMMATIC_BOUNDS_UPDATE.store(false, Ordering::SeqCst);
        if window.is_visible().unwrap_or(false) {
            position_and_show_near_cursor(app);
        }
    }
}

pub fn hide_popup(app: &AppHandle) {
    hotkey_winv::clear_transient_state();
    POPUP_VISIBLE.store(false, Ordering::SeqCst);

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(cfg) = state.config.lock() {
            let _ = cfg.save();
        }
    }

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
pub fn reorder_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    ordered_ids: Vec<i64>,
) -> Result<(), String> {
    state.storage.reorder_pinned(&ordered_ids)?;
    emit_clipboard_updated(&app);
    Ok(())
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
pub fn restore_default_categories(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<CategoryItem>, String> {
    let cats = state.storage.restore_default_categories()?;
    emit_clipboard_updated(&app);
    Ok(cats)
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
pub fn reset_window_bounds(app: AppHandle) -> Result<(), String> {
    reset_window_bounds_internal(&app);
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

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let cfg = state
        .config
        .lock()
        .map_err(|_| "Failed to lock config".to_string())?;
    Ok(AppSettings {
        theme: cfg.theme.clone(),
        dark_mode: cfg.dark_mode,
        glass_blur: cfg.glass_blur,
        accent_color: cfg.accent_color.clone(),
        translucency: cfg.translucency,
        winv_enabled: hotkey_winv::is_hook_enabled(),
        start_with_windows: cfg.start_with_windows,
        max_history_items: cfg.max_history_items,
        image_hover_delay_ms: cfg.image_hover_delay_ms,
        category_rules: cfg.category_rules.clone(),
    })
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let theme = match settings.theme.as_str() {
        "translucent" | "light" | "dark" => settings.theme.clone(),
        _ => "translucent".to_string(),
    };
    let dark_mode = if theme == "dark" {
        true
    } else if theme == "light" {
        false
    } else {
        settings.dark_mode
    };
    let glass_blur = theme == "translucent" && settings.glass_blur;
    let translucency = settings.translucency.clamp(8, 96);
    let accent_color = if settings.accent_color.starts_with('#') && settings.accent_color.len() == 7
    {
        settings.accent_color.clone()
    } else {
        "#2563eb".to_string()
    };
    let max_history_items = settings.max_history_items.clamp(100, 50_000);
    let image_hover_delay_ms = if settings.image_hover_delay_ms == 0 {
        0
    } else {
        settings.image_hover_delay_ms.clamp(500, 15_000)
    };

    let _ = set_startup_registry(settings.start_with_windows);
    hotkey_winv::set_hook_enabled(settings.winv_enabled);

    let updated = AppSettings {
        theme: theme.clone(),
        dark_mode,
        glass_blur,
        accent_color: accent_color.clone(),
        translucency,
        winv_enabled: settings.winv_enabled,
        start_with_windows: settings.start_with_windows,
        max_history_items,
        image_hover_delay_ms,
        category_rules: settings.category_rules,
    };

    {
        let mut cfg = state
            .config
            .lock()
            .map_err(|_| "Failed to lock config".to_string())?;
        cfg.theme = updated.theme.clone();
        cfg.dark_mode = updated.dark_mode;
        cfg.glass_blur = updated.glass_blur;
        cfg.accent_color = updated.accent_color.clone();
        cfg.translucency = updated.translucency;
        cfg.winv_enabled = updated.winv_enabled;
        cfg.start_with_windows = updated.start_with_windows;
        cfg.max_history_items = updated.max_history_items;
        cfg.image_hover_delay_ms = updated.image_hover_delay_ms;
        cfg.category_rules = updated.category_rules.clone();
        cfg.save()?;
    }

    if let Some(window) = app.get_webview_window("main") {
        apply_backdrop_for_settings(
            &window,
            &updated.theme,
            updated.dark_mode,
            updated.glass_blur,
            updated.translucency,
        );
        let _ = window.emit("settings-updated", &updated);
    }

    Ok(updated)
}

#[tauri::command]
pub fn apply_category_rules_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let rules = state
        .config
        .lock()
        .map_err(|_| "Failed to lock config".to_string())?
        .category_rules
        .clone();
    let valid_slugs: std::collections::HashSet<String> = state
        .storage
        .list_categories()?
        .into_iter()
        .map(|c| c.slug)
        .collect();

    let clips = state.storage.list_clips(&ClipQuery {
        search: None,
        category: None,
        limit: Some(10_000),
        offset: Some(0),
    })?;

    let mut updated_count = 0usize;
    for clip in clips {
        if let Some(target_slug) = match_category_rule(clip.kind, &clip.content_text, &rules) {
            if valid_slugs.contains(&target_slug)
                && clip.category != target_slug
                && state
                    .storage
                    .set_clip_category(clip.id, &target_slug)
                    .is_ok()
            {
                updated_count += 1;
            }
        }
    }

    emit_clipboard_updated(&app);
    Ok(updated_count)
}

#[tauri::command]
pub fn open_data_folder(state: State<'_, AppState>) -> Result<(), String> {
    let data_dir = state
        .config
        .lock()
        .map_err(|_| "Failed to lock config".to_string())?
        .data_dir
        .clone();
    let _ = std::fs::create_dir_all(&data_dir);
    std::process::Command::new("explorer.exe")
        .arg(&data_dir)
        .spawn()
        .map_err(|e| format!("Failed to open data folder: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn rule(
        id: &str,
        category_slug: &str,
        match_kind: &str,
        min_chars: Option<usize>,
        max_chars: Option<usize>,
        strict_bounds: bool,
        contains: Option<&str>,
        enabled: bool,
    ) -> CategoryRule {
        CategoryRule {
            id: id.to_string(),
            category_slug: category_slug.to_string(),
            match_kind: match_kind.to_string(),
            min_chars,
            max_chars,
            strict_bounds,
            contains: contains.map(str::to_string),
            enabled,
        }
    }

    #[test]
    fn match_category_rule_handles_strict_and_inclusive_bounds() {
        let strict_rules = vec![rule(
            "r1",
            "notes",
            "text",
            Some(5),
            Some(10),
            true,
            None,
            true,
        )];
        assert_eq!(
            match_category_rule(ClipKind::Text, "12345", &strict_rules),
            None
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "123456", &strict_rules).as_deref(),
            Some("notes")
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "123456789", &strict_rules).as_deref(),
            Some("notes")
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "1234567890", &strict_rules),
            None
        );

        let inclusive_rules = vec![rule(
            "r2",
            "notes",
            "text",
            Some(5),
            Some(10),
            false,
            None,
            true,
        )];
        assert_eq!(
            match_category_rule(ClipKind::Text, "12345", &inclusive_rules).as_deref(),
            Some("notes")
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "1234567890", &inclusive_rules).as_deref(),
            Some("notes")
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "1234", &inclusive_rules),
            None
        );
    }

    #[test]
    fn match_category_rule_filters_kind_substring_enabled_and_priority() {
        let rules = vec![
            rule("disabled", "ignored", "any", None, None, false, None, false),
            rule("empty", "   ", "any", None, None, false, None, true),
            rule(
                "sql",
                "queries",
                "code",
                None,
                None,
                false,
                Some("SELECT"),
                true,
            ),
            rule(
                "any-https",
                "urls",
                "any",
                None,
                None,
                false,
                Some("https://"),
                true,
            ),
        ];

        assert_eq!(
            match_category_rule(ClipKind::Code, "select * from clips", &rules).as_deref(),
            Some("queries")
        );
        // Same text marked as Text does not satisfy the `code` kind filter.
        assert_eq!(
            match_category_rule(ClipKind::Text, "select * from clips", &rules),
            None
        );
        assert_eq!(
            match_category_rule(ClipKind::Link, "HTTPS://example.com", &rules).as_deref(),
            Some("urls")
        );
        assert_eq!(
            match_category_rule(ClipKind::Text, "plain note", &rules),
            None
        );
    }
}
