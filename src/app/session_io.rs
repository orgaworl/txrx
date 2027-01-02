//! Serial port lifecycle, async I/O event ingestion, auto-reconnect, modem pins, file streaming, and log export.

use super::{
    ConnectionState, FileTransferStatus, MAX_PAUSED_QUEUE, MAX_SEND_FILE_BYTES, SerialWorkspace,
    WRAP_COLUMN_WIDTH,
};
use crate::config::{ThemeMode, ThemePalette, WorkMode};
use crate::framing::{EntryKind, LogEntry};
use crate::i18n::{I18n, UiLang};
use crate::protocol::{
    CharEncoding, TxMode, build_tx_payload_encoded, encode_text_with_encoding, format_hex_upper,
};
use crate::serial::{IoCommand, IoEvent, ModemLines, SerialSession, discover_ports};
use crate::terminal::ByteOrigin;
use crate::theme::{apply_ui_scale, resolve_is_dark, sync_component_theme_and_locale};
use crate::ui_widgets::build_display_rows_encoded;
use gpui_kit::{
    AppContext, ClipboardItem, Context, Focusable, PathPromptOptions, ScrollStrategy, Window,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

impl SerialWorkspace {
    pub fn i18n(&self) -> I18n {
        I18n::new(self.config.lang)
    }

    pub(super) fn tx_placeholder_for(mode: TxMode, t: I18n) -> &'static str {
        match mode {
            TxMode::Ascii => t.tx_ascii_placeholder(),
            TxMode::Hex => t.tx_hex_placeholder(),
        }
    }

    pub(super) fn persist_config(&self) {
        if self.persist_enabled {
            let _ = self.config.save();
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    pub fn set_port_name(
        &mut self,
        name: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = name.into();
        self.config.serial.port_name = name.clone();
        self.port_input
            .update(cx, |i, cx| i.set_value(name, window, cx));
        self.persist_config();
        cx.notify();
    }

    pub fn set_baud_rate(&mut self, rate: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.config.serial.baud_rate = rate;
        self.baud_invalid = false;
        self.baud_input
            .update(cx, |i, cx| i.set_value(rate.to_string(), window, cx));
        self.persist_config();
        cx.notify();
    }

    pub fn set_tx_text(
        &mut self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.suppress_tx_change = true;
        self.tx_input
            .update(cx, |i, cx| i.set_value(text.clone(), window, cx));
        self.suppress_tx_change = false;
        self.sync_tx_validation_state(&text);
        cx.notify();
    }

    pub fn set_periodic_ms_text(
        &mut self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.periodic_input
            .update(cx, |i, cx| i.set_value(text, window, cx));
        cx.notify();
    }

    pub(super) fn sync_tx_validation_state(&mut self, raw: &str) {
        if raw.is_empty() {
            self.tx_invalid = false;
            self.tx_error_message = None;
            return;
        }
        match build_tx_payload_encoded(
            raw,
            self.config.tx_mode,
            self.config.encoding,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            Ok(_) => {
                self.tx_invalid = false;
                self.tx_error_message = None;
            }
            Err(err) => {
                self.tx_invalid = true;
                self.tx_error_message = Some(err.to_string());
            }
        }
    }

    pub fn sync_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.palette,
            self.config.lang,
            Some(window),
            cx,
        );
        cx.notify();
    }

    pub fn set_terminal_font_size(&mut self, size: u8, cx: &mut Context<Self>) {
        let clamped = size.clamp(10, 18);
        if self.config.terminal_font_size != clamped {
            self.config.terminal_font_size = clamped;
            self.persist_config();
            cx.notify();
        }
    }

    pub fn set_ui_scale_percent(
        &mut self,
        scale_percent: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = scale_percent.clamp(80, 150);
        if self.config.ui_scale_percent != clamped {
            self.config.ui_scale_percent = clamped;
            apply_ui_scale(clamped, Some(window), cx);
            self.persist_config();
            cx.notify();
        }
    }

    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let currently_dark = resolve_is_dark(self.config.theme, window.appearance());
        self.set_theme_mode(ThemeMode::toggle_from_dark(currently_dark), window, cx);
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme = mode;
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.palette,
            self.config.lang,
            Some(window),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn set_theme_palette(
        &mut self,
        palette: ThemePalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.palette = palette;
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.palette,
            self.config.lang,
            Some(window),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_language(self.config.lang.toggle(), window, cx);
    }

    pub fn set_language(&mut self, lang: UiLang, window: &mut Window, cx: &mut Context<Self>) {
        self.config.lang = lang;
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.palette,
            self.config.lang,
            Some(window),
            cx,
        );
        let t = self.i18n();
        let tx_ph = Self::tx_placeholder_for(self.config.tx_mode, t);
        self.port_input.update(cx, |i, cx| {
            i.set_placeholder(t.port_placeholder(), window, cx)
        });
        self.baud_input.update(cx, |i, cx| {
            i.set_placeholder(t.baud_placeholder(), window, cx)
        });
        self.filter_input.update(cx, |i, cx| {
            i.set_placeholder(t.filter_placeholder(), window, cx)
        });
        self.search_input.update(cx, |i, cx| {
            i.set_placeholder(t.search_placeholder(), window, cx)
        });
        self.tx_input
            .update(cx, |i, cx| i.set_placeholder(tx_ph, window, cx));
        self.quick_name_input.update(cx, |i, cx| {
            i.set_placeholder(t.preset_name_placeholder(), window, cx)
        });
        self.quick_payload_input.update(cx, |i, cx| {
            i.set_placeholder(t.preset_payload_placeholder(), window, cx)
        });
        self.preset_search_input.update(cx, |i, cx| {
            i.set_placeholder(t.preset_search_placeholder(), window, cx)
        });
        self.persist_config();
        cx.notify();
    }

    pub fn set_work_mode(&mut self, mode: WorkMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.work_mode != mode {
            self.config.work_mode = mode;
            self.persist_config();
        }
        if mode == WorkMode::Terminal {
            self.focus_terminal(window, cx);
        } else {
            self.tx_input.update(cx, |i, cx| i.focus(window, cx));
        }
        cx.notify();
    }

    pub fn focus_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.terminal_capture.focus_handle(cx);
        window.focus(&handle, cx);
        self.terminal_capture.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn set_encoding(&mut self, encoding: CharEncoding, cx: &mut Context<Self>) {
        self.config.encoding = encoding;
        self.display_dirty = true;
        self.rebuild_display_rows_if_needed();
        let raw_tx = self.tx_input.read(cx).value().to_string();
        self.sync_tx_validation_state(&raw_tx);
        self.persist_config();
        cx.notify();
    }

    pub fn send_terminal_live_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.connection.is_open() {
            let msg = self.i18n().port_closed_hint().to_string();
            self.set_status(msg, true);
            cx.notify();
            return;
        }
        match encode_text_with_encoding(text, self.config.encoding) {
            Ok(bytes) if !bytes.is_empty() => {
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                }
            }
            Ok(_) => {}
            Err(err) => {
                self.set_status(format!("{err}"), true);
                cx.notify();
            }
        }
    }

    pub fn send_terminal_raw_bytes(&mut self, raw: &[u8], cx: &mut Context<Self>) {
        if raw.is_empty() {
            return;
        }
        if !self.connection.is_open() {
            let msg = self.i18n().port_closed_hint().to_string();
            self.set_status(msg, true);
            cx.notify();
            return;
        }
        if let Some(session) = &self.session {
            session.send_command(IoCommand::Write {
                bytes: raw.to_vec(),
                note: None,
            });
        }
        cx.notify();
    }

    pub fn refresh_ports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ports = discover_ports();
        let hw_count = self.ports.iter().filter(|p| !p.is_virtual).count();
        if !self.connection.is_busy()
            && !self
                .ports
                .iter()
                .any(|p| p.name == self.config.serial.port_name)
            && let Some(first) = self.ports.first()
        {
            let name = first.name.clone();
            self.set_port_name(name, window, cx);
        }
        self.set_status(format!("Ports: {hw_count} (+1 virtual)"), false);
        cx.notify();
    }

    pub fn toggle_connection(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_busy() {
            self.disconnect_port(cx);
        } else {
            self.connect_port(cx);
        }
    }

    pub fn connect_port(&mut self, cx: &mut Context<Self>) {
        let baud_txt = self.baud_input.read(cx).value().trim().to_string();
        match baud_txt.parse::<u32>() {
            Ok(rate) if (50..=20_000_000).contains(&rate) => {
                self.config.serial.baud_rate = rate;
                self.baud_invalid = false;
            }
            _ => {
                self.baud_invalid = true;
                self.set_status(
                    format!("Invalid baud rate '{baud_txt}' (50..20000000)"),
                    true,
                );
                cx.notify();
                return;
            }
        }

        let port_txt = self.port_input.read(cx).value().trim().to_string();
        if !port_txt.is_empty() {
            self.config.serial.port_name = port_txt;
        }
        if self.config.serial.port_name.trim().is_empty() {
            self.set_status("No serial port selected.", true);
            cx.notify();
            return;
        }

        self._reconnect_task = None;
        self._io_task = None;
        if let Some(mut old) = self.session.take() {
            old.close();
        }

        self.connection = ConnectionState::Connecting;
        self.persist_config();

        let serial_cfg = self.config.serial.clone();
        let (session, event_rx) = SerialSession::spawn(serial_cfg);
        self.session = Some(session);

        self._io_task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = event_rx.recv().await {
                let alive = this
                    .update(cx, |ws, cx| {
                        ws.handle_io_event(event, cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));

        cx.notify();
    }

    pub fn disconnect_port(&mut self, cx: &mut Context<Self>) {
        self._reconnect_task = None;
        self.stop_periodic_send();
        self.stop_all_preset_timers();
        self.file_transfer = None;
        self._io_task = None;
        if let Some(mut session) = self.session.take() {
            session.close();
        }
        self.flush_pending_rx_now();
        let was_connected = self.connection.is_open();
        self.connection = ConnectionState::Disconnected;
        self.modem_lines = ModemLines::default();
        if was_connected {
            let log_msg = format!("Closed {}", self.config.serial.port_name);
            self.record_system_entry(log_msg);
            self.set_status(self.i18n().status_closed(), false);
        } else {
            self.set_status(self.i18n().status_closed(), false);
        }
        cx.notify();
    }

    pub(super) fn handle_io_event(&mut self, event: IoEvent, cx: &mut Context<Self>) {
        match event {
            IoEvent::Connected {
                port_name,
                dtr,
                rts,
            } => {
                self._reconnect_task = None;
                self.connection = ConnectionState::Connected;
                self.dtr_level = dtr;
                self.rts_level = rts;
                if self.config.work_mode == WorkMode::Terminal {
                    self.pending_focus_terminal = true;
                }
                let log_msg = format!(
                    "Connected to {} ({})",
                    port_name,
                    self.config.serial.summary_badge()
                );
                self.record_system_entry(log_msg);
                let short_status = format!(
                    "{} · {}",
                    self.i18n().status_connected(),
                    self.config.serial.summary_badge()
                );
                self.set_status(short_status, false);
            }
            IoEvent::OpenFailed { port_name, error } => {
                self.session = None;
                self._io_task = None;
                self.stop_periodic_send();
                self.stop_all_preset_timers();
                self.connection = ConnectionState::Disconnected;
                self.record_system_entry(error.clone());
                self.set_status(format!("{port_name}: {error}"), true);
            }
            IoEvent::Rx { bytes, timestamp } => {
                self.rx_event_seq = self.rx_event_seq.wrapping_add(1);
                if self.paused {
                    self.buffer_paused_terminal_chunk(ByteOrigin::Rx, &bytes);
                } else {
                    self.terminal_screen.feed_bytes_with_origin(
                        &bytes,
                        self.config.encoding,
                        ByteOrigin::Rx,
                    );
                    self.scroll_terminal_to_bottom();
                    if self.show_search_bar && !self.search_query.is_empty() {
                        self.recompute_search_matches();
                    }
                }

                let completed = self
                    .accumulator
                    .push_chunk(&bytes, timestamp, Instant::now());
                for (ts, frame_bytes) in completed {
                    self.ingest_entry_kind(EntryKind::Rx, ts, frame_bytes, None);
                }
            }
            IoEvent::Tx {
                bytes,
                timestamp,
                note,
            } => {
                if self.config.terminal_local_echo && !bytes.is_empty() {
                    if self.paused {
                        self.buffer_paused_terminal_chunk(ByteOrigin::Tx, &bytes);
                    } else {
                        self.terminal_screen.feed_bytes_with_origin(
                            &bytes,
                            self.config.encoding,
                            ByteOrigin::Tx,
                        );
                        self.scroll_terminal_to_bottom();
                        if self.show_search_bar && !self.search_query.is_empty() {
                            self.recompute_search_matches();
                        }
                    }
                }
                self.flush_pending_rx_now();
                self.ingest_entry_kind(EntryKind::Tx, timestamp, bytes, note);
            }
            IoEvent::FileProgress {
                file_name,
                sent_bytes,
                total_bytes,
            } => {
                self.file_transfer = Some(FileTransferStatus {
                    file_name,
                    sent_bytes,
                    total_bytes,
                });
            }
            IoEvent::FileDone {
                file_name,
                total_bytes,
                cancelled,
            } => {
                self.file_transfer = None;
                if cancelled {
                    self.set_status(format!("Cancelled '{file_name}' ({total_bytes} B)"), true);
                } else {
                    self.set_status(format!("Sent '{file_name}' ({total_bytes} B)"), false);
                }
            }
            IoEvent::ModemStatus(lines) => {
                self.modem_lines = lines;
            }
            IoEvent::Warning(warn) => {
                self.set_status(warn, true);
            }
            IoEvent::Disconnected {
                port_name,
                reason,
                unexpected,
            } => {
                self.flush_pending_rx_now();
                self.session = None;
                self._io_task = None;
                self.file_transfer = None;
                self.stop_periodic_send();
                self.stop_all_preset_timers();
                self.modem_lines = ModemLines::default();

                if unexpected && self.config.serial.auto_reconnect {
                    let detail = reason.unwrap_or_else(|| "link lost".to_string());
                    let msg = format!("{port_name} lost ({detail}), reconnecting...");
                    self.record_system_entry(msg.clone());
                    self.set_status(msg, true);
                    self.start_auto_reconnect(cx);
                } else {
                    self.connection = ConnectionState::Disconnected;
                    if let Some(reason) = reason {
                        let msg = format!("{port_name}: {reason}");
                        self.record_system_entry(msg.clone());
                        self.set_status(msg, unexpected);
                    }
                }
            }
        }
        cx.notify();
    }

    pub(super) fn start_auto_reconnect(&mut self, cx: &mut Context<Self>) {
        self.connection = ConnectionState::Reconnecting { attempt: 1 };
        let target_port = self.config.serial.port_name.clone();

        self._reconnect_task = Some(cx.spawn(async move |this, cx| {
            let mut attempt = 1u32;
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let should_continue = this
                    .update(cx, |ws, cx| {
                        if !matches!(ws.connection, ConnectionState::Reconnecting { .. }) {
                            return false;
                        }
                        ws.ports = discover_ports();
                        if ws.ports.iter().any(|p| p.name == target_port) {
                            ws.connect_port(cx);
                            return false;
                        }
                        attempt = attempt.saturating_add(1);
                        ws.connection = ConnectionState::Reconnecting { attempt };
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !should_continue {
                    break;
                }
            }
        }));
    }

    pub(super) fn on_periodic_tick(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;

        if let Some((ts, bytes)) = self.accumulator.flush_if_expired(Instant::now()) {
            self.ingest_entry_kind(EntryKind::Rx, ts, bytes, None);
            dirty = true;
        }

        let elapsed = self.last_rate_sample.elapsed().as_secs_f64();
        if elapsed >= 0.5 {
            let rx_delta = self
                .log_buffer
                .rx_bytes
                .saturating_sub(self.last_rx_bytes_sample);
            let tx_delta = self
                .log_buffer
                .tx_bytes
                .saturating_sub(self.last_tx_bytes_sample);
            let new_rx_rate = rx_delta as f64 / elapsed;
            let new_tx_rate = tx_delta as f64 / elapsed;

            if (new_rx_rate - self.rx_rate_bps).abs() > 0.5
                || (new_tx_rate - self.tx_rate_bps).abs() > 0.5
            {
                dirty = true;
            }
            self.rx_rate_bps = new_rx_rate;
            self.tx_rate_bps = new_tx_rate;
            self.last_rx_bytes_sample = self.log_buffer.rx_bytes;
            self.last_tx_bytes_sample = self.log_buffer.tx_bytes;
            self.last_rate_sample = Instant::now();
        }

        if let Some(logger) = &mut self.live_logger {
            let _ = logger.flush();
        }

        if self.window_size_dirty
            && self
                .last_window_resize_at
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(600))
        {
            self.window_size_dirty = false;
            self.last_window_resize_at = None;
            self.persist_config();
        }

        if dirty {
            cx.notify();
        }
    }

    pub(super) fn flush_pending_rx_now(&mut self) {
        if let Some((ts, bytes)) = self.accumulator.flush_all() {
            self.ingest_entry_kind(EntryKind::Rx, ts, bytes, None);
        }
    }

    pub(super) fn record_system_entry(&mut self, message: String) {
        if let Some(logger) = &mut self.live_logger {
            let _ = logger.log_system(&message);
        }
        if self.paused {
            self.enqueue_paused(LogEntry {
                id: 0,
                timestamp: chrono::Local::now(),
                kind: EntryKind::System,
                bytes: Vec::new(),
                note: Some(message),
            });
            return;
        }
        let len_before = self.log_buffer.len();
        self.log_buffer.push_system(message);
        self.after_buffer_push(len_before);
    }

    pub(super) fn ingest_entry_kind(
        &mut self,
        kind: EntryKind,
        timestamp: chrono::DateTime<chrono::Local>,
        bytes: Vec<u8>,
        note: Option<String>,
    ) {
        if let Some(logger) = &mut self.live_logger {
            let _ = logger.log_chunk(kind, &bytes, self.config.display_mode, self.config.encoding);
        }
        if self.paused {
            match kind {
                EntryKind::Rx => self.log_buffer.record_wire_rx(bytes.len()),
                EntryKind::Tx => self.log_buffer.record_wire_tx(bytes.len()),
                EntryKind::System => {}
            }
            self.enqueue_paused(LogEntry {
                id: 0,
                timestamp,
                kind,
                bytes,
                note,
            });
            return;
        }

        let len_before = self.log_buffer.len();
        match kind {
            EntryKind::Rx => {
                self.log_buffer.push_rx(timestamp, bytes);
            }
            EntryKind::Tx => {
                self.log_buffer.push_tx(timestamp, bytes, note);
            }
            EntryKind::System => {
                self.log_buffer
                    .push_system(note.unwrap_or_else(|| String::from("Event")));
            }
        }
        self.after_buffer_push(len_before);
    }

    pub(super) fn enqueue_paused(&mut self, entry: LogEntry) {
        if self.paused_queue.len() >= MAX_PAUSED_QUEUE {
            self.paused_queue.pop_front();
        }
        self.paused_queue.push_back(entry);
    }

    fn buffer_paused_terminal_chunk(&mut self, origin: ByteOrigin, bytes: &[u8]) {
        const MAX_PAUSED_TERMINAL_BYTES: usize = 1024 * 1024;
        let remaining = MAX_PAUSED_TERMINAL_BYTES.saturating_sub(self.paused_terminal_total_bytes);
        if remaining == 0 || bytes.is_empty() {
            return;
        }
        let take = bytes.len().min(remaining);
        self.paused_terminal_total_bytes += take;
        if let Some((last_origin, last_buf)) = self.paused_terminal_chunks.last_mut()
            && *last_origin == origin
        {
            last_buf.extend_from_slice(&bytes[..take]);
        } else {
            self.paused_terminal_chunks
                .push((origin, bytes[..take].to_vec()));
        }
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.paused = !self.paused;
        if !self.paused {
            if !self.paused_terminal_chunks.is_empty() {
                let pending = std::mem::take(&mut self.paused_terminal_chunks);
                self.paused_terminal_total_bytes = 0;
                for (origin, chunk) in pending {
                    self.terminal_screen.feed_bytes_with_origin(
                        &chunk,
                        self.config.encoding,
                        origin,
                    );
                }
                self.scroll_terminal_to_bottom();
            }
            if !self.paused_queue.is_empty() {
                let queued: Vec<LogEntry> = self.paused_queue.drain(..).collect();
                for item in queued {
                    self.log_buffer.push_uncounted(
                        item.kind,
                        item.timestamp,
                        item.bytes,
                        item.note,
                    );
                }
                self.display_dirty = true;
                if self.config.work_mode == WorkMode::Direct {
                    self.rebuild_display_rows_if_needed();
                    if self.config.auto_scroll && !self.display_rows.is_empty() {
                        self.log_scroll
                            .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
                    }
                }
            }
            if self.show_search_bar && !self.search_query.is_empty() {
                self.recompute_search_matches();
            }
        }
        cx.notify();
    }

    pub(super) fn after_buffer_push(&mut self, len_before: usize) {
        // Defer framed display_rows work while the user is in Terminal Mode so high-throughput
        // UART bursts never spend O(N) CPU formatting hidden framed log rows.
        if self.config.work_mode == WorkMode::Terminal {
            self.display_dirty = true;
            return;
        }

        let evicted = self.log_buffer.len() <= len_before;
        if evicted || self.display_dirty {
            self.display_dirty = true;
            self.rebuild_display_rows_if_needed();
        } else if let Some(last) = self.log_buffer.entries().back() {
            let q_lower = self.filter_query.to_lowercase();
            if self.entry_matches_filter_lower(last, &q_lower) {
                let rows = build_display_rows_encoded(
                    last,
                    self.config.display_mode,
                    self.config.encoding,
                    self.config.show_control_tokens,
                    self.config.word_wrap,
                    WRAP_COLUMN_WIDTH,
                );
                self.display_rows.extend(rows);
            }
        }

        if self.show_search_bar && !self.search_query.is_empty() {
            self.recompute_search_matches();
        }
        if self.config.auto_scroll && !self.display_rows.is_empty() {
            self.log_scroll
                .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn entry_matches_filter_lower(&self, entry: &LogEntry, q_lower: &str) -> bool {
        if q_lower.is_empty() {
            return true;
        }
        let body = entry
            .render_body_encoded(
                self.config.display_mode,
                self.config.encoding,
                self.config.show_control_tokens,
            )
            .to_lowercase();
        if body.contains(q_lower) {
            return true;
        }
        format_hex_upper(&entry.bytes)
            .to_lowercase()
            .contains(q_lower)
    }

    pub fn rebuild_display_rows_if_needed(&mut self) {
        if !self.display_dirty {
            return;
        }
        self.display_rows.clear();
        let q_lower = self.filter_query.to_lowercase();
        for entry in self.log_buffer.entries() {
            if self.entry_matches_filter_lower(entry, &q_lower) {
                let rows = build_display_rows_encoded(
                    entry,
                    self.config.display_mode,
                    self.config.encoding,
                    self.config.show_control_tokens,
                    self.config.word_wrap,
                    WRAP_COLUMN_WIDTH,
                );
                self.display_rows.extend(rows);
            }
        }
        self.display_dirty = false;
    }

    pub fn clear_terminal(&mut self, cx: &mut Context<Self>) {
        self.accumulator.flush_all();
        self.log_buffer.clear_entries();
        self.terminal_screen.clear();
        self.paused_queue.clear();
        self.paused_terminal_chunks.clear();
        self.paused_terminal_total_bytes = 0;
        self.display_rows.clear();
        self.display_dirty = false;
        self.selected_entry_id = None;
        self.term_vscroll_px = 0.0;
        self.term_stick_to_bottom = true;
        self.term_tty_hscroll_px = 0.0;
        self.term_hex_hscroll_px = 0.0;
        self.terminal_selection = None;
        self.terminal_selecting = false;
        self.term_context_menu = None;
        self.search_matches.clear();
        self.framed_search_rows.clear();
        self.search_cursor = 0;
        cx.notify();
    }

    pub fn toggle_dtr(&mut self, cx: &mut Context<Self>) {
        self.dtr_level = !self.dtr_level;
        self.config.serial.dtr_on_open = self.dtr_level;
        if let Some(session) = &self.session {
            session.send_command(IoCommand::SetDtr(self.dtr_level));
        }
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_rts(&mut self, cx: &mut Context<Self>) {
        self.rts_level = !self.rts_level;
        self.config.serial.rts_on_open = self.rts_level;
        if let Some(session) = &self.session {
            session.send_command(IoCommand::SetRts(self.rts_level));
        }
        self.persist_config();
        cx.notify();
    }

    pub fn send_break_signal(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &self.session
            && self.connection.is_open()
        {
            session.send_command(IoCommand::SendBreak);
            self.set_status("BREAK (50 ms)", false);
        } else {
            self.set_status("Port closed.", true);
        }
        cx.notify();
    }

    pub fn prompt_and_send_file(&mut self, cx: &mut Context<Self>) {
        if !self.connection.is_open() {
            self.set_status("Open port first.", true);
            cx.notify();
            return;
        }

        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Send File".into()),
        });

        let chunk_size = self.config.file_chunk_size;
        let chunk_delay_ms = self.config.file_chunk_delay_ms;

        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            let read_res = cx
                .background_spawn(async move {
                    let meta = std::fs::metadata(&path)?;
                    if meta.len() > MAX_SEND_FILE_BYTES {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "Exceeds 32 MiB limit",
                        ));
                    }
                    let data = std::fs::read(&path)?;
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "file.bin".to_string());
                    Ok((name, data))
                })
                .await;

            let _ = this.update(cx, |ws, cx| {
                match read_res {
                    Ok((file_name, data)) => {
                        if let Some(session) = &ws.session {
                            let len = data.len();
                            session.send_command(IoCommand::SendFile {
                                file_name: file_name.clone(),
                                data,
                                chunk_size,
                                chunk_delay_ms,
                            });
                            ws.set_status(format!("Sending '{file_name}' ({len} B)..."), false);
                        }
                    }
                    Err(err) => {
                        ws.set_status(format!("File error: {err}"), true);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_file_transfer(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            session.send_command(IoCommand::CancelFile);
        }
        self.file_transfer = None;
        cx.notify();
    }

    pub fn prompt_save_log(&mut self, raw_binary: bool, cx: &mut Context<Self>) {
        let is_empty = if self.config.work_mode == WorkMode::Terminal && !raw_binary {
            self.terminal_screen.is_empty() && self.log_buffer.is_empty()
        } else {
            self.log_buffer.is_empty()
        };
        if is_empty {
            self.set_status(self.i18n().status_log_empty(), true);
            cx.notify();
            return;
        }

        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = if raw_binary {
            "serial-rx.bin"
        } else {
            "serial-capture.log"
        };

        let payload_bytes = if raw_binary {
            self.log_buffer.export_raw_rx()
        } else if self.config.work_mode == WorkMode::Terminal && !self.terminal_screen.is_empty() {
            self.terminal_screen.export_all_text().into_bytes()
        } else {
            self.log_buffer
                .export_text_encoded(
                    self.config.display_mode,
                    self.config.encoding,
                    self.config.show_timestamps,
                    self.config.show_direction,
                    self.config.show_control_tokens,
                )
                .into_bytes()
        };

        let rx = cx.prompt_for_new_path(&dir, Some(suggested));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let len = payload_bytes.len();
            let dest_clone = dest.clone();
            let res = cx
                .background_spawn(async move { std::fs::write(&dest_clone, payload_bytes) })
                .await;
            let _ = this.update(cx, |ws, cx| {
                match res {
                    Ok(()) => ws.set_status(format!("Saved {len} B -> {}", dest.display()), false),
                    Err(err) => ws.set_status(format!("Save failed: {err}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn is_live_logging(&self) -> bool {
        self.live_logger.is_some()
    }

    pub fn live_log_bytes(&self) -> u64 {
        self.live_logger
            .as_ref()
            .map_or(0, |l| l.total_bytes_written())
    }

    pub fn start_live_log(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match crate::logger::SessionLogger::open(path.to_path_buf()) {
            Ok(logger) => {
                self.live_logger = Some(logger);
                self.set_status(format!("Live log -> {}", path.display()), false);
            }
            Err(err) => {
                self.set_status(format!("Live log open failed: {err}"), true);
            }
        }
        cx.notify();
    }

    pub fn stop_live_log(&mut self, cx: &mut Context<Self>) {
        if let Some(mut logger) = self.live_logger.take() {
            let _ = logger.flush();
            let total = logger.total_bytes_written();
            let path = logger.active_path().display().to_string();
            self.set_status(format!("Live log stopped ({total} B -> {path})"), false);
            cx.notify();
        }
    }

    pub fn prompt_toggle_live_log(&mut self, cx: &mut Context<Self>) {
        if self.live_logger.is_some() {
            self.stop_live_log(cx);
            return;
        }
        let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let suggested = format!(
            "txrx-live-{}.log",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dest))) = rx.await else {
                return;
            };
            let _ = this.update(cx, |ws, cx| {
                ws.start_live_log(&dest, cx);
            });
        })
        .detach();
    }

    pub fn check_for_updates(&mut self, silent: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_status,
            crate::updater::UpdateStatus::Checking
                | crate::updater::UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        if !silent {
            self.update_status = crate::updater::UpdateStatus::Checking;
            cx.notify();
        }
        let current = env!("CARGO_PKG_VERSION").to_string();
        self._update_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(
                    async move { crate::updater::check_for_updates_blocking(&current) },
                )
                .await;
            let _ = this.update(cx, |ws, cx| {
                match result {
                    Ok(Some(info)) => {
                        ws.update_status = crate::updater::UpdateStatus::Available(info);
                    }
                    Ok(None) => {
                        if !silent || ws.update_status == crate::updater::UpdateStatus::Checking {
                            ws.update_status = crate::updater::UpdateStatus::UpToDate;
                        }
                    }
                    Err(err) => {
                        if !silent {
                            ws.update_status = crate::updater::UpdateStatus::Error(err);
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn install_available_update(&mut self, cx: &mut Context<Self>) {
        let info = match &self.update_status {
            crate::updater::UpdateStatus::Available(info) => info.clone(),
            _ => return,
        };
        if info.binary_download_url.is_none() {
            let url = info
                .installer_download_url
                .as_deref()
                .unwrap_or(&info.html_url);
            crate::updater::open_url_in_browser(url);
            return;
        }
        let tag = info.tag_name.clone();
        self.update_status = crate::updater::UpdateStatus::Downloading { tag: tag.clone() };
        cx.notify();

        self._update_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(
                    async move { crate::updater::download_and_replace_blocking(&info) },
                )
                .await;
            let _ = this.update(cx, |ws, cx| {
                match result {
                    Ok(target_path) => {
                        ws.update_status = crate::updater::UpdateStatus::ReadyToRestart {
                            tag: tag.clone(),
                            target_path,
                        };
                        ws.set_status(format!("Updated to {tag}. Restart txrx to apply."), false);
                    }
                    Err(err) => {
                        ws.update_status = crate::updater::UpdateStatus::Error(err.clone());
                        ws.set_status(err, true);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn restart_after_update(&mut self, cx: &mut Context<Self>) {
        let target_path = match &self.update_status {
            crate::updater::UpdateStatus::ReadyToRestart { target_path, .. } => target_path.clone(),
            _ => return,
        };
        self.stop_live_log(cx);
        self.disconnect_port(cx);
        match crate::updater::spawn_restarted_executable(&target_path) {
            Ok(()) => cx.quit(),
            Err(err) => {
                self.update_status = crate::updater::UpdateStatus::Error(err.clone());
                self.set_status(err, true);
                cx.notify();
            }
        }
    }

    pub fn copy_all_logs(&mut self, cx: &mut Context<Self>) {
        let text =
            if self.config.work_mode == WorkMode::Terminal && !self.terminal_screen.is_empty() {
                self.terminal_screen.export_all_text()
            } else if !self.log_buffer.is_empty() {
                self.log_buffer.export_text_encoded(
                    self.config.display_mode,
                    self.config.encoding,
                    self.config.show_timestamps,
                    self.config.show_direction,
                    self.config.show_control_tokens,
                )
            } else {
                self.set_status(self.i18n().status_log_empty(), true);
                cx.notify();
                return;
            };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_status(self.i18n().status_copied(), false);
        cx.notify();
    }
}
