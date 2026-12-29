//! One-time Microsoft Clipboard History backup, import, and registry toggle.
//!
//! Safety order enforced by [`run_one_time_migration`]:
//! 1. Short-circuit immediately if `already_ran()` is true.
//! 2. Read existing items from Windows Clipboard History via WinRT.
//! 3. Atomically write a JSON backup file to disk.
//! 4. Import converted [`NewClipInput`] entries into SQLite.
//! 5. Disable MS Clipboard History registry values **only** after both backup
//!    and SQLite import succeed.

use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use image::ImageFormat;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows::ApplicationModel::DataTransfer::{
    Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats,
};
use windows::Foundation::{AsyncStatus, IAsyncOperation};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_DWORD, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};
use windows_core::{w, RuntimeType, PCWSTR};

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *const core::ffi::c_void, dw_co_init: u32) -> i32;
    fn CoUninitialize();
}

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const S_OK: i32 = 0;
const S_FALSE: i32 = 1;

struct StaGuard(bool);

impl StaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(core::ptr::null(), COINIT_APARTMENTTHREADED) };
        StaGuard(hr == S_OK || hr == S_FALSE)
    }
}

impl Drop for StaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn await_async_sta<T: RuntimeType>(
    op: &IAsyncOperation<T>,
    timeout: Duration,
) -> Result<T, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match op.Status() {
            Ok(AsyncStatus::Started) => {
                if Instant::now() >= deadline {
                    let _ = op.Cancel();
                    return Err("WinRT async operation timed out".to_string());
                }
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(AsyncStatus::Completed) => {
                return op
                    .GetResults()
                    .map_err(|e| format!("WinRT GetResults failed: {e}"));
            }
            Ok(AsyncStatus::Canceled) => {
                return Err("WinRT async operation was canceled".to_string());
            }
            Ok(AsyncStatus::Error) => {
                return Err(format!(
                    "WinRT async operation failed: {:?}",
                    op.ErrorCode()
                ));
            }
            Ok(_) => {
                return Err("WinRT async operation returned unknown status".to_string());
            }
            Err(e) => {
                return Err(format!("WinRT Status() failed: {e}"));
            }
        }
    }
}

use crate::models::{ClipKind, MigrationReport, NewClipInput};

const MS_CLIPBOARD_KEY: PCWSTR = w!("Software\\Microsoft\\Clipboard");
const VALUE_ENABLE_HISTORY: PCWSTR = w!("EnableClipboardHistory");
const VALUE_ENABLE_CLOUD: PCWSTR = w!("EnableCloudClipboard");

/// Offset from Windows FILETIME epoch (1601-01-01) to Unix epoch (1970-01-01)
/// measured in 100-nanosecond ticks.
const WINRT_EPOCH_OFFSET_100NS: i64 = 116_444_736_000_000_000;

/// Guard against unexpectedly huge clipboard image streams during migration.
const MAX_IMAGE_BYTES: u64 = 50 * 1024 * 1024;
const THUMB_MAX_WIDTH: u32 = 240;
const THUMB_MAX_HEIGHT: u32 = 160;
const PREVIEW_MAX_CHARS: usize = 180;
const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// Raw clip payload extracted from Microsoft Clipboard History via WinRT.
#[derive(Debug, Clone)]
pub enum RawMsClipData {
    Text(String),
    ImagePng {
        bytes: Vec<u8>,
        width: u32,
        height: u32,
        thumb_data_url: Option<String>,
    },
}

/// Raw clip item extracted from Microsoft Clipboard History.
#[derive(Debug, Clone)]
pub struct RawMsClip {
    pub timestamp_ms: i64,
    pub data: RawMsClipData,
}

/// Top-level JSON backup structure written atomically before disabling MS Clipboard History.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFile {
    pub exported_at_ms: i64,
    pub count: usize,
    pub items: Vec<BackupClipEntry>,
}

/// Single clip record stored inside [`BackupFile`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupClipEntry {
    pub kind: ClipKind,
    pub timestamp_ms: i64,
    pub sha256_hash: String,
    pub text: Option<String>,
    pub image_png_base64: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub image_bytes_len: Option<u64>,
    pub thumb_data_url: Option<String>,
}

