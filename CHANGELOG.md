# Changelog

All notable changes to `txrx` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-30

### Added
- **Multi-Tab Sessions**: Open and monitor multiple independent serial ports concurrently in a single window (`Cmd/Ctrl+Shift+T` to open, `Cmd/Ctrl+W` to close), with live per-tab connection & recording indicators.
- **Live Streaming Disk Logging**: Continuous buffered log streaming to disk with automatic `64 MiB` file rotation (`Save ▾ -> Start Live Disk Log...` or `--log <PATH>`) for overnight burn-in captures.
- **CLI Launch Arguments**: Connect directly from the terminal (`txrx /dev/cu.usbserial-10 -b 115200 --hex --log capture.log`, `--framed`, `--version`, `--help`).
- **Terminal Word Wrap Toggle**: Added an always-visible `Word Wrap` switch in the left `Terminal & View` panel that automatically wraps overflowing TTY (including wide CJK glyphs) and byte-aligned HEX lines while preserving 1-to-1 vertical alignment in `TTY | HEX` split mode, unbroken drag-selection copy, and keyword search jumping.
- **Global UI Scale (`80%`–`150%`)**: Added a UI scale option in `Settings -> Appearance` scaling GPUI root `rem` units, typography, controls, modals, and terminal text uniformly (with one-click percentage reset to `100%`).
- **In-App Auto-Update**: Automatic startup & manual update checks against GitHub Releases (`Settings -> About` and `txrx -> Check for Updates...`), non-intrusive tab-bar update badge, native binary magic verification, one-click in-place self-update, and instant restart.
- **Portable + Installer Releases**: Every release ships both portable executables and native installers across all three platforms (`macOS .dmg`, `Linux .deb`, `Windows Inno Setup -setup.exe`).
- **Native Branding & Packaging**: Minimalist bidirectional TX/RX vector logo (`assets/logo.svg`), runtime macOS Dock/`Cmd+Tab` icon injection, macOS `.icns` + `.app`/`.dmg`, Windows `.ico` + version metadata embedded via `build.rs`, and Linux `.desktop` launcher.
- **Open-Source Governance**: Added `CHANGELOG.md`, `CONTRIBUTING.md`, GitHub Issue/PR templates, and a PR-only CI check workflow.

### Changed
- Renamed project, crate, binary, and repository from `gpui-serial` to `txrx` with automatic config migration from legacy `gpui-serial/config.json`.
- Promoted the comfortable `1.2×` UI density to the new `100%` default scale with proportional `rems`-based controls and `1240×760` default window dimensions.
- Unified left-panel `Terminal & View` and `Auto-Reconnect` rows into a consistent left-label + right-control layout and moved the RX/TX color legend and switch directly into the left panel.
- Simplified Release artifacts to direct native executables plus native OS installers across macOS, Linux, and Windows.

### Fixed
- Prevented the bottom multi-line TX composer input from collapsing to `80px` width under GPUI/Taffy flex layout.

## [0.1.0] - 2026-12-27

### Added
- Initial beta release of the three-column GPU-accelerated serial debugging workbench (`Left Config | Center Terminal + Manual Composer | Right Quick-Send Presets`) built with Rust 2024, GPUI, and `gpui-component`.
- Interactive VT100/ANSI Terminal Mode and Framed Log Mode with synchronized draggable `TTY | HEX` split view, mouse drag selection, right-click copy/paste menu, and keyword search (`Cmd/Ctrl+F`).
- Orthogonal `2 × 3` theme matrix (`Follow System / Light / Dark` × `Default / Nord / One Dark`), automatic OS language detection (`Follow System / 中文 / EN`), terminal font zoom (`Cmd/Ctrl +/-/0`), customizable shortcuts, remembered window size, and About tab.
- 10 character encodings (`UTF-8`, `GBK`, `GB18030`, `Big5`, `Shift_JIS`, `EUC-KR`, `Latin-1`, `ASCII`, `UTF-16LE`, `UTF-16BE`), 8 checksum/CRC engines, per-preset Manual & Periodic Timers, chunked file transfer, and `loopback://virtual` simulator.
