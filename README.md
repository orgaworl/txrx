<div align="center">

# gpui-serial

[![Release](https://github.com/orgaworl/gpui-serial/actions/workflows/release.yml/badge.svg)](https://github.com/orgaworl/gpui-serial/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#installation)

Cross-platform, GPU-accelerated serial port debugging workbench built with Rust and [GPUI](https://gpui.rs).

<img src="assets/preview.svg" alt="gpui-serial preview" width="960">

</div>

## Installation

Download prebuilt binaries from [GitHub Releases](https://github.com/orgaworl/gpui-serial/releases), or install from source (`Rust 1.88+`):

```sh
# Install via Cargo
cargo install --git https://github.com/orgaworl/gpui-serial.git

# Or build from source
git clone --depth 1 https://github.com/orgaworl/gpui-serial.git
cd gpui-serial && cargo build --release
```

### Build Dependencies

| Platform | Requirements |
| :--- | :--- |
| **macOS** | `xcode-select --install` |
| **Windows** | Rust MSVC toolchain + Visual Studio C++ Build Tools |
| **Ubuntu / Debian** | `sudo apt-get install -y pkg-config libudev-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev libfreetype6-dev libssl-dev` |
| **Fedora / RHEL** | `sudo dnf install -y pkgconf-pkg-config systemd-devel libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel wayland-devel fontconfig-devel freetype-devel openssl-devel` |
| **Arch Linux** | `sudo pacman -S --needed pkgconf systemd-libs libxcb libxkbcommon libxkbcommon-x11 wayland fontconfig freetype2 openssl` |

### Linux Serial Permissions

```sh
sudo usermod -aG dialout "$USER"  # Debian / Ubuntu / Fedora
sudo usermod -aG uucp "$USER"     # Arch Linux
```

## Configuration

| OS | Path |
| :--- | :--- |
| **macOS** | `~/Library/Application Support/gpui-serial/config.json` |
| **Linux** | `${XDG_CONFIG_HOME:-~/.config}/gpui-serial/config.json` |
| **Windows** | `%APPDATA%\gpui-serial\config.json` |

## License

[MIT](LICENSE)
