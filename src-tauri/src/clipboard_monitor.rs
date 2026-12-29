//! Background Win32 clipboard monitor using a hidden message-only window (`HWND_MESSAGE`)
//! and `AddClipboardFormatListener` for zero-polling `WM_CLIPBOARDUPDATE` capture.

use std::cell::RefCell;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use image::{DynamicImage, ImageFormat};
use sha2::{Digest, Sha256};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{BI_BITFIELDS, HBRUSH};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowTextW, GetWindowThreadProcessId, PostThreadMessageW, RegisterClassExW,
    TranslateMessage, HCURSOR, HICON, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CLIPBOARDUPDATE, WM_QUIT, WNDCLASSEXW, WNDCLASS_STYLES,
};

use crate::models::{ClipKind, NewClipInput};

// Standard Win32 clipboard format constants (defined locally so we don't depend on Win32_System_Ole).
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
const BI_ALPHABITFIELDS: u32 = 6;

const SELF_WRITE_IGNORE_WINDOW_MS: u64 = 650;
const OPEN_CLIPBOARD_RETRIES: usize = 5;
const OPEN_CLIPBOARD_RETRY_DELAY_MS: u64 = 25;
const MAX_RAW_DIB_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 16_384;
const PREVIEW_MAX_CHARS: usize = 240;

static IGNORE_NEXT_UPDATE: AtomicBool = AtomicBool::new(false);
static IGNORE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static LAST_EXTERNAL_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static MONITOR_CTX: RefCell<Option<MonitorContext>> = const { RefCell::new(None) };
}

struct MonitorContext {
    thumb_max_w: u32,
    thumb_max_h: u32,
    max_image_bytes: usize,
    last_seq: u32,
    on_clip: Arc<dyn Fn(NewClipInput) + Send + Sync>,
}

/// Handle controlling the lifetime of the background clipboard listener thread.
pub struct MonitorHandle {
    thread_id: u32,
    hwnd: isize,
    stopped: AtomicBool,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl MonitorHandle {
    /// Returns the native `HWND` value of the hidden message-only monitor window.
    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// Stops the clipboard listener thread cleanly by posting `WM_QUIT` and joining it.
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.thread_id != 0 {
            // SAFETY: `thread_id` is the OS thread ID of our message-loop thread.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for MonitorHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Explicitly ignores (or stops ignoring) the next single `WM_CLIPBOARDUPDATE` notification.
pub fn set_ignore_next_update(ignore: bool) {
    IGNORE_NEXT_UPDATE.store(ignore, Ordering::SeqCst);
    if !ignore {
        IGNORE_UNTIL_MS.store(0, Ordering::SeqCst);
    }
}

/// Marks that our application is writing to the clipboard so updates arriving within ~650ms
/// are ignored and never self-captured back into history.
pub fn mark_self_write() {
    let until = now_ms().saturating_add(SELF_WRITE_IGNORE_WINDOW_MS);
    IGNORE_UNTIL_MS.store(until, Ordering::SeqCst);
    IGNORE_NEXT_UPDATE.store(true, Ordering::SeqCst);
}

/// Returns `true` if the current clipboard update should be ignored due to a recent self-write.
pub fn should_ignore_update() -> bool {
    let flag = IGNORE_NEXT_UPDATE.swap(false, Ordering::SeqCst);
    let within_window = now_ms() <= IGNORE_UNTIL_MS.load(Ordering::SeqCst);
    flag || within_window
}

/// Returns the last recorded foreground window handle belonging to an external process.
pub fn last_external_hwnd() -> isize {
    LAST_EXTERNAL_HWND.load(Ordering::SeqCst)
}

/// Records `hwnd` as the most recent external foreground window if it is non-zero and does
/// not belong to our own process.
pub fn record_foreground_hwnd(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let mut pid: u32 = 0;
    // SAFETY: `GetWindowThreadProcessId` safely validates `hwnd` and writes to `pid`.
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd as *mut core::ffi::c_void), Some(&mut pid));
    }
    if pid != 0 && pid != std::process::id() {
        LAST_EXTERNAL_HWND.store(hwnd, Ordering::SeqCst);
    }
}

