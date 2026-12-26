# Architecture Overview

`gpui-serial` is organized as a modular Rust workspace separating pure serial protocol/framing logic from the background hardware I/O worker and the foreground GPUI presentation layer.

## Module Layout

- `src/protocol.rs` — Hexadecimal parser, C-style ASCII escape expander, lossless non-UTF8 display formatters (`ASCII`, `HEX`, `HEX+ASCII`), line-ending rules, and checksum/CRC implementations (`SUM-8`, `XOR-8`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS`, `CRC-16/CCITT`, `CRC-32`).
- `src/framing.rs` — `FrameAccumulator` stream segmenter (`NewlineWithIdle`, `PacketTimeout`, `Immediate`) and `LogBuffer`, a `VecDeque`-backed ring buffer capped by both entry count (`10,000` entries) and raw payload memory (`16 MiB`).
- `src/config.rs` — Typed UART parameters, Quick Command macro definitions, atomic temporary-file JSON persistence, and input bound sanitization.
- `src/serial.rs` — Cross-platform port discovery, natural OS port sorting, `SerialEndpoint` trait abstraction, built-in `VirtualLoopbackEndpoint`, macOS PTY `IOSSIOSPEED` fallback, and `SerialSession` single-handle worker thread.
- `src/text_input.rs` — Custom `FlatTextInput` GPUI entity implementing `EntityInputHandler`, UTF-8/UTF-16 IME composition mapping, clipboard operations, selection rendering, and horizontal caret viewport auto-scrolling.
- `src/theme.rs` & `src/ui_widgets.rs` — Flat Dark and Light industrial color palettes, crisp 1px-bordered controls, directional `deferred(anchored())` floating popover menus, and constant-height line wrapping into `DisplayRow` slices.
- `src/app.rs` & `src/main.rs` — Top-level `SerialWorkspace` entity orchestrating reactive GPUI tasks, auto-reconnect timers, periodic auto-send timers, native file dialogs, and virtualized terminal rendering.

## Key Engineering Decisions

### 1. Single-Handle Non-Blocking Serial I/O Loop
On Windows, duplicating or `try_clone()`-ing a synchronous Win32 `COM` port `HANDLE` across separate reader and writer threads causes `WriteFile` or `EscapeCommFunction` (DTR/RTS) to block while `ReadFile` is pending. To ensure identical, deadlock-free behavior across Windows, Linux, and macOS:

1. A single dedicated background OS thread (`gpui-serial-io`) owns the `Box<dyn SerialPort>` with a `12 ms` read timeout.
2. Each iteration drains queued `IoCommand`s (`Write`, `SendFile` chunks, `SetDtr`, `SetRts`, `SendBreak`, `Close`) via `mpsc::Receiver::try_recv()`, polls incoming RX bytes, and samples modem input lines (`CTS`, `DSR`, `CD`, `RI`) every `200 ms`.
3. Events stream back to the GPUI foreground thread over a bounded `async_channel`, keeping the UI thread 100% non-blocking at 120 FPS.

### 2. Constant-Height Virtualized Terminal Rendering
GPUI's `uniform_list` achieves $O(\text{visible rows})$ layout cost by requiring every rendered item to share an identical pixel height (`22 px`). Rather than letting multi-line frames dynamically stretch row heights—which causes row overlap in `uniform_list`—`ui_widgets::build_display_rows_for_entry` pre-segments wrapped frames on Unicode character boundaries into indented `22 px` continuation rows, and `SerialWorkspace` caches `Vec<DisplayRow>` incrementally so hover and cursor repaints perform zero redundant formatting.

### 3. Capture-Phase Popover Dismissal Without Bounce
GPUI dispatches `on_mouse_down_out` during `DispatchPhase::Capture` on mouse-down, before `on_click` fires on mouse-up. Dropdown triggers suppress their `on_click` open handler while their own menu is already open, allowing a second click on the trigger to close the menu cleanly on mouse-down without re-opening on mouse-up.
