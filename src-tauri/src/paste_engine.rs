//! Win32 clipboard writer and focus-restoring `Ctrl+V` paste engine.

use std::thread;
use std::time::{Duration, Instant};

use image::ImageFormat;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow, SetForegroundWindow,
    ShowWindow, SW_RESTORE,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

const OPEN_CLIPBOARD_RETRIES: usize = 8;
const OPEN_CLIPBOARD_RETRY_DELAY_MS: u64 = 20;
const FOCUS_SETTLE_DELAY_MS: u64 = 55;
const MODIFIER_RELEASE_TIMEOUT_MS: u64 = 800;

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn open_clipboard_with_retry() -> Result<ClipboardGuard, String> {
    let mut last_err = String::new();
    for attempt in 0..OPEN_CLIPBOARD_RETRIES {
        match unsafe { OpenClipboard(HWND::default()) } {
            Ok(()) => return Ok(ClipboardGuard),
            Err(e) => {
                last_err = e.to_string();
                if attempt + 1 < OPEN_CLIPBOARD_RETRIES {
                    thread::sleep(Duration::from_millis(OPEN_CLIPBOARD_RETRY_DELAY_MS));
                }
            }
        }
    }
    Err(format!(
        "failed to open clipboard after {OPEN_CLIPBOARD_RETRIES} attempts: {last_err}"
    ))
}

fn set_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("cannot write empty buffer to clipboard".to_string());
    }
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }
        .map_err(|e| format!("GlobalAlloc failed: {e}"))?;

    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        let _ = unsafe { GlobalFree(hglobal) };
        return Err("GlobalLock returned null".to_string());
    }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        let _ = GlobalUnlock(hglobal);
    }

    if let Err(e) = unsafe { SetClipboardData(format, HANDLE(hglobal.0)) } {
        let _ = unsafe { GlobalFree(hglobal) };
        return Err(format!("SetClipboardData({format}) failed: {e}"));
    }
    Ok(())
}

/// Writes UTF-16 text to the Windows clipboard while suppressing self-capture in the monitor.
pub fn write_text_to_clipboard(text: &str) -> Result<(), String> {
    crate::clipboard_monitor::mark_self_write();

    let _guard = open_clipboard_with_retry()?;
    unsafe { EmptyClipboard() }.map_err(|e| format!("EmptyClipboard failed: {e}"))?;

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0u16)).collect();
    let mut bytes = Vec::with_capacity(wide.len() * 2);
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }

    set_clipboard_bytes(CF_UNICODETEXT, &bytes)?;
    crate::clipboard_monitor::mark_self_write();
    Ok(())
}

