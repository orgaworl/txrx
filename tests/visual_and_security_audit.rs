//! Multi-layer visual geometry, UI interaction, concurrency, and security/edge-case test suite.

use chrono::Local;
use gpui::{
    Bounds, EntityInputHandler, Focusable, Modifiers, Pixels, TestAppContext, VisualTestContext,
    WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use gpui_serial::app::{
    ActiveMenu, ClearTerminal, ConnectionState, SerialWorkspace, ToggleThemeMode,
    bind_workspace_keys,
};
use gpui_serial::config::{ThemeMode, WorkspaceConfig};
use gpui_serial::framing::{
    DEFAULT_MAX_LOG_ENTRIES, FrameAccumulator, FramingMode, LogBuffer, MAX_TOTAL_BUFFERED_BYTES,
};
use gpui_serial::protocol::{
    ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload, expand_ascii_escapes,
    format_bytes, parse_hex_input,
};
use gpui_serial::serial::VIRTUAL_LOOPBACK_PORT;
use gpui_serial::text_input::{FlatTextInput, bind_text_input_keys};
use gpui_serial::theme::Palette;
use std::time::{Duration, Instant};

fn assert_within_viewport(name: &str, b: Bounds<Pixels>, width: f32, height: f32) {
    assert!(
        b.size.width > px(8.) && b.size.height >= px(18.),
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
async fn visual_layout_never_clips_or_overflows_across_window_sizes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bind_text_input_keys(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();
    cfg.show_quick_panel = true;

    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1180.), px(760.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, cx)),
            )
        })
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();

    let selectors = [
        "pin-dtr",
        "pin-rts",
        "btn-toggle-macros",
        "btn-theme",
        "port-trigger",
        "baud-trigger",
        "btn-open-close",
        "btn-framing-menu",
        "btn-clear-log",
        "btn-crc-menu",
        "btn-send-now",
    ];

    // 1. Default 1180x760 desktop layout with both sidebars visible
    for sel in selectors {
        let bounds = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing painted bounds for '{sel}' at 1180x760"));
        assert_within_viewport(sel, bounds, 1180.0, 760.0);
    }

    // 2. Minimum supported window size 900x560 with both sidebars open (responsive toolbar wrap check!)
    vcx.simulate_resize(size(px(900.), px(560.)));
    vcx.run_until_parked();

    for sel in selectors {
        let bounds = vcx
            .debug_bounds(sel)
            .unwrap_or_else(|| panic!("Missing painted bounds for '{sel}' at 900x560"));
        assert_within_viewport(sel, bounds, 900.0, 560.0);
    }
}

#[gpui::test]
async fn dropdown_popovers_open_close_on_second_click_and_anchor_cleanly(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bind_text_input_keys(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1180.), px(760.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, cx)),
            )
        })
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    let ws = window.root(&mut vcx).unwrap();

    // Click Port trigger -> opens downward right below trigger
    let port_bounds = vcx.debug_bounds("port-trigger").unwrap();
    vcx.simulate_click(port_bounds.center(), Modifiers::none());
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.active_menu),
        ActiveMenu::Port,
        "First click on port trigger should open Port menu"
    );

    let menu_bounds = vcx
        .debug_bounds("menu-overlay")
        .expect("Port menu overlay should paint");
    assert_within_viewport("port-menu-overlay", menu_bounds, 1180.0, 760.0);
    assert!(
        menu_bounds.top() >= port_bounds.bottom(),
        "Downward menu should open below trigger ({menu_bounds:?} vs {port_bounds:?})"
    );

    // Click Port trigger a SECOND time -> must close cleanly without re-opening bounce!
    vcx.simulate_click(port_bounds.center(), Modifiers::none());
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.active_menu),
        ActiveMenu::None,
        "Second click on open trigger must close menu without bounce"
    );

    // Click bottom CRC trigger -> opens UPWARD above TX toolbar without covering TX input!
    let crc_bounds = vcx.debug_bounds("btn-crc-menu").unwrap();
    vcx.simulate_click(crc_bounds.center(), Modifiers::none());
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.active_menu),
        ActiveMenu::Checksum
    );
    let crc_menu_bounds = vcx
        .debug_bounds("menu-overlay")
        .expect("CRC menu overlay should paint");
    assert_within_viewport("crc-menu-overlay", crc_menu_bounds, 1180.0, 760.0);
    assert!(
        crc_menu_bounds.bottom() <= crc_bounds.top() + px(1.0),
        "Bottom-bar CRC menu should anchor upward above trigger ({crc_menu_bounds:?} vs {crc_bounds:?})"
    );

    // Outside click dismisses menu
    vcx.simulate_click(point(px(550.), px(250.)), Modifiers::none());
    assert_eq!(ws.read_with(&vcx, |w, _| w.active_menu), ActiveMenu::None);
}

