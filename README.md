<div align="center">

# gpui-serial

[![Build Status](https://github.com/orgaworl/gpui-serial/actions/workflows/ci.yml/badge.svg)](https://github.com/orgaworl/gpui-serial/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#installation)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](Cargo.toml)

`gpui-serial` is a general-purpose, GPU-accelerated serial port debugging assistant.

</div>

It is an interactive desktop UART monitor and binary protocol debugger for embedded firmware bring-up, Modbus/industrial buses, AT cellular/Wi-Fi modems, and hardware reverse engineering across **macOS**, **Linux**, and **Windows**—built with Rust and Zed's [GPUI](https://gpui.rs) framework.

<p align="center">
  <img src="assets/preview.svg" alt="gpui-serial interface preview" width="960">
</p>

## Highlights

* **Portable** — Distributed as a single native executable with zero runtime bloat (no Electron, no WebView, no Python or Qt runtime).
* **Blazingly fast** — Draws directly on Metal, DirectX, and Vulkan/Wayland/X11 at 120 FPS via GPUI, backed by a virtualized terminal list and a memory-capped ring buffer (`10,000` frames / `16 MiB`).
* **Comprehensive** — Custom baud rates, live `DTR`/`RTS`/`BREAK` control, `CTS`/`DSR`/`CD`/`RI` status LEDs, `ASCII`/`HEX`/`HEX+ASCII` views, configurable packet framing, 8 checksum/CRC engines, periodic auto-send, chunked file streaming, and hot-plug auto-reconnect.
* **Batteries-included** — Ships with ready-to-use AT and Modbus RTU quick macros, a built-in `loopback://virtual` UART simulator for hardware-free testing, and automatic macOS `socat` / QEMU pseudo-terminal compatibility.

## Table of Contents

* [Highlights](#highlights)
* [Installation](#installation)
  * [Using Cargo](#using-cargo)
  * [Building from Source](#building-from-source)
  * [System Dependencies by Platform](#system-dependencies-by-platform)
  * [Linux Serial Port Permissions](#linux-serial-port-permissions)
* [Upgrading](#upgrading)
* [Usage](#usage)
  * [Connecting to Hardware and Virtual Ports](#connecting-to-hardware-and-virtual-ports)
  * [Display Modes](#display-modes)
  * [Stream Framing Strategies](#stream-framing-strategies)
  * [Filtering, Pausing, and Frame Inspection](#filtering-pausing-and-frame-inspection)
  * [Transmit Composer and Checksums](#transmit-composer-and-checksums)
  * [Periodic Auto-Send and File Streaming](#periodic-auto-send-and-file-streaming)
  * [Quick Command Macros](#quick-command-macros)
* [Key Bindings](#key-bindings)
* [Examples](#examples)
  * [Hardware-Free Trial with `loopback://virtual`](#hardware-free-trial-with-loopbackvirtual)
  * [Virtual Null-Modem Pair with `socat` or QEMU](#virtual-null-modem-pair-with-socat-or-qemu)
  * [Modbus RTU Inspection with Automatic CRC-16](#modbus-rtu-inspection-with-automatic-crc-16)
  * [Non-Standard Baud Rates (`74880` / `250000` / `2000000` bps)](#non-standard-baud-rates-74880--250000--2000000-bps)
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
```

Then launch the binary from anywhere:

```sh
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

On Linux distributions, serial devices (`/dev/ttyUSB*`, `/dev/ttyACM*`) typically belong to the `dialout` or `uucp` group. Add your user once and re-login so root privileges are never needed:

```sh
# Debian / Ubuntu / Fedora
sudo usermod -aG dialout "$USER"

# Arch Linux
sudo usermod -aG uucp "$USER"
```

---

## Upgrading

If installed via `cargo install --git`:

```sh
cargo install --git https://github.com/orgaworl/gpui-serial.git --force
```

If built from a local Git checkout:

```sh
git pull --ff-only
cargo build --release
```

---

## Usage

### Connecting to Hardware and Virtual Ports

1. **Port Selection Combo-Box** — Click `▾` next to **SERIAL PORT** to pick a discovered port (with USB `VID:PID` and product description), or type any custom device path directly (e.g. `/dev/ttys004`, `/tmp/vserial0`, `COM12`, `\\.\COM25`).
   * Ports are sorted naturally: `COM1, COM2, COM10` on Windows; `/dev/cu.usb*` ahead of blocking `/dev/tty.*` dial-in nodes on macOS; `/dev/ttyUSB*` and `/dev/ttyACM*` first on Linux.
2. **Baud Rate Combo-Box** — Pick from 16 standard presets (`1200` up to `2000000` bps) via `▾`, or type any custom integer rate (`50` – `20,000,000` bps).
3. **Frame Format & Flow Control** — Select data bits (`5`/`6`/`7`/`8`), parity (`None`/`Odd`/`Even`), stop bits (`1`/`2`), and flow control (`None`, `XON/XOFF`, `RTS/CTS`).
4. **Auto-Reconnect** — Keep `[x] Auto-Reconnect on Unplug` enabled to automatically resume the session whenever a power-cycled or unplugged USB-UART dongle reappears.
5. **Modem Signals** — Toggle `DTR` and `RTS` output pins live in the top header, send a `50 ms` `BRK` condition, and observe `CTS`, `DSR`, `CD`, and `RI` hardware lines in real time.

### Display Modes

Switch terminal rendering on the fly without losing raw buffered bytes:

| Mode | Output Style | Best For |
| :--- | :--- | :--- |
| `ASCII` | Lossless UTF-8 text (non-UTF8 bytes shown as `·` or `\xHH`) | Firmware logs, Linux consoles, AT commands, NMEA GPS |
| `HEX` | Space-separated uppercase hex (`01 03 00 00 00 02 C4 0B`) | Binary protocols, custom packet headers, sensor frames |
| `HEX+ASCII` | Side-by-side hex dump and printable text (`4F 4B 0D 0A  \|  OK`) | Mixed text/binary streams and protocol reverse engineering |

Additional view toggles in the monitor toolbar:
* **`Time`** — Show or hide millisecond arrival/departure timestamps (`HH:MM:SS.mmm`).
* **`Dir`** — Show or hide `RX` / `TX` / `SYS` direction badges.
* **`Ctrl`** — Render control characters explicitly (`␍` for CR, `␊` for LF, `␉` for TAB, `␀` for NUL, `\xHH` for raw bytes).
* **`Wrap`** — Wrap long frames across fixed-height continuation rows (`↳`) without horizontal clipping.
* **`Follow`** — Tail incoming traffic automatically.

### Stream Framing Strategies

Raw OS serial reads arrive in arbitrary chunk sizes depending on USB bulk transfer timers and kernel buffers. Choose how `gpui-serial` segments incoming bytes into discrete rows via the **`Frame:`** menu:

* **`Line (\n + 40ms idle)`** *(Default)* — Splits immediately on `\n` (and `\r\n`), while automatically flushing partial trailing bytes after `40 ms` of bus silence so interactive prompts without a trailing newline (such as `login: ` or `uboot> `) appear without hanging.
* **`Timeout (10 / 20 / 50 ms)`** — Groups bursts of bytes separated by an inter-frame silence gap into a single packet—ideal for Modbus RTU and binary request/response buses.
* **`Raw Chunks (0 ms)`** — Emits each OS read buffer immediately with zero aggregation delay.

### Filtering, Pausing, and Frame Inspection

* **Live Filter (`Cmd/Ctrl+F`)** — Type any case-insensitive text or hex byte sequence (e.g. `error` or `01 03`) into `Filter frames...` to narrow visible traffic instantly. Press `Escape` or click `×` to clear.
* **Pause Viewport** — Click `Pause` to freeze the visible log snapshot while background capture and live `RX/TX` throughput meters continue running (`Paused (+N)`). Click again to flush queued frames seamlessly.
* **Frame Inspector** — Click any log row to open the bottom inspector bar showing exact frame ID, byte length, full `HEX` and `ASCII` representations, and one-click `Copy HEX` / `Copy ASCII` buttons.
* **Export (`Save ▾` / `Cmd/Ctrl+S`)** — Save either formatted text logs (`.log`) or raw concatenated `RX` bytes (`.bin`).

### Transmit Composer and Checksums

* **`ASCII` vs `HEX` Input**
  * In **`ASCII`** mode, choose `NONE`, `LF`, `CR`, or `CRLF` line endings, and optionally enable **`Esc`** to expand C-style escapes (`\n`, `\r`, `\t`, `\0`, `\\`, `\xHH`).
  * In **`HEX`** mode, enter bytes in any convenient notation (`01 03 00 00`, `01030000`, `0x01, 0x03`, `aa:55:01`). Line endings are automatically suppressed in `HEX` mode so binary frames are never corrupted by stray `0D 0A` bytes.
* **Automatic Checksum / CRC Appending**
  * Select from `No CRC`, `SUM-8`, `XOR-8 (BCC)`, `LRC-8`, `CRC-8`, `CRC-16/MODBUS (LE)`, `CRC-16/CCITT (BE)`, or `CRC-32 (LE)`.
  * As you type, the live preview strip underneath the input displays the exact total byte length and outgoing hex frame (including computed CRC bytes) or highlights syntax errors inline before transmission.

### Periodic Auto-Send and File Streaming

* **Auto-Send Timer** — Set an interval between `10 ms` and `3,600,000 ms` and click `Auto-Send` to transmit the composer payload on a repeating schedule.
* **Chunked File Transfer (`Send File…`)** — Stream binary firmware images or test vectors (up to `32 MiB`) in paced chunks (`256 B` default) with a live progress bar and instant cancellation.

### Quick Command Macros

Toggle the **`Macros`** panel in the top-right header to manage reusable one-click transmission slots:
* Click **`Send`** on any card to transmit immediately (or load into the composer when offline).
* Click **`+ New`** or **`Edit`** to customize the slot's label, payload, `ASCII`/`HEX` mode, line ending, and CRC algorithm in the inline drawer. All changes persist automatically.

---

## Key Bindings

| Keystroke (macOS) | Keystroke (Windows / Linux) | Action |
| :--- | :--- | :--- |
| `Cmd-D` | `Ctrl-D` | Open or close the active serial port |
| `Enter` / `Cmd-Enter` | `Enter` / `Ctrl-Enter` | Transmit the current composer payload |
| `Up` / `Down` | `Up` / `Down` | Cycle backward / forward through TX history (when TX input is focused) |
| `Cmd-K` | `Ctrl-K` | Clear terminal log buffer |
| `Cmd-F` | `Ctrl-F` | Focus the live frame filter input |
| `Cmd-L` | `Ctrl-L` | Focus the TX payload input |
| `Cmd-R` | `Ctrl-R` | Rescan hardware serial ports |
| `Cmd-S` | `Ctrl-S` | Export formatted terminal log to disk |
| `Alt-Backspace` | `Ctrl-Backspace` | Delete previous word in any text input |
| `Escape` | `Escape` | Close open dropdown menu or clear active filter |
| `Cmd-Q` | `Ctrl-Q` | Quit `gpui-serial` |

---

## Examples

### Hardware-Free Trial with `loopback://virtual`

No board plugged in? Select `loopback://virtual` from the **SERIAL PORT** menu and click **Open Port**:

* Send `AT` or `AT+GMR` in `ASCII` (`CRLF`) mode to receive simulated modem responses (`GPUI-SERIAL VIRTUAL UART v0.1.0` / `OK`).
* Send `PING` to receive `PONG`.
* Send any arbitrary `HEX` frame or file stream to verify pure byte-for-byte loopback echo.
* Toggle `DTR` and `RTS` in the header to watch `DSR`, `CTS`, and `CD` status LEDs react in real time.

### Virtual Null-Modem Pair with `socat` or QEMU

Bridge two local virtual serial ports on macOS or Linux using `socat`:

```sh
socat -d -d pty,raw,echo=0 pty,raw,echo=0
# Example output:
# N PTY is /dev/ttys004
# N PTY is /dev/ttys005
```

Type `/dev/ttys004` directly into `gpui-serial`'s **SERIAL PORT** input box, click **Open Port**, and attach your firmware simulator, Python script, or QEMU guest (`-serial /dev/ttys005`) to the peer PTY. On macOS, `gpui-serial` automatically detects pseudo-terminals that reject Apple's `IOSSIOSPEED` ioctl and falls back cleanly.

### Modbus RTU Inspection with Automatic CRC-16

To query 2 holding registers starting at address `0x0000` from slave ID `0x01`:

1. Set the monitor toolbar to **`HEX`** (or **`HEX+ASCII`**) and **`Frame: 20ms`**.
2. In the TX composer, select **`HEX`** mode and **`CRC16-MODBUS ▾`**.
3. Type `01 03 00 00 00 02` — verify the preview strip reads:
   ```text
   Frame ready (8 B): 01 03 00 00 00 02 C4 0B
   ```
4. Press `Enter` to transmit, then click the incoming response row to inspect and copy its raw bytes.

### Non-Standard Baud Rates (`74880` / `250000` / `2000000` bps)

* **ESP8266 / ESP32 ROM Bootloader:** Select preset `74880 bps` to read early crystal-clock boot diagnostics without garbled characters.
* **DMX512 / Klipper / Marlin 3D Printers:** Type `250000` directly into the **BAUD RATE** box and open the port.
* **High-Speed FPGA / Logic Traces:** Select `1000000` or `2000000 bps`; the ring buffer and virtualized renderer keep memory usage flat and UI framerate locked.

---

## Configuration

All workspace settings—including last selected port, UART framing parameters, display & theme preferences, recent TX history (up to 30 entries), and Quick Command macros—are saved atomically as pretty-printed JSON:

| OS | Configuration Path |
| :--- | :--- |
| **macOS** | `~/Library/Application Support/gpui-serial/config.json` |
| **Linux** | `$XDG_CONFIG_HOME/gpui-serial/config.json` (fallback: `~/.config/gpui-serial/config.json`) |
| **Windows** | `%APPDATA%\gpui-serial\config.json` |

Corrupted or out-of-range manual edits in `config.json` are sanitized safely to defaults on startup without crashing.

---

## Advanced Topics

### Performance and Memory Bounds

Long-running serial captures often crash traditional GUI monitors due to unbounded DOM/widget growth. `gpui-serial` enforces two hard invariants:
1. **Ring-Buffer Eviction (`src/framing.rs`)** — Retains at most `10,000` frames and `16 MiB` of raw payload bytes in `O(1)` amortized time while keeping cumulative wire counters monotonic.
2. **Constant-Height Virtualization (`src/ui_widgets.rs`)** — Pre-wraps long frames on character boundaries into `22 px` rows and caches `Vec<DisplayRow>` incrementally, so GPUI lays out only the ~25 rows currently visible in the viewport.

### Single-Handle Cross-Platform I/O Loop

Cloning a synchronous Win32 `COM` port `HANDLE` across separate reader and writer threads causes `WriteFile` and `EscapeCommFunction` (`SETDTR`/`SETRTS`) to stall while `ReadFile` is blocked. `gpui-serial` runs a single dedicated `gpui-serial-io` worker thread with a `12 ms` poll cadence that drains `IoCommand`s, streams paced file chunks, reads incoming bytes, and polls modem lines without cross-thread handle contention. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for full details.

### Automated Visual and Smoke Testing

Run the full unit, GPUI visual geometry (`1180×760` and `900×560` viewport bounds audit), POSIX PTY hardware roundtrip, and fuzz test suite:

```sh
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

Run an automated native GPU window smoke test (opens a real desktop window, runs a live `loopback://virtual` TX/RX cycle on the GPU, and exits with code `0`):

```sh
cargo run --release -- --smoke-test
```

---

## Tips and Troubleshooting

* **macOS `/dev/cu.*` vs `/dev/tty.*`:** Always prefer `/dev/cu.*` (Call-Up) devices for outgoing serial debugging on macOS. `/dev/tty.*` nodes wait for hardware Data Carrier Detect (`DCD`) assertion on `open()` unless non-blocking flags are forced. `gpui-serial` automatically sorts `/dev/cu.*` devices to the top of the port list.
* **Board Resets When Opening Port (Arduino / ESP32):** Many USB-UART circuits wire `DTR` and `RTS` to the MCU's `RESET` / `BOOT0` transistor network. Toggle **`DTR`** or **`RTS`** off in the top header before clicking **Open Port** if you want to attach without resetting the target MCU; `gpui-serial` remembers your `DTR`/`RTS` levels across sessions.
* **Binary Packets Have Extra `0D 0A` Bytes:** Ensure the TX composer is set to **`HEX`** mode (or set line ending to **`NONE`** if sending raw ASCII commands).

---

## License

[MIT](LICENSE) © orgaworl