struct ReadOutcome {
    items: Vec<RawMsClip>,
    note: Option<String>,
}

/// Disables Microsoft Clipboard History (`EnableClipboardHistory = 0`) and
/// Cloud Clipboard (`EnableCloudClipboard = 0`) under `HKCU\Software\Microsoft\Clipboard`.
pub fn disable_ms_clipboard_history_registry() -> Result<(), String> {
    set_hkcu_dword(MS_CLIPBOARD_KEY, VALUE_ENABLE_HISTORY, 0)
        .map_err(|e| format!("Failed to set EnableClipboardHistory=0: {e}"))?;
    set_hkcu_dword(MS_CLIPBOARD_KEY, VALUE_ENABLE_CLOUD, 0)
        .map_err(|e| format!("Failed to set EnableCloudClipboard=0: {e}"))?;
    Ok(())
}

/// Re-enables Microsoft Clipboard History (`EnableClipboardHistory = 1`) under
/// `HKCU\Software\Microsoft\Clipboard`.
///
/// Leaves `EnableCloudClipboard` untouched so cloud sync is never re-enabled unexpectedly.
pub fn restore_ms_clipboard_history_registry() -> Result<(), String> {
    set_hkcu_dword(MS_CLIPBOARD_KEY, VALUE_ENABLE_HISTORY, 1)
        .map_err(|e| format!("Failed to set EnableClipboardHistory=1: {e}"))
}

/// Reads existing items from Microsoft Clipboard History via WinRT.
///
/// Gracefully returns `Ok(vec![])` if clipboard history is already disabled,
/// access is denied, or WinRT cannot be queried in the current environment.
pub fn read_ms_clipboard_history_items() -> Result<Vec<RawMsClip>, String> {
    Ok(read_ms_clipboard_history_internal().items)
}

/// Runs the one-time backup, SQLite import, and MS Clipboard History disable flow.
///
/// Guarantees:
/// - Never re-runs if `already_ran()` returns `true`.
/// - Writes the backup JSON atomically before importing.
/// - Disables MS Clipboard History registry keys **only** when both backup file
///   creation and `import_items` succeed.
/// - Never panics under any condition.
pub fn run_one_time_migration<FExists, FImport, FSaveReport>(
    backup_path: &Path,
    already_ran: FExists,
    import_items: FImport,
    save_report: FSaveReport,
) -> MigrationReport
where
    FExists: FnOnce() -> bool,
    FImport: FnOnce(Vec<NewClipInput>) -> Result<usize, String>,
    FSaveReport: FnOnce(&MigrationReport) -> Result<(), String>,
{
    let already = catch_unwind(std::panic::AssertUnwindSafe(already_ran)).unwrap_or(false);
    if already {
        return MigrationReport {
            already_ran: true,
            backed_up_count: 0,
            imported_count: 0,
            backup_path: Some(backup_path.to_string_lossy().into_owned()),
            registry_disabled: false,
            note: "One-time migration already completed.".to_string(),
        };
    }

    let outcome =
        catch_unwind(read_ms_clipboard_history_internal).unwrap_or_else(|_| ReadOutcome {
            items: Vec::new(),
            note: Some(
                "WinRT clipboard history reader panicked; continuing with empty backup."
                    .to_string(),
            ),
        });

    let mut notes = Vec::new();
    if let Some(read_note) = outcome.note {
        notes.push(read_note);
    }

    let (backup_entries, inputs) = build_backup_and_inputs(&outcome.items);
    let backup_file = BackupFile {
        exported_at_ms: now_unix_ms(),
        count: backup_entries.len(),
        items: backup_entries,
    };

    if let Err(err) = write_backup_atomic(backup_path, &backup_file) {
        notes.push(format!("Backup write failed; registry left enabled: {err}"));
        let mut report = MigrationReport {
            already_ran: false,
            backed_up_count: 0,
            imported_count: 0,
            backup_path: None,
            registry_disabled: false,
            note: notes.join(" "),
        };
        persist_report(save_report, &mut report);
        return report;
    }

    let backup_path_str = backup_path.to_string_lossy().into_owned();
    let backed_up_count = backup_file.count;

    let import_result = catch_unwind(std::panic::AssertUnwindSafe(|| import_items(inputs)))
        .unwrap_or_else(|_| Err("SQLite import callback panicked".to_string()));

    let imported_count = match import_result {
        Ok(count) => count,
        Err(err) => {
            notes.push(format!(
                "SQLite import failed after backup; registry left enabled: {err}"
            ));
            let mut report = MigrationReport {
                already_ran: false,
                backed_up_count,
                imported_count: 0,
                backup_path: Some(backup_path_str),
                registry_disabled: false,
                note: notes.join(" "),
            };
            persist_report(save_report, &mut report);
            return report;
        }
    };

    // Strict gate: registry is ONLY disabled after both backup and SQLite import succeed.
    let registry_disabled = match disable_ms_clipboard_history_registry() {
        Ok(()) => {
            notes.push(format!(
                "Backed up {backed_up_count} item(s), imported {imported_count}, and disabled Windows Clipboard History."
            ));
            true
        }
        Err(err) => {
            notes.push(format!(
                "Backed up {backed_up_count} item(s) and imported {imported_count}, but failed to disable Windows Clipboard History registry: {err}"
            ));
            false
        }
    };

    let mut report = MigrationReport {
        already_ran: false,
        backed_up_count,
        imported_count,
        backup_path: Some(backup_path_str),
        registry_disabled,
        note: notes.join(" "),
    };
    persist_report(save_report, &mut report);
    report
}

