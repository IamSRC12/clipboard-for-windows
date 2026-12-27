# Clipboard for Windows

A lightweight, native clipboard manager for Windows 11/10 built with **Rust**, **Tauri v2**, **React**, **TypeScript**, and **Tailwind CSS**, featuring a translucent light frosted **Mica** UI and single-file local SQLite storage.

## Features

- **Native Translucent Fluent UI** — Compact frameless floating window (`540 × 410 px`) using Windows 11 light Mica (with Acrylic fallback) and native DWM rounded corners. Opens near the cursor and hides on `Esc`, blur, or paste.
- **Zero-Polling Clipboard Capture** — Hidden `HWND_MESSAGE` Win32 listener (`WM_CLIPBOARDUPDATE`) capturing text, links, code snippets, and images (`PNG`, `CF_DIBV5`, `CF_DIB`) with SHA-256 deduplication and source app detection.
- **Instant Paste & Copy** — Clicking any clip or pressing `Enter` writes it back to the clipboard, restores focus to your previous foreground window, and sends `Ctrl+V` via `SendInput`.
- **Unlimited Pinned Clips** — Horizontal wheel-scrollable pinned card strip with inline label editing. Pinned items are never pruned by history limits or `Delete Unpinned`.
- **Fast Full-Text Search & Categories** — SQLite WAL + **FTS5** instant search across text, labels, URLs, and source apps. Built-in (`All`, `Pinned`, `Text`, `Links`, `Code`, `Images`) and custom categories via the `+` button.
- **Safe Clear Controls** — Title bar menu with `Delete Unpinned` and 2-step confirmed `Delete All`.
- **Global `Win + V` Override** — Dedicated low-level keyboard hook (`WH_KEYBOARD_LL`) with `0xFF` Start Menu suppression and non-blocking event dispatch. Pause/resume anytime from the system tray.
- **One-Time Windows Clipboard History Migration** — Before disabling Microsoft Clipboard History registry keys, backs up existing Win+V items via WinRT STA to `data/ms_clipboard_backup.json` and imports them into `data/clipboard.db`.
- **100% Local Single-App Storage** — Everything lives locally in `./data/clipboard.db` (SQLite WAL + FTS5 + PNG/thumbnail blobs). No cloud sync, no telemetry, no accounts.

## Download

Grab the latest prebuilt release from the [Releases](https://github.com/IamSRC12/clipboard-for-windows/releases) page:

- `clipboard-for-windows.exe` — Standalone Windows x64 executable (embedded frontend)
- `Clipboard-for-Windows-v0.1.0-win-x64-portable.zip` — Portable bundle with executable, `RESTORE_MS_CLIPBOARD.BAT`, `README.md`, and `LICENSE`
- `SHA256SUMS.txt` — SHA-256 verification checksums

> **Note:** All clipboard data is created locally in a `data/` folder next to the executable on first run. No personal clipboard data is included in this repository or release.

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Win + V` | Toggle popup near cursor |
| `Ctrl + F` | Focus search bar |
| `↑` / `↓` | Move selection |
| `Enter` | Paste selected clip into previous window |
| `Ctrl + C` | Copy selected clip without closing |
| `Delete` | Delete selected clip |
| `Esc` | Close popover, clear search, or hide window |

## Restoring Default Windows `Win + V`

Quit **Clipboard for Windows** from the system tray, then either:
- Click **Restore Microsoft Clipboard History** in the tray menu before quitting, or
- Run `RESTORE_MS_CLIPBOARD.BAT` (sets `HKCU\Software\Microsoft\Clipboard\EnableClipboardHistory = 1`).

## Build from Source

### Prerequisites
- Windows 10/11 (x64)
- [Rust](https://rustup.rs/) (edition 2021)
- [Node.js](https://nodejs.org/) 18+
- Visual Studio C++ Build Tools & WebView2 Runtime

### Commands

```bat
:: Build standalone release executable (embeds dist/ via tauri/custom-protocol)
BUILD_RELEASE.BAT

:: Launch (starts release executable with --show if built, otherwise dev mode)
START.BAT

:: Export source code bundle to CODE.TXT
powershell -ExecutionPolicy Bypass -File scripts\export_code_txt.ps1
```

## Project Structure

```text
clipboard-for-windows/
├── src/
│   ├── theme/tokens.css          # Fluent light frosted Mica tokens
│   ├── components/               # TitleBar, SearchBar, CategoryPills, PinnedStrip, ClipList, ClipRow
│   ├── hooks/useKeyboardNav.ts   # Keyboard navigation & shortcuts
│   ├── api.ts                    # Typed Tauri v2 IPC wrappers
│   ├── types.ts                  # Shared TypeScript interfaces
│   └── App.tsx
├── src-tauri/
│   ├── src/
│   │   ├── clipboard_monitor.rs  # Win32 WM_CLIPBOARDUPDATE listener
│   │   ├── paste_engine.rs       # Clipboard writer & SendInput Ctrl+V
│   │   ├── hotkey_winv.rs        # WH_KEYBOARD_LL Win+V hook
│   │   ├── ms_migration.rs       # One-time WinRT STA backup & migration
│   │   ├── storage.rs            # SQLite WAL + FTS5 + blobs
│   │   ├── config.rs             # Portable ./data path resolution
│   │   ├── commands.rs           # 19 Tauri IPC commands
│   │   ├── tray.rs               # System tray menu
│   │   ├── models.rs             # Shared Rust DTOs
│   │   └── lib.rs / main.rs
│   ├── Cargo.toml
│   └── tauri.conf.json
├── scripts/export_code_txt.ps1
├── START.BAT
├── BUILD_RELEASE.BAT
└── RESTORE_MS_CLIPBOARD.BAT
```

## License

MIT — see [LICENSE](LICENSE).
