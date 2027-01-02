//! Three-column workbench spatial geometry audit, `gpui-component` widget interaction,
//! add-to-presets button & keyboard shortcut, per-preset manual vs periodic timer execution,
//! bilingual/theme switch, multi-encoding (GBK/UTF-8/UTF-16), interactive Terminal Mode,
//! POSIX PTY hardware, and memory-cap fuzz test suite.

use chrono::Local;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme, Sizable};
use gpui_kit::{
    Bounds, Entity, EntityInputHandler, Modifiers, Pixels, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use std::time::{Duration, Instant};
use txrx::app::{
    AddComposerToPresets, ClearTerminal, ConnectionState, FocusFilterInput, SerialWorkspace,
    TabWorkbench, TermEnter, ToggleThemeMode, ZoomIn, ZoomReset, bind_workspace_keys,
};
use txrx::config::{ThemeMode, ThemePalette, WorkMode, WorkspaceConfig};
use txrx::framing::{
    DEFAULT_MAX_LOG_ENTRIES, FrameAccumulator, FramingMode, LogBuffer, MAX_TOTAL_BUFFERED_BYTES,
};
use txrx::i18n::UiLang;
use txrx::protocol::{
    CharEncoding, ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload_encoded,
    expand_ascii_escapes, format_bytes_encoded, parse_hex_input,
};
use txrx::serial::VIRTUAL_LOOPBACK_PORT;

fn assert_within_viewport(name: &str, b: Bounds<Pixels>, width: f32, height: f32) {
    assert!(
        b.size.width > px(8.) && b.size.height >= px(14.),
        "Control '{name}' collapsed or zero-sized: {b:?}"
    );
    assert!(
        b.left() >= px(0.) && b.top() >= px(0.),
        "Control '{name}' clipped off top/left edge: {b:?}"
    );
    assert!(
        b.right() <= px(width + 1.0) && b.bottom() <= px(height + 1.0),
        "Control '{name}' overflowed viewport ({width}x{height}): {b:?}"
    );
}

#[gpui_kit::test]
async fn three_column_daylight_layout_never_overlaps_or_clips_across_sizes_languages_and_themes(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    // Verify Follow System theme/language, Default palette, 12px terminal font, and Terminal Mode are out-of-the-box defaults!
    assert_eq!(cfg.theme, ThemeMode::System);
    assert_eq!(cfg.palette, ThemePalette::Default);
    assert_eq!(cfg.lang, UiLang::System);
    assert!(matches!(cfg.lang.resolved(), UiLang::Zh | UiLang::En));
    assert_eq!(cfg.terminal_font_size, 12);
    assert_eq!(cfg.work_mode, WorkMode::Terminal);
    cfg.lang = UiLang::Zh;
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let (window, ws) = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1120.), px(680.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx)),
            )
        })
        .await
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();

    // Verify gpui-component global theme is Light with refined Steel Blue primary (not pitch black)
    vcx.update(|_, cx| {
        assert!(
            !cx.theme().is_dark(),
            "gpui-component must start in Light / Daylight theme by default"
        );
        // Steel blue primary has substantial saturation (not achromatic black)
        assert!(
            cx.theme().primary.s > 0.4,
            "Primary accent should be refined steel blue, got {:?}",
            cx.theme().primary
        );
    });

    // Verify strict Left -> Center -> Right 3-column non-overlapping horizontal partition!
    let left_col = vcx.debug_bounds("col-left-config").unwrap();
    let center_col = vcx.debug_bounds("col-center-terminal").unwrap();
    let right_col = vcx.debug_bounds("col-right-presets").unwrap();
    let manual_panel = vcx.debug_bounds("panel-manual-send").unwrap();
    let break_btn = vcx.debug_bounds("btn-send-break").unwrap();

    assert!(
        break_btn.right() <= left_col.right() + px(1.0),
        "BREAK button clipped outside Left Column: {break_btn:?} vs {left_col:?}"
    );
    assert!(
        left_col.right() <= center_col.left() + px(1.0),
        "Left column overlapped center column: {left_col:?} vs {center_col:?}"
    );
    assert!(
        center_col.right() <= right_col.left() + px(1.0),
        "Center column overlapped right column: {center_col:?} vs {right_col:?}"
    );
    assert!(
        manual_panel.left() >= center_col.left() - px(1.0)
            && manual_panel.right() <= center_col.right() + px(1.0),
        "Manual send panel must sit inside the bottom of the Center column: {manual_panel:?} vs {center_col:?}"
    );

    // Drag Left|Center divider rightward by +44px (step 1 initiates drag, step 2 resizes!)
    let left_before = left_col.size.width;
    let divider_left = point(left_col.right(), px(260.));
    let divider_left_mid = point(left_col.right() + px(8.), px(260.));
    let divider_left_target = point(left_col.right() + px(44.), px(260.));
    vcx.simulate_mouse_move(divider_left, None, Modifiers::none());
    vcx.simulate_mouse_down(divider_left, gpui_kit::MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(
        divider_left_mid,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        divider_left_target,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_up(
        divider_left_target,
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.run_until_parked();
    let left_after = vcx.debug_bounds("col-left-config").unwrap().size.width;
    assert!(
        left_after > left_before + px(20.),
        "Dragging Left|Center boundary should widen Left column: before={left_before:?}, after={left_after:?}"
    );

    // Drag Center|Right divider leftward by -40px and verify Right Column widens smoothly!
    let right_before = vcx.debug_bounds("col-right-presets").unwrap().size.width;
    let divider_right_x = vcx.debug_bounds("col-right-presets").unwrap().left();
    let divider_right = point(divider_right_x, px(260.));
    let divider_right_mid = point(divider_right_x - px(8.), px(260.));
    let divider_right_target = point(divider_right_x - px(40.), px(260.));
    vcx.simulate_mouse_move(divider_right, None, Modifiers::none());
    vcx.simulate_mouse_down(
        divider_right,
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        divider_right_mid,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        divider_right_target,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_up(
        divider_right_target,
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.run_until_parked();
    let right_after = vcx.debug_bounds("col-right-presets").unwrap().size.width;
    assert!(
        right_after > right_before + px(15.),
        "Dragging Center|Right boundary should widen Right column: before={right_before:?}, after={right_after:?}"
    );

    let core_selectors = [
        "col-left-config",
        "col-center-terminal",
        "col-right-presets",
        "panel-manual-send",
        "port-trigger",
        "baud-trigger",
        "btn-open-close",
        "btn-encoding-menu",
        "btn-theme",
        "btn-settings",
        "btn-lang",
        "pin-dtr",
        "pin-rts",
        "mode-terminal",
        "mode-direct",
        "btn-copy-all",
        "btn-save-menu",
        "btn-clear-log",
        "tx-mode-ascii",
        "tx-mode-hex",
        "btn-eol-menu",
        "btn-crc-menu",
        "btn-periodic",
        "btn-add-preset",
        "btn-send-now",
        "btn-new-preset",
    ];

    // 1. Default 1120x680 in Chinese Light mode
    for sel in core_selectors {
        let b = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing '{sel}' at 1120x680"));
        assert_within_viewport(sel, b, 1120.0, 680.0);
    }

    // 2. Toggle language to English, toggle Dark theme, and change parity in Left Column ButtonGroup
    let lang_btn = vcx.debug_bounds("btn-lang").unwrap();
    vcx.simulate_click(lang_btn.center(), Modifiers::none());
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.lang), UiLang::En);
    vcx.update(|_, _| {
        assert_eq!(&*gpui_kit::component::locale(), "en");
    });

    let theme_btn = vcx.debug_bounds("btn-theme").unwrap();
    vcx.simulate_click(theme_btn.center(), Modifiers::none());
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::Default
    );
    vcx.update(|_, cx| assert!(cx.theme().is_dark()));

    // 2b. Open full Settings modal and verify the full 2×3 orthogonal theme matrix (Dark/Light × Default/Nord/One Dark)!
    let settings_btn = vcx.debug_bounds("btn-settings").unwrap();
    vcx.simulate_click(settings_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.show_settings));
    assert!(
        vcx.debug_bounds("settings-overlay").is_some(),
        "Settings modal should open when clicking btn-settings"
    );

    // Dark × (Default, Nord, One Dark): switching palettes in Dark mode must STAY in Dark mode!
    let dark_default_bg = vcx.update(|_, cx| {
        assert!(cx.theme().is_dark());
        cx.theme().background
    });

    let palette_nord_btn = vcx.debug_bounds("btn-palette-nord").unwrap();
    vcx.simulate_click(palette_nord_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::Nord
    );
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);
    let dark_nord_bg = vcx.update(|_, cx| {
        assert!(cx.theme().is_dark());
        cx.theme().background
    });

    let palette_onedark_btn = vcx.debug_bounds("btn-palette-onedark").unwrap();
    vcx.simulate_click(palette_onedark_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::OneDark
    );
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);
    let dark_onedark_bg = vcx.update(|_, cx| {
        assert!(cx.theme().is_dark());
        cx.theme().background
    });

    assert_ne!(
        dark_default_bg, dark_nord_bg,
        "Default Dark and Nord Dark must produce distinct backgrounds"
    );
    assert_ne!(
        dark_nord_bg, dark_onedark_bg,
        "Nord Dark and One Dark must produce distinct backgrounds"
    );
    assert_ne!(
        dark_default_bg, dark_onedark_bg,
        "Default Dark and One Dark must produce distinct backgrounds"
    );

    // Switch Appearance to Light -> preserves active One Dark palette, then test Nord Light & Default Light!
    let set_light_btn = vcx.debug_bounds("btn-set-light").unwrap();
    vcx.simulate_click(set_light_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Light);
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::OneDark
    );
    let light_onedark_bg = vcx.update(|_, cx| {
        assert!(!cx.theme().is_dark());
        cx.theme().background
    });

    let palette_nord_btn = vcx.debug_bounds("btn-palette-nord").unwrap();
    vcx.simulate_click(palette_nord_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::Nord
    );
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Light);
    let light_nord_bg = vcx.update(|_, cx| {
        assert!(!cx.theme().is_dark());
        cx.theme().background
    });

    let palette_def_btn = vcx.debug_bounds("btn-palette-default").unwrap();
    vcx.simulate_click(palette_def_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.palette),
        ThemePalette::Default
    );
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Light);
    let light_def_bg = vcx.update(|_, cx| {
        assert!(!cx.theme().is_dark());
        cx.theme().background
    });

    assert_ne!(
        light_nord_bg, light_def_bg,
        "Nord Light and Default Light must produce distinct backgrounds"
    );
    assert_ne!(
        light_onedark_bg, light_nord_bg,
        "One Dark Light and Nord Light must produce distinct backgrounds"
    );
    assert_ne!(
        light_onedark_bg, light_def_bg,
        "One Dark Light and Default Light must produce distinct backgrounds"
    );

    // Verify Follow System theme & language selectors plus Terminal Font Size zoom controls
    let sys_theme_btn = vcx.debug_bounds("btn-set-system").unwrap();
    vcx.simulate_click(sys_theme_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::System);

    let sys_lang_btn = vcx.debug_bounds("btn-lang-system").unwrap();
    vcx.simulate_click(sys_lang_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.lang), UiLang::System);

    let scale_inc = vcx.debug_bounds("btn-scale-inc").unwrap();
    vcx.simulate_click(scale_inc.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.ui_scale_percent), 105);
    vcx.update(|window, _| {
        assert!((f32::from(window.rem_size()) - 20.16).abs() < 0.05);
    });

    let scale_reset = vcx.debug_bounds("btn-scale-reset").unwrap();
    vcx.simulate_click(scale_reset.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.ui_scale_percent), 100);
    vcx.update(|window, _| {
        assert!((f32::from(window.rem_size()) - 19.2).abs() < 0.05);
    });

    let scale_dec = vcx.debug_bounds("btn-scale-dec").unwrap();
    vcx.simulate_click(scale_dec.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.ui_scale_percent), 95);

    let scale_reset2 = vcx.debug_bounds("btn-scale-reset").unwrap();
    vcx.simulate_click(scale_reset2.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.ui_scale_percent), 100);

    let font_inc = vcx.debug_bounds("btn-font-inc").unwrap();
    vcx.simulate_click(font_inc.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.terminal_font_size), 13);

    let font_dec = vcx.debug_bounds("btn-font-dec").unwrap();
    vcx.simulate_click(font_dec.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.terminal_font_size), 12);

    // Switch to About tab inside Settings modal and verify update controls render cleanly
    let about_tab = vcx.debug_bounds("tab-settings-about").unwrap();
    vcx.simulate_click(about_tab.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("btn-check-updates").is_some(),
        "About tab should display Check for Updates button"
    );
    ws.update_in(&mut vcx, |w, _, cx| {
        w.update_status = txrx::updater::UpdateStatus::Available(txrx::updater::ReleaseInfo {
            tag_name: "v0.2.0".to_string(),
            title: "txrx v0.2.0".to_string(),
            html_url: "https://github.com/orgaworl/txrx/releases/tag/v0.2.0".to_string(),
            prerelease: false,
            binary_download_url: Some("https://example.com/txrx".to_string()),
            binary_asset_name: Some("txrx-v0.2.0-macos-aarch64".to_string()),
            installer_download_url: Some("https://example.com/txrx.dmg".to_string()),
        });
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("btn-install-update").is_some(),
        "About tab should show Update Now button when a newer release is available"
    );
    ws.update_in(&mut vcx, |w, _, cx| {
        w.update_status = txrx::updater::UpdateStatus::Idle;
        cx.notify();
    });
    vcx.run_until_parked();

    // Switch to Shortcuts tab inside Settings modal, verify default Enter/Shift+Enter, record custom shortcut, then reset!
    let kb_tab = vcx.debug_bounds("tab-settings-shortcuts").unwrap();
    vcx.simulate_click(kb_tab.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.keybindings.tx_send.clone()),
        "enter"
    );
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.keybindings.tx_newline.clone()),
        "shift-enter"
    );

    let clear_kb_btn = vcx.debug_bounds("kb-btn-clear_terminal").unwrap();
    vcx.simulate_click(clear_kb_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    vcx.simulate_keystrokes("ctrl-shift-x");
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.keybindings.clear_terminal.clone()),
        "ctrl-shift-x"
    );

    let reset_kb_btn = vcx.debug_bounds("btn-reset-keybindings").unwrap();
    vcx.simulate_click(reset_kb_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_ne!(
        ws.read_with(&vcx, |w, _| w.config.keybindings.clear_terminal.clone()),
        "ctrl-shift-x"
    );

    // Close Settings modal via Done button
    let done_settings = vcx.debug_bounds("btn-done-settings").unwrap();
    vcx.simulate_click(done_settings.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.show_settings));

    // Verify keyboard ZoomIn / ZoomReset actions on the workspace
    ws.update_in(&mut vcx, |w, window, cx| {
        window.focus(&w.focus_handle, cx);
    });
    vcx.dispatch_action(ZoomIn);
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.terminal_font_size), 13);
    vcx.dispatch_action(ZoomReset);
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.terminal_font_size), 12);

    // Verify "+ Add Preset" sits on Row A toolbar ABOVE the bottom "Send" button
    // AND the bottom multi-line tx_input stretches full width (never collapses to 80px!).
    let add_preset_b = vcx.debug_bounds("btn-add-preset").unwrap();
    let send_now_b = vcx.debug_bounds("btn-send-now").unwrap();
    let tx_wrap_b = vcx.debug_bounds("tx-composer-wrap").unwrap();
    assert!(
        add_preset_b.bottom() <= send_now_b.top() + px(4.0),
        "+ Add Preset button should be on the composer toolbar row above Send: add={add_preset_b:?}, send={send_now_b:?}"
    );
    assert!(
        tx_wrap_b.size.width > px(360.0),
        "Bottom tx_input wrapper must fill composer width (not collapse to 80px): {tx_wrap_b:?}"
    );
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("whoamipwdclearwoa1234567890", window, cx);
    });
    vcx.run_until_parked();
    let tx_wrap_1line = vcx.debug_bounds("tx-composer-wrap").unwrap();
    assert!(
        tx_wrap_1line.size.width > px(360.0) && tx_wrap_1line.size.height < px(42.0),
        "A 27-char single-line command must stay on 1 line (not wrap inside a narrow 80px box): {tx_wrap_1line:?}"
    );
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("whoami\npwdclearwoa\njdflaj", window, cx);
    });
    vcx.run_until_parked();
    let tx_wrap_3line = vcx.debug_bounds("tx-composer-wrap").unwrap();
    assert!(
        tx_wrap_3line.size.width > px(360.0) && tx_wrap_3line.size.height < px(90.0),
        "A 3-line multi-line command must stay 3 lines tall without narrow 80px line wrapping: {tx_wrap_3line:?}"
    );

    // 2c. Verify unambiguous Text/HEX mode switching clears invalid-hex flag on plain text
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("whoami", window, cx);
    });
    vcx.run_until_parked();
    let hex_btn = vcx.debug_bounds("tx-mode-hex").unwrap();
    vcx.simulate_click(hex_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.tx_mode), TxMode::Hex);
    assert!(ws.read_with(&vcx, |w, _| w.tx_invalid));

    let ascii_btn = vcx.debug_bounds("tx-mode-ascii").unwrap();
    vcx.simulate_click(ascii_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.tx_mode), TxMode::Ascii);
    assert!(!ws.read_with(&vcx, |w, _| w.tx_invalid));

    let even_btn = vcx.debug_bounds("par-opt-2").unwrap();
    vcx.simulate_click(even_btn.center(), Modifiers::none());
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.serial.format_code()),
        "8E1"
    );

    // 3. Resize down to minimum 3-column size 900x580 and verify zero clipping or column overlap
    vcx.simulate_resize(size(px(900.), px(580.)));
    vcx.run_until_parked();

    let left_sm = vcx.debug_bounds("col-left-config").unwrap();
    let center_sm = vcx.debug_bounds("col-center-terminal").unwrap();
    let right_sm = vcx.debug_bounds("col-right-presets").unwrap();
    assert!(left_sm.right() <= center_sm.left() + px(1.0));
    assert!(center_sm.right() <= right_sm.left() + px(1.0));
    assert!(center_sm.size.width >= px(320.));

    for sel in core_selectors {
        let b = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing '{sel}' at 900x580"));
        assert_within_viewport(sel, b, 900.0, 580.0);
    }
}