fn persist_report<FSaveReport>(save_report: FSaveReport, report: &mut MigrationReport)
where
    FSaveReport: FnOnce(&MigrationReport) -> Result<(), String>,
{
    let save_res = catch_unwind(std::panic::AssertUnwindSafe(|| save_report(report)))
        .unwrap_or_else(|_| Err("save_report callback panicked".to_string()));
    if let Err(err) = save_res {
        if !report.note.is_empty() {
            report.note.push(' ');
        }
        report
            .note
            .push_str(&format!("Failed to save migration report: {err}"));
    }
}

fn read_ms_clipboard_history_internal() -> ReadOutcome {
    // Run WinRT Clipboard queries on a dedicated STA thread with message pumping
    // because Windows.ApplicationModel.DataTransfer.Clipboard is a single-threaded
    // WinRT class (activating it from MTA fails with 0x8000001D / hangs).
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::Builder::new()
        .name("ms-clipboard-migration".to_string())
        .spawn(move || {
            let _sta = StaGuard::enter();
            let outcome =
                catch_unwind(read_ms_clipboard_history_winrt).unwrap_or_else(|_| ReadOutcome {
                    items: Vec::new(),
                    note: Some(
                        "WinRT clipboard history query panicked; skipping import.".to_string(),
                    ),
                });
            let _ = tx.send(outcome);
        });

    match handle {
        Ok(_join) => match rx.recv_timeout(Duration::from_secs(12)) {
            Ok(outcome) => outcome,
            Err(_) => ReadOutcome {
                items: Vec::new(),
                note: Some(
                    "Timed out reading Windows Clipboard History; continuing startup cleanly."
                        .to_string(),
                ),
            },
        },
        Err(err) => ReadOutcome {
            items: Vec::new(),
            note: Some(format!(
                "Failed to spawn migration worker thread ({err}); skipping import."
            )),
        },
    }
}