/// Classifies captured text into `Link`, `Code`, or plain `Text` using fast heuristics.
pub fn classify_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ClipKind::Text;
    }

    // Single-line URL / link check (no internal whitespace).
    if !trimmed.contains(char::is_whitespace) {
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ftp://")
            || lower.starts_with("mailto:")
        {
            return ClipKind::Link;
        }
    }

    // Unambiguous code/CLI markers.
    const CODE_MARKERS: &[&str] = &[
        "fn ",
        "pub ",
        "const ",
        "let ",
        "import ",
        "export ",
        "def ",
        "class ",
        "struct ",
        "impl ",
        "SELECT ",
        "INSERT ",
        "UPDATE ",
        "DELETE ",
        "CREATE TABLE",
        "docker ",
        "cargo ",
        "git ",
        "npm ",
        "pnpm ",
        "yarn ",
        "=>",
        "::",
        "</",
        "#!/",
        "$ ",
        "```",
    ];
    if CODE_MARKERS.iter().any(|m| trimmed.contains(m)) {
        return ClipKind::Code;
    }

    // Brace blocks with typical code delimiters.
    if trimmed.contains('{')
        && trimmed.contains('}')
        && (trimmed.contains('\n') || trimmed.contains(';') || trimmed.contains(':'))
    {
        return ClipKind::Code;
    }

    // Multi-line heuristic: at least two lines ending with code punctuation or starting with comments/indents.
    let mut lines = trimmed.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next();
    let second = lines.next();
    if first.is_some() && second.is_some() {
        let code_like_lines = trimmed
            .lines()
            .filter(|line| {
                let lt = line.trim();
                !lt.is_empty()
                    && (lt.ends_with(';')
                        || lt.ends_with('{')
                        || lt.ends_with('}')
                        || lt.starts_with("//")
                        || lt.starts_with("/*")
                        || lt.starts_with("-- ")
                        || lt.starts_with("==")
                        || line.starts_with("    ")
                        || line.starts_with('\t'))
            })
            .count();
        if code_like_lines >= 2 {
            return ClipKind::Code;
        }
    }

    ClipKind::Text
}

/// Collapses whitespace/newlines cleanly and truncates safely at a Unicode char boundary.
pub fn make_preview_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let count = collapsed.chars().count();
    if count <= max_chars {
        return collapsed;
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = chars.by_ref().take(keep).collect();
    let trimmed_len = out.trim_end().len();
    out.truncate(trimmed_len);
    out.push('…');
    out
}

/// Computes lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Encodes `img` to canonical full PNG bytes and generates a proportionally scaled
/// `data:image/png;base64,...` thumbnail URL.
///
/// Returns `(full_png_bytes, width, height, thumb_data_url)`.
pub fn encode_image_and_thumb(
    img: &DynamicImage,
    thumb_max_w: u32,
    thumb_max_h: u32,
) -> Result<(Vec<u8>, u32, u32, String), String> {
    let width = img.width();
    let height = img.height();
    if width == 0 || height == 0 {
        return Err("image has zero dimensions".to_string());
    }

    let mut full_png = Vec::new();
    img.write_to(&mut Cursor::new(&mut full_png), ImageFormat::Png)
        .map_err(|e| format!("failed to encode full PNG: {e}"))?;

    let max_w = thumb_max_w.max(1);
    let max_h = thumb_max_h.max(1);
    let thumb_img = if width > max_w || height > max_h {
        img.thumbnail(max_w, max_h)
    } else {
        img.clone()
    };

    let mut thumb_png = Vec::new();
    thumb_img
        .write_to(&mut Cursor::new(&mut thumb_png), ImageFormat::Png)
        .map_err(|e| format!("failed to encode thumbnail PNG: {e}"))?;

    let thumb_data_url = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&thumb_png)
    );
    Ok((full_png, width, height, thumb_data_url))
}