#[gpui::test]
async fn end_to_end_virtual_serial_workflow_tx_rx_pause_filter_macros_and_theme(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        bind_text_input_keys(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1180.), px(760.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, cx)),
            )
        })
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    let ws = window.root(&mut vcx).unwrap();

    // 1. Click Open Port button
    let open_btn = vcx.debug_bounds("btn-open-close").unwrap();
    vcx.simulate_click(open_btn.center(), Modifiers::none());

    // Allow background OS worker thread to emit Connected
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

    // 2. Toggle RTS pin via mouse click
    let rts_btn = vcx.debug_bounds("pin-rts").unwrap();
    assert!(!ws.read_with(&vcx, |w, _| w.rts_level));
    vcx.simulate_click(rts_btn.center(), Modifiers::none());
    assert!(ws.read_with(&vcx, |w, _| w.rts_level));

    // 3. Transmit ASCII "AT+GMR" command and verify virtual UART response
    ws.update_in(&mut vcx, |w, _, cx| {
        w.tx_input.update(cx, |i, cx| i.set_text("AT+GMR", cx));
        w.transmit_composer_payload(cx);
    });

    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.log_buffer.rx_frames >= 2) {
            break;
        }
    }

    ws.read_with(&vcx, |w, _| {
        assert_eq!(w.log_buffer.tx_frames, 1);
        assert!(w.log_buffer.rx_frames >= 2);
        let exported = w
            .log_buffer
            .export_text(DisplayMode::Ascii, false, true, false);
        assert!(exported.contains("TX: AT+GMR"));
        assert!(exported.contains("RX: GPUI-SERIAL VIRTUAL UART v0.1.0"));
        assert!(exported.contains("RX: OK"));
        assert_eq!(
            w.config.tx_history.first().map(String::as_str),
            Some("AT+GMR")
        );
    });

    // 4. Test Pause freezing display while wire counters still advance accurately
    let rows_before_pause = ws.read_with(&vcx, |w, _| w.display_rows.len());
    let rx_bytes_before = ws.read_with(&vcx, |w, _| w.log_buffer.rx_bytes);

    ws.update_in(&mut vcx, |w, _, cx| {
        w.toggle_pause(cx);
        w.tx_input.update(cx, |i, cx| i.set_text("PING", cx));
        w.transmit_composer_payload(cx);
    });

    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.log_buffer.rx_bytes > rx_bytes_before) {
            break;
        }
    }

    let rx_bytes_during_pause = ws.read_with(&vcx, |w, _| {
        assert_eq!(
            w.display_rows.len(),
            rows_before_pause,
            "Display rows must stay frozen while Paused"
        );
        assert!(!w.paused_queue.is_empty());
        w.log_buffer.rx_bytes
    });
    assert!(rx_bytes_during_pause > rx_bytes_before);

    // Unpause -> flushes queued entries WITHOUT double-counting rx_bytes!
    ws.update_in(&mut vcx, |w, _, cx| w.toggle_pause(cx));
    ws.read_with(&vcx, |w, _| {
        assert_eq!(
            w.log_buffer.rx_bytes, rx_bytes_during_pause,
            "Unpausing must not double-count wire bytes"
        );
        assert!(w.display_rows.len() > rows_before_pause);
    });

    // 5. Verify multi-step TX History Up -> Up -> Down recall (AT+GMR then PING were sent)
    ws.update_in(&mut vcx, |w, window, cx| {
        window.focus(&w.tx_input.focus_handle(cx));
    });
    vcx.simulate_keystrokes("up");
    assert_eq!(
        ws.read_with(&vcx, |w, cx| w.tx_input.read(cx).text().to_string()),
        "PING",
        "First Up arrow should recall most recent payload 'PING'"
    );
    vcx.simulate_keystrokes("up");
    assert_eq!(
        ws.read_with(&vcx, |w, cx| w.tx_input.read(cx).text().to_string()),
        "AT+GMR",
        "Second Up arrow should recall older payload 'AT+GMR'"
    );
    vcx.simulate_keystrokes("down");
    assert_eq!(
        ws.read_with(&vcx, |w, cx| w.tx_input.read(cx).text().to_string()),
        "PING",
        "Down arrow should step forward to 'PING'"
    );

    // 6. Execute Modbus HEX + CRC-16 Quick Command macro (index 3)
    ws.update_in(&mut vcx, |w, _, cx| {
        w.execute_quick_command(3, cx);
    });
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| {
            w.log_buffer
                .entries()
                .iter()
                .any(|e| e.bytes == [0x01, 0x03, 0x00, 0x00, 0x00, 0x02, 0xC4, 0x0B])
        }) {
            break;
        }
    }

    // 7. Test search filter + Frame Inspector selection + Theme toggle + Clear action
    ws.update_in(&mut vcx, |w, _, cx| {
        w.filter_input
            .update(cx, |i, cx| i.set_text_and_emit("01 03", cx));
    });
    vcx.run_until_parked();

    ws.update_in(&mut vcx, |w, window, cx| {
        assert!(!w.display_rows.is_empty());
        let first_id = w.display_rows[0].entry_id;
        w.selected_entry_id = Some(first_id);
        window.focus(&w.focus_handle);
        cx.notify();
    });
    vcx.run_until_parked();

    vcx.dispatch_action(ToggleThemeMode);
    assert_eq!(ws.read_with(&vcx, |w, _| w.config.theme), ThemeMode::Light);

    vcx.dispatch_action(ClearTerminal);
    ws.read_with(&vcx, |w, _| {
        assert!(w.log_buffer.is_empty());
        assert!(w.display_rows.is_empty());
        assert_eq!(w.selected_entry_id, None);
    });

    ws.update_in(&mut vcx, |w, _, cx| {
        w.disconnect_port(cx);
    });

    assert_eq!(
        ws.read_with(&vcx, |w, _| w.connection.clone()),
        ConnectionState::Disconnected
    );
}

