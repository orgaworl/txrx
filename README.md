<div align="center">

<img src="assets/logo.svg" alt="txrx logo" width="84">

# txrx

[![Release](https://github.com/orgaworl/txrx/actions/workflows/release.yml/badge.svg)](https://github.com/orgaworl/txrx/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-informational)](#installation)

A lightweight, GPU-accelerated serial debugging workbench built with Rust and [GPUI](https://gpui.rs).

<img src="assets/preview.svg" alt="txrx preview" width="960">

</div>

`txrx` is a native cross-platform serial monitor designed for everyday embedded and hardware debugging. It brings together an interactive terminal, raw hex inspection, multi-session tabs, and reusable send presets in a clean, responsive workspace.

## Installation

Prebuilt binaries and installers for macOS, Linux, and Windows are available on [GitHub Releases](https://github.com/orgaworl/txrx/releases).

You can also install from source with Rust 1.88+:

```sh
cargo install --git https://github.com/orgaworl/txrx.git
```

## Usage

Launch the desktop app directly or connect to a port from the command line:

```sh
txrx
txrx /dev/cu.usbserial-10 -b 115200
```

Run `txrx --help` for available flags.

## License

[MIT](LICENSE) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)
