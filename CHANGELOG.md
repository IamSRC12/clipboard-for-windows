# Changelog

All notable changes to **Clipboard for Windows** are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [0.5.2] - 2026-12-29

### Added
- Dedicated GitHub Actions CI workflow (TypeScript typecheck, Vite build, `cargo test`, `rustfmt`, `clippy`).
- Additional Rust unit tests for pin reorder persistence, FTS5 label update/delete lifecycle, and category auto-filter rules (`13 passed`).
- Weekly Dependabot updates for Cargo, npm, and GitHub Actions.

### Changed
- Clean semver release replacing intermediate `-build.X` CI tags; tag-only auto-releases.
- Moved root helper scripts (`BUILD_RELEASE.BAT`, `PUBLISH_GITHUB.BAT`, `RESTORE_MS_CLIPBOARD.BAT`, `START.BAT`) into `scripts/` and untracked `CODE.TXT`.

## [0.5.0] - 2026-12-27

### Added
- True transparent Acrylic fix, deletable prebuilt categories with Restore Defaults, strict `>`/`<` auto-filter rules, and configurable 5s image hover preview.

## [0.4.0] - 2026-12-27

### Added
- Drag-and-drop reordering for pinned clips across the bottom strip and Pinned tab.

## [0.3.0] - 2026-12-27

### Added
- Settings UI, category auto-filter rules, Win+V toggle fix, and Inno Setup installer.

## [0.1.0] - 2026-12-27

### Added
- Initial release with Rust + Tauri v2 shell, SQLite WAL + FTS5 local storage, unlimited pins, and global `Win+V` hook.