fn read_ms_clipboard_history_winrt() -> ReadOutcome {
    let async_op = match Clipboard::GetHistoryItemsAsync() {
        Ok(op) => op,
        Err(err) => {
            return ReadOutcome {
                items: Vec::new(),
                note: Some(format!(
                    "Windows Clipboard History unavailable via WinRT ({err}); backed up 0 items."
                )),
            };
        }
    };

    let result = match await_async_sta(&async_op, Duration::from_secs(5)) {
        Ok(res) => res,
        Err(err) => {
            return ReadOutcome {
                items: Vec::new(),
                note: Some(format!(
                    "Could not await Windows Clipboard History ({err}); backed up 0 items."
                )),
            };
        }
    };

    let status = match result.Status() {
        Ok(s) => s,
        Err(err) => {
            return ReadOutcome {
                items: Vec::new(),
                note: Some(format!(
                    "Could not read Windows Clipboard History status ({err}); backed up 0 items."
                )),
            };
        }
    };

    if status != ClipboardHistoryItemsResultStatus::Success {
        let reason = if status == ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled {
            "Windows Clipboard History is already disabled."
        } else if status == ClipboardHistoryItemsResultStatus::AccessDenied {
            "Access to Windows Clipboard History was denied."
        } else {
            "Windows Clipboard History returned a non-success status."
        };
        return ReadOutcome {
            items: Vec::new(),
            note: Some(reason.to_string()),
        };
    }

    let items_view = match result.Items() {
        Ok(view) => view,
        Err(err) => {
            return ReadOutcome {
                items: Vec::new(),
                note: Some(format!(
                    "Could not enumerate Windows Clipboard History items ({err}); backed up 0 items."
                )),
            };
        }
    };

    let count = match items_view.Size() {
        Ok(c) => c,
        Err(err) => {
            return ReadOutcome {
                items: Vec::new(),
                note: Some(format!(
                    "Could not read Windows Clipboard History item count ({err}); backed up 0 items."
                )),
            };
        }
    };

    let text_fmt = StandardDataFormats::Text().ok();
    let bitmap_fmt = StandardDataFormats::Bitmap().ok();
    let mut collected = Vec::with_capacity(count as usize);
    let mut skipped = 0usize;

    for idx in 0..count {
        let item = match items_view.GetAt(idx) {
            Ok(i) => i,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };

        let timestamp_ms = item
            .Timestamp()
            .map(|dt| winrt_datetime_to_unix_ms(dt.UniversalTime))
            .unwrap_or_else(|_| now_unix_ms());

        let content = match item.Content() {
            Ok(c) => c,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };

        if let Some(ref fmt) = text_fmt {
            if content.Contains(fmt).unwrap_or(false) {
                if let Ok(text_op) = content.GetTextAsync() {
                    if let Ok(hstr) = await_async_sta(&text_op, Duration::from_secs(2)) {
                        let text = hstr.to_string_lossy();
                        if !text.is_empty() {
                            collected.push(RawMsClip {
                                timestamp_ms,
                                data: RawMsClipData::Text(text),
                            });
                            continue;
                        }
                    }
                }
            }
        }

        if let Some(ref fmt) = bitmap_fmt {
            if content.Contains(fmt).unwrap_or(false) {
                if let Some(image_data) = read_bitmap_from_package(&content) {
                    collected.push(RawMsClip {
                        timestamp_ms,
                        data: image_data,
                    });
                    continue;
                }
            }
        }

        skipped += 1;
    }

    let note = if skipped > 0 {
        Some(format!(
            "Skipped {skipped} empty or unsupported Win+V item(s)."
        ))
    } else {
        None
    };

    ReadOutcome {
        items: collected,
        note,
    }
}