#[gpui_kit::test]
async fn add_to_presets_button_and_shortcut_plus_right_column_manual_and_periodic_send(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();
    cfg.quick_commands.clear();

    let (window, ws) = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1120.), px(680.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx)),
            )
        })
        .await
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();

    // 1. Open virtual loopback port from Left Config Column
    let open_btn = vcx.debug_bounds("btn-open-close").unwrap();
    vcx.simulate_click(open_btn.center(), Modifiers::none());
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Connected
    );

    // 2. Type "AT+GMR" in Center Bottom Manual Input and click "+ 存入快捷" (btn-add-preset)
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("AT+GMR", window, cx);
    });
    vcx.run_until_parked();

    let add_preset_btn = vcx.debug_bounds("btn-add-preset").unwrap();
    vcx.simulate_click(add_preset_btn.center(), Modifiers::none());
    vcx.run_until_parked();

    assert_eq!(ws.read_with(&vcx, |w, _| w.config.quick_commands.len()), 1);
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.quick_commands[0].payload.clone()),
        "AT+GMR"
    );

    // 3. Also test keyboard shortcut action `AddComposerToPresets` (Cmd+B / Ctrl+B) with "PING"!
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("PING", window, cx);
        w.set_periodic_ms_text("25", window, cx);
        w.config.periodic_interval_ms = 25;
        window.focus(&w.focus_handle, cx);
    });
    vcx.dispatch_action(AddComposerToPresets);
    vcx.run_until_parked();

    assert_eq!(ws.read_with(&vcx, |w, _| w.config.quick_commands.len()), 2);
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.quick_commands[1].payload.clone()),
        "PING"
    );
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.quick_commands[1].interval_ms),
        25
    );
    // Adding presets must NOT open an editor at the top of the Right Column
    assert_eq!(ws.read_with(&vcx, |w, _| w.editing_quick_idx), None);

    // 3b. Clicking Edit on preset #1 must open the inline editor IN PLACE below preset #0 (NOT pinned at top!)
    let p0_bounds = vcx
        .debug_bounds("preset-card-0")
        .expect("preset #0 card bounds");
    let edit_p1 = vcx
        .debug_bounds("preset-edit-1")
        .expect("preset #1 edit button");
    vcx.simulate_click(edit_p1.center(), Modifiers::none());
    vcx.run_until_parked();
    let editor_bounds = vcx
        .debug_bounds("preset-inline-editor")
        .expect("inline preset editor bounds");
    assert!(
        editor_bounds.top() >= p0_bounds.bottom() - px(2.0),
        "Editing preset #1 must expand in-place below preset #0, not jump to the top: editor={editor_bounds:?}, p0={p0_bounds:?}"
    );
    // Close inline editor via Done button so preset #1 returns to normal card mode
    let done_btn = vcx
        .debug_bounds("btn-preset-editor-done")
        .expect("inline preset editor done button");
    vcx.simulate_click(done_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.editing_quick_idx), None);

    // 4. Click Manual Send (`preset-send-0`) on preset #0 ("AT+GMR") in Right Column -> verify Center Terminal receives reply!
    let send_p0 = vcx
        .debug_bounds("preset-send-0")
        .expect("preset #0 manual send button");
    vcx.simulate_click(send_p0.center(), Modifiers::none());

    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            w.terminal_screen.export_all_text().contains("OK")
        }) {
            break;
        }
    }
    assert!(
        ws.read_with(&vcx, |w, _| w
            .terminal_screen
            .export_all_text()
            .contains("OK")),
        "Manual click on Right-Column preset should transmit AT+GMR and display OK in Center Terminal"
    );

    // 5. Switch preset #1 ("PING") in Right Column to Periodic Timer (`preset-periodic-1`) and start (`preset-timer-run-1`)!
    ws.update_in(&mut vcx, |w, _, cx| w.clear_terminal(cx));
    vcx.run_until_parked();

    let per_mode_btn = vcx
        .debug_bounds("preset-periodic-1")
        .expect("preset #1 periodic mode button");
    vcx.simulate_click(per_mode_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.config.quick_commands[1].periodic));

    let run_btn = vcx
        .debug_bounds("preset-timer-run-1")
        .expect("preset #1 start timer button");
    vcx.simulate_click(run_btn.center(), Modifiers::none());
    assert!(ws.read_with(&vcx, |w, _| w.is_preset_timer_running(1)));

    for _ in 0..100 {
        vcx.executor().advance_clock(Duration::from_millis(30));
        std::thread::sleep(Duration::from_millis(15));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            w.terminal_screen.export_all_text().contains("PONG")
        }) {
            break;
        }
    }
    assert!(
        ws.read_with(&vcx, |w, _| w
            .terminal_screen
            .export_all_text()
            .contains("PONG")),
        "Right-Column Periodic Preset Timer should transmit PING repeatedly and receive PONG"
    );

    // Stop preset #1 periodic timer and disconnect cleanly
    let stop_btn = vcx.debug_bounds("preset-timer-run-1").unwrap();
    vcx.simulate_click(stop_btn.center(), Modifiers::none());
    assert!(!ws.read_with(&vcx, |w, _| w.is_preset_timer_running(1)));

    ws.update_in(&mut vcx, |w, _, cx| w.disconnect_port(cx));
}

