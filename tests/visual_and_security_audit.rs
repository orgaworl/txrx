//! Multi-layer visual geometry, `gpui-component` widget interaction, bilingual/theme switch,
//! multi-encoding (GBK/UTF-8/UTF-16), interactive Terminal Mode, periodic auto-send,
//! POSIX PTY hardware, and memory-cap fuzz test suite.

use chrono::Local;
use gpui::{
    Bounds, Entity, EntityInputHandler, Modifiers, Pixels, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme, Root, Sizable};
use gpui_serial::app::{
    ClearTerminal, ConnectionState, SerialWorkspace, TermEnter, ToggleThemeMode,
    bind_workspace_keys,
};
use gpui_serial::config::{ThemeMode, WorkMode, WorkspaceConfig};
use gpui_serial::framing::{
    DEFAULT_MAX_LOG_ENTRIES, FrameAccumulator, FramingMode, LogBuffer, MAX_TOTAL_BUFFERED_BYTES,
};
use gpui_serial::i18n::UiLang;
use gpui_serial::protocol::{
    CharEncoding, ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload_encoded,
    expand_ascii_escapes, format_bytes_encoded, parse_hex_input,
};
use gpui_serial::serial::VIRTUAL_LOOPBACK_PORT;
use std::time::{Duration, Instant};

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

#[gpui::test]
async fn gpui_component_daylight_layout_never_clips_across_sizes_languages_and_modes(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    // Verify Light / Daylight theme is the out-of-the-box default!
    assert_eq!(cfg.theme, ThemeMode::Light);
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let mut ws_slot: Option<Entity<SerialWorkspace>> = None;
    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(960.), px(600.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let ws = cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx));
                    ws_slot = Some(ws.clone());
                    cx.new(|cx| Root::new(ws, window, cx))
                },
            )
        })
        .unwrap();

    let ws = ws_slot.expect("workspace entity");
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();

    // Verify gpui-component global theme is explicitly Light on startup!
    vcx.update(|_, cx| {
        assert!(
            !cx.theme().is_dark(),
            "gpui-component must start in Light / Daylight theme by default"
        );
    });

    let core_selectors = [
        "port-trigger",
        "baud-trigger",
        "btn-serial-cfg",
        "btn-open-close",
        "mode-direct",
        "mode-terminal",
        "btn-encoding-menu",
        "btn-theme",
        "btn-lang",
        "btn-toggle-macros",
        "btn-save-menu",
        "btn-clear-log",
        "btn-eol-menu",
        "btn-crc-menu",
        "btn-periodic",
        "btn-send-now",
        "pin-dtr",
        "pin-rts",
    ];

    // 1. Default 960x600 in Chinese Light mode
    for sel in core_selectors {
        let b = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing '{sel}' at 960x600"));
        assert_within_viewport(sel, b, 960.0, 600.0);
    }

    // 2. Toggle language to English & toggle Dark theme via real pixel clicks on gpui-component Buttons
    let lang_btn = vcx.debug_bounds("btn-lang").unwrap();
    vcx.simulate_click(lang_btn.center(), Modifiers::none());
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.lang), UiLang::En);
    vcx.update(|_, _| {
        assert_eq!(&*gpui_component::locale(), "en");
    });

    let theme_btn = vcx.debug_bounds("btn-theme").unwrap();
    vcx.simulate_click(theme_btn.center(), Modifiers::none());
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);
    vcx.update(|_, cx| {
        assert!(
            cx.theme().is_dark(),
            "gpui-component theme must sync to Dark mode on toggle"
        );
    });

    // 3. Resize down to ultra-compact minimum 680x420 with Macros bar open
    let macro_btn = vcx.debug_bounds("btn-toggle-macros").unwrap();
    vcx.simulate_click(macro_btn.center(), Modifiers::none());
    vcx.simulate_resize(size(px(680.), px(420.)));
    vcx.run_until_parked();

    for sel in core_selectors {
        let b = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing '{sel}' at 680x420"));
        assert_within_viewport(sel, b, 680.0, 420.0);
    }
}

