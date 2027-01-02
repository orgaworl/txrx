# Architecture Overview

`txrx` separates serial transport and protocol processing from its GPU-accelerated desktop interface.

## Core Layers

- **Transport & I/O** (`src/serial.rs`, `src/logger.rs`): Hardware port discovery, single-threaded serial session worker, virtual loopback endpoint for offline testing, and rotating disk logging.
- **Protocol & Emulation** (`src/protocol.rs`, `src/framing.rs`, `src/terminal.rs`): Character encoding conversion, checksum calculation, packet framing, bounded log storage, and line-oriented terminal emulation.
- **Configuration & Localization** (`src/config.rs`, `src/i18n.rs`, `src/cli.rs`, `src/updater.rs`): Persistent workspace preferences, bilingual UI copy, CLI parsing, and self-update support.
- **Desktop UI** (`src/theme.rs`, `src/ui_widgets.rs`, `src/app/`): Multi-tab workbench, collapsible three-column layout, synchronized terminal/hex viewports, payload composer, preset manager, and settings dialog built on GPUI and `gpui-component`.