/// Decodes `png_bytes` and writes both `CF_DIB` and `"PNG"` to the Windows clipboard.
pub fn write_image_png_to_clipboard(png_bytes: &[u8]) -> Result<(), String> {
    crate::clipboard_monitor::mark_self_write();

    let img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
        .map_err(|e| format!("failed to decode PNG image: {e}"))?;
    let rgba = img.to_rgba8();
    let width = rgba.width();
    let height = rgba.height();
    if width == 0 || height == 0 {
        return Err("image has zero dimensions".to_string());
    }

    let pixel_bytes_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or_else(|| "image byte size overflow".to_string())?;
    let bi_size_image =
        u32::try_from(pixel_bytes_len).map_err(|_| "image exceeds 4 GiB DIB limit".to_string())?;

    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: i32::try_from(width).map_err(|_| "image width overflow".to_string())?,
        biHeight: i32::try_from(height).map_err(|_| "image height overflow".to_string())?,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: bi_size_image,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let mut dib = Vec::with_capacity(header.biSize as usize + pixel_bytes_len);
    dib.extend_from_slice(&header.biSize.to_le_bytes());
    dib.extend_from_slice(&header.biWidth.to_le_bytes());
    dib.extend_from_slice(&header.biHeight.to_le_bytes());
    dib.extend_from_slice(&header.biPlanes.to_le_bytes());
    dib.extend_from_slice(&header.biBitCount.to_le_bytes());
    dib.extend_from_slice(&header.biCompression.to_le_bytes());
    dib.extend_from_slice(&header.biSizeImage.to_le_bytes());
    dib.extend_from_slice(&header.biXPelsPerMeter.to_le_bytes());
    dib.extend_from_slice(&header.biYPelsPerMeter.to_le_bytes());
    dib.extend_from_slice(&header.biClrUsed.to_le_bytes());
    dib.extend_from_slice(&header.biClrImportant.to_le_bytes());

    let raw = rgba.as_raw();
    let row_len = width as usize * 4;
    for y in (0..height as usize).rev() {
        let row = &raw[y * row_len..(y + 1) * row_len];
        for px in row.as_chunks::<4>().0 {
            dib.push(px[2]);
            dib.push(px[1]);
            dib.push(px[0]);
            dib.push(px[3]);
        }
    }

    let _guard = open_clipboard_with_retry()?;
    unsafe { EmptyClipboard() }.map_err(|e| format!("EmptyClipboard failed: {e}"))?;

    set_clipboard_bytes(CF_DIB, &dib)?;

    let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if png_fmt != 0 {
        let _ = set_clipboard_bytes(png_fmt, png_bytes);
    }

    crate::clipboard_monitor::mark_self_write();
    Ok(())
}

/// Returns `true` if `hwnd` belongs to the current process.
pub fn is_own_hwnd(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd as *mut core::ffi::c_void), Some(&mut pid));
    }
    pid != 0 && pid == std::process::id()
}

/// Captures the currently active foreground window into `clipboard_monitor` if it belongs
/// to an external process.
pub fn capture_current_external_foreground() {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return;
    }
    let raw = hwnd.0 as isize;
    if !is_own_hwnd(raw) {
        crate::clipboard_monitor::record_foreground_hwnd(raw);
    }
}

fn any_modifier_down() -> bool {
    const MODS: &[VIRTUAL_KEY] = &[
        VK_LWIN,
        VK_RWIN,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
    ];
    unsafe {
        MODS.iter()
            .any(|vk| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0)
    }
}

fn wait_for_modifiers_released(timeout_ms: u64) {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while any_modifier_down() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(15));
    }
}

/// Waits for physical modifier keys to release, reliably restores focus to `target_hwnd`
/// using `AttachThreadInput` + `SetForegroundWindow`, and sends synthetic `Ctrl+V`.
pub fn focus_hwnd_and_send_ctrl_v(target_hwnd: isize) -> Result<(), String> {
    wait_for_modifiers_released(MODIFIER_RELEASE_TIMEOUT_MS);

    if target_hwnd != 0 {
        let hwnd = HWND(target_hwnd as *mut core::ffi::c_void);
        if unsafe { IsWindow(hwnd) }.as_bool() {
            unsafe {
                let cur_tid = GetCurrentThreadId();
                let fg_hwnd = GetForegroundWindow();
                let fg_tid = if !fg_hwnd.0.is_null() {
                    GetWindowThreadProcessId(fg_hwnd, None)
                } else {
                    0
                };
                let attached = fg_tid != 0
                    && fg_tid != cur_tid
                    && AttachThreadInput(cur_tid, fg_tid, true).as_bool();

                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);

                if attached {
                    let _ = AttachThreadInput(cur_tid, fg_tid, false);
                }
            }
            thread::sleep(Duration::from_millis(FOCUS_SETTLE_DELAY_MS));
        }
    }

    let inputs = [
        keyboard_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        keyboard_input(VK_V, KEYBD_EVENT_FLAGS(0)),
        keyboard_input(VK_V, KEYEVENTF_KEYUP),
        keyboard_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];

    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        return Err(format!(
            "SendInput only sent {sent} of {} Ctrl+V events",
            inputs.len()
        ));
    }
    Ok(())
}

fn keyboard_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
