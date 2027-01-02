# Contributing to txrx

Thank you for your interest in contributing to `txrx`!

## Development Setup

1. Install **Rust 1.88+** (2024 edition) via [rustup](https://rustup.rs).
2. Ensure your platform's native desktop build toolchain is available (Xcode Command Line Tools on macOS, MSVC Build Tools on Windows, or standard `libudev`/`xcb`/`wayland`/`fontconfig`/`openssl` dev headers on Linux).
3. Clone and run locally:

```sh
git clone https://github.com/orgaworl/txrx.git
cd txrx
cargo run
```

You can test without physical UART hardware by selecting `loopback://virtual` or launching:

```sh
cargo run -- loopback://virtual -b 115200
```

## Before Opening a Pull Request

Run formatting, lints, and the full test suite locally:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

## Guidelines

- Keep all repository code, comments, commit messages, and documentation in **English** (runtime UI strings belong in `src/i18n.rs` with both Chinese and English entries).
- Follow the modular architecture documented in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Keep pull requests focused and include unit or integration tests for protocol, framing, terminal, or UI behavior changes.
