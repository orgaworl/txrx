# Architecture Overview

`gpui-serial` separates pure protocol/encoding/framing engines from the single-handle hardware I/O worker and the compact `gpui-component` desktop presentation layer.

## Module Layout

- `src/protocol.rs` — Multi-encoding engine (`UTF-8`, `GBK`, `GB18030`, `Big5`, `Shift_JIS`, `EUC-KR`, `Latin-1`, `ASCII`, `UTF-16LE`, `UTF-16BE`) backed by `encoding_rs`, hex parser, C-style escape expander, and 8 checksum/CRC engines (`SUM-8`, `XOR-8`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS`, `CRC-16/CCITT`, `CRC-32`).
- `src/terminal.rs` — `TerminalScreen` interactive VT100/ANSI-lite emulator handling `\r` carriage-return overwrite, `\n`, `\x08` backspace, SGR/CSI sequences (`ESC[2J`, `ESC[K`), and split multi-byte boundary reassembly across OS read chunks.
- `src/framing.rs` — `FrameAccumulator` packet segmenter (`NewlineWithIdle`, `PacketTimeout`, `Immediate`) and `LogBuffer` ring buffer capped at `10,000` frames / `16 MiB`.
- `src/i18n.rs` — Zero-allocation bilingual (`中文` / `EN`) runtime UI dictionary synced with `gpui_component::set_locale`.
- `src/config.rs` — Typed UART parameters, `WorkMode` (`Direct` / `Terminal`), `ThemeMode` (`Light` default / `Dark`), macro presets, and atomic JSON persistence.
- `src/serial.rs` — Cross-platform port discovery, natural OS port sorting, `SerialEndpoint` trait, `VirtualLoopbackEndpoint` interactive shell/echo simulator, macOS PTY `IOSSIOSPEED` fallback, and `SerialSession` single-handle worker thread.
- `src/theme.rs` & `src/ui_widgets.rs` — Daylight-first and carbon-dark `gpui_component::Theme` synchronization (`ActiveTheme`), `SerialPalette` semantic RX/TX tokens, hardware modem-line `signal_pill` indicators, and constant-height line wrapping (`DisplayRow`).
- `src/app.rs` & `src/main.rs` — Compact sidebar-free `SerialWorkspace` wrapped in `gpui_component::Root` with `gpui-component-assets` Lucide SVG icons, `Input`/`InputState`, segmented `TabBar`s, `Popover` (`8N1` config), `DropdownMenu`s, `ButtonGroup`s, `Switch`es, `Progress` bar, and `TerminalInputCapture` live TTY keystroke streaming.