#[gpui_kit::test]
async fn terminal_live_typing_gbk_encoding_manual_periodic_and_save_log_workflow(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let (window, ws) = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1120.), px(680.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx)),
            )
        })
        .await
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();

    ws.update_in(&mut vcx, |w, _, cx| w.connect_port(cx));
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }

    // 1. Live Interactive Terminal Mode typing via REAL click-to-focus + simulate_input ("AT" + Enter -> "OK")
    ws.update_in(&mut vcx, |w, window, cx| {
        w.clear_terminal(cx);
        // Move focus away to tx_input first, then prove clicking terminal-viewport focuses & registers handle_input!
        w.tx_input.update(cx, |i, cx| i.focus(window, cx));
    });
    vcx.run_until_parked();

    let term_bounds = vcx
        .debug_bounds("terminal-viewport")
        .expect("terminal-viewport bounds");
    vcx.simulate_click(term_bounds.center(), Modifiers::none());
    vcx.run_until_parked();

    // Use REAL GPUI simulate_input (invokes window.handle_input registered by TerminalInputHook!)
    vcx.simulate_input("AT");
    vcx.run_until_parked();
    vcx.dispatch_action(TermEnter);

    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            let txt = w.terminal_screen.export_all_text();
            txt.contains("AT") && txt.contains("OK")
        }) {
            break;
        }
    }
    let tty_text = ws.read_with(&vcx, |w, _| w.terminal_screen.export_all_text());
    assert!(
        tty_text.contains("AT") && tty_text.contains("OK"),
        "Real click + simulate_input in Terminal Mode should echo 'AT' and receive 'OK', got: {tty_text:?}"
    );

    // 1b. Verify multi-line manual composer: Shift+Enter inserts newline without sending, Enter transmits!
    ws.update_in(&mut vcx, |w, window, cx| {
        w.clear_terminal(cx);
        w.set_tx_text("AT", window, cx);
        w.tx_input.update(cx, |i, cx| i.focus(window, cx));
    });
    vcx.run_until_parked();
    let tx_before_shift = ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames);
    vcx.simulate_keystrokes("shift-enter");
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames),
        tx_before_shift,
        "Shift+Enter must insert a newline without transmitting"
    );
    assert!(
        ws.read_with(&vcx, |w, cx| w.tx_input.read(cx).value().contains('\n')),
        "Shift+Enter must insert '\\n' into the bottom input box"
    );
    vcx.simulate_keystrokes("enter");
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames > tx_before_shift) {
            break;
        }
    }
    assert!(
        ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames > tx_before_shift),
        "Pressing Enter in the bottom input box must transmit the payload"
    );

    // 1c. Verify independent [TTY] + [HEX] multi-select toggles, draggable divider, horizontal scroll,
    // auto-scroll on new output, keyword Search Bar (Cmd/Ctrl+F), RX/TX coloring toggle, drag selection, and right-click menu!
    // Starting in TTY-only (Ascii): clicking HEX enables BOTH (DisplayMode::Mixed split)!
    let hex_toggle = vcx
        .debug_bounds("mode-hex-only")
        .expect("HEX independent toggle button");
    vcx.simulate_click(hex_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.display_mode),
        DisplayMode::Mixed
    );

    // Toggling TTY off while HEX is on switches to HEX-only; clicking HEX again cannot disable the sole active pane!
    let tty_toggle = vcx
        .debug_bounds("mode-tty-only")
        .expect("TTY independent toggle button");
    vcx.simulate_click(tty_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.display_mode),
        DisplayMode::Hex
    );
    vcx.simulate_click(hex_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.display_mode),
        DisplayMode::Hex,
        "At least one of TTY / HEX must remain enabled"
    );
    // Re-enable TTY so BOTH TTY + HEX are active (split view)
    vcx.simulate_click(tty_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.display_mode),
        DisplayMode::Mixed
    );

    // Verify RX/TX colorize, Local Echo & Word Wrap switches + right-edge alignment across Terminal & View rows
    assert!(ws.read_with(&vcx, |w, _| w.config.colorize_rx_tx));
    assert!(ws.read_with(&vcx, |w, _| w.config.word_wrap));
    let mode_dir_btn = vcx.debug_bounds("mode-direct").expect("Framed mode button");
    let echo_btn = vcx.debug_bounds("tog-echo").expect("Local Echo switch");
    let wrap_btn = vcx.debug_bounds("tog-wrap").expect("Word Wrap switch");
    let colorize_btn = vcx
        .debug_bounds("tog-colorize-rx-tx")
        .expect("RX/TX colorize toggle");
    let right_ref = f32::from(colorize_btn.right());
    for (name, b) in [
        ("mode-direct", mode_dir_btn),
        ("mode-hex-only", hex_toggle),
        ("tog-echo", echo_btn),
        ("tog-wrap", wrap_btn),
    ] {
        let diff = (f32::from(b.right()) - right_ref).abs();
        assert!(
            diff <= 4.0,
            "{name} right edge ({:?}) should align with tog-colorize-rx-tx ({right_ref})",
            b.right()
        );
    }
    let echo_before = ws.read_with(&vcx, |w, _| w.config.terminal_local_echo);
    vcx.simulate_click(echo_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.terminal_local_echo),
        !echo_before
    );
    vcx.simulate_click(echo_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.terminal_local_echo),
        echo_before
    );
    vcx.simulate_click(colorize_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.config.colorize_rx_tx));
    vcx.simulate_click(colorize_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.config.colorize_rx_tx));

    // Verify auto-scroll keeps latest lines in view when 40 lines arrive
    ws.update_in(&mut vcx, |w, _, cx| {
        w.clear_terminal(cx);
        for i in 0..45 {
            let line = format!("stream_line_{i:02}_needle\r\n");
            w.terminal_screen
                .feed_bytes(line.as_bytes(), CharEncoding::Utf8);
        }
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(
        ws.read_with(&vcx, |w, _| w.term_vscroll_px > 100.0),
        "Terminal must auto-scroll to latest bottom output when new lines arrive"
    );

    // Verify floating top-right keyword Search Bar opens via shortcut (FocusFilterInput),
    // floats over the viewport without shifting it downward, finds matches, steps, and closes!
    let vp_before_search = vcx.debug_bounds("terminal-viewport").unwrap();
    ws.update_in(&mut vcx, |w, window, cx| {
        window.focus(&w.focus_handle, cx);
    });
    vcx.dispatch_action(FocusFilterInput);
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.show_search_bar));
    let search_b = vcx
        .debug_bounds("log-search-bar")
        .expect("Floating search bar must appear on Cmd/Ctrl+F");
    let vp_during_search = vcx.debug_bounds("terminal-viewport").unwrap();
    assert!(
        (vp_during_search.top() - vp_before_search.top()).abs() <= px(1.0),
        "Floating search bar must overlay viewport without pushing it down: before={vp_before_search:?}, during={vp_during_search:?}"
    );
    assert!(
        search_b.right() >= vp_during_search.right() - px(24.0)
            && search_b.left() > vp_during_search.left() + px(120.0),
        "Floating search bar must anchor cleanly to top-right corner of viewport: search={search_b:?}, vp={vp_during_search:?}"
    );
    ws.update_in(&mut vcx, |w, window, cx| {
        w.search_input
            .update(cx, |i, cx| i.replace_all("needle", window, cx));
    });
    vcx.run_until_parked();
    assert!(
        ws.read_with(&vcx, |w, _| w.search_match_count() >= 45),
        "Search bar must find all matching lines"
    );
    let next_hit = vcx.debug_bounds("btn-search-next").unwrap();
    vcx.simulate_click(next_hit.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(ws.read_with(&vcx, |w, _| w.search_cursor), 1);
    let close_search = vcx.debug_bounds("btn-search-close").unwrap();
    vcx.simulate_click(close_search.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.show_search_bar));

    ws.update_in(&mut vcx, |w, _, cx| {
        w.clear_terminal(cx);
        w.terminal_screen.feed_bytes(
            b"whoami_long_serial_output_for_hscroll_test_0123456789_abcdefghij\r\nsecond_line\r\n",
            CharEncoding::Utf8,
        );
        cx.notify();
    });
    vcx.run_until_parked();

    // Verify Left TTY and Right HEX panes are side-by-side and divider is draggable
    let tty_split = vcx
        .debug_bounds("tty-split-left")
        .expect("Left TTY split pane");
    let hex_split = vcx
        .debug_bounds("tty-split-right")
        .expect("Right HEX split pane");
    assert!(
        tty_split.right() <= hex_split.left() + px(2.0),
        "TTY left pane overlapped HEX right pane: tty={tty_split:?}, hex={hex_split:?}"
    );
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.terminal_screen.line_at(1, false)),
        "second_line"
    );
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.terminal_screen.hex_line_at(1)),
        "73 65 63 6F 6E 64 5F 6C 69 6E 65 0D 0A"
    );

    // Drag TTY|HEX divider rightward and confirm TTY pane widens
    let tty_w_before = tty_split.size.width;
    let mid_y = tty_split.center().y;
    let div_x = tty_split.right();
    vcx.simulate_mouse_move(point(div_x, mid_y), None, Modifiers::none());
    vcx.simulate_mouse_down(
        point(div_x, mid_y),
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        point(div_x + px(8.), mid_y),
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        point(div_x + px(48.), mid_y),
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_up(
        point(div_x + px(48.), mid_y),
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.run_until_parked();
    let tty_w_after = vcx.debug_bounds("tty-split-left").unwrap().size.width;
    assert!(
        tty_w_after > tty_w_before + px(15.),
        "Dragging TTY|HEX divider should widen Left TTY pane: before={tty_w_before:?}, after={tty_w_after:?}"
    );

    // With Word Wrap ON (default), the long line wraps across multiple visual rows with 0 horizontal overflow
    let logical_lines = ws.read_with(&vcx, |w, _| w.terminal_screen.total_lines(true));
    let wrapped_vrows = ws.read_with(&vcx, |w, _| w.total_terminal_visual_rows());
    assert!(
        wrapped_vrows > logical_lines,
        "With Word Wrap enabled, overflowing terminal line must wrap into multiple visual rows (logical={logical_lines}, visual={wrapped_vrows})"
    );
    let tty_pane_wrapped = vcx.debug_bounds("term-pane-tty").unwrap();
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: tty_pane_wrapped.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(-60.), px(0.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        ..Default::default()
    });
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.term_tty_hscroll_px),
        0.0,
        "Horizontal wheel must not scroll while Word Wrap is ON"
    );

    // Drag-selecting across wrapped sub-rows 0 -> 1 of logical line 0 captures unbroken logical text (no fake newline!)
    let wrap_sel_start = point(
        tty_pane_wrapped.left() + px(12.),
        tty_pane_wrapped.top() + px(12.),
    );
    let wrap_sel_end = point(
        tty_pane_wrapped.left() + px(60.),
        tty_pane_wrapped.top() + px(38.),
    );
    vcx.simulate_mouse_down(
        wrap_sel_start,
        gpui_kit::MouseButton::Left,
        Modifiers::none(),
    );
    vcx.simulate_mouse_move(
        wrap_sel_end,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_up(wrap_sel_end, gpui_kit::MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();
    let wrapped_sel = ws.read_with(&vcx, |w, _| w.selected_terminal_text());
    assert!(
        wrapped_sel
            .as_deref()
            .is_some_and(|s| s.starts_with("who") && !s.contains('\n') && s.len() > 20),
        "Drag selection across wrapped sub-rows of line 0 should extract unbroken logical text, got: {wrapped_sel:?}"
    );

    // Toggle Word Wrap OFF via Left Column switch -> horizontal scroll slides TTY independently of HEX!
    let wrap_toggle = vcx.debug_bounds("tog-wrap").expect("Word Wrap switch");
    vcx.simulate_click(wrap_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.config.word_wrap));
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.total_terminal_visual_rows()),
        logical_lines
    );

    let tty_pane = vcx.debug_bounds("term-pane-tty").unwrap();
    vcx.simulate_event(gpui_kit::ScrollEvent {
        position: tty_pane.center(),
        delta: gpui_kit::ScrollDelta::Pixels(point(px(-60.), px(0.))),
        modifiers: Modifiers::none(),
        touch_phase: gpui_kit::TouchPhase::Moved,
        ..Default::default()
    });
    vcx.run_until_parked();
    assert!(
        ws.read_with(&vcx, |w, _| w.term_tty_hscroll_px > 10.0
            && w.term_hex_hscroll_px == 0.0),
        "Horizontal wheel in TTY pane should slide only TTY horizontally when Word Wrap is OFF"
    );

    // Toggling Word Wrap back ON resets horizontal scroll back to 0 cleanly
    vcx.simulate_click(wrap_toggle.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.config.word_wrap));
    assert_eq!(ws.read_with(&vcx, |w, _| w.term_tty_hscroll_px), 0.0);

    // Turn Word Wrap OFF briefly or keep ON: drag-select characters on row 0 and copy via Right-Click Context Menu!
    let tty_pane = vcx.debug_bounds("term-pane-tty").unwrap();
    let sel_start = point(tty_pane.left() + px(10.), tty_pane.top() + px(12.));
    let sel_end = point(tty_pane.left() + px(60.), tty_pane.top() + px(12.));
    vcx.simulate_mouse_down(sel_start, gpui_kit::MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(
        sel_end,
        Some(gpui_kit::MouseButton::Left),
        Modifiers::none(),
    );
    vcx.simulate_mouse_up(sel_end, gpui_kit::MouseButton::Left, Modifiers::none());
    vcx.run_until_parked();

    let selected = ws.read_with(&vcx, |w, _| w.selected_terminal_text());
    assert!(
        selected.as_deref().is_some_and(|s| s.starts_with("who")),
        "Mouse drag selection in terminal should capture 'who...', got: {selected:?}"
    );

    // Right-click inside TTY pane -> open context menu -> click Copy Selection
    vcx.simulate_mouse_down(sel_end, gpui_kit::MouseButton::Right, Modifiers::none());
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("terminal-context-menu").is_some(),
        "Right-click should open terminal-context-menu"
    );
    let copy_ctx = vcx.debug_bounds("ctx-term-copy").unwrap();
    vcx.simulate_click(copy_ctx.center(), Modifiers::none());
    vcx.run_until_parked();
    let clip = vcx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(clip, selected);

    // Right-click -> Paste transmits clipboard text over loopback
    let tx_before_paste = ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames);
    let tty_len_before_paste = ws.read_with(&vcx, |w, _| w.terminal_screen.export_all_text().len());
    vcx.simulate_mouse_down(sel_end, gpui_kit::MouseButton::Right, Modifiers::none());
    vcx.run_until_parked();
    let paste_ctx = vcx.debug_bounds("ctx-term-paste").unwrap();
    vcx.simulate_click(paste_ctx.center(), Modifiers::none());
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            w.log_buffer.tx_frames > tx_before_paste
                && w.terminal_screen.export_all_text().len() > tty_len_before_paste
        }) {
            break;
        }
    }
    assert!(
        ws.read_with(&vcx, |w, _| w.log_buffer.tx_frames > tx_before_paste),
        "Right-click Paste must transmit clipboard contents to the connected serial port"
    );

    // Switch back to TTY-only mode by toggling HEX off before continuing
    let hex_off_btn = vcx.debug_bounds("mode-hex-only").unwrap();
    vcx.simulate_click(hex_off_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.display_mode),
        DisplayMode::Ascii
    );

    // 2. Switch encoding to GBK and verify genuine 8-byte GBK + CRLF transmission & decoding
    let expected_gbk = vec![0xB4, 0xAE, 0xBF, 0xDA, 0xB2, 0xE2, 0xCA, 0xD4, b'\r', b'\n'];
    ws.update_in(&mut vcx, |w, window, cx| {
        w.clear_terminal(cx);
        w.set_encoding(CharEncoding::Gbk, cx);
        w.set_tx_text("串口测试", window, cx);
        w.transmit_composer_payload(cx);
    });

    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            w.log_buffer
                .entries()
                .iter()
                .any(|e| e.kind == txrx::framing::EntryKind::Rx && e.bytes == expected_gbk)
        }) {
            break;
        }
    }

    ws.read_with(&vcx, |w, _| {
        let rx_entry = w
            .log_buffer
            .entries()
            .iter()
            .find(|e| e.kind == txrx::framing::EntryKind::Rx && e.bytes == expected_gbk)
            .expect("expected GBK RX entry");
        assert_eq!(rx_entry.bytes, expected_gbk);
        assert!(w.terminal_screen.export_all_text().contains("串口测试"));
    });

    // 3. Save Log verification
    let temp_dir = tempfile::tempdir().unwrap();
    let export_file = temp_dir.path().join("three-column-session.log");
    let export_clone = export_file.clone();

    ws.update_in(&mut vcx, |w, _, cx| {
        w.prompt_save_log(false, cx);
    });
    vcx.simulate_new_path_selection(move |_| Some(export_clone));

    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if export_file.exists() {
            break;
        }
    }
    let saved = std::fs::read_to_string(&export_file).expect("saved log file");
    assert!(saved.contains("串口测试"));

    // 4. Keyboard actions + clean disconnect
    ws.update_in(&mut vcx, |w, window, cx| {
        window.focus(&w.focus_handle, cx);
    });
    vcx.dispatch_action(ToggleThemeMode);
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);

    vcx.dispatch_action(ClearTerminal);
    assert!(ws.read_with(&vcx, |w, _| w.log_buffer.is_empty()));

    ws.update_in(&mut vcx, |w, _, cx| w.disconnect_port(cx));
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Disconnected
    );
}

