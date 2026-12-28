# Architecture Overview

`txrx` separates pure protocol/encoding/framing engines from the single-handle hardware I/O worker and the compact `gpui-component` desktop presentation layer.

## Module Layout

- `src/cli.rs` — Zero-dependency CLI argument parser (`PORT`, `-b/--baud`, `-l/--log`, `--hex`, `--framed`, `--version`, `--help`).
- `src/logger.rs` — `SessionLogger` continuous buffered disk logger with automatic `64 MiB` size-based file rotation.
- `src/protocol.rs` — Multi-encoding engine (`UTF-8`, `GBK`, `GB18030`, `Big5`, `Shift_JIS`, `EUC-KR`, `Latin-1`, `ASCII`, `UTF-16LE`, `UTF-16BE`) backed by `encoding_rs`, hex parser, C-style escape expander, and 8 checksum/CRC engines (`SUM-8`, `XOR-8`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS`, `CRC-16/CCITT`, `CRC-32`).
- `src/terminal.rs` — `TerminalScreen` interactive VT100/ANSI-lite emulator handling `\r` carriage-return overwrite, `\n`, `\x08` backspace, SGR/CSI sequences (`ESC[2J`, `ESC[K`), split multi-byte boundary reassembly, per-line 1-to-1 raw bytes for TTY|HEX split view, per-char/per-byte `ByteOrigin` (`Rx`/`Tx`) tracking, and case-insensitive keyword search.
- `src/framing.rs` — `FrameAccumulator` packet segmenter (`NewlineWithIdle`, `PacketTimeout`, `Immediate`) and `LogBuffer` ring buffer capped at `10,000` frames / `16 MiB`.
- `src/i18n.rs` — Zero-allocation bilingual (`中文` / `EN`) runtime UI dictionary synced with `gpui_component::set_locale`.
- `src/config.rs` — Typed UART parameters, `WorkMode` (`Terminal` default / `Direct` framed), `ThemeMode` (`System` / `Light` / `Dark`), `ThemePalette` (`Default` / `Nord` / `OneDark`), `KeybindingsConfig`, `colorize_rx_tx`, `QuickCommand` presets, and atomic JSON persistence (`txrx/config.json` with legacy `gpui-serial` fallback).
- `src/serial.rs` — Cross-platform port discovery, natural OS port sorting, `SerialEndpoint` trait, `VirtualLoopbackEndpoint` interactive shell/echo simulator, macOS PTY `IOSSIOSPEED` fallback, and `SerialSession` single-handle worker thread.
- `src/theme.rs` & `src/ui_widgets.rs` — Daylight Steel Blue, Nord Dark, and One Dark `gpui_component::Theme` synchronization, calm secondary toggle variants (`soft_toggle_variant`), `SerialPalette` semantic RX/TX tokens, hardware modem-line `signal_pill` indicators, and constant-height line wrapping (`DisplayRow`).
- `src/app/` & `src/main.rs` — Modular three-column `SerialWorkspace` split cleanly by responsibility:
  - `src/app/tabs.rs` — `TabWorkbench` multi-tab container hosting concurrent independent `SerialWorkspace` sessions with live connection/recording tab badges.
  - `src/app/mod.rs` — `SerialWorkspace` state, constructors, `Focusable`, `Render`, and public re-exports.
  - `src/app/keybindings.rs` — GPUI actions, `ShortcutSlot`, keystroke parsing/display, and live keymap rebinding.
  - `src/app/terminal_capture.rs` — Hidden IME/keyboard capture entity (`EntityInputHandler`) for live Terminal Mode input.
  - `src/app/session_io.rs` — Serial port connect/disconnect/auto-reconnect, async `IoEvent` ingestion, modem pins, file streaming, and log export.
  - `src/app/terminal_ops.rs` — Terminal scroll math, drag-selection extraction, clipboard helpers, and keyword search navigation.
  - `src/app/presets.rs` — Manual composer transmission, TX history recall, periodic auto-send, and quick-send preset execution.
  - `src/app/left_panel.rs` — Column 1: Serial configuration, encoding, modem lines, independent `[TTY]` / `[HEX]` toggles, and RX/TX colorize toggle.
  - `src/app/viewport_terminal.rs` — Column 2 top: Center header, keyword Search Bar (`Cmd/Ctrl-F`), synchronized TTY / HEX / Split viewports, and right-click context menu.
  - `src/app/viewport_framed.rs` — Column 2 Framed Log Mode virtualized packet list and Frame Inspector strip.
  - `src/app/composer.rs` — Column 2 bottom: Multi-line auto-grow input (`Enter` send / `Shift+Enter` newline), Text/HEX, EOL, CRC, and file streaming.
  - `src/app/right_panel.rs` — Column 3: Quick-Send Preset cards with in-place editing and per-card Manual/Timer controls.
  - `src/app/settings_modal.rs` — Centered Settings modal (Appearance, Nord/One Dark palettes, language, RX/TX coloring, and interactive shortcut recorder).
