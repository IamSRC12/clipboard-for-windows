# Clipboard for Windows

[![CI](https://github.com/IamSRC12/clipboard-for-windows/actions/workflows/ci.yml/badge.svg)](https://github.com/IamSRC12/clipboard-for-windows/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/IamSRC12/clipboard-for-windows?style=flat-square)](https://github.com/IamSRC12/clipboard-for-windows/releases/latest)
[![License](https://img.shields.io/github/license/IamSRC12/clipboard-for-windows?style=flat-square)](LICENSE)

A lightweight, native clipboard manager for Windows 11/10 built with **Rust**, **Tauri v2**, **React**, **TypeScript**, and **Tailwind CSS**, featuring **Translucent (Acrylic)**, **Light**, and **Dark** themes, custom accent colors, draggable pins, auto-filter rules, 5s image hover preview, and single-file local SQLite storage.

- **[Download Latest Release (`v0.5.2`)](https://github.com/IamSRC12/clipboard-for-windows/releases/latest)** · [Changelog](CHANGELOG.md) · [MIT License](LICENSE)

## Screenshots

<table>
  <tr>
    <td align="center"><b>Main Window</b></td>
    <td align="center"><b>Settings — Themes &amp; Categories</b></td>
    <td align="center"><b>Settings — Behavior &amp; Data</b></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/screenshots/main-window.jpg" alt="Clipboard for Windows main window" width="280" /></td>
    <td align="center"><img src="docs/screenshots/settings-appearance-categories.png" alt="Settings - Theme, Accent Color, and Manage Categories" width="280" /></td>
    <td align="center"><img src="docs/screenshots/settings-behavior-data.png" alt="Settings - Behavior and Data & System" width="280" /></td>
  </tr>
</table>

## Architecture

```mermaid
flowchart LR
  OS["Windows OS\nWin+V Hook & WM_CLIPBOARDUPDATE"] --> CORE["Rust / Tauri v2 Backend\nclipboard_monitor · hotkey_winv · paste_engine"]
  CORE --> DB["SQLite WAL + FTS5\n./data/clipboard.db"]
  CORE <--> UI["React + TypeScript + Tailwind\nFrameless Acrylic / Dark / Light UI"]
```

## Features

- **Translucent, Light & Dark Themes** — Resizable frameless floating window (`540 × 410 px` default, bounds saved to `data/config.json`) with native Windows **Acrylic** transparency, customizable opacity, dark mode glass, and 7 Fluent accent presets + custom color picker. Closes via `X`, `Win+V`, `Esc`, or paste (no accidental blur auto-hide).
- **Zero-Polling Clipboard Capture** — Hidden `HWND_MESSAGE` Win32 listener (`WM_CLIPBOARDUPDATE`) capturing text, links, code snippets, and images (`PNG`, `CF_DIBV5`, `CF_DIB`) with SHA-256 deduplication and source app detection.
- **Instant Paste & Copy** — Clicking any clip or pressing `Enter` writes it back to the clipboard, restores focus to your previous foreground window, and sends `Ctrl+V` via `SendInput`.
- **Unlimited Draggable Pinned Clips** — Horizontal wheel-scrollable pinned strip anchored at the bottom (and all pinned clips grouped at the bottom of clip lists), with inline label editing and smooth drag-and-drop reordering persisted in SQLite.
- **Fast Full-Text Search, Deletable Categories & Auto-Filter Rules** — SQLite WAL + **FTS5** search across text, labels, URLs, and source apps. Manage both prebuilt and custom categories (with **Restore Defaults**) plus automated `>` / `<` length and substring filter rules inside Settings.
- **Image Hover Preview** — Hover over any image clip for **5s** (configurable `1s–8s` in Settings) to preview it full-size with dimensions, file size, Copy, and Paste.
- **Safe Clear Controls** — Title bar menu with `Delete Unpinned` and 2-step confirmed `Delete All`.
- **Global `Win + V` Override** — Dedicated low-level keyboard hook (`WH_KEYBOARD_LL`) with `0xFF` Start Menu suppression and non-blocking event dispatch. Pause/resume anytime from Settings or the system tray.
- **One-Time Windows Clipboard History Migration** — Backs up existing Win+V items via WinRT STA to `data/ms_clipboard_backup.json` and imports them into `data/clipboard.db`.
- **100% Local Single-App Storage** — Everything lives locally in `./data/clipboard.db` (SQLite WAL + FTS5 + PNG/thumbnail blobs). No cloud sync, no telemetry, no accounts.

## Download

Grab the latest prebuilt release from the [Latest Release](https://github.com/IamSRC12/clipboard-for-windows/releases/latest) page:

- `ClipboardForWindows-Setup-v*.exe` — Proper Windows **Inno Setup** installer (recommended)
- `clipboard-for-windows.exe` — Standalone Windows x64 executable (embedded frontend)
- `Clipboard-for-Windows-v*-win-x64-portable.zip` — Portable bundle with executable, `RESTORE_MS_CLIPBOARD.BAT`, `README.md`, and `LICENSE`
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
- Run `scripts\RESTORE_MS_CLIPBOARD.BAT` (sets `HKCU\Software\Microsoft\Clipboard\EnableClipboardHistory = 1`).

## Build from Source

### Prerequisites
- Windows 10/11 (x64)
- [Rust](https://rustup.rs/) (edition 2021)
- [Node.js](https://nodejs.org/) 18+
- Visual Studio C++ Build Tools & WebView2 Runtime

### Commands

```bat
:: Build standalone release executable (embeds dist/ via tauri/custom-protocol)
scripts\BUILD_RELEASE.BAT

:: Launch (starts release executable with --show if built, otherwise dev mode)
scripts\START.BAT

:: Export local source snapshot (gitignored)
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
├── scripts/
│   ├── START.BAT
│   ├── BUILD_RELEASE.BAT
│   ├── PUBLISH_GITHUB.BAT
│   ├── RESTORE_MS_CLIPBOARD.BAT
│   ├── export_code_txt.ps1
│   └── publish_github.ps1
```

## License

MIT — see [LICENSE](LICENSE).