#[gpui::test]
async fn gpui_component_popover_8n1_opens_interacts_and_dismisses_cleanly(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let mut ws_slot: Option<Entity<SerialWorkspace>> = None;
    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(960.), px(600.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let ws = cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx));
                    ws_slot = Some(ws.clone());
                    cx.new(|cx| Root::new(ws, window, cx))
                },
            )
        })
        .unwrap();

    let ws = ws_slot.expect("workspace entity");
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();

    assert!(!ws.read_with(&vcx, |w, _| w.serial_cfg_popover_open));

    // 1. Open gpui-component 8N1 SerialParams Popover, verify downward bounds inside viewport
    let cfg_bounds = vcx.debug_bounds("btn-serial-cfg").unwrap();
    vcx.simulate_click(cfg_bounds.center(), Modifiers::none());
    vcx.run_until_parked();

    assert!(ws.read_with(&vcx, |w, _| w.serial_cfg_popover_open));
    let menu_bounds = vcx
        .debug_bounds("menu-overlay")
        .expect("expected gpui-component 8N1 Popover overlay");
    assert_within_viewport("8n1-popover", menu_bounds, 960.0, 600.0);
    assert!(menu_bounds.top() >= cfg_bounds.bottom() - px(2.0));

    // 2. Click 'Even' inside gpui-component ButtonGroup -> live update from 8N1 to 8E1 without closing
    let even_btn = vcx
        .debug_bounds("par-opt-2")
        .expect("Even parity ButtonGroup item");
    vcx.simulate_mouse_move(even_btn.center(), None, Modifiers::none());
    vcx.simulate_click(even_btn.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.serial.format_code()),
        "8E1"
    );
    assert!(ws.read_with(&vcx, |w, _| w.serial_cfg_popover_open));

    // 3. Outside click dismisses the gpui-component Popover cleanly
    let outside = point(px(80.), px(360.));
    vcx.simulate_mouse_move(outside, None, Modifiers::none());
    vcx.simulate_click(outside, Modifiers::none());
    vcx.run_until_parked();
    assert!(
        !ws.read_with(&vcx, |w, _| w.serial_cfg_popover_open),
        "Popover should dismiss on outside click"
    );
}