fn read_bitmap_from_package(
    content: &windows::ApplicationModel::DataTransfer::DataPackageView,
) -> Option<RawMsClipData> {
    let stream_ref_op = content.GetBitmapAsync().ok()?;
    let stream_ref = await_async_sta(&stream_ref_op, Duration::from_secs(3)).ok()?;
    let stream_op = stream_ref.OpenReadAsync().ok()?;
    let stream = await_async_sta(&stream_op, Duration::from_secs(3)).ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_IMAGE_BYTES {
        return None;
    }

    let input_stream = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input_stream).ok()?;
    let load_op: IAsyncOperation<u32> =
        windows_core::Interface::cast(&reader.LoadAsync(size as u32).ok()?).ok()?;
    let loaded = await_async_sta(&load_op, Duration::from_secs(4)).ok()?;
    if loaded == 0 {
        return None;
    }

    let mut raw_bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut raw_bytes).ok()?;

    let img = image::load_from_memory(&raw_bytes).ok()?;
    let width = img.width();
    let height = img.height();

    // Keep original bytes if already a valid PNG; otherwise normalize to PNG.
    let png_bytes = if raw_bytes.starts_with(&PNG_MAGIC) {
        raw_bytes
    } else {
        let mut encoded = Vec::new();
        img.write_to(&mut Cursor::new(&mut encoded), ImageFormat::Png)
            .ok()?;
        encoded
    };

    let thumb_img = if width > THUMB_MAX_WIDTH || height > THUMB_MAX_HEIGHT {
        img.thumbnail(THUMB_MAX_WIDTH, THUMB_MAX_HEIGHT)
    } else {
        img
    };

    let mut thumb_bytes = Vec::new();
    let thumb_data_url = thumb_img
        .write_to(&mut Cursor::new(&mut thumb_bytes), ImageFormat::Png)
        .ok()
        .map(|_| {
            format!(
                "data:image/png;base64,{}",
                BASE64_STANDARD.encode(&thumb_bytes)
            )
        });

    Some(RawMsClipData::ImagePng {
        bytes: png_bytes,
        width,
        height,
        thumb_data_url,
    })
}

fn build_backup_and_inputs(raw_items: &[RawMsClip]) -> (Vec<BackupClipEntry>, Vec<NewClipInput>) {
    let mut backups = Vec::with_capacity(raw_items.len());
    let mut inputs = Vec::with_capacity(raw_items.len());

    for raw in raw_items {
        match &raw.data {
            RawMsClipData::Text(text) => {
                let kind = classify_text(text);
                let hash = sha256_hex(text.as_bytes());
                let preview = make_text_preview(text);

                backups.push(BackupClipEntry {
                    kind,
                    timestamp_ms: raw.timestamp_ms,
                    sha256_hash: hash.clone(),
                    text: Some(text.clone()),
                    image_png_base64: None,
                    image_width: None,
                    image_height: None,
                    image_bytes_len: None,
                    thumb_data_url: None,
                });

                inputs.push(NewClipInput {
                    kind,
                    content_text: text.clone(),
                    preview_text: preview,
                    category: None,
                    source_app: Some("Windows Clipboard History".to_string()),
                    source_title: Some("Migrated from Win+V".to_string()),
                    sha256_hash: hash,
                    image_bytes: None,
                    image_width: None,
                    image_height: None,
                    image_bytes_len: None,
                    thumb_data_url: None,
                });
            }
            RawMsClipData::ImagePng {
                bytes,
                width,
                height,
                thumb_data_url,
            } => {
                let hash = sha256_hex(bytes);
                let len = bytes.len() as u64;
                let preview = format!("Image ({width} × {height})");

                backups.push(BackupClipEntry {
                    kind: ClipKind::Image,
                    timestamp_ms: raw.timestamp_ms,
                    sha256_hash: hash.clone(),
                    text: None,
                    image_png_base64: Some(BASE64_STANDARD.encode(bytes)),
                    image_width: Some(*width),
                    image_height: Some(*height),
                    image_bytes_len: Some(len),
                    thumb_data_url: thumb_data_url.clone(),
                });

                inputs.push(NewClipInput {
                    kind: ClipKind::Image,
                    content_text: String::new(),
                    preview_text: preview,
                    category: None,
                    source_app: Some("Windows Clipboard History".to_string()),
                    source_title: Some("Migrated from Win+V".to_string()),
                    sha256_hash: hash,
                    image_bytes: Some(bytes.clone()),
                    image_width: Some(*width),
                    image_height: Some(*height),
                    image_bytes_len: Some(len),
                    thumb_data_url: thumb_data_url.clone(),
                });
            }
        }
    }

    (backups, inputs)
}