/// Starts the Win32 clipboard listener on a dedicated background thread.
///
/// Returns once the hidden `HWND_MESSAGE` window is created and registered with
/// `AddClipboardFormatListener`, or returns an error if initialization fails.
pub fn start_clipboard_monitor<F>(
    thumb_max_w: u32,
    thumb_max_h: u32,
    max_image_bytes: usize,
    on_clip: F,
) -> Result<MonitorHandle, String>
where
    F: Fn(NewClipInput) + Send + Sync + 'static,
{
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(u32, isize), String>>(1);
    let on_clip_arc: Arc<dyn Fn(NewClipInput) + Send + Sync> = Arc::new(on_clip);

    let join = thread::Builder::new()
        .name("clipboard-monitor".to_string())
        .spawn(move || {
            let thread_id = unsafe { GetCurrentThreadId() };
            let hwnd = match create_monitor_window() {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };

            // SAFETY: `hwnd` is a valid window owned by the current thread.
            if let Err(e) = unsafe { AddClipboardFormatListener(hwnd) } {
                let _ = unsafe { DestroyWindow(hwnd) };
                let _ = ready_tx.send(Err(format!("AddClipboardFormatListener failed: {e}")));
                return;
            }

            let initial_seq = unsafe { GetClipboardSequenceNumber() };
            MONITOR_CTX.with(|cell| {
                *cell.borrow_mut() = Some(MonitorContext {
                    thumb_max_w,
                    thumb_max_h,
                    max_image_bytes,
                    last_seq: initial_seq,
                    on_clip: on_clip_arc,
                });
            });

            let _ = ready_tx.send(Ok((thread_id, hwnd.0 as isize)));

            let mut msg = MSG::default();
            loop {
                // SAFETY: Standard Win32 message pump for this thread's hidden window.
                let ret = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
                if ret.0 <= 0 {
                    break;
                }
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            // SAFETY: Clean up listener and window on the thread that created them.
            unsafe {
                let _ = RemoveClipboardFormatListener(hwnd);
                let _ = DestroyWindow(hwnd);
            }
            MONITOR_CTX.with(|cell| {
                *cell.borrow_mut() = None;
            });
        })
        .map_err(|e| format!("failed to spawn clipboard monitor thread: {e}"))?;

    match ready_rx.recv() {
        Ok(Ok((thread_id, hwnd))) => Ok(MonitorHandle {
            thread_id,
            hwnd,
            stopped: AtomicBool::new(false),
            join: Mutex::new(Some(join)),
        }),
        Ok(Err(err)) => {
            let _ = join.join();
            Err(err)
        }
        Err(err) => {
            let _ = join.join();
            Err(format!("clipboard monitor startup channel failed: {err}"))
        }
    }
}

fn create_monitor_window() -> Result<HWND, String> {
    let class_name = w!("ClipboardForWindowsMonitorClass");
    // SAFETY: Passing `None` returns the current module handle.
    let hmodule =
        unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
    let hinstance = HINSTANCE(hmodule.0);

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: Some(monitor_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: HICON::default(),
        hCursor: HCURSOR::default(),
        hbrBackground: HBRUSH::default(),
        lpszMenuName: windows::core::PCWSTR::null(),
        lpszClassName: class_name,
        hIconSm: HICON::default(),
    };

    // SAFETY: `wc` fields point to valid static strings and a valid `extern "system"` proc.
    // A return value of 0 may mean the class is already registered in this process, so proceed.
    unsafe {
        let _ = RegisterClassExW(&wc);
    }

    // SAFETY: Creating a message-only window (`HWND_MESSAGE`) with no menu or extra param.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("ClipboardForWindowsMonitor"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW(HWND_MESSAGE) failed: {e}"))
}

unsafe extern "system" fn monitor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        handle_clipboard_update();
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn handle_clipboard_update() {
    let seq = unsafe { GetClipboardSequenceNumber() };

    let maybe_params = MONITOR_CTX.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let ctx = borrow.as_mut()?;
        if seq != 0 && seq == ctx.last_seq {
            return None;
        }
        ctx.last_seq = seq;
        Some((
            ctx.thumb_max_w,
            ctx.thumb_max_h,
            ctx.max_image_bytes,
            Arc::clone(&ctx.on_clip),
        ))
    });

    let Some((thumb_max_w, thumb_max_h, max_image_bytes, on_clip)) = maybe_params else {
        return;
    };

    if should_ignore_update() {
        return;
    }

    let (source_app, source_title) = capture_foreground_info();

    let Some(clip) = read_current_clipboard(
        thumb_max_w,
        thumb_max_h,
        max_image_bytes,
        source_app,
        source_title,
    ) else {
        return;
    };

    on_clip(clip);
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Only constructed immediately after a successful `OpenClipboard`.
        let _ = unsafe { CloseClipboard() };
    }
}