struct InputHarness {
    state: Entity<InputState>,
}

impl Render for InputHarness {
    fn render(
        &mut self,
        _window: &mut gpui_kit::Window,
        _cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        gpui_kit::div()
            .size_full()
            .child(Input::new(&self.state).xsmall())
    }
}

#[gpui_kit::test]
async fn gpui_component_input_utf8_utf16_ime_and_long_line_torture_test(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);

    let (window, harness) = cx
        .update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Type...")
                        .default_value("A🙂€Z")
                });
                cx.new(|_| InputHarness { state })
            })
        })
        .await
        .unwrap();

    let state = harness.read_with(cx, |h, _| h.state.clone());
    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();

    state.update_in(&mut vcx, |input, window, cx| {
        input.replace_and_mark_text_in_range(Some(1..3), "é🚀", Some(1..3), window, cx);
        assert_eq!(input.value().as_ref(), "Aé🚀€Z");

        input.replace_text_in_range(None, "Ω", window, cx);
        assert_eq!(input.value().as_ref(), "AΩ€Z");

        let mut adjusted = None;
        let slice = input.text_for_range(0..99_999, &mut adjusted, window, cx);
        assert_eq!(slice.as_deref(), Some("AΩ€Z"));

        input.set_value("F".repeat(25_000), window, cx);
    });

    vcx.run_until_parked();
    assert_eq!(state.read_with(&vcx, |i, _| i.value().len()), 25_000);
}