fn write_backup_atomic(backup_path: &Path, backup: &BackupFile) -> Result<(), String> {
    if let Some(parent) = backup_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create backup directory {}: {e}",
                    parent.display()
                )
            })?;
        }
    }

    let tmp_path = backup_tmp_path(backup_path);
    let payload = serde_json::to_vec_pretty(backup)
        .map_err(|e| format!("Failed to serialize backup JSON: {e}"))?;

    {
        let mut file = File::create(&tmp_path).map_err(|e| {
            format!(
                "Failed to create temp backup file {}: {e}",
                tmp_path.display()
            )
        })?;
        file.write_all(&payload)
            .and_then(|_| file.flush())
            .and_then(|_| file.sync_all())
            .map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                format!(
                    "Failed to write temp backup file {}: {e}",
                    tmp_path.display()
                )
            })?;
    }

    if let Err(err) = fs::rename(&tmp_path, backup_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to finalize backup file {}: {err}",
            backup_path.display()
        ));
    }

    Ok(())
}

fn backup_tmp_path(backup_path: &Path) -> PathBuf {
    if backup_path.extension().is_some() {
        backup_path.with_extension("json.tmp")
    } else {
        let mut name = backup_path.as_os_str().to_os_string();
        name.push(".tmp");
        PathBuf::from(name)
    }
}

fn set_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR, value: u32) -> Result<(), String> {
    // SAFETY: `subkey` and `value_name` are valid static NUL-terminated UTF-16 strings
    // and `hkey` is closed before returning whenever `RegCreateKeyExW` succeeds.
    unsafe {
        let mut hkey = HKEY::default();
        let open_err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if open_err != ERROR_SUCCESS {
            return Err(format!(
                "RegCreateKeyExW failed with WIN32_ERROR({})",
                open_err.0
            ));
        }

        let bytes = value.to_le_bytes();
        let set_err = RegSetValueExW(hkey, value_name, 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);

        if set_err != ERROR_SUCCESS {
            return Err(format!(
                "RegSetValueExW failed with WIN32_ERROR({})",
                set_err.0
            ));
        }
    }

    Ok(())
}

fn classify_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ClipKind::Text;
    }

    let is_single_token = !trimmed.chars().any(char::is_whitespace);
    let lower = trimmed.to_ascii_lowercase();
    if is_single_token
        && (lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ftp://")
            || (lower.starts_with("www.") && lower.contains('.')))
    {
        return ClipKind::Link;
    }

    if trimmed.starts_with("#!/") {
        return ClipKind::Code;
    }

    let mut score = 0u32;
    let is_multiline = trimmed.contains('\n');
    let strong_tokens = [
        "fn ",
        "pub fn ",
        "const ",
        "let ",
        "var ",
        "import ",
        "export ",
        "function ",
        "class ",
        "def ",
        "SELECT ",
        "INSERT ",
        "UPDATE ",
        "DELETE ",
        "CREATE TABLE",
        "=>",
        "::",
        "</",
        "->",
        "#include",
        "package ",
    ];
    for token in strong_tokens {
        if trimmed.contains(token) {
            score += 1;
        }
    }

    if (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'))
    {
        score += 1;
    }

    if is_multiline && (trimmed.contains('{') || trimmed.contains(';')) {
        score += 1;
    }

    if score >= 2 {
        ClipKind::Code
    } else {
        ClipKind::Text
    }
}

fn make_text_preview(text: &str) -> String {
    let mut collapsed = String::with_capacity(PREVIEW_MAX_CHARS.min(text.len()) + 4);
    let mut last_was_ws = false;
    let mut chars_written = 0usize;
    let mut truncated = false;

    for ch in text.trim().chars() {
        if chars_written >= PREVIEW_MAX_CHARS {
            truncated = true;
            break;
        }
        if ch.is_whitespace() {
            if !last_was_ws {
                collapsed.push(' ');
                chars_written += 1;
                last_was_ws = true;
            }
        } else {
            collapsed.push(ch);
            chars_written += 1;
            last_was_ws = false;
        }
    }

    let trimmed = collapsed.trim_end().to_string();
    if truncated {
        format!("{trimmed}…")
    } else {
        trimmed
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn winrt_datetime_to_unix_ms(universal_time_100ns: i64) -> i64 {
    if universal_time_100ns <= WINRT_EPOCH_OFFSET_100NS {
        return now_unix_ms();
    }
    (universal_time_100ns - WINRT_EPOCH_OFFSET_100NS) / 10_000
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