struct GlobalLockGuard {
    hglobal: HGLOBAL,
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: Only constructed immediately after a successful `GlobalLock`.
        let _ = unsafe { GlobalUnlock(self.hglobal) };
    }
}

fn open_clipboard_with_retry() -> Result<ClipboardGuard, ()> {
    for attempt in 0..OPEN_CLIPBOARD_RETRIES {
        // SAFETY: Passing null/default HWND associates the open clipboard with the current task.
        if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
            return Ok(ClipboardGuard);
        }
        if attempt + 1 < OPEN_CLIPBOARD_RETRIES {
            thread::sleep(Duration::from_millis(OPEN_CLIPBOARD_RETRY_DELAY_MS));
        }
    }
    Err(())
}

fn read_format_bytes(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
    if unsafe { IsClipboardFormatAvailable(format) }.is_err() {
        return None;
    }
    let handle: HANDLE = unsafe { GetClipboardData(format) }.ok()?;
    if handle.0.is_null() {
        return None;
    }
    let hglobal = HGLOBAL(handle.0);
    // SAFETY: `hglobal` is owned by the clipboard while it remains open.
    let size = unsafe { GlobalSize(hglobal) };
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let _unlock = GlobalLockGuard { hglobal };
    let mut out = vec![0u8; size];
    // SAFETY: `ptr` is valid and locked for at least `size` bytes; `out` is freshly allocated.
    unsafe {
        std::ptr::copy_nonoverlapping(ptr as *const u8, out.as_mut_ptr(), size);
    }
    Some(out)
}