#[test]
fn memory_cap_multi_encoding_and_malformed_input_fuzz_stress_test() {
    let mut acc = FrameAccumulator::new(FramingMode::NewlineWithIdle { idle_ms: 40 });
    let mut buf = LogBuffer::new(DEFAULT_MAX_LOG_ENTRIES);
    let ts = Local::now();
    let mut now = Instant::now();

    let noisy_chunk: Vec<u8> = (0..1024).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();

    for step in 0..25_000u64 {
        now += Duration::from_millis(2);
        for (f_ts, f_bytes) in acc.push_chunk(&noisy_chunk, ts, now) {
            buf.push_rx(f_ts, f_bytes);
        }
        if step.is_multiple_of(50)
            && let Some((f_ts, f_bytes)) = acc.flush_if_expired(now + Duration::from_millis(50))
        {
            buf.push_rx(f_ts, f_bytes);
        }
    }

    assert!(buf.len() <= DEFAULT_MAX_LOG_ENTRIES);
    let retained_bytes: usize = buf.entries().iter().map(|e| e.bytes.len()).sum();
    assert!(retained_bytes <= MAX_TOTAL_BUFFERED_BYTES);

    if let Some(sample) = buf.entries().back() {
        for enc in CharEncoding::ALL {
            for mode in DisplayMode::ALL {
                let _ = format_bytes_encoded(&sample.bytes, mode, enc, false);
                let _ = format_bytes_encoded(&sample.bytes, mode, enc, true);
            }
        }
    }

    let tricky_inputs = [
        "",
        "   ",
        "0x",
        "0X",
        "0x1",
        "0xGG",
        "AA 5",
        "12:34:5",
        "🎉🚀",
        "串口",
        "€",
        "\\",
        "\\x",
        "\\x1",
        "\\xZZ",
        "\\q",
        "00 ff 7f 80",
    ];
    for case in tricky_inputs {
        let _ = parse_hex_input(case);
        let _ = expand_ascii_escapes(case);
        for enc in CharEncoding::ALL {
            for algo in ChecksumAlgo::ALL {
                let _ =
                    build_tx_payload_encoded(case, TxMode::Hex, enc, LineEnding::CrLf, algo, false);
                let _ = build_tx_payload_encoded(
                    case,
                    TxMode::Ascii,
                    enc,
                    LineEnding::CrLf,
                    algo,
                    true,
                );
                let _ = build_tx_payload_encoded(
                    case,
                    TxMode::Ascii,
                    enc,
                    LineEnding::CrLf,
                    algo,
                    false,
                );
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn real_posix_pty_hardware_endpoint_roundtrip_and_chunked_file_transfer() {
    use serialport::SerialPort;
    use std::io::{Read, Write};
    use txrx::config::SerialConfig;
    use txrx::serial::{IoCommand, IoEvent, SerialSession};

    let (mut master, slave) = serialport::TTYPort::pair().expect("failed to create POSIX PTY pair");
    master
        .set_timeout(Duration::from_millis(500))
        .expect("set master timeout");
    let slave_name = slave.name().expect("slave PTY path");
    drop(slave);

    let cfg = SerialConfig {
        port_name: slave_name.clone(),
        baud_rate: 115_200,
        ..Default::default()
    };

    let (mut session, event_rx) = SerialSession::spawn(cfg);

    let ev = event_rx.recv_blocking().expect("expected Connected event");
    assert!(
        matches!(ev, IoEvent::Connected { .. }),
        "Expected real HardwareEndpoint Connected on {slave_name}, got {ev:?}"
    );

    master.write_all(b"HELLO_").unwrap();
    master.write_all(b"FROM_KERNEL_PTY\r\n").unwrap();
    master.flush().unwrap();

    let mut received = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !received.ends_with(b"PTY\r\n") {
        if let Ok(IoEvent::Rx { bytes, .. }) = event_rx.recv_blocking() {
            received.extend_from_slice(&bytes);
        }
    }
    assert_eq!(received, b"HELLO_FROM_KERNEL_PTY\r\n");

    let file_payload: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    assert!(session.send_command(IoCommand::SendFile {
        file_name: "firmware.bin".to_string(),
        data: file_payload.clone(),
        chunk_size: 128,
        chunk_delay_ms: 1,
    }));

    let mut master_rx = vec![0u8; file_payload.len()];
    master.read_exact(&mut master_rx).unwrap();
    assert_eq!(master_rx, file_payload);

    session.close();
}

#[gpui_kit::test]
async fn multi_tab_and_live_streaming_disk_log_workflow(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let (window, bench) = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1120.), px(680.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| TabWorkbench::with_config(cfg, false, window, cx)),
            )
        })
        .await
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();

    assert_eq!(bench.read_with(&vcx, |b, _| b.tabs.len()), 1);
    assert!(vcx.debug_bounds("workbench-tab-bar").is_some());

    // Connect Tab 0 to virtual loopback
    let tab0 = bench.read_with(&vcx, |b, _| b.active_workspace());
    tab0.update_in(&mut vcx, |w, _, cx| w.connect_port(cx));
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if tab0.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }
    assert_eq!(
        tab0.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Connected
    );

    // Click '+' to spawn Tab 1 and verify independent connection + live streaming disk log
    let new_tab_btn = vcx.debug_bounds("btn-new-tab").expect("new tab button");
    vcx.simulate_click(new_tab_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(bench.read_with(&vcx, |b, _| b.tabs.len()), 2);
    assert_eq!(bench.read_with(&vcx, |b, _| b.active_idx), 1);

    let tab1 = bench.read_with(&vcx, |b, _| b.active_workspace());
    let temp_dir = tempfile::tempdir().unwrap();
    let live_log_file = temp_dir.path().join("live-session.log");

    tab1.update_in(&mut vcx, |w, window, cx| {
        w.set_port_name(VIRTUAL_LOOPBACK_PORT, window, cx);
        w.start_live_log(&live_log_file, cx);
        w.connect_port(cx);
    });
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if tab1.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }
    assert!(tab1.read_with(&vcx, |w, _| w.is_live_logging()));

    tab1.update_in(&mut vcx, |w, window, cx| {
        w.set_tx_text("AT+GMR", window, cx);
        w.transmit_composer_payload(cx);
    });
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if tab1.read_with(&vcx, |w, _| {
            w.terminal_screen.export_all_text().contains("OK")
        }) {
            break;
        }
    }

    // Close Tab 1 via close button -> flushes & closes live log, disconnects Tab 1, keeps Tab 0 connected
    let close_tab1 = vcx
        .debug_bounds("btn-close-tab-1")
        .expect("close button on tab 1");
    vcx.simulate_click(close_tab1.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(bench.read_with(&vcx, |b, _| b.tabs.len()), 1);
    assert_eq!(bench.read_with(&vcx, |b, _| b.active_idx), 0);
    assert_eq!(
        tab0.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Connected
    );

    let live_contents = std::fs::read_to_string(&live_log_file).expect("live log file on disk");
    assert!(
        live_contents.contains("AT+GMR") && live_contents.contains("OK"),
        "Live streaming disk log should contain TX AT+GMR and RX OK, got: {live_contents:?}"
    );

    tab0.update_in(&mut vcx, |w, _, cx| w.disconnect_port(cx));
}

