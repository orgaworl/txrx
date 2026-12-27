<div align="center">

# gpui-serial

[![Release](https://github.com/orgaworl/gpui-serial/actions/workflows/release.yml/badge.svg)](https://github.com/orgaworl/gpui-serial/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#installation)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](Cargo.toml)
[![UI: gpui-component](https://img.shields.io/badge/UI-gpui--component-18181B.svg)](https://github.com/longbridge/gpui-component)

`gpui-serial` is a three-column, daylight-first, GPU-accelerated serial port debugging workbench.

</div>

It organizes serial & display configuration on the **left**, an interactive **VT100/ANSI Terminal** plus **Manual Input & Send** composer in the **center**, and a **Quick-Send Presets** sidebar (supporting per-item **Manual** and **Periodic Timer** transmission) on the **right**—built in Rust for **macOS**, **Linux**, and **Windows** with Zed's [GPUI](https://gpui.rs) engine and Longbridge's [`gpui-component`](https://github.com/longbridge/gpui-component) UI kit.

<p align="center">
  <img src="assets/preview.svg" alt="gpui-serial three-column daylight workbench preview" width="980">
</p>

## Highlights

* **Three-Column Resizable Workbench (`gpui-component`)** — Cleanly partitioned into draggable **Left Serial & Display Config**, **Center Terminal + Manual Composer**, and **Right Quick-Send Presets** panels. Built on `gpui-component` (`Input`, `Resizable`, `DropdownMenu`, `ButtonGroup`, `Switch`, `Progress`, and Lucide SVG icons) with automatic **Follow System** language (`中文` / `EN`) and Light/Dark appearance detection, **Default**, **Nord**, & **One Dark** Light palettes, **Nord** & **One Dark** Dark palettes, adjustable **terminal font size** (`Cmd/Ctrl +/-/0`), remembered window dimensions, **customizable keyboard shortcuts** & **About** tab in **Settings** (`Cmd/Ctrl-,`).
* **Interactive Terminal + Synchronized TTY|HEX Split + Multi-Line Composer** — Opens directly in **Terminal Mode** (live keystrokes, `\r` carriage-return overwrite, ANSI CSI handling, `Ctrl-C`/`Tab`/arrow keys, drag-to-select characters + right-click **Copy / Paste / Select All / Clear** menu, or switch to **`TTY+HEX`** side-by-side split view with a draggable divider, horizontal scrolling, and strict 1-to-1 line-to-HEX alignment), paired with an auto-growing manual input panel (`Enter` to send, `Shift+Enter` for newline, customizable in Settings) and one-click **`+ Add Preset`** (`Cmd-B` / `Ctrl-B`).
* **Per-Preset Manual & Periodic Auto-Send** — Every quick-send preset card in the right column supports in-place editing and can run in **Manual** one-shot mode (`Send`) or **Periodic Timer** mode (`10 ms` – `3600 s`, `Start` / `Stop`), allowing multiple independent periodic polling or heartbeat timers concurrently.
* **Multi-Encoding Engine** — First-class RX decoding and TX encoding across 10 character sets: `UTF-8`, `GBK`, `GB18030`, `Big5`, `Shift_JIS`, `EUC-KR`, `Latin-1`, `ASCII`, `UTF-16LE`, and `UTF-16BE`.
* **Blazingly Fast & Memory-Safe** — Rendered at 120 FPS on Metal, DirectX, and Vulkan/Wayland/X11 with a virtualized list (`10,000` frames / `16 MiB` ring-buffer cap), built-in `loopback://virtual` simulator, macOS `socat`/QEMU PTY compatibility, log saving (`.log` & `.bin`), chunked file streaming, and hot-plug auto-reconnect.

## Table of Contents

* [Highlights](#highlights)
* [Installation](#installation)
  * [Using Cargo](#using-cargo)
  * [Building from Source](#building-from-source)
  * [System Dependencies by Platform](#system-dependencies-by-platform)
  * [Linux Serial Port Permissions](#linux-serial-port-permissions)
* [Upgrading](#upgrading)
* [Usage](#usage)
  * [Three-Column Workbench Layout](#three-column-workbench-layout)
  * [Terminal Mode vs Framed Log Mode](#terminal-mode-vs-framed-log-mode)
  * [Character Encodings (`UTF-8`, `GBK`, `UTF-16`, etc.)](#character-encodings-utf-8-gbk-utf-16-etc)
  * [Display Formats, Framing, and Log Export](#display-formats-framing-and-log-export)
  * [Quick-Send Presets (Manual & Periodic) and Checksums](#quick-send-presets-manual--periodic-and-checksums)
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

### Three-Column Workbench Layout

1. **Left Column (Serial & Display Configuration)** — Select discovered hardware or virtual ports (`COM*`, `/dev/cu.*`, `/dev/ttyUSB*`), enter any custom device path or baud rate (`50` – `20,000,000` bps), configure Data Bits (`5`/`6`/`7`/`8`), Parity (`None`/`Odd`/`Even`), Stop Bits (`1`/`2`), Flow Control (`None`/`XON`/`RTS`), Character Encoding, **Auto-Reconnect**, hardware modem pins (`DTR`, `RTS`, `BREAK`, live `CTS`/`DSR`), **Terminal / Framed** view options, and **Settings** (Light/Dark theme, **Nord** vs **One Dark** dark palette, **`中文`/`EN`** language, and terminal local echo). Drag column boundaries to resize any pane smoothly.
2. **Center Column (Live Terminal + Bottom Manual Composer)** — Upper viewport renders incoming/outgoing serial data in **Terminal Mode** (default) or **Framed Log Mode** with live `RX`/`TX` counters, `Pause`, `Copy`, `Save` (`.log` & `.bin`), and `Clear` controls. Lower panel provides high-contrast `Text`/`HEX` payload entry (with an inline `HEX` badge when HEX mode is active), `EOL`, `CRC`, manual periodic loop, file streaming, and **`+ Add Preset`** (`Cmd-B` / `Ctrl-B`) to save the current input directly into the right column.
3. **Right Column (Quick-Send Presets)** — Manages predefined commands with in-place card editing and per-card **`[ Manual | Timer ]`** mode selection: click **`Send`** for immediate one-shot transmission, or switch to **`Timer`** (`10` – `3,600,000 ms`) and click **`Start` / `Stop`** for independent periodic transmission.

### Terminal Mode vs Framed Log Mode

Toggle **`[ Terminal | Framed ]`** (`[ 终端模式 | 分帧日志 ]` or `Cmd/Ctrl-T`) at any time without dropping the connection or losing buffered data:

* **Terminal Mode (Default)** — Interactive VT100/ANSI console stream. Click inside the terminal canvas to type directly (live keystroke-by-keystroke transmission, `Enter`, `Backspace`, `Tab`, ANSI cursor arrows, `Ctrl-C`/`Ctrl-D`/`Ctrl-Z`, `\r` in-place overwrite, `ESC[2J` clear, optional local `Echo`), or send commands from the manual input box below and quick-send presets on the right.
* **Framed Log Mode** — Packet-oriented view with millisecond timestamps, `RX`/`TX` direction tags, configurable packet framing (`LF+40ms`, `10/20/50 ms` timeout, `Raw`), substring/hex filtering, and a clickable **Frame Inspector**.

### Character Encodings (`UTF-8`, `GBK`, `UTF-16`, etc.)

Select the wire character set from the left configuration panel (`UTF-8 ▾`):

| Category | Supported Encodings |
| :--- | :--- |
| **Unicode** | `UTF-8` *(default)*, `UTF-16LE`, `UTF-16BE` |
| **Chinese** | `GBK`, `GB18030`, `Big5` |
| **East Asian** | `Shift_JIS` (Japanese), `EUC-KR` (Korean) |
| **Single-Byte** | `Latin-1 (ISO-8859-1)`, `ASCII (7-bit strict)` |

The selected encoding applies symmetrically to **incoming RX decoding**, **outgoing TX encoding**, **live Terminal Mode keystrokes**, **Quick-Send Presets**, and **formatted log exports**. Split multi-byte sequences arriving across OS read chunk boundaries are reassembled automatically.

### Display Formats, Framing, and Log Export

* **`[ TTY ]` + `[ HEX ]` Multi-Select & RX/TX Colorization** — Independently enable `TTY`, `HEX`, or both together for a synchronized **TTY | HEX** side-by-side split pane with a draggable divider, independent horizontal scrolling, strict 1-to-1 row correspondence, and optional **RX / TX color distinction** (emerald RX vs steel-blue TX). Drag-select any text or HEX bytes and right-click for **Copy / Paste / Select All / Clear**, or press **`Cmd-F` / `Ctrl-F`** to search keywords and jump between highlighted matches.
* **`LF+40ms ▾` Framing** — Choose `Line (\n + 40ms idle)` (splits lines while flushing trailing prompts like `uart:~$ ` after `40 ms`), `10 / 20 / 50 ms` packet gap timeout, or `0 ms` raw chunks.
* **`Pause` (`暂停`)** — Freezes the viewport for inspection while background capture and live wire byte/throughput counters keep running.
* **`Save ▾` (`保存 ▾` / `Cmd/Ctrl-S`)** — Export either formatted text logs (`.log`) or raw received bytes (`.bin`).

### Quick-Send Presets (Manual & Periodic) and Checksums

* **One-Click / Shortcut Preset Creation (`Cmd-B` / `Ctrl-B`)** — Type any `Text` or `HEX` command in the center-bottom manual input box and press **`Cmd-B` / `Ctrl-B`** (or click **`+ Add Preset`**) to append it—along with its mode, line ending, CRC, and interval—into the right-hand Quick-Send column.
* **Per-Preset Manual or Periodic Timer** — Switch any preset card on the right between **`Manual`** (one-click `Send`) and **`Timer`** (`Start` / `Stop` at a configurable `10` – `3,600,000 ms` interval). Multiple presets can loop concurrently.
* **Checksums & CRCs (`No CRC ▾`)** — Auto-append `SUM-8`, `XOR-8 (BCC)`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS (LE)`, `CRC-16/CCITT (BE)`, or `CRC-32 (LE)`. In `HEX` mode, ASCII line endings are automatically disabled so binary frames stay exact.

---

## Key Bindings

| Keystroke (macOS) | Keystroke (Windows / Linux) | Action (Customizable in Settings) |
| :--- | :--- | :--- |
| `Enter` | `Enter` | Transmit manual input payload (or send EOL in Terminal) |
| `Shift-Enter` | `Shift-Enter` | Insert newline in the bottom manual input box |
| `Cmd-,` | `Ctrl-,` | Open Settings (Follow System, Light/Dark Palettes, Font Size, Shortcuts, About) |
| `Cmd-=` / `Cmd--` / `Cmd-0` | `Ctrl-=` / `Ctrl--` / `Ctrl-0` | Increase / decrease / reset terminal font size (`10`–`18 px`) |
| `Cmd-D` | `Ctrl-D` | Open or close the serial port |
| `Cmd-B` | `Ctrl-B` | Save current manual input payload to Right Quick-Send Presets |
| `Cmd-T` | `Ctrl-T` | Switch between Terminal Mode and Framed Log Mode |
| `Up` / `Down` | `Up` / `Down` | Recall TX history (single-line input) or send ANSI arrows (Terminal) |
| `Cmd-K` | `Ctrl-K` | Clear terminal screen and log buffer |
| `Cmd-F` | `Ctrl-F` | Open keyword search bar in terminal / log (`Enter` / `Shift-Enter` to step matches) |
| `Cmd-L` | `Ctrl-L` | Focus the bottom manual TX input |
| `Cmd-R` | `Ctrl-R` | Rescan hardware serial ports |
| `Cmd-S` | `Ctrl-S` | Save formatted log to disk |
| `Cmd-Q` | `Ctrl-Q` | Quit `gpui-serial` |

---

## Examples

### Hardware-Free Trial with `loopback://virtual`

Select `loopback://virtual` in the left column and click **Open Port**:

* Click **`Send`** on `AT Probe` or `Firmware Info` in the right column (or type `HELP` + `Enter` directly in the center terminal) to interact with the built-in UART shell simulator.
* Toggle `Heartbeat Ping` on the right to **`Timer`** and click **`Start`** to watch periodic `PONG` responses stream into the center terminal.

### Debugging `GBK` / `GB18030` MCU Firmware Output

Many Keil MDK / IAR embedded C projects on STM32 and GD32 emit `GBK`-encoded diagnostics over `USART1`:

1. Click **`UTF-8`** in the left configuration panel and select **`GBK`** (or **`GB18030`**).
2. All incoming terminal text and outgoing manual/preset commands immediately decode and encode as genuine `GBK` bytes without mojibake.

### Virtual Null-Modem Pair with `socat` or QEMU

```sh
socat -d -d pty,raw,echo=0 pty,raw,echo=0
# N PTY is /dev/ttys004
# N PTY is /dev/ttys005
```

Paste `/dev/ttys004` into the left **Port** box and click **Open Port**, then attach your script or QEMU guest (`-serial /dev/ttys005`) to the peer node.

### Modbus RTU Inspection with Automatic CRC-16

1. Switch display format to **`HEX`** (or **`Framed`** -> **`Mix`**) and framing to **`20ms`**.
2. In the center-bottom manual input panel, select **`HEX`** and **`CRC-16/MODBUS (LE)`**.
3. Enter `01 03 00 00 00 02`, press `Cmd/Ctrl-B` to save it as a reusable right-column preset, and click **`Send`** — `gpui-serial` appends `C4 0B` automatically.

---

## Configuration

Settings, language/theme preferences, TX history, and right-column presets (including per-preset manual/timer mode and interval) are stored atomically at:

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
# Unit, 3-column spatial geometry (1120x680 & 820x480), preset timers, POSIX PTY, and fuzz tests:
cargo test --all-targets
cargo clippy --all-targets -- -D warnings

# Native GPU window live loopback smoke test:
cargo run --release -- --smoke-test
```

---

## Tips and Troubleshooting

* **macOS `/dev/cu.*` vs `/dev/tty.*`:** Prefer `/dev/cu.*` devices for outgoing connections; `/dev/tty.*` blocks waiting for carrier detect (`DCD`). `gpui-serial` sorts `/dev/cu.*` first automatically.
* **Preventing Arduino / ESP32 Reset on Connect:** Toggle **`DTR`** / **`RTS`** off in the left **Modem Lines** section before clicking **Open Port** if your board wires DTR/RTS to its auto-reset circuit.

---

## License

[MIT](LICENSE) © orgaworl