#[gpui::test]
fn text_input_utf8_utf16_ime_and_long_line_torture_test(cx: &mut TestAppContext) {
    cx.update(bind_text_input_keys);
    let palette = Palette::dark();

    let (view, vcx) =
        cx.add_window_view(|_, cx| FlatTextInput::new(cx, "Type...", "A🙂€Z", true, palette));

    vcx.run_until_parked();

    view.update_in(vcx, |input, window, cx| {
        // Test IME composition across multi-byte UTF-8 / UTF-16 surrogate pairs ("🙂" = 2 UTF-16 code units, 4 UTF-8 bytes)
        input.replace_and_mark_text_in_range(Some(1..3), "é🚀", Some(1..3), window, cx);
        assert_eq!(input.text(), "Aé🚀€Z");

        // Commit composition
        input.replace_text_in_range(None, "Ω", window, cx);
        assert_eq!(input.text(), "AΩ€Z");

        // Out-of-bounds UTF-16 range query must clamp safely without panicking
        let mut adjusted = None;
        let slice = input.text_for_range(0..99_999, &mut adjusted, window, cx);
        assert_eq!(slice.as_deref(), Some("AΩ€Z"));

        // Newline injection via replace_text_in_range is sanitized to spaces
        input.replace_text_in_range(Some(0..99), "AT+CMD\r\nAT+INJECT\n", window, cx);
        assert_eq!(input.text(), "AT+CMD  AT+INJECT ");

        // Very long 25,000-char line renders and auto-scrolls horizontally without panic
        input.set_text("F".repeat(25_000), cx);
    });

    vcx.run_until_parked();
    assert_eq!(view.read_with(vcx, |i, _| i.text().len()), 25_000);
}