#[gpui::test]
async fn terminal_mode_direct_mode_gbk_encoding_periodic_timer_and_save_log_workflow(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let mut ws_slot: Option<Entity<SerialWorkspace>> = None;
    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(960.), px(600.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let ws = cx.new(|cx| SerialWorkspace::with_config(cfg, false, window, cx));
                    ws_slot = Some(ws.clone());
                    cx.new(|cx| Root::new(ws, window, cx))
                },
            )
        })
        .unwrap();

    let ws = ws_slot.expect("workspace entity");
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();

    // 1. Open virtual loopback port via gpui-component primary Button
    let open_btn = vcx.debug_bounds("btn-open-close").unwrap();
    vcx.simulate_click(open_btn.center(), Modifiers::none());
    for _ in 0..30 {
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

    // 2. Switch encoding to GBK and test Direct Send Mode with GBK Chinese text!
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_encoding(CharEncoding::Gbk, cx);
        w.set_tx_text("串口测试", window, cx);
        w.transmit_composer_payload(cx);
    });

    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.log_buffer.rx_frames >= 1) {
            break;
        }
    }

    ws.read_with(&vcx, |w, _| {
        // Verify raw wire bytes are genuine 8-byte GBK + CRLF (B4 AE BF DA B2 E2 CA D4 0D 0A), NOT 12-byte UTF-8!
        let rx_entry = w
            .log_buffer
            .entries()
            .iter()
            .find(|e| e.kind == gpui_serial::framing::EntryKind::Rx)
            .expect("expected GBK RX entry");
        assert_eq!(
            rx_entry.bytes,
            vec![0xB4, 0xAE, 0xBF, 0xDA, 0xB2, 0xE2, 0xCA, 0xD4, b'\r', b'\n']
        );
        let exported = w.log_buffer.export_text_encoded(
            DisplayMode::Ascii,
            CharEncoding::Gbk,
            false,
            true,
            false,
        );
        assert!(exported.contains("RX: 串口测试"));
    });

    // 3. Switch to Interactive Terminal Mode via pixel click on gpui-component Segmented TabBar `[终端]`!
    let term_tab = vcx.debug_bounds("mode-terminal").unwrap();
    vcx.simulate_click(term_tab.center(), Modifiers::none());
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.work_mode),
        WorkMode::Terminal
    );

    // Clear screen, then type live into TerminalInputCapture ("AT" + Enter)
    ws.update_in(&mut vcx, |w, window, cx| {
        w.clear_terminal(cx);
        w.terminal_capture.update(cx, |cap, cx| {
            cap.replace_text_in_range(None, "AT", window, cx);
        });
    });
    vcx.run_until_parked();
    vcx.dispatch_action(TermEnter);

    for _ in 0..40 {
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
        "Interactive Terminal Mode should receive 'OK' after live typing 'AT' + Enter"
    );

    // 4. Test Periodic Auto-Send (定时发送) at 25 ms interval
    ws.update_in(&mut vcx, |w, window, cx| {
        w.set_work_mode(WorkMode::Direct, window, cx);
        w.clear_terminal(cx);
        w.set_tx_text("PING", window, cx);
        w.set_periodic_ms_text("25", window, cx);
        w.toggle_periodic_send(cx);
        assert!(w.periodic_active);
    });

    for _ in 0..10 {
        vcx.executor().advance_clock(Duration::from_millis(30));
        std::thread::sleep(Duration::from_millis(15));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.log_buffer.len() >= 4) {
            break;
        }
    }
    assert!(
        ws.read_with(&vcx, |w, _| w.log_buffer.len() >= 4),
        "Periodic Auto-Send timer should transmit and receive multiple frames automatically"
    );

    // Stop periodic timer
    ws.update_in(&mut vcx, |w, _, cx| {
        w.toggle_periodic_send(cx);
        assert!(!w.periodic_active);
    });

    // 5. Save Log (保存日志) verification
    let temp_dir = tempfile::tempdir().unwrap();
    let export_file = temp_dir.path().join("gpui-component-session.log");
    let export_clone = export_file.clone();

    ws.update_in(&mut vcx, |w, _, cx| {
        w.prompt_save_log(false, cx);
    });
    vcx.simulate_new_path_selection(move |_| Some(export_clone));

    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if export_file.exists() {
            break;
        }
    }
    let saved = std::fs::read_to_string(&export_file).expect("saved log file");
    assert!(saved.contains("TX: PING"));
    assert!(saved.contains("RX: PONG"));

    // 6. Theme & Clear keyboard action dispatch + clean disconnect
    ws.update_in(&mut vcx, |w, window, _| {
        window.focus(&w.focus_handle);
    });
    vcx.dispatch_action(ToggleThemeMode);
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Dark);
    vcx.update(|_, cx| assert!(cx.theme().is_dark()));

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
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        gpui::div()
            .size_full()
            .child(Input::new(&self.state).xsmall())
    }
}

#[gpui::test]
fn gpui_component_input_utf8_utf16_ime_and_long_line_torture_test(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);

    let mut state_slot: Option<Entity<InputState>> = None;
    let window = cx
        .update(|cx| {
            cx.open_window(WindowOptions::default(), |window, cx| {
                let state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("Type...")
                        .default_value("A🙂€Z")
                });
                state_slot = Some(state.clone());
                let harness = cx.new(|_| InputHarness { state });
                cx.new(|cx| Root::new(harness, window, cx))
            })
        })
        .unwrap();

    let state = state_slot.unwrap();
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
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
    use gpui_serial::config::SerialConfig;
    use gpui_serial::serial::{IoCommand, IoEvent, SerialSession};
    use serialport::SerialPort;
    use std::io::{Read, Write};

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