/// CopyQ-compatible Windows clipboard privacy filter.
/// Skips passwords and sensitive payloads tagged by password managers
/// or Windows 10/11 Clipboard History / Cloud Clipboard exclusion formats.
fn is_clipboard_private() -> bool {
    unsafe {
        let ignore_fmt = RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"));
        if ignore_fmt != 0 && IsClipboardFormatAvailable(ignore_fmt).is_ok() {
            return true;
        }
        let exclude_fmt =
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok() {
            return true;
        }
        for name in [
            w!("CanIncludeInClipboardHistory"),
            w!("CanUploadToCloudClipboard"),
        ] {
            let fmt = RegisterClipboardFormatW(name);
            if fmt != 0 {
                if let Some(bytes) = read_format_bytes(fmt, 16) {
                    if bytes.len() >= 4
                        && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == 0
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn read_current_clipboard(
    thumb_max_w: u32,
    thumb_max_h: u32,
    max_image_bytes: usize,
    source_app: Option<String>,
    source_title: Option<String>,
) -> Option<NewClipInput> {
    let _guard = open_clipboard_with_retry().ok()?;

    if is_clipboard_private() {
        return None;
    }

    // 1. Prefer registered "PNG" format to preserve alpha & avoid lossy/clunky BMP conversion.
    // SAFETY: Static UTF-16 string literal.
    let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if png_fmt != 0 {
        if let Some(raw_png) = read_format_bytes(png_fmt, max_image_bytes) {
            if let Ok(img) = image::load_from_memory_with_format(&raw_png, ImageFormat::Png) {
                if img.width() <= MAX_IMAGE_DIMENSION && img.height() <= MAX_IMAGE_DIMENSION {
                    if let Some(clip) = build_image_clip(
                        &img,
                        thumb_max_w,
                        thumb_max_h,
                        max_image_bytes,
                        source_app.clone(),
                        source_title.clone(),
                    ) {
                        return Some(clip);
                    }
                }
            }
        }
    }

    // 2. Fall back to CF_DIBV5 then CF_DIB.
    let max_dib = max_image_bytes.saturating_mul(4).min(MAX_RAW_DIB_BYTES);
    for dib_fmt in [CF_DIBV5, CF_DIB] {
        if let Some(dib_bytes) = read_format_bytes(dib_fmt, max_dib) {
            if let Ok(bmp_bytes) = dib_to_bmp_bytes(&dib_bytes) {
                if let Ok(mut img) =
                    image::load_from_memory_with_format(&bmp_bytes, ImageFormat::Bmp)
                {
                    if img.width() <= MAX_IMAGE_DIMENSION && img.height() <= MAX_IMAGE_DIMENSION {
                        fix_opaque_zero_alpha_dib(&mut img);
                        if let Some(clip) = build_image_clip(
                            &img,
                            thumb_max_w,
                            thumb_max_h,
                            max_image_bytes,
                            source_app.clone(),
                            source_title.clone(),
                        ) {
                            return Some(clip);
                        }
                    }
                }
            }
        }
    }

    // 3. Fall back to CF_UNICODETEXT.
    if let Some(raw_utf16) = read_format_bytes(CF_UNICODETEXT, 8 * 1024 * 1024) {
        let mut units = Vec::with_capacity(raw_utf16.len() / 2);
        for chunk in raw_utf16.as_chunks::<2>().0 {
            let code_unit = u16::from_le_bytes([chunk[0], chunk[1]]);
            if code_unit == 0 {
                break;
            }
            units.push(code_unit);
        }
        let text = String::from_utf16_lossy(&units);
        if !text.trim().is_empty() {
            let kind = classify_text(&text);
            let category = match kind {
                ClipKind::Text => "text",
                ClipKind::Link => "links",
                ClipKind::Code => "code",
                ClipKind::Image => "images",
            };
            let preview_text = make_preview_text(&text, PREVIEW_MAX_CHARS);
            let sha256_hash = sha256_hex(text.as_bytes());
            return Some(NewClipInput {
                kind,
                content_text: text,
                preview_text,
                category: Some(category.to_string()),
                source_app,
                source_title,
                sha256_hash,
                image_bytes: None,
                image_width: None,
                image_height: None,
                image_bytes_len: None,
                thumb_data_url: None,
            });
        }
    }

    None
}

fn build_image_clip(
    img: &DynamicImage,
    thumb_max_w: u32,
    thumb_max_h: u32,
    max_image_bytes: usize,
    source_app: Option<String>,
    source_title: Option<String>,
) -> Option<NewClipInput> {
    let (full_png, width, height, thumb_data_url) =
        encode_image_and_thumb(img, thumb_max_w, thumb_max_h).ok()?;
    if full_png.len() > max_image_bytes {
        return None;
    }
    let sha256_hash = sha256_hex(&full_png);
    let len = full_png.len() as u64;
    let preview_text = format!("Image {}×{}", width, height);
    Some(NewClipInput {
        kind: ClipKind::Image,
        content_text: preview_text.clone(),
        preview_text,
        category: Some("images".to_string()),
        source_app,
        source_title,
        sha256_hash,
        image_bytes: Some(full_png),
        image_width: Some(width),
        image_height: Some(height),
        image_bytes_len: Some(len),
        thumb_data_url: Some(thumb_data_url),
    })
}

/// Some legacy Windows apps put 32-bit `CF_DIB` buffers where every pixel's alpha channel is 0.
/// Only apply this fixup to DIB fallbacks (never to registered PNG clipboard payloads).
fn fix_opaque_zero_alpha_dib(img: &mut DynamicImage) {
    if let DynamicImage::ImageRgba8(ref mut rgba) = img {
        let all_zero_alpha = rgba.pixels().all(|p| p[3] == 0);
        if all_zero_alpha {
            for p in rgba.pixels_mut() {
                p[3] = 255;
            }
        }
    }
}

/// Prepends a 14-byte `BITMAPFILEHEADER` to raw `CF_DIB` / `CF_DIBV5` bytes so the `image`
/// crate can decode them reliably as a BMP stream.
fn dib_to_bmp_bytes(dib: &[u8]) -> Result<Vec<u8>, String> {
    if dib.len() < 40 {
        return Err("DIB buffer smaller than BITMAPINFOHEADER".to_string());
    }
    let bi_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    if bi_size < 40 || bi_size > dib.len() {
        return Err("invalid DIB header size".to_string());
    }

    let width = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]).unsigned_abs();
    let height = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]).unsigned_abs();
    if width == 0 || height == 0 || width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err("DIB dimensions out of supported range".to_string());
    }

    let bit_count = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
    let clr_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]);

    let extra_offset = if clr_used > 0 {
        (clr_used as usize)
            .checked_mul(4)
            .ok_or_else(|| "color table overflow".to_string())?
    } else if bit_count > 0 && bit_count <= 8 {
        (1usize << bit_count)
            .checked_mul(4)
            .ok_or_else(|| "palette overflow".to_string())?
    } else if bi_size == 40 && compression == BI_BITFIELDS.0 {
        12
    } else if bi_size == 40 && compression == BI_ALPHABITFIELDS {
        16
    } else {
        0
    };

    let pixel_offset = 14usize
        .checked_add(bi_size)
        .and_then(|v| v.checked_add(extra_offset))
        .ok_or_else(|| "BMP pixel offset overflow".to_string())?;
    let file_size = 14usize
        .checked_add(dib.len())
        .ok_or_else(|| "BMP file size overflow".to_string())?;

    if pixel_offset > file_size {
        return Err("BMP pixel offset exceeds buffer size".to_string());
    }

    let file_size_u32 =
        u32::try_from(file_size).map_err(|_| "BMP exceeds 4 GiB limit".to_string())?;
    let pixel_offset_u32 =
        u32::try_from(pixel_offset).map_err(|_| "BMP offset exceeds 4 GiB limit".to_string())?;

    let mut bmp = Vec::with_capacity(file_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size_u32.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes()); // reserved1 + reserved2
    bmp.extend_from_slice(&pixel_offset_u32.to_le_bytes());
    bmp.extend_from_slice(dib);
    Ok(bmp)
}

fn capture_foreground_info() -> (Option<String>, Option<String>) {
    // SAFETY: `GetForegroundWindow` takes no arguments and may return null.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return (None, None);
    }

    let mut pid: u32 = 0;
    // SAFETY: `hwnd` is non-null; `pid` is a valid mutable local.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }

    if pid != 0 && pid != std::process::id() {
        LAST_EXTERNAL_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    }

    let title = read_window_title(hwnd);
    let app = if pid != 0 {
        read_process_exe_name(pid)
    } else {
        None
    };
    (app, title)
}

fn read_window_title(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 512];
    // SAFETY: `buf` is valid writable UTF-16 storage.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..(len as usize).min(buf.len())];
    let title = String::from_utf16_lossy(slice).trim().to_string();
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

fn read_process_exe_name(pid: u32) -> Option<String> {
    // SAFETY: Opening with limited query rights is safe and read-only.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let res = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    res.ok()?;

    let full_path = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
    let name = full_path
        .rsplit(['\\', '/'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(name.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
