<div align="center">

# gpui-serial

[![Build Status](https://github.com/orgaworl/gpui-serial/actions/workflows/ci.yml/badge.svg)](https://github.com/orgaworl/gpui-serial/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#installation)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](Cargo.toml)
[![UI: gpui-component](https://img.shields.io/badge/UI-gpui--component-18181B.svg)](https://github.com/longbridge/gpui-component)

`gpui-serial` is a compact, daylight-first, GPU-accelerated serial port debugging assistant.

</div>

It combines an interactive **VT100/ANSI TTY Terminal Mode** and a framed **Direct Send Packet Mode** into a single sidebar-free desktop window for **macOS**, **Linux**, and **Windows**—built in Rust with Zed's [GPUI](https://gpui.rs) engine and Longbridge's [`gpui-component`](https://github.com/longbridge/gpui-component) UI kit.

<p align="center">
  <img src="assets/preview.svg" alt="gpui-serial compact daylight UI preview" width="920">
</p>

## Highlights

* **Compact & Daylight-First (`gpui-component`)** — Built on `gpui-component` (`Input`, `TabBar`, `Popover`, `DropdownMenu`, `ButtonGroup`, `Switch`, `Progress`, and Lucide SVG icons) with zero permanent sidebars and only `118 px` of total chrome height. Defaults to a crisp daylight theme with instant **Light / Dark** and **Chinese / English (`中文` / `EN`)** runtime switching.
* **Dual Operating Modes** — Switch seamlessly between **Direct Send Mode** (packet framing, checksum/CRC appending, periodic timer) and **Terminal Mode** (live keystroke-by-keystroke UART transmission, `\r` overwrite, ANSI CSI handling, `Ctrl-C`/`Tab`/arrow keys).
* **Multi-Encoding Engine** — First-class RX decoding and TX encoding across 10 character sets: `UTF-8`, `GBK`, `GB18030`, `Big5`, `Shift_JIS`, `EUC-KR`, `Latin-1`, `ASCII`, `UTF-16LE`, and `UTF-16BE`.
* **Blazingly Fast & Memory-Safe** — Rendered at 120 FPS on Metal, DirectX, and Vulkan/Wayland/X11 with a virtualized list (`10,000` frames / `16 MiB` ring-buffer cap) and a deadlock-free background I/O worker.
* **Batteries-Included** — Built-in `loopback://virtual` UART simulator, automatic macOS `socat` / QEMU PTY compatibility, periodic auto-send (`10 ms` – `3600 s`), log saving (`.log` & `.bin`), chunked file streaming, and hot-plug auto-reconnect.

## Table of Contents

* [Highlights](#highlights)
* [Installation](#installation)
  * [Using Cargo](#using-cargo)
  * [Building from Source](#building-from-source)
  * [System Dependencies by Platform](#system-dependencies-by-platform)
  * [Linux Serial Port Permissions](#linux-serial-port-permissions)
* [Upgrading](#upgrading)
* [Usage](#usage)
  * [Compact Top Bar and `8N1` Popover](#compact-top-bar-and-8n1-popover)
  * [Direct Send Mode vs Terminal Mode](#direct-send-mode-vs-terminal-mode)
  * [Character Encodings (`UTF-8`, `GBK`, `UTF-16`, etc.)](#character-encodings-utf-8-gbk-utf-16-etc)
  * [Display Formats, Framing, and Log Export](#display-formats-framing-and-log-export)
  * [Periodic Auto-Send, Checksums, and Quick Macros](#periodic-auto-send-checksums-and-quick-macros)
* [Key Bindings](#key-bindings)
* [Examples](#examples)
  * [Hardware-Free Trial with `loopback://virtual`](#hardware-free-trial-with-loopbackvirtual)
  * [Debugging `GBK` / `GB18030` MCU Firmware Output](#debugging-gbk--gb18030-mcu-firmware-output)
  * [Virtual Null-Modem Pair with `socat` or QEMU](#virtual-null-modem-pair-with-socat-or-qemu)
  * [Modbus RTU Inspection with Automatic CRC-16](#modbus-rtu-inspection-with-automatic-crc-16)
* [Configuration](#configuration)
* [Advanced Topics](#advanced-topics)
  * [Performance and Memory Bounds](#performance-and-memory-bounds)
  * [Single-Handle Cross-Platform I/O Loop](#single-handle-cross-platform-io-loop)
  * [Automated Visual and Smoke Testing](#automated-visual-and-smoke-testing)
* [Tips and Troubleshooting](#tips-and-troubleshooting)
* [License](#license)

---

## Installation

### Using Cargo

Install directly from GitHub using Cargo (`Rust 1.85+` with the 2024 edition):

```sh
cargo install --git https://github.com/orgaworl/gpui-serial.git
gpui-serial
```

### Building from Source

```sh
git clone --depth 1 https://github.com/orgaworl/gpui-serial.git
cd gpui-serial
cargo build --release

# Binary is placed at:
./target/release/gpui-serial
```

### System Dependencies by Platform

| Platform | Requirements |
| :--- | :--- |
| **macOS** | Xcode Command Line Tools (`xcode-select --install`). Uses Metal with runtime shader compilation (`runtime_shaders`)—no separate Metal toolchain download is needed. |
| **Windows** | Rust MSVC toolchain (`x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`) + Visual Studio C++ Build Tools / Windows 10+ SDK. |
| **Linux (Ubuntu / Debian)** | `sudo apt-get install -y pkg-config libudev-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev libfreetype6-dev libssl-dev` |
| **Linux (Fedora / RHEL)** | `sudo dnf install -y pkgconf-pkg-config systemd-devel libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel wayland-devel fontconfig-devel freetype-devel openssl-devel` |
| **Linux (Arch Linux)** | `sudo pacman -S --needed pkgconf systemd-libs libxcb libxkbcommon libxkbcommon-x11 wayland fontconfig freetype2 openssl` |

> **Note:** On minimal Linux targets without `libudev`, build with `--no-default-features`:
> ```sh
> cargo build --release --no-default-features
> ```

### Linux Serial Port Permissions

Add your user once to the serial device group (`dialout` or `uucp`) and re-login so root privileges are never needed:

```sh
# Debian / Ubuntu / Fedora
sudo usermod -aG dialout "$USER"

# Arch Linux
sudo usermod -aG uucp "$USER"
```

---

## Upgrading

```sh
# If installed via cargo install:
cargo install --git https://github.com/orgaworl/gpui-serial.git --force

# If built from a local Git checkout:
git pull --ff-only && cargo build --release
```

---

## Usage

### Compact Top Bar and `8N1` Popover

All connection and global controls live in a single `34 px` top bar:

1. **Port Combo-Box** — Pick a discovered hardware port from `▾` (sorted naturally across `COM*`, `/dev/cu.*`, `/dev/ttyUSB*`), or type any custom device path (`/dev/ttys004`, `/tmp/vserial0`, `\\.\COM25`).
2. **Baud Combo-Box** — Pick from 16 standard rates (`1200` .. `2000000`, including `74880` for ESP ROM logs) or enter any custom integer baud rate (`50` – `20,000,000` bps).
3. **`8N1 ▾` Popover** — Click to configure Data Bits (`5`/`6`/`7`/`8`), Parity (`None`/`Odd`/`Even`), Stop Bits (`1`/`2`), Flow Control (`None`/`XON/XOFF`/`RTS/CTS`), **Auto-Reconnect**, and `50 ms` UART **BREAK** without cluttering the main window.
4. **Footer Signal Strip** — Toggle `DTR` and `RTS` output pins directly in the `21 px` status footer and monitor live `CTS` and `DSR` line states alongside byte/rate counters.
5. **Theme & Language** — Click the **Moon / Sun** icon button to switch Light and Dark themes across `gpui-component` and **`EN` / `中`** to switch UI languages instantaneously.

### Direct Send Mode vs Terminal Mode

Toggle **`[ Direct | Terminal ]`** (`[ 直接发送 | 终端 ]` or `Cmd/Ctrl-T`) at any time without dropping the connection or losing buffered data:

* **Direct Send Mode** — Packet-oriented view with millisecond timestamps, `RX`/`TX` tags, configurable packet framing (`Line`, `10/20/50 ms` timeout, `Raw`), substring/hex filtering, clickable **Frame Inspector**, and composer-driven transmission.
* **Terminal Mode** — Interactive VT100/ANSI console stream. Click inside the viewport and type directly:
  * Printable text & IME input are encoded in the active character set and transmitted immediately.
  * Supports `Enter`, `Backspace` (`0x08`), `Tab` (`\t`), ANSI cursor arrows (`ESC [ A..D`), `Ctrl-C` (`0x03` SIGINT), `Ctrl-D` (`0x04`), `Ctrl-Z` (`0x1A`), clipboard paste, `\r` in-place carriage-return overwrite, `ESC [ 2 J` clear, and SGR escape stripping.
  * Optional **`Echo` (`回显`)** toggle for half-duplex targets that do not echo typed characters.

### Character Encodings (`UTF-8`, `GBK`, `UTF-16`, etc.)

Select the wire character set from the top-bar encoding menu (`UTF-8 ▾`):

| Category | Supported Encodings |
| :--- | :--- |
| **Unicode** | `UTF-8` *(default)*, `UTF-16LE`, `UTF-16BE` |
| **Chinese** | `GBK`, `GB18030`, `Big5` |
| **East Asian** | `Shift_JIS` (Japanese), `EUC-KR` (Korean) |
| **Single-Byte** | `Latin-1 (ISO-8859-1)`, `ASCII (7-bit strict)` |

The selected encoding applies symmetrically to **incoming RX text decoding**, **outgoing TX text encoding**, **live Terminal Mode keystrokes**, and **formatted log exports**. Split multi-byte sequences arriving across OS read chunk boundaries are reassembled automatically.

### Display Formats, Framing, and Log Export

* **`[ Text | HEX | Mix ]`** — Switch instantaneously between decoded text, uppercase hex bytes, or side-by-side `HEX | Text` dump.
* **`Line ▾` Framing** — Choose `Line (\n + 40ms idle)` (splits lines while flushing trailing prompts like `login: ` after `40 ms`), `10 / 20 / 50 ms` packet gap timeout, or `0 ms` raw chunks.
* **`Pause` (`暂停`)** — Freezes the viewport for inspection while background capture and live wire byte/throughput counters keep running.
* **`Save ▾` (`保存 ▾` / `Cmd/Ctrl-S`)** — Export either formatted text logs (`.log`) or raw received bytes (`.bin`).

### Periodic Auto-Send, Checksums, and Quick Macros

* **Periodic Timer (`Loop` / `定时`)** — Enter an interval (`10` – `3,600,000 ms`) in the bottom bar and toggle the **`Loop`** switch to transmit the composer payload repeatedly.
* **Checksums & CRCs (`No CRC ▾`)** — Auto-append `SUM-8`, `XOR-8 (BCC)`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS (LE)`, `CRC-16/CCITT (BE)`, or `CRC-32 (LE)`. In `HEX` mode, ASCII line endings are automatically disabled so binary frames stay exact.
* **Collapsible Macro Strip (`Macros` / `快捷`)** — Toggles a single `28 px` horizontal bar of clickable quick-command chips with inline editing and JSON persistence.

---

## Key Bindings

| Keystroke (macOS) | Keystroke (Windows / Linux) | Action |
| :--- | :--- | :--- |
| `Cmd-D` | `Ctrl-D` | Open or close the serial port |
| `Cmd-T` | `Ctrl-T` | Switch between Direct Send Mode and Terminal Mode |
| `Enter` / `Cmd-Enter` | `Enter` / `Ctrl-Enter` | Transmit composer payload (Direct) or send EOL (Terminal) |
| `Up` / `Down` | `Up` / `Down` | Recall TX history (composer) or send ANSI history arrows (Terminal) |
| `Cmd-K` | `Ctrl-K` | Clear log and terminal screen |
| `Cmd-F` | `Ctrl-F` | Focus the live frame filter input |
| `Cmd-L` | `Ctrl-L` | Focus the bottom TX composer input |
| `Cmd-R` | `Ctrl-R` | Rescan hardware serial ports |
| `Cmd-S` | `Ctrl-S` | Save formatted log to disk |
| `Escape` | `Escape` | Dismiss active popover menu or clear filter |
| `Cmd-Q` | `Ctrl-Q` | Quit `gpui-serial` |

---

## Examples

### Hardware-Free Trial with `loopback://virtual`

Select `loopback://virtual` from the port dropdown and click **Open**:

* In **Direct Mode**, send `AT+GMR` or `PING` to receive simulated UART replies, or send binary `HEX` packets and streamed files for byte-exact loopback echo.
* Switch to **Terminal Mode**, click the white canvas, and type `HELP` + `Enter` (with live `Backspace` editing) to interact with the virtual UART shell directly.

### Debugging `GBK` / `GB18030` MCU Firmware Output

Many Keil MDK / IAR embedded C projects on STM32 and GD32 emit `GBK`-encoded diagnostics over `USART1`:

1. Click **`UTF-8 ▾`** in the top bar and select **`GBK`** (or **`GB18030`**).
2. All buffered and incoming frames immediately re-render cleanly without mojibake, and text typed into the TX bar or Terminal Mode is transmitted as genuine `GBK` bytes.

### Virtual Null-Modem Pair with `socat` or QEMU

```sh
socat -d -d pty,raw,echo=0 pty,raw,echo=0
# N PTY is /dev/ttys004
# N PTY is /dev/ttys005
```

Paste `/dev/ttys004` directly into `gpui-serial`'s port input box and click **Open**, then attach your script or QEMU guest (`-serial /dev/ttys005`) to the peer node.

### Modbus RTU Inspection with Automatic CRC-16

1. Set display format to **`HEX`** (or **`Mix`**) and framing to **`20ms ▾`**.
2. In the bottom send bar, select **`HEX`** and **`CRC16-MODBUS ▾`**.
3. Enter `01 03 00 00 00 02` and press `Enter` — `gpui-serial` appends `C4 0B` (little-endian Modbus CRC-16) automatically.

---

## Configuration

Settings, language/theme preferences, TX history, and macro chips are stored atomically at:

| OS | Configuration Path |
| :--- | :--- |
| **macOS** | `~/Library/Application Support/gpui-serial/config.json` |
| **Linux** | `$XDG_CONFIG_HOME/gpui-serial/config.json` (fallback: `~/.config/gpui-serial/config.json`) |
| **Windows** | `%APPDATA%\gpui-serial\config.json` |

---

## Advanced Topics

### Performance and Memory Bounds

* **Ring-Buffer Cap (`src/framing.rs`)** — Retains at most `10,000` frames and `16 MiB` of payload bytes (`5,000` lines in `TerminalScreen`) so multi-day high-baud captures never leak memory.
* **Virtualized Rendering (`src/ui_widgets.rs`)** — Pre-wraps long entries into constant `19 px` rows and caches `Vec<DisplayRow>` incrementally, laying out only visible rows per GPU frame.

### Single-Handle Cross-Platform I/O Loop

To avoid Win32 synchronous `COM` `HANDLE` deadlocks when `ReadFile` and `WriteFile`/`EscapeCommFunction` contend across threads, `gpui-serial` drives each port from a single dedicated `gpui-serial-io` worker thread (`12 ms` poll slice) communicating over bounded `async_channel` queues. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

### Automated Visual and Smoke Testing

```sh
# Unit, multi-encoding, POSIX PTY hardware, fuzz, and 960x600 / 680x420 viewport bounds tests:
cargo test --all-targets
cargo clippy --all-targets -- -D warnings

# Native GPU window live loopback smoke test:
cargo run --release -- --smoke-test
```

---

## Tips and Troubleshooting

* **macOS `/dev/cu.*` vs `/dev/tty.*`:** Prefer `/dev/cu.*` devices for outgoing connections; `/dev/tty.*` blocks waiting for carrier detect (`DCD`). `gpui-serial` sorts `/dev/cu.*` first automatically.
* **Preventing Arduino / ESP32 Reset on Connect:** Toggle **`DTR`** / **`RTS`** off in the bottom-right footer before clicking **Open** if your board wires DTR/RTS to its auto-reset circuit.

---

## License

[MIT](LICENSE) © orgaworl
