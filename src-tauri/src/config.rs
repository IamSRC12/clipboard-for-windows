//! Application paths and configuration helpers.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_MAX_HISTORY_ITEMS: usize = 5000;
const DEFAULT_MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;
const DEFAULT_WINDOW_WIDTH: u32 = 540;
const DEFAULT_WINDOW_HEIGHT: u32 = 410;
const DEFAULT_THUMB_MAX_WIDTH: u32 = 96;
const DEFAULT_THUMB_MAX_HEIGHT: u32 = 64;

fn default_max_history_items() -> usize {
    DEFAULT_MAX_HISTORY_ITEMS
}

fn default_max_image_bytes() -> usize {
    DEFAULT_MAX_IMAGE_BYTES
}

fn default_window_width() -> u32 {
    DEFAULT_WINDOW_WIDTH
}

fn default_window_height() -> u32 {
    DEFAULT_WINDOW_HEIGHT
}

fn default_thumb_max_width() -> u32 {
    DEFAULT_THUMB_MAX_WIDTH
}

fn default_thumb_max_height() -> u32 {
    DEFAULT_THUMB_MAX_HEIGHT
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "resolve_data_dir")]
    pub data_dir: PathBuf,
    #[serde(default = "default_max_history_items")]
    pub max_history_items: usize,
    #[serde(default = "default_max_image_bytes")]
    pub max_image_bytes: usize,
    #[serde(default = "default_window_width")]
    pub window_width: u32,
    #[serde(default = "default_window_height")]
    pub window_height: u32,
    #[serde(default = "default_thumb_max_width")]
    pub thumb_max_width: u32,
    #[serde(default = "default_thumb_max_height")]
    pub thumb_max_height: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            data_dir: resolve_data_dir(),
            max_history_items: DEFAULT_MAX_HISTORY_ITEMS,
            max_image_bytes: DEFAULT_MAX_IMAGE_BYTES,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            thumb_max_width: DEFAULT_THUMB_MAX_WIDTH,
            thumb_max_height: DEFAULT_THUMB_MAX_HEIGHT,
        }
    }
}

impl AppConfig {
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("clipboard.db")
    }

    pub fn ms_backup_path(&self) -> PathBuf {
        self.data_dir.join("ms_clipboard_backup.json")
    }

    pub fn config_path(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    /// Loads `<data_dir>/config.json` if present, otherwise returns defaults.
    /// Ensures `data_dir` exists on disk.
    pub fn load_or_default() -> Self {
        let default_dir = resolve_data_dir();
        let _ = fs::create_dir_all(&default_dir);

        let cfg_file = default_dir.join("config.json");
        let mut cfg = if cfg_file.is_file() {
            fs::read_to_string(&cfg_file)
                .ok()
                .and_then(|raw| serde_json::from_str::<AppConfig>(&raw).ok())
                .unwrap_or_else(|| Self {
                    data_dir: default_dir.clone(),
                    ..Self::default()
                })
        } else {
            Self {
                data_dir: default_dir.clone(),
                ..Self::default()
            }
        };

        if cfg.data_dir.as_os_str().is_empty() {
            cfg.data_dir = default_dir;
        }
        let _ = fs::create_dir_all(&cfg.data_dir);
        cfg
    }
}

/// Resolves the portable single-app `./data` directory.
///
/// - For packaged builds, uses `<exe_dir>/data` when writable.
/// - For `cargo run` / `cargo test` binaries inside `target/{debug,release}`,
///   walks up out of `target` (and `src-tauri` if present) to use `<repo_root>/data`.
/// - Falls back to `<cwd>/data` if the executable directory is not writable.
pub fn resolve_data_dir() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let base_dir = resolve_base_dir_from_exe(exe_dir);
            let candidate = base_dir.join("data");
            if ensure_writable_dir(&candidate) {
                return candidate;
            }
        }
    }

    let fallback = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("data");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

fn dir_name_eq(path: &Path, expected: &str) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

fn resolve_base_dir_from_exe(exe_dir: &Path) -> PathBuf {
    // Handle Cargo build layouts such as:
    //   <root>/src-tauri/target/debug
    //   <root>/src-tauri/target/release
    //   <root>/src-tauri/target/debug/deps
    //   <root>/src-tauri/target/<triple>/release
    let mut cursor: Option<&Path> = Some(exe_dir);
    for _ in 0..5 {
        let Some(dir) = cursor else { break };
        if dir_name_eq(dir, "target") {
            if let Some(target_parent) = dir.parent() {
                if dir_name_eq(target_parent, "src-tauri") {
                    if let Some(repo_root) = target_parent.parent() {
                        return repo_root.to_path_buf();
                    }
                }
                return target_parent.to_path_buf();
            }
        }
        cursor = dir.parent();
    }

    exe_dir.to_path_buf()
}

fn ensure_writable_dir(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }

    let probe = dir.join(format!(".write_probe_{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_repo_root_from_cargo_target_dirs() {
        let debug_dir = Path::new(r"C:\apps\clipboard-for-windows\src-tauri\target\debug");
        assert_eq!(
            resolve_base_dir_from_exe(debug_dir),
            PathBuf::from(r"C:\apps\clipboard-for-windows")
        );

        let deps_dir = Path::new(r"C:\apps\clipboard-for-windows\src-tauri\target\debug\deps");
        assert_eq!(
            resolve_base_dir_from_exe(deps_dir),
            PathBuf::from(r"C:\apps\clipboard-for-windows")
        );

        let triple_release = Path::new(
            r"C:\apps\clipboard-for-windows\src-tauri\target\x86_64-pc-windows-msvc\release",
        );
        assert_eq!(
            resolve_base_dir_from_exe(triple_release),
            PathBuf::from(r"C:\apps\clipboard-for-windows")
        );
    }

    #[test]
    fn keeps_exe_dir_for_packaged_binary() {
        let packaged = Path::new(r"C:\Program Files\Clipboard for Windows");
        assert_eq!(
            resolve_base_dir_from_exe(packaged),
            PathBuf::from(r"C:\Program Files\Clipboard for Windows")
        );
    }

    #[test]
    fn config_paths_live_under_data_dir() {
        let cfg = AppConfig {
            data_dir: PathBuf::from(r"C:\portable\data"),
            ..AppConfig::default()
        };
        assert_eq!(
            cfg.db_path(),
            PathBuf::from(r"C:\portable\data").join("clipboard.db")
        );
        assert_eq!(
            cfg.ms_backup_path(),
            PathBuf::from(r"C:\portable\data").join("ms_clipboard_backup.json")
        );
        assert_eq!(cfg.max_history_items, 5000);
        assert_eq!(cfg.max_image_bytes, 15 * 1024 * 1024);
        assert_eq!(cfg.window_width, 540);
        assert_eq!(cfg.window_height, 410);
        assert_eq!(cfg.thumb_max_width, 96);
        assert_eq!(cfg.thumb_max_height, 64);
    }
}