#[test]
fn memory_cap_and_malformed_input_fuzz_stress_test() {
    // 1. Feed 25,000 noisy binary frames (>25 MiB total) to ensure strict memory bounds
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
    assert!(
        retained_bytes <= MAX_TOTAL_BUFFERED_BYTES,
        "Retained bytes {retained_bytes} exceeded safety cap {MAX_TOTAL_BUFFERED_BYTES}"
    );

    // Format arbitrary invalid UTF-8 bytes in all 3 modes without panic
    if let Some(sample) = buf.entries().back() {
        for mode in DisplayMode::ALL {
            let _ = format_bytes(&sample.bytes, mode, false);
            let _ = format_bytes(&sample.bytes, mode, true);
        }
    }

    // 2. Adversarial hex & escape parser fuzzing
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
        for algo in ChecksumAlgo::ALL {
            let _ = build_tx_payload(case, TxMode::Hex, LineEnding::CrLf, algo, false);
            let _ = build_tx_payload(case, TxMode::Ascii, LineEnding::CrLf, algo, true);
        }
    }

    // 3. Adversarial WorkspaceConfig sanitization
    let corrupt_json = r#"{
        "serial": { "baud_rate": 0 },
        "periodic_interval_ms": 0,
        "file_chunk_size": 0,
        "file_chunk_delay_ms": 99999999
    }"#;
    let mut cfg: WorkspaceConfig = serde_json::from_str(corrupt_json).unwrap();
    cfg.sanitize();
    assert_eq!(cfg.serial.baud_rate, 115_200);
    assert!(cfg.periodic_interval_ms >= 10);
    assert!(cfg.file_chunk_size >= 16);
    assert!(cfg.file_chunk_delay_ms <= 5_000);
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

    // 1. Master -> Slave RX stream (fragmented across 2 writes)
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

    // 2. Slave -> Master chunked file transfer (1000 bytes in 128-byte chunks)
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

    // Confirm FileDone event arrives cleanly
    let mut saw_file_done = false;
    for _ in 0..30 {
        if let Ok(IoEvent::FileDone {
            file_name,
            total_bytes,
            cancelled,
        }) = event_rx.recv_blocking()
        {
            assert_eq!(file_name, "firmware.bin");
            assert_eq!(total_bytes, 1000);
            assert!(!cancelled);
            saw_file_done = true;
            break;
        }
    }
    assert!(
        saw_file_done,
        "Expected FileDone event after chunked stream"
    );

    session.close();
}

#[gpui::test]
async fn validation_guards_macro_editor_and_log_export_audit(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        bind_text_input_keys(cx);
        bind_workspace_keys(cx);
    });

    let mut cfg = WorkspaceConfig::default();
    cfg.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();

    let window = cx
        .update(|cx| {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1180.), px(760.)));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| SerialWorkspace::with_config(cfg, false, cx)),
            )
        })
        .unwrap();

    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    let ws = window.root(&mut vcx).unwrap();

    // 1. Reject invalid baud rate gracefully without opening port or crashing
    ws.update_in(&mut vcx, |w, _, cx| {
        w.baud_input
            .update(cx, |i, cx| i.set_text("not_a_number", cx));
        w.connect_port(cx);
        assert_eq!(w.connection, ConnectionState::Disconnected);
        assert!(w.status_is_error);

        // Restore valid custom baud rate (250000 bps for DMX512 / 3D printer)
        w.baud_input.update(cx, |i, cx| i.set_text("250000", cx));
        w.connect_port(cx);
    });

    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        vcx.run_until_parked();
        if ws.read_with(&vcx, |w, _| w.connection == ConnectionState::Connected) {
            break;
        }
    }
    assert_eq!(
        ws.read_with(&vcx, |w, _| w.config.serial.baud_rate),
        250_000
    );

    // 2. Reject invalid odd-nibble HEX payload safely and prevent Auto-Send start on bad HEX
    ws.update_in(&mut vcx, |w, _, cx| {
        w.config.tx_mode = TxMode::Hex;
        w.tx_input.update(cx, |i, cx| i.set_text("AA 5", cx));
        w.transmit_composer_payload(cx);
        assert!(w.status_is_error);
        w.toggle_periodic_send(cx);
        assert!(!w.periodic_active, "Auto-Send must refuse invalid HEX");
    });

    // 3. Export formatted log via simulated native Save dialog
    let temp_dir = tempfile::tempdir().unwrap();
    let export_file = temp_dir.path().join("exported-session.log");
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
    let saved_content = std::fs::read_to_string(&export_file).expect("exported log file");
    assert!(saved_content.contains("Connected to loopback://virtual (250000 8N1)"));

    ws.update_in(&mut vcx, |w, _, cx| w.disconnect_port(cx));
}
