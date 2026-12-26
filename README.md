# GPUI Serial

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#platform-support)

**GPUI Serial** is a fast, minimalist, GPU-accelerated cross-platform serial port debugging assistant written in Rust with [GPUI](https://gpui.rs) (the UI engine created by Zed). It is designed with a clean, flat, utilitarian interface tailored for embedded systems, firmware bring-up, Modbus/industrial protocol inspection, and hardware debugging across **macOS**, **Linux**, and **Windows**.

---

## Features

- **Cross-Platform Hardware & Virtual Port Discovery**
  - Automatic detection of USB-UART adapters (FTDI, CH340, CP210x, CDC-ACM), onboard PCI UARTs, and Bluetooth serial links with USB `VID:PID` and product metadata.
  - Natural device ordering across platforms (`COM1, COM2, COM10` on Windows; `/dev/cu.usb*` prioritized ahead of blocking `/dev/tty.*` on macOS; `/dev/ttyUSB*` and `/dev/ttyACM*` on Linux).
  - Editable port combo-box supporting custom paths such as `socat` / QEMU pseudo-terminals (`/dev/ttys*`, `/tmp/vserial0`, `\\.\COM25`), including automatic macOS PTY `IOSSIOSPEED` fallback.
  - Built-in `loopback://virtual` UART and AT simulator for hardware-free testing.
- **Full UART Configuration & Auto-Reconnect**
  - Standard baud rate presets (`1200` bps up to `2,000,000` bps, including `74880` for ESP boot ROM output) plus arbitrary custom integer baud rates (e.g., `250000` for DMX512 / 3D printers, `31250` for MIDI).
  - Configurable data bits (`5`, `6`, `7`, `8`), parity (`None`, `Odd`, `Even`), stop bits (`1`, `2`), and flow control (`None`, `XON/XOFF`, `RTS/CTS`).
  - Automatic hot-plug reconnection when a USB serial adapter is unplugged and reconnected.
- **Hardware Modem Control & Signal Monitoring**
  - Real-time interactive toggling of `DTR` and `RTS` output pins.
  - Live status indicators for `CTS`, `DSR`, `CD`, and `RI` input lines.
  - One-click `50 ms` UART `BREAK` signal transmission.
- **High-Throughput Virtualized Terminal Monitor**
  - GPU-accelerated virtualized log rendering (`uniform_list`) capable of smooth scrolling under sustained high-baud traffic.
  - Strict ring-buffer memory bounds (`10,000` frames / `16 MiB` raw payload cap) preventing unbounded memory growth during overnight captures.
  - Instant display switching between `ASCII` (UTF-8 clean with lossless non-UTF8 byte safety), `HEX`, and `HEX+ASCII` side-by-side views.
  - Configurable stream framing: **Line + Idle Flush** (`\n` split with `40 ms` trailing prompt flush), **Packet Timeout** (`10 ms`, `20 ms`, `50 ms` inter-byte gap), or **Raw Chunks (`0 ms`)**.
  - Millisecond timestamps (`HH:MM:SS.mmm`), `RX`/`TX`/`SYS` direction tags, visible control-character tokens (`␍`, `␊`, `␉`, `␀`), uniform-height column wrapping, auto-scroll (`Follow`), and **Pause** (freezes viewport while accurately tracking live wire throughput).
  - Real-time substring & hex search filter and an interactive **Frame Inspector** bar with one-click `Copy HEX` and `Copy ASCII`.
  - Native export to formatted `.log` text or raw received `.bin` binary streams.
- **Protocol-Grade Transmit Composer & Quick Macros**
  - `ASCII` mode (with optional `\n`, `\r`, `\t`, `\0`, `\xHH` escape sequence expansion and `None` / `LF` / `CR` / `CRLF` line endings) and `HEX` mode (accepting flexible spacing, `0x` prefixes, and punctuation separators without appending unintended ASCII line endings).
  - Built-in checksum/CRC calculator & auto-appender: `SUM-8`, `XOR-8 (BCC)`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS (LE)`, `CRC-16/CCITT (BE)`, and `CRC-32 (LE)`, with live outgoing byte count and hex preview as you type.
  - Periodic timed **Auto-Send** (`10 ms` – `3,600,000 ms`), command history (`Up`/`Down` keys and dropdown), and chunked **File Streaming** with live progress and cancellation.
  - Toggleable **Quick Commands** macro sidebar with persistent JSON storage.
  - Flat **Dark** and **Light** industrial themes.

---

## Platform Support & Prerequisites

### macOS
- Rust stable toolchain (`1.85+` / Rust 2024 edition)
- Xcode Command Line Tools (`xcode-select --install`)
- Uses Metal GPU rendering with runtime shader compilation (`runtime_shaders`), requiring no separate Metal toolchain download.

### Linux (X11 & Wayland)
Install development headers for X11/Wayland, fontconfig, and `libudev`:

```bash
sudo apt-get update
sudo apt-get install -y \
  pkg-config libudev-dev libxcb1-dev libxcb-render0-dev \
  libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev \
  libfreetype6-dev libssl-dev
```

*(To build without `libudev` on minimal Linux targets, pass `--no-default-features`.)*

### Windows
- Rust stable toolchain (`x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`)
- Visual Studio C++ Build Tools / Windows 10+ SDK

---

## Building & Running

```bash
# Clone the repository
git clone https://github.com/orgaworl/gpui-serial.git
cd gpui-serial

# Run in development mode
cargo run

# Build optimized release binary
cargo build --release
```

### Running Tests & Lints

```bash
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

---

## Keyboard Shortcuts

| Action | macOS | Windows / Linux |
| :--- | :--- | :--- |
| Open / Close Port | `Cmd + D` | `Ctrl + D` |
| Send Payload | `Enter` or `Cmd + Enter` | `Enter` or `Ctrl + Enter` |
| Recall TX History | `Up` / `Down` (in TX input) | `Up` / `Down` (in TX input) |
| Clear Terminal Log | `Cmd + K` | `Ctrl + K` |
| Focus Search Filter | `Cmd + F` | `Ctrl + F` |
| Focus TX Input | `Cmd + L` | `Ctrl + L` |
| Refresh Serial Ports | `Cmd + R` | `Ctrl + R` |
| Export Formatted Log | `Cmd + S` | `Ctrl + S` |
| Dismiss Menu / Clear Filter | `Escape` | `Escape` |
| Quit Application | `Cmd + Q` | `Ctrl + Q` |

---

## Configuration Storage

Workspace preferences, recent TX history, and Quick Command macros are automatically persisted in JSON format at:

- **macOS:** `~/Library/Application Support/gpui-serial/config.json`
- **Linux:** `$XDG_CONFIG_HOME/gpui-serial/config.json` (or `~/.config/gpui-serial/config.json`)
- **Windows:** `%APPDATA%\gpui-serial\config.json`

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for internal design details covering the single-handle I/O worker loop, stream framing state machine, and GPUI rendering pipeline.

---

## License

Released under the [MIT License](LICENSE).