#[gpui_kit::test]
async fn commercial_ux_proportions_collapsible_sidebars_status_bar_scrollbar_and_presets_workflow(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let (window, bench) = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1240.), px(760.)));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| TabWorkbench::with_config(cfg, false, window, cx)),
            )
        })
        .await
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window, cx);
    vcx.run_until_parked();
    let ws = bench.read_with(&vcx, |b, _| b.active_workspace());

    // 1. Verify golden-ratio default column proportions at 1240x760 + dedicated Bottom Status Bar
    let left_b = vcx.debug_bounds("col-left-config").unwrap();
    let center_b = vcx.debug_bounds("col-center-terminal").unwrap();
    let right_b = vcx.debug_bounds("col-right-presets").unwrap();
    let status_b = vcx.debug_bounds("workspace-status-bar").unwrap();
    assert_within_viewport("workspace-status-bar", status_b, 1240.0, 760.0);
    assert!(
        center_b.size.width >= px(680.),
        "Center viewport should hold >=55% (~738px) at 1240px width, got: {:?}",
        center_b.size.width
    );
    assert!(
        left_b.bottom() <= status_b.top() + px(1.0)
            && center_b.bottom() <= status_b.top() + px(1.0)
            && right_b.bottom() <= status_b.top() + px(1.0),
        "All three columns must sit cleanly above the dedicated Bottom Status Bar"
    );

    // 2. Verify collapsible Left & Right sidebars expand Center to full width, then restore
    let tog_left = vcx.debug_bounds("btn-toggle-left-panel").unwrap();
    vcx.simulate_click(tog_left.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.config.show_left_panel));
    let center_after_left = vcx.debug_bounds("col-center-terminal").unwrap();
    assert!(
        center_after_left.left() <= px(2.0)
            && center_after_left.size.width > center_b.size.width + px(180.),
        "Collapsing left panel should expand center to left edge: {center_after_left:?} vs {center_b:?}"
    );

    let tog_right = vcx.debug_bounds("btn-toggle-right-panel").unwrap();
    vcx.simulate_click(tog_right.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!ws.read_with(&vcx, |w, _| w.config.show_right_panel));
    let center_full = vcx.debug_bounds("col-center-terminal").unwrap();
    assert!(
        center_full.size.width >= px(1220.),
        "Collapsing both sidebars should expand center to full viewport width: {center_full:?}"
    );

    // Open Settings -> General -> Reset Panels & Widths restores both sidebars
    ws.update_in(&mut vcx, |w, _, cx| {
        w.show_settings = true;
        w.settings_tab = txrx::app::SettingsTab::General;
        cx.notify();
    });
    vcx.run_until_parked();
    let reset_layout_btn = vcx.debug_bounds("btn-reset-layout").unwrap();
    vcx.simulate_click(reset_layout_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.config.show_left_panel
        && w.config.show_right_panel));
    let center_restored = vcx.debug_bounds("col-center-terminal").unwrap();
    assert!(
        center_restored.left() >= px(200.) && center_restored.size.width < px(860.),
        "Resetting workspace layout must restore both sidebars around center: {center_restored:?}"
    );
    ws.update_in(&mut vcx, |w, _, cx| {
        w.show_settings = false;
        cx.notify();
    });
    vcx.run_until_parked();

    // 3. Verify Default Light theme primary tokens are genuinely Blue (never black!)
    //    and connect Virtual Loopback cleanly via the sidebar.
    ws.read_with(&vcx, |_, cx| {
        use gpui_kit::component::ActiveTheme;
        let btn_primary: gpui_kit::Hsla = cx.theme().tokens.button_primary.into();
        let sw_primary: gpui_kit::Hsla = cx.theme().tokens.primary.into();
        assert!(
            btn_primary.s > 0.5 && btn_primary.h > 0.55 && btn_primary.h < 0.72,
            "Default Light primary button token must be crisp blue, not black: {btn_primary:?}"
        );
        assert!(
            sw_primary.s > 0.5 && sw_primary.h > 0.55 && sw_primary.h < 0.72,
            "Default Light switch primary token must be crisp blue, not black: {sw_primary:?}"
        );
    });
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_port_name(txrx::serial::VIRTUAL_LOOPBACK_PORT, window, cx);
    });
    vcx.run_until_parked();
    let connect_btn = vcx.debug_bounds("btn-open-close").unwrap();
    vcx.simulate_click(connect_btn.center(), Modifiers::none());
    for _ in 0..150 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Connected
    );

    // 4. Verify vertical scrollbar + floating Jump to Bottom button + Case-Sensitive search toggle
    ws.update_in(&mut vcx, |w, _, cx| {
        for i in 0..60 {
            let line = format!("Line_{i:02}_Alpha alpha\r\n");
            w.terminal_screen
                .feed_bytes(line.as_bytes(), CharEncoding::Utf8);
        }
        w.term_stick_to_bottom = false;
        w.term_vscroll_px = 0.0;
        cx.notify();
    });
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("term-vscrollbar").is_some(),
        "Terminal vertical scrollbar must appear when content overflows vertically"
    );
    let jump_btn = vcx
        .debug_bounds("btn-jump-bottom")
        .expect("Floating Jump to Bottom button when scrolled away from bottom");
    vcx.simulate_click(jump_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| w.term_stick_to_bottom
        && w.term_vscroll_px > 100.0));

    // Case-sensitive search distinguishes "Alpha" vs "alpha"
    ws.update_in(&mut vcx, |w, window, cx| {
        w.open_search_bar(window, cx);
        w.search_input
            .update(cx, |i, cx| i.set_value("Alpha", window, cx));
    });
    vcx.run_until_parked();
    let insensitive_hits = ws.read_with(&vcx, |w, _| w.search_match_count());
    let case_btn = vcx.debug_bounds("btn-search-case").unwrap();
    vcx.simulate_click(case_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    let sensitive_hits = ws.read_with(&vcx, |w, _| w.search_match_count());
    assert_eq!(
        insensitive_hits,
        sensitive_hits * 2,
        "Case-sensitive search should match half as many occurrences of 'Alpha' vs 'Alpha alpha'"
    );

    // 5. Verify Preset Duplicate, Delete, and Status Bar Undo restore
    let orig_preset_count = ws.read_with(&vcx, |w, _| w.config.quick_commands.len());
    ws.update_in(&mut vcx, |w, _, cx| {
        w.duplicate_preset(0, cx);
    });
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.quick_commands.len()),
        orig_preset_count + 1
    );
    ws.update_in(&mut vcx, |w, _, cx| {
        w.move_preset(0, 1, cx);
    });
    vcx.run_until_parked();
    assert!(ws.read_with(&vcx, |w, _| {
        w.config.quick_commands[0].name.ends_with("(2)")
    }));

    ws.update_in(&mut vcx, |w, _, cx| {
        w.config.quick_commands.remove(0);
        w.last_deleted_preset = Some((0, txrx::config::QuickCommand::default()));
        cx.notify();
    });
    vcx.run_until_parked();
    let undo_btn = vcx
        .debug_bounds("btn-undo-preset-del")
        .expect("Undo button should appear in status bar after preset deletion");
    vcx.simulate_click(undo_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.quick_commands.len()),
        orig_preset_count + 1
    );

    // 6. Verify clear_input_after_send clears composer after manual send
    ws.update_in(&mut vcx, |w, window, cx| {
        w.config.clear_input_after_send = true;
        w.set_tx_text("AT", window, cx);
        w.transmit_composer_payload(cx);
    });
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, cx| w.tx_input.read(cx).value().to_string()),
        ""
    );

    ws.update_in(&mut vcx, |w, _, cx| w.disconnect_port(cx));
}
