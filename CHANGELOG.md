# Changelog

All notable changes to `txrx` are documented in this file.

## [Unreleased]

## [0.3.0] - 2027-01-02

- Migrated the UI framework to unified `gpui-kit 1.2.0` (`gpui 0.3.0`) with native shadcn/ui Neutral surfaces and crisp blue primary accents across Light, Dark, Nord, and One Dark palettes.
- Adopted native GPUI Kit composite widgets: curved folder `TabBar`, `StatusBar`, `InputGroup` port/baud selectors, `Empty` states, `Tag` badges, `Kbd` shortcut chips, and `Separator` dividers.
- Redesigned the manual TX composer into a unified elevated card with integrated toolbar and borderless auto-growing multi-line `Textarea`.
- Redesigned Settings into a two-pane macOS/Zed-style window with vertical icon navigation and grouped setting cards.
- Converted keyword log search into a floating top-right viewport overlay that never shifts terminal layout, and trimmed redundant empty-state and status-bar text.

## [0.2.1] - 2026-12-31

- Refined workspace proportions with a dedicated bottom status bar and collapsible sidebars that persist layout state.
- Improved terminal usability with a vertical scrollbar, jump-to-latest control, case-sensitive search, and expanded context actions.
- Enhanced multi-tab and preset workflows with tab renaming, unread activity indicators, preset filtering, reordering, undo, and JSON import/export.
- Added general behavior and transfer settings, hover tooltips, shortcut conflict hints, and expanded native menus.

## [0.2.0] - 2026-12-30

- Added multi-tab sessions, live disk logging with rotation, and CLI launch options.
- Added terminal word wrap, global UI scaling, and built-in release update support.
- Renamed the project to `txrx` and added native installers and packaging across macOS, Linux, and Windows.

## [0.1.0] - 2026-12-27

- Initial release of the cross-platform serial debugging workbench built with Rust and GPUI.
- Included interactive terminal and framed views, multi-encoding and checksum support, quick-send presets, themes, and a built-in virtual loopback port.
