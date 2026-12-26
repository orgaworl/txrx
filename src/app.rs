//! Main GPUI application workspace view for `gpui-serial`.

use crate::config::{
    BAUD_RATE_PRESETS, DataBitsSetting, FlowControlSetting, ParitySetting, QuickCommand,
    StopBitsSetting, WorkspaceConfig,
};
use crate::framing::{EntryKind, FrameAccumulator, FramingMode, LogBuffer, LogEntry};
use crate::protocol::{
    ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload, format_ascii_clean,
    format_hex_upper, format_rate,
};
use crate::serial::{
    IoCommand, IoEvent, ModemLines, PortInfoEntry, SerialSession, VIRTUAL_LOOPBACK_PORT,
    discover_ports,
};
use crate::text_input::{FlatTextInput, TextInputEvent, platform_mono_font};
use crate::theme::Palette;
use crate::ui_widgets::{
    ButtonVariant, DisplayRow, build_display_rows_for_entry, flat_button, floating_menu,
    section_title, signal_pill,
};
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyBinding, MouseButton, ParentElement, PathPromptOptions, Render, ScrollStrategy,
    StatefulInteractiveElement, Styled, Subscription, Task, UniformListScrollHandle, Window,
    actions, div, prelude::*, px, uniform_list,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_PAUSED_QUEUE: usize = 5_000;
const MAX_SEND_FILE_BYTES: u64 = 32 * 1024 * 1024; // 32 MiB safety cap
const WRAP_COLUMN_WIDTH: usize = 92;

actions!(
    serial_workspace,
    [
        ToggleConnection,
        ClearTerminal,
        TransmitNow,
        FocusFilterInput,
        FocusTxInput,
        RefreshPortList,
        ExportTextLog,
        ToggleThemeMode,
        CloseActiveMenu,
        QuitApp,
    ]
);

pub fn bind_workspace_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseActiveMenu, Some("SerialWorkspace")),
        // macOS shortcuts
        KeyBinding::new("cmd-enter", TransmitNow, Some("SerialWorkspace")),
        KeyBinding::new("cmd-k", ClearTerminal, Some("SerialWorkspace")),
        KeyBinding::new("cmd-d", ToggleConnection, Some("SerialWorkspace")),
        KeyBinding::new("cmd-f", FocusFilterInput, Some("SerialWorkspace")),
        KeyBinding::new("cmd-l", FocusTxInput, Some("SerialWorkspace")),
        KeyBinding::new("cmd-r", RefreshPortList, Some("SerialWorkspace")),
        KeyBinding::new("cmd-s", ExportTextLog, Some("SerialWorkspace")),
        KeyBinding::new("cmd-q", QuitApp, None),
        // Windows & Linux shortcuts
        KeyBinding::new("ctrl-enter", TransmitNow, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-k", ClearTerminal, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-d", ToggleConnection, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-f", FocusFilterInput, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-l", FocusTxInput, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-r", RefreshPortList, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-s", ExportTextLog, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-q", QuitApp, None),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
}

impl ConnectionState {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Connected)
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Connected | Self::Reconnecting { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveMenu {
    None,
    Port,
    Baud,
    Framing,
    Checksum,
    History,
    Save,
}

#[derive(Debug, Clone)]
pub struct FileTransferStatus {
    pub file_name: String,
    pub sent_bytes: usize,
    pub total_bytes: usize,
}

pub struct SerialWorkspace {
    pub focus_handle: FocusHandle,
    pub config: WorkspaceConfig,
    pub ports: Vec<PortInfoEntry>,
    pub connection: ConnectionState,
    pub active_menu: ActiveMenu,

    // Live hardware pin levels
    pub dtr_level: bool,
    pub rts_level: bool,
    pub modem_lines: ModemLines,

    // Framing, ring buffer & display cache
    pub accumulator: FrameAccumulator,
    pub log_buffer: LogBuffer,
    pub paused: bool,
    pub paused_queue: VecDeque<LogEntry>,
    pub filter_query: String,
    pub display_rows: Vec<DisplayRow>,
    pub display_dirty: bool,
    pub selected_entry_id: Option<u64>,
    pub log_scroll: UniformListScrollHandle,

    // Throughput meters
    last_rate_sample: Instant,
    last_rx_bytes_sample: u64,
    last_tx_bytes_sample: u64,
    pub rx_rate_bps: f64,
    pub tx_rate_bps: f64,

    // Status & transfer state
    pub status_message: String,
    pub status_is_error: bool,
    pub periodic_active: bool,
    pub file_transfer: Option<FileTransferStatus>,
    pub history_cursor: Option<usize>,
    pub editing_quick_idx: Option<usize>,
    pub persist_enabled: bool,

    // Text Input Entities
    pub port_input: Entity<FlatTextInput>,
    pub baud_input: Entity<FlatTextInput>,
    pub filter_input: Entity<FlatTextInput>,
    pub tx_input: Entity<FlatTextInput>,
    pub periodic_input: Entity<FlatTextInput>,
    pub quick_name_input: Entity<FlatTextInput>,
    pub quick_payload_input: Entity<FlatTextInput>,

    // Active handles & tasks
    session: Option<SerialSession>,
    _io_task: Option<Task<()>>,
    _ticker_task: Option<Task<()>>,
    _periodic_task: Option<Task<()>>,
    _reconnect_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for SerialWorkspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SerialWorkspace {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_options(WorkspaceConfig::load(), true, true, cx)
    }

    pub fn with_config(
        config: WorkspaceConfig,
        spawn_ticker: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_options(config, spawn_ticker, false, cx)
    }

    pub fn with_options(
        mut config: WorkspaceConfig,
        spawn_ticker: bool,
        persist_enabled: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        config.sanitize();
        let palette = Palette::for_theme(config.theme);
        let ports = discover_ports();

        if config.serial.port_name.is_empty()
            || !ports.iter().any(|p| p.name == config.serial.port_name)
        {
            if let Some(first) = ports.first() {
                config.serial.port_name = first.name.clone();
            } else {
                config.serial.port_name = VIRTUAL_LOOPBACK_PORT.to_string();
            }
        }

        let port_str = config.serial.port_name.clone();
        let baud_str = config.serial.baud_rate.to_string();
        let periodic_str = config.periodic_interval_ms.to_string();
        let tx_placeholder = Self::tx_placeholder_for(config.tx_mode);

        let port_input =
            cx.new(|cx| FlatTextInput::new(cx, "Port path or COMx", port_str, true, palette));
        let baud_input = cx.new(|cx| FlatTextInput::new(cx, "Baud rate", baud_str, true, palette));
        let filter_input =
            cx.new(|cx| FlatTextInput::new(cx, "Filter frames...", "", false, palette));
        let tx_input = cx.new(|cx| FlatTextInput::new(cx, tx_placeholder, "", true, palette));
        let periodic_input = cx.new(|cx| FlatTextInput::new(cx, "ms", periodic_str, true, palette));
        let quick_name_input =
            cx.new(|cx| FlatTextInput::new(cx, "Command label", "", false, palette));
        let quick_payload_input = cx.new(|cx| FlatTextInput::new(cx, "Payload", "", true, palette));

        let mut subscriptions = Vec::new();

        subscriptions.push(
            cx.subscribe(&port_input, |this, _, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() && !this.connection.is_busy() {
                        this.config.serial.port_name = trimmed.to_string();
                        this.persist_config();
                        cx.notify();
                    }
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&baud_input, |this, _, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev {
                    let trimmed = text.trim();
                    if let Ok(rate) = trimmed.parse::<u32>()
                        && (50..=20_000_000).contains(&rate)
                    {
                        this.config.serial.baud_rate = rate;
                        this.persist_config();
                        cx.notify();
                    }
                }
            }),
        );

        subscriptions.push(cx.subscribe(
            &filter_input,
            |this, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) => {
                    this.filter_query = text.trim().to_string();
                    this.display_dirty = true;
                    this.rebuild_display_rows_if_needed();
                    cx.notify();
                }
                TextInputEvent::Escape => {
                    this.clear_filter(cx);
                }
                _ => {}
            },
        ));

        subscriptions.push(
            cx.subscribe(&tx_input, |this, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Changed(_) => {
                    this.history_cursor = None;
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => {
                    this.transmit_composer_payload(cx);
                }
                TextInputEvent::HistoryPrev => {
                    this.recall_history(true, cx);
                }
                TextInputEvent::HistoryNext => {
                    this.recall_history(false, cx);
                }
                TextInputEvent::Escape => {
                    this.active_menu = ActiveMenu::None;
                    cx.notify();
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&periodic_input, |this, _, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev
                    && let Ok(ms) = text.trim().parse::<u64>()
                    && (10..=3_600_000).contains(&ms)
                {
                    this.config.periodic_interval_ms = ms;
                    this.persist_config();
                    if this.periodic_active {
                        this.restart_periodic_timer(cx);
                    }
                    cx.notify();
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&quick_name_input, |this, _, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev
                    && let Some(idx) = this.editing_quick_idx
                    && let Some(slot) = this.config.quick_commands.get_mut(idx)
                {
                    slot.name = text.clone();
                    this.persist_config();
                    cx.notify();
                }
            }),
        );

        subscriptions.push(cx.subscribe(
            &quick_payload_input,
            |this, _, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev
                    && let Some(idx) = this.editing_quick_idx
                    && let Some(slot) = this.config.quick_commands.get_mut(idx)
                {
                    slot.payload = text.clone();
                    this.persist_config();
                    cx.notify();
                }
            },
        ));

        let ticker_task = if spawn_ticker {
            Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(25))
                        .await;
                    let alive = this
                        .update(cx, |ws, cx| {
                            ws.on_periodic_tick(cx);
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
            }))
        } else {
            None
        };

        let dtr = config.serial.dtr_on_open;
        let rts = config.serial.rts_on_open;
        let framing = config.framing_mode;

        Self {
            focus_handle: cx.focus_handle(),
            config,
            ports,
            connection: ConnectionState::Disconnected,
            active_menu: ActiveMenu::None,
            dtr_level: dtr,
            rts_level: rts,
            modem_lines: ModemLines::default(),
            accumulator: FrameAccumulator::new(framing),
            log_buffer: LogBuffer::default(),
            paused: false,
            paused_queue: VecDeque::new(),
            filter_query: String::new(),
            display_rows: Vec::new(),
            display_dirty: false,
            selected_entry_id: None,
            log_scroll: UniformListScrollHandle::new(),
            last_rate_sample: Instant::now(),
            last_rx_bytes_sample: 0,
            last_tx_bytes_sample: 0,
            rx_rate_bps: 0.0,
            tx_rate_bps: 0.0,
            status_message: "Ready. Select a serial port and click Open Port.".to_string(),
            status_is_error: false,
            periodic_active: false,
            file_transfer: None,
            history_cursor: None,
            editing_quick_idx: None,
            persist_enabled,
            port_input,
            baud_input,
            filter_input,
            tx_input,
            periodic_input,
            quick_name_input,
            quick_payload_input,
            session: None,
            _io_task: None,
            _ticker_task: ticker_task,
            _periodic_task: None,
            _reconnect_task: None,
            _subscriptions: subscriptions,
        }
    }

    fn tx_placeholder_for(mode: TxMode) -> &'static str {
        match mode {
            TxMode::Ascii => "Enter ASCII payload (Enter to send, Up/Down for history)...",
            TxMode::Hex => "Enter HEX bytes, e.g. 01 03 00 00 00 02 (Enter to send)...",
        }
    }

    pub fn palette(&self) -> Palette {
        Palette::for_theme(self.config.theme)
    }

    fn persist_config(&self) {
        if self.persist_enabled {
            let _ = self.config.save();
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = self.config.theme.toggle();
        let palette = self.palette();
        self.port_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.baud_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.filter_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.tx_input.update(cx, |i, cx| i.set_palette(palette, cx));
        self.periodic_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.quick_name_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.quick_payload_input
            .update(cx, |i, cx| i.set_palette(palette, cx));
        self.persist_config();
        cx.notify();
    }

    pub fn refresh_ports(&mut self, cx: &mut Context<Self>) {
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
            self.config.serial.port_name = name.clone();
            self.port_input.update(cx, |i, cx| i.set_text(name, cx));
        }
        self.set_status(
            format!("Detected {hw_count} hardware port(s) (+1 virtual loopback)."),
            false,
        );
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
        self.active_menu = ActiveMenu::None;
        // Validate baud input box before connecting
        let baud_txt = self.baud_input.read(cx).text().trim().to_string();
        match baud_txt.parse::<u32>() {
            Ok(rate) if (50..=20_000_000).contains(&rate) => {
                self.config.serial.baud_rate = rate;
            }
            _ => {
                self.set_status(
                    format!("Invalid baud rate '{baud_txt}'. Enter 50..20000000."),
                    true,
                );
                cx.notify();
                return;
            }
        }

        let port_txt = self.port_input.read(cx).text().trim().to_string();
        if !port_txt.is_empty() {
            self.config.serial.port_name = port_txt;
        }
        if self.config.serial.port_name.trim().is_empty() {
            self.set_status("Select or enter a serial port first.", true);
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
        self.active_menu = ActiveMenu::None;
        self._reconnect_task = None;
        self.stop_periodic_send();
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
            let msg = format!("Closed {}", self.config.serial.port_name);
            self.record_system_entry(msg.clone());
            self.set_status(msg, false);
        } else {
            self.set_status("Disconnected.", false);
        }
        cx.notify();
    }

    fn handle_io_event(&mut self, event: IoEvent, cx: &mut Context<Self>) {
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
                let msg = format!(
                    "Connected to {} ({})",
                    port_name,
                    self.config.serial.summary_badge()
                );
                self.record_system_entry(msg.clone());
                self.set_status(msg, false);
            }
            IoEvent::OpenFailed { port_name, error } => {
                self.session = None;
                self._io_task = None;
                self.stop_periodic_send();
                self.connection = ConnectionState::Disconnected;
                self.record_system_entry(error.clone());
                self.set_status(format!("Open failed ({port_name}): {error}"), true);
            }
            IoEvent::Rx { bytes, timestamp } => {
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
                // Flush any half-open RX line before logging TX so causal ordering stays clear.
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
                    self.set_status(
                        format!("Cancelled file transfer '{file_name}' at {total_bytes} B."),
                        true,
                    );
                } else {
                    self.set_status(
                        format!("Finished transmitting '{file_name}' ({total_bytes} B)."),
                        false,
                    );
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
                self.modem_lines = ModemLines::default();

                if unexpected && self.config.serial.auto_reconnect {
                    let detail = reason.unwrap_or_else(|| "link lost".to_string());
                    let msg =
                        format!("{port_name} disconnected ({detail}); waiting to reconnect...");
                    self.record_system_entry(msg.clone());
                    self.set_status(msg, true);
                    self.start_auto_reconnect(cx);
                } else {
                    self.connection = ConnectionState::Disconnected;
                    if let Some(reason) = reason {
                        let msg = format!("Disconnected from {port_name}: {reason}");
                        self.record_system_entry(msg.clone());
                        self.set_status(msg, unexpected);
                    }
                }
            }
        }
        cx.notify();
    }

    fn start_auto_reconnect(&mut self, cx: &mut Context<Self>) {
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
                        let present = ws.ports.iter().any(|p| p.name == target_port);
                        if present {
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

    fn on_periodic_tick(&mut self, cx: &mut Context<Self>) {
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
                self.rx_rate_bps = new_rx_rate;
                self.tx_rate_bps = new_tx_rate;
                dirty = true;
            } else {
                self.rx_rate_bps = new_rx_rate;
                self.tx_rate_bps = new_tx_rate;
            }

            self.last_rx_bytes_sample = self.log_buffer.rx_bytes;
            self.last_tx_bytes_sample = self.log_buffer.tx_bytes;
            self.last_rate_sample = Instant::now();
        }

        if dirty {
            cx.notify();
        }
    }

    fn flush_pending_rx_now(&mut self) {
        if let Some((ts, bytes)) = self.accumulator.flush_all() {
            self.ingest_entry_kind(EntryKind::Rx, ts, bytes, None);
        }
    }

    fn record_system_entry(&mut self, message: String) {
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

    fn ingest_entry_kind(
        &mut self,
        kind: EntryKind,
        timestamp: chrono::DateTime<chrono::Local>,
        bytes: Vec<u8>,
        note: Option<String>,
    ) {
        if self.paused {
            // Advance live wire counters immediately so RX/TX rates remain accurate while paused.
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

    fn enqueue_paused(&mut self, entry: LogEntry) {
        if self.paused_queue.len() >= MAX_PAUSED_QUEUE {
            self.paused_queue.pop_front();
        }
        self.paused_queue.push_back(entry);
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.paused = !self.paused;
        if !self.paused && !self.paused_queue.is_empty() {
            let queued: Vec<LogEntry> = self.paused_queue.drain(..).collect();
            for item in queued {
                self.log_buffer
                    .push_uncounted(item.kind, item.timestamp, item.bytes, item.note);
            }
            self.display_dirty = true;
            self.rebuild_display_rows_if_needed();
            if self.config.auto_scroll && !self.display_rows.is_empty() {
                self.log_scroll
                    .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
            }
        }
        cx.notify();
    }

    fn after_buffer_push(&mut self, len_before: usize) {
        let evicted = self.log_buffer.len() <= len_before;
        if evicted || self.display_dirty {
            self.display_dirty = true;
            self.rebuild_display_rows_if_needed();
        } else if let Some(last) = self.log_buffer.entries().back()
            && self.entry_matches_filter(last)
        {
            let rows = build_display_rows_for_entry(
                last,
                self.config.display_mode,
                self.config.show_control_tokens,
                self.config.word_wrap,
                WRAP_COLUMN_WIDTH,
            );
            self.display_rows.extend(rows);
        }

        if self.config.auto_scroll && !self.display_rows.is_empty() {
            self.log_scroll
                .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn entry_matches_filter(&self, entry: &LogEntry) -> bool {
        if self.filter_query.is_empty() {
            return true;
        }
        let q = self.filter_query.to_ascii_lowercase();
        let body = entry
            .render_body(self.config.display_mode, self.config.show_control_tokens)
            .to_ascii_lowercase();
        if body.contains(&q) {
            return true;
        }
        let hex = format_hex_upper(&entry.bytes).to_ascii_lowercase();
        hex.contains(&q)
    }

    pub fn rebuild_display_rows_if_needed(&mut self) {
        if !self.display_dirty {
            return;
        }
        self.display_rows.clear();
        for entry in self.log_buffer.entries() {
            if self.entry_matches_filter(entry) {
                let rows = build_display_rows_for_entry(
                    entry,
                    self.config.display_mode,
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
        self.paused_queue.clear();
        self.display_rows.clear();
        self.display_dirty = false;
        self.selected_entry_id = None;
        self.set_status("Cleared terminal log.", false);
        cx.notify();
    }

    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.filter_query.clear();
        self.filter_input.update(cx, |i, cx| i.clear(cx));
        self.display_dirty = true;
        self.rebuild_display_rows_if_needed();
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
            self.set_status("Sent 50 ms UART BREAK signal.", false);
        } else {
            self.set_status("Open a serial port before sending BREAK.", true);
        }
        cx.notify();
    }

    pub fn transmit_composer_payload(&mut self, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).text().to_string();
        if raw.is_empty()
            && (self.config.tx_mode == TxMode::Hex || self.config.line_ending == LineEnding::None)
        {
            self.set_status("Enter payload bytes before sending.", true);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status(
                "Port is closed. Open a serial port before transmitting.",
                true,
            );
            cx.notify();
            return;
        }

        match build_tx_payload(
            &raw,
            self.config.tx_mode,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            Ok(bytes) => {
                if bytes.is_empty() {
                    return;
                }
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    if !raw.trim().is_empty() {
                        self.config.record_history(&raw);
                        self.persist_config();
                    }
                    self.history_cursor = None;
                }
            }
            Err(err) => {
                self.set_status(format!("TX validation error: {err}"), true);
            }
        }
        cx.notify();
    }

    pub fn execute_quick_command(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
            // Load into composer for convenience and inform user
            self.load_quick_into_composer(&cmd, cx);
            self.set_status(
                format!(
                    "Loaded '{}' into composer (open port to transmit).",
                    cmd.name
                ),
                true,
            );
            cx.notify();
            return;
        }

        match build_tx_payload(&cmd.payload, cmd.mode, cmd.line_ending, cmd.checksum, false) {
            Ok(bytes) => {
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    self.set_status(format!("Sent macro '{}'.", cmd.name), false);
                }
            }
            Err(err) => {
                self.set_status(format!("Macro '{}' invalid: {err}", cmd.name), true);
            }
        }
        cx.notify();
    }

    fn load_quick_into_composer(&mut self, cmd: &QuickCommand, cx: &mut Context<Self>) {
        self.config.tx_mode = cmd.mode;
        self.config.line_ending = cmd.line_ending;
        self.config.checksum = cmd.checksum;
        let placeholder = Self::tx_placeholder_for(cmd.mode);
        let payload = cmd.payload.clone();
        self.tx_input.update(cx, |i, cx| {
            i.set_placeholder(placeholder, cx);
            i.set_text(payload, cx);
        });
    }

    fn recall_history(&mut self, older: bool, cx: &mut Context<Self>) {
        let len = self.config.tx_history.len();
        if len == 0 {
            return;
        }
        let next_idx = match (self.history_cursor, older) {
            (None, true) => Some(0),
            (None, false) => None,
            (Some(i), true) => Some((i + 1).min(len - 1)),
            (Some(0), false) => None,
            (Some(i), false) => Some(i - 1),
        };
        self.history_cursor = next_idx;
        let text = next_idx
            .and_then(|i| self.config.tx_history.get(i).cloned())
            .unwrap_or_default();
        self.tx_input.update(cx, |input, cx| {
            input.set_text(text, cx);
        });
        // Re-keep cursor since set_text emits Changed which clears history_cursor
        self.history_cursor = next_idx;
        cx.notify();
    }

    pub fn toggle_periodic_send(&mut self, cx: &mut Context<Self>) {
        if self.periodic_active {
            self.stop_periodic_send();
            self.set_status("Stopped periodic auto-send.", false);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Open a serial port before starting Auto-Send.", true);
            cx.notify();
            return;
        }

        let raw = self.tx_input.read(cx).text().to_string();
        if let Err(err) = build_tx_payload(
            &raw,
            self.config.tx_mode,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            self.set_status(format!("Cannot start Auto-Send: {err}"), true);
            cx.notify();
            return;
        }
        if raw.is_empty() {
            self.set_status("Enter a TX payload before starting Auto-Send.", true);
            cx.notify();
            return;
        }

        let ms_txt = self.periodic_input.read(cx).text().trim().to_string();
        let Ok(ms) = ms_txt.parse::<u64>() else {
            self.set_status("Invalid Auto-Send interval (enter 10..3600000 ms).", true);
            cx.notify();
            return;
        };
        if !(10..=3_600_000).contains(&ms) {
            self.set_status(
                "Auto-Send interval must be between 10 ms and 3600000 ms.",
                true,
            );
            cx.notify();
            return;
        }

        self.config.periodic_interval_ms = ms;
        self.periodic_active = true;
        self.restart_periodic_timer(cx);
        self.set_status(format!("Auto-Send active (every {ms} ms)."), false);
        cx.notify();
    }

    fn restart_periodic_timer(&mut self, cx: &mut Context<Self>) {
        let interval = Duration::from_millis(self.config.periodic_interval_ms.max(10));
        self._periodic_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let keep_going = this
                    .update(cx, |ws, cx| {
                        if !ws.periodic_active || !ws.connection.is_open() {
                            ws.periodic_active = false;
                            cx.notify();
                            return false;
                        }
                        ws.transmit_composer_payload(cx);
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn stop_periodic_send(&mut self) {
        self.periodic_active = false;
        self._periodic_task = None;
    }

    pub fn prompt_and_send_file(&mut self, cx: &mut Context<Self>) {
        if !self.connection.is_open() {
            self.set_status("Open a serial port before sending a file.", true);
            cx.notify();
            return;
        }

        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Transmit File".into()),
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
                            "File exceeds 32 MiB safety limit",
                        ));
                    }
                    let data = std::fs::read(&path)?;
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "payload.bin".to_string());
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
                            ws.set_status(
                                format!("Streaming '{file_name}' ({len} bytes)..."),
                                false,
                            );
                        }
                    }
                    Err(err) => {
                        ws.set_status(format!("Failed to read file: {err}"), true);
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
        self.active_menu = ActiveMenu::None;
        if self.log_buffer.is_empty() {
            self.set_status("Nothing to export (log buffer is empty).", true);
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
        } else {
            self.log_buffer
                .export_text(
                    self.config.display_mode,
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
                    Ok(()) => {
                        ws.set_status(format!("Saved {len} bytes to {}", dest.display()), false)
                    }
                    Err(err) => ws.set_status(format!("Export failed: {err}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn copy_all_logs(&mut self, cx: &mut Context<Self>) {
        if self.log_buffer.is_empty() {
            self.set_status("Log is empty.", true);
            cx.notify();
            return;
        }
        let text = self.log_buffer.export_text(
            self.config.display_mode,
            self.config.show_timestamps,
            self.config.show_direction,
            self.config.show_control_tokens,
        );
        let count = self.log_buffer.len();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_status(format!("Copied {count} frame(s) to clipboard."), false);
        cx.notify();
    }

    fn toggle_menu(&mut self, menu: ActiveMenu, cx: &mut Context<Self>) {
        if self.active_menu == menu {
            self.active_menu = ActiveMenu::None;
        } else {
            self.active_menu = menu;
        }
        cx.notify();
    }

    fn open_quick_editor(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.editing_quick_idx == Some(idx) {
            self.editing_quick_idx = None;
            cx.notify();
            return;
        }
        if let Some(cmd) = self.config.quick_commands.get(idx).cloned() {
            self.editing_quick_idx = None; // suppress feedback while populating inputs
            self.quick_name_input
                .update(cx, |i, cx| i.set_text(cmd.name, cx));
            self.quick_payload_input
                .update(cx, |i, cx| i.set_text(cmd.payload, cx));
            self.editing_quick_idx = Some(idx);
            cx.notify();
        }
    }

    // --- UI Section Renderers ---

    fn render_top_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let (dot_color, conn_text) = match &self.connection {
            ConnectionState::Connected => (
                p.success,
                format!(
                    "{} · {}",
                    self.config.serial.port_name,
                    self.config.serial.summary_badge()
                ),
            ),
            ConnectionState::Connecting => (p.warning, "Opening...".to_string()),
            ConnectionState::Reconnecting { attempt } => (
                p.warning,
                format!(
                    "Reconnecting {} (#{})",
                    self.config.serial.port_name, attempt
                ),
            ),
            ConnectionState::Disconnected => (p.text_muted, "Offline".to_string()),
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .h(px(38.))
            .bg(p.bg_header)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.text_primary)
                            .whitespace_nowrap()
                            .child("GPUI SERIAL"),
                    )
                    .child(div().w(px(1.)).h(px(14.)).bg(p.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_2()
                            .h(px(22.))
                            .rounded(px(3.))
                            .bg(p.bg_surface)
                            .border_1()
                            .border_color(p.border)
                            .max_w(px(300.))
                            .min_w_0()
                            .child(div().size(px(7.)).rounded(px(3.5)).bg(dot_color))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_family(platform_mono_font())
                                    .text_color(p.text_secondary)
                                    .truncate()
                                    .child(conn_text),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    // Output control pins (clickable)
                    .child(
                        signal_pill("pin-dtr", "DTR", self.dtr_level, true, p)
                            .debug_selector(|| "pin-dtr".to_string())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_dtr(cx))),
                    )
                    .child(
                        signal_pill("pin-rts", "RTS", self.rts_level, true, p)
                            .debug_selector(|| "pin-rts".to_string())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_rts(cx))),
                    )
                    .child(
                        flat_button(
                            "btn-break",
                            "BRK",
                            ButtonVariant::Secondary,
                            !self.connection.is_open(),
                            p,
                        )
                        .h(px(22.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| this.send_break_signal(cx))),
                    )
                    .child(div().w(px(1.)).h(px(14.)).mx_1().bg(p.border))
                    // Input modem status lines (read-only LEDs)
                    .child(signal_pill(
                        "line-cts",
                        "CTS",
                        self.modem_lines.cts,
                        false,
                        p,
                    ))
                    .child(signal_pill(
                        "line-dsr",
                        "DSR",
                        self.modem_lines.dsr,
                        false,
                        p,
                    ))
                    .child(signal_pill("line-cd", "CD", self.modem_lines.cd, false, p))
                    .child(signal_pill("line-ri", "RI", self.modem_lines.ri, false, p))
                    .child(div().w(px(1.)).h(px(14.)).mx_1().bg(p.border))
                    .child(
                        flat_button(
                            "btn-toggle-macros",
                            "Macros",
                            if self.config.show_quick_panel {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-toggle-macros".to_string())
                        .h(px(24.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.show_quick_panel = !this.config.show_quick_panel;
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-theme",
                            self.config.theme.label(),
                            ButtonVariant::Secondary,
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-theme".to_string())
                        .h(px(24.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
                    ),
            )
    }

    fn render_left_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let locked = self.connection.is_busy();
        let port_open = self.active_menu == ActiveMenu::Port;
        let baud_open = self.active_menu == ActiveMenu::Baud;

        let (connect_label, connect_variant) = match &self.connection {
            ConnectionState::Disconnected => ("Open Port", ButtonVariant::Primary),
            ConnectionState::Connecting => ("Connecting...", ButtonVariant::Warning),
            ConnectionState::Connected => ("Close Port", ButtonVariant::Danger),
            ConnectionState::Reconnecting { .. } => ("Cancel Reconnect", ButtonVariant::Warning),
        };

        div()
            .id("left-sidebar-scroll")
            .flex()
            .flex_col()
            .justify_between()
            .gap_3()
            .w(px(236.))
            .h_full()
            .overflow_y_scroll()
            .p_3()
            .bg(p.bg_panel)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    // 1. PORT SELECTOR
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(section_title("SERIAL PORT", p))
                                    .child(
                                        flat_button(
                                            "btn-refresh-ports",
                                            "Refresh",
                                            ButtonVariant::Ghost,
                                            locked,
                                            p,
                                        )
                                        .h(px(20.))
                                        .px_1p5()
                                        .text_size(px(11.))
                                        .when(!locked, |el| {
                                            el.on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_ports(cx);
                                            }))
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .h(px(28.))
                                    .when(locked, |el| el.opacity(0.6))
                                    .child(div().flex_1().h_full().child(self.port_input.clone()))
                                    .child(
                                        div()
                                            .relative()
                                            .h_full()
                                            .child(
                                                div()
                                                    .id("port-dropdown-trigger")
                                                    .debug_selector(|| "port-trigger".to_string())
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .w(px(28.))
                                                    .h_full()
                                                    .rounded(px(3.))
                                                    .border_1()
                                                    .border_color(if port_open {
                                                        p.border_focus
                                                    } else {
                                                        p.border
                                                    })
                                                    .bg(p.bg_surface)
                                                    .text_size(px(11.))
                                                    .text_color(p.text_secondary)
                                                    .when(!locked, |el| {
                                                        el.cursor_pointer()
                                                            .hover(move |s| s.bg(p.bg_hover))
                                                    })
                                                    .when(!locked && !port_open, |el| {
                                                        el.on_click(cx.listener(
                                                            |this, _, _, cx| {
                                                                this.toggle_menu(
                                                                    ActiveMenu::Port,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                    })
                                                    .child("▾"),
                                            )
                                            .when(port_open && !locked, |wrap| {
                                                let list = div()
                                                    .flex()
                                                    .flex_col()
                                                    .on_mouse_down_out(cx.listener(
                                                        |this, _, _, cx| {
                                                            this.active_menu = ActiveMenu::None;
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .children(self.ports.iter().enumerate().map(
                                                        |(ix, port)| {
                                                            let name = port.name.clone();
                                                            let subtitle = port.subtitle.clone();
                                                            let selected = name
                                                                == self.config.serial.port_name;
                                                            div()
                                                                .id(("port-opt", ix))
                                                                .flex()
                                                                .flex_col()
                                                                .px_2p5()
                                                                .py_1p5()
                                                                .cursor_pointer()
                                                                .bg(if selected {
                                                                    p.bg_selected
                                                                } else {
                                                                    gpui::transparent_black()
                                                                })
                                                                .hover(move |s| s.bg(p.bg_hover))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.config
                                                                            .serial
                                                                            .port_name =
                                                                            name.clone();
                                                                        this.port_input.update(
                                                                            cx,
                                                                            |i, cx| {
                                                                                i.set_text(
                                                                                    name.clone(),
                                                                                    cx,
                                                                                )
                                                                            },
                                                                        );
                                                                        this.active_menu =
                                                                            ActiveMenu::None;
                                                                        this.persist_config();
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    div()
                                                                        .font_family(
                                                                            platform_mono_font(),
                                                                        )
                                                                        .text_size(px(12.))
                                                                        .text_color(p.text_primary)
                                                                        .truncate()
                                                                        .child(port.name.clone()),
                                                                )
                                                                .when(!subtitle.is_empty(), |row| {
                                                                    row.child(
                                                                        div()
                                                                            .text_size(px(10.5))
                                                                            .text_color(
                                                                                p.text_muted,
                                                                            )
                                                                            .truncate()
                                                                            .child(subtitle),
                                                                    )
                                                                })
                                                        },
                                                    ));
                                                wrap.child(
                                                    div().absolute().right_0().top_full().child(
                                                        floating_menu(
                                                            "port-menu",
                                                            270.,
                                                            260.,
                                                            false,
                                                            p,
                                                            list,
                                                        ),
                                                    ),
                                                )
                                            }),
                                    ),
                            ),
                    )
                    // 2. BAUD RATE COMBO-BOX (Custom Input + Presets Menu)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("BAUD RATE (CUSTOM OR PRESET)", p))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .h(px(28.))
                                    .when(locked, |el| el.opacity(0.6))
                                    .child(div().flex_1().h_full().child(self.baud_input.clone()))
                                    .child(
                                        div()
                                            .relative()
                                            .h_full()
                                            .child(
                                                div()
                                                    .id("baud-preset-trigger")
                                                    .debug_selector(|| "baud-trigger".to_string())
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .w(px(28.))
                                                    .h_full()
                                                    .rounded(px(3.))
                                                    .border_1()
                                                    .border_color(if baud_open {
                                                        p.border_focus
                                                    } else {
                                                        p.border
                                                    })
                                                    .bg(p.bg_surface)
                                                    .text_size(px(11.))
                                                    .text_color(p.text_secondary)
                                                    .when(!locked, |el| {
                                                        el.cursor_pointer()
                                                            .hover(move |s| s.bg(p.bg_hover))
                                                    })
                                                    .when(!locked && !baud_open, |el| {
                                                        el.on_click(cx.listener(
                                                            |this, _, _, cx| {
                                                                this.toggle_menu(
                                                                    ActiveMenu::Baud,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                    })
                                                    .child("▾"),
                                            )
                                            .when(baud_open && !locked, |wrap| {
                                                let list = div()
                                                    .flex()
                                                    .flex_col()
                                                    .on_mouse_down_out(cx.listener(
                                                        |this, _, _, cx| {
                                                            this.active_menu = ActiveMenu::None;
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .children(
                                                        BAUD_RATE_PRESETS.iter().enumerate().map(
                                                            |(ix, &rate)| {
                                                                let selected = rate
                                                                    == self.config.serial.baud_rate;
                                                                div()
                                                                    .id(("baud-opt", ix))
                                                                    .px_2p5()
                                                                    .py_1()
                                                                    .cursor_pointer()
                                                                    .font_family(
                                                                        platform_mono_font(),
                                                                    )
                                                                    .text_size(px(12.))
                                                                    .text_color(p.text_primary)
                                                                    .bg(if selected {
                                                                        p.bg_selected
                                                                    } else {
                                                                        gpui::transparent_black()
                                                                    })
                                                                    .hover(move |s| {
                                                                        s.bg(p.bg_hover)
                                                                    })
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.config
                                                                                .serial
                                                                                .baud_rate = rate;
                                                                            this.baud_input.update(
                                                                                cx,
                                                                                |i, cx| {
                                                                                    i.set_text(
                                                                                        rate.to_string(),
                                                                                        cx,
                                                                                    )
                                                                                },
                                                                            );
                                                                            this.active_menu =
                                                                                ActiveMenu::None;
                                                                            this.persist_config();
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(format!("{rate} bps"))
                                                            },
                                                        ),
                                                    );
                                                wrap.child(
                                                    div().absolute().left_0().top_full().child(
                                                        floating_menu(
                                                            "baud-menu",
                                                            150.,
                                                            260.,
                                                            false,
                                                            p,
                                                            list,
                                                        ),
                                                    ),
                                                )
                                            }),
                                    ),
                            ),
                    )
                    // 3. DATA BITS
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("DATA BITS", p))
                            .child(
                                div().flex().gap_1().children(
                                    DataBitsSetting::ALL.iter().enumerate().map(|(ix, &bits)| {
                                        let active = self.config.serial.data_bits == bits;
                                        flat_button(
                                            ("dbits", ix),
                                            bits.label(),
                                            if active {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            locked,
                                            p,
                                        )
                                        .flex_1()
                                        .h(px(25.))
                                        .when(!locked, |b| {
                                            b.on_click(cx.listener(move |this, _, _, cx| {
                                                this.config.serial.data_bits = bits;
                                                this.persist_config();
                                                cx.notify();
                                            }))
                                        })
                                    }),
                                ),
                            ),
                    )
                    // 4. PARITY
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("PARITY", p))
                            .child(
                                div().flex().gap_1().children(
                                    ParitySetting::ALL.iter().enumerate().map(|(ix, &par)| {
                                        let active = self.config.serial.parity == par;
                                        flat_button(
                                            ("parity", ix),
                                            par.label(),
                                            if active {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            locked,
                                            p,
                                        )
                                        .flex_1()
                                        .h(px(25.))
                                        .when(!locked, |b| {
                                            b.on_click(cx.listener(move |this, _, _, cx| {
                                                this.config.serial.parity = par;
                                                this.persist_config();
                                                cx.notify();
                                            }))
                                        })
                                    }),
                                ),
                            ),
                    )
                    // 5. STOP BITS
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("STOP BITS", p))
                            .child(
                                div().flex().gap_1().children(
                                    StopBitsSetting::ALL.iter().enumerate().map(|(ix, &sb)| {
                                        let active = self.config.serial.stop_bits == sb;
                                        flat_button(
                                            ("sbits", ix),
                                            sb.label(),
                                            if active {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            locked,
                                            p,
                                        )
                                        .flex_1()
                                        .h(px(25.))
                                        .when(!locked, |b| {
                                            b.on_click(cx.listener(move |this, _, _, cx| {
                                                this.config.serial.stop_bits = sb;
                                                this.persist_config();
                                                cx.notify();
                                            }))
                                        })
                                    }),
                                ),
                            ),
                    )
                    // 6. FLOW CONTROL
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("FLOW CONTROL", p))
                            .child(
                                div().flex().gap_1().children(
                                    FlowControlSetting::ALL.iter().enumerate().map(|(ix, &fc)| {
                                        let active = self.config.serial.flow_control == fc;
                                        flat_button(
                                            ("flow", ix),
                                            fc.label(),
                                            if active {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            locked,
                                            p,
                                        )
                                        .flex_1()
                                        .px_1()
                                        .h(px(25.))
                                        .text_size(px(11.))
                                        .when(!locked, |b| {
                                            b.on_click(cx.listener(move |this, _, _, cx| {
                                                this.config.serial.flow_control = fc;
                                                this.persist_config();
                                                cx.notify();
                                            }))
                                        })
                                    }),
                                ),
                            ),
                    )
                    // 7. AUTO-RECONNECT TOGGLE
                    .child(
                        flat_button(
                            "btn-auto-reconnect",
                            if self.config.serial.auto_reconnect {
                                "[x] Auto-Reconnect on Unplug"
                            } else {
                                "[ ] Auto-Reconnect on Unplug"
                            },
                            if self.config.serial.auto_reconnect {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .w_full()
                        .justify_start()
                        .text_size(px(11.5))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.serial.auto_reconnect = !this.config.serial.auto_reconnect;
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    // PRIMARY OPEN / CLOSE ACTION
                    .child(
                        flat_button("btn-open-close", connect_label, connect_variant, false, p)
                            .debug_selector(|| "btn-open-close".to_string())
                            .w_full()
                            .h(px(34.))
                            .mt_1()
                            .text_size(px(13.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_connection(cx);
                            })),
                    ),
            )
            // Keyboard shortcut cheat sheet at bottom of sidebar
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.border)
                    .text_size(px(10.5))
                    .text_color(p.text_muted)
                    .child("Shortcuts:")
                    .child("Cmd/Ctrl+D  Open / Close")
                    .child("Cmd/Ctrl+K  Clear Log")
                    .child("Cmd/Ctrl+F  Filter Frames")
                    .child("Enter       Send Payload"),
            )
    }

    fn render_monitor_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let framing_open = self.active_menu == ActiveMenu::Framing;
        let save_open = self.active_menu == ActiveMenu::Save;
        let pause_label = if self.paused {
            if self.paused_queue.is_empty() {
                "Paused".to_string()
            } else {
                format!("Paused (+{})", self.paused_queue.len())
            }
        } else {
            "Pause".to_string()
        };

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_1p5()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    // Display format: ASCII | HEX | HEX+ASCII
                    .children(DisplayMode::ALL.iter().enumerate().map(|(ix, &m)| {
                        let active = self.config.display_mode == m;
                        flat_button(
                            ("disp-mode", ix),
                            m.label(),
                            if active {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.config.display_mode = m;
                            this.display_dirty = true;
                            this.rebuild_display_rows_if_needed();
                            this.persist_config();
                            cx.notify();
                        }))
                    }))
                    .child(div().w(px(1.)).h(px(14.)).mx_0p5().bg(p.border))
                    // Framing dropdown
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-framing-menu",
                                    format!("{} ▾", self.config.framing_mode.short_label()),
                                    if framing_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .debug_selector(|| "btn-framing-menu".to_string())
                                .h(px(24.))
                                .text_size(px(11.))
                                .when(!framing_open, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_menu(ActiveMenu::Framing, cx);
                                    }))
                                }),
                            )
                            .when(framing_open, |wrap| {
                                let list = div()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.active_menu = ActiveMenu::None;
                                        cx.notify();
                                    }))
                                    .children(FramingMode::PRESETS.iter().enumerate().map(
                                        |(ix, &fm)| {
                                            let selected = self.config.framing_mode == fm;
                                            div()
                                                .id(("framing-opt", ix))
                                                .px_2p5()
                                                .py_1p5()
                                                .cursor_pointer()
                                                .text_size(px(12.))
                                                .text_color(p.text_primary)
                                                .bg(if selected {
                                                    p.bg_selected
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .hover(move |s| s.bg(p.bg_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.config.framing_mode = fm;
                                                    if let Some((ts, bytes)) =
                                                        this.accumulator.set_mode(fm)
                                                    {
                                                        this.ingest_entry_kind(
                                                            EntryKind::Rx,
                                                            ts,
                                                            bytes,
                                                            None,
                                                        );
                                                    }
                                                    this.active_menu = ActiveMenu::None;
                                                    this.persist_config();
                                                    cx.notify();
                                                }))
                                                .child(fm.label())
                                        },
                                    ));
                                wrap.child(div().absolute().left_0().top_full().child(
                                    floating_menu("framing-menu", 200., 220., false, p, list),
                                ))
                            }),
                    )
                    .child(div().w(px(1.)).h(px(14.)).mx_0p5().bg(p.border))
                    // Display toggles: Time, Dir, Ctrl, Wrap, Follow, Pause
                    .child(
                        flat_button(
                            "btn-ts",
                            "Time",
                            if self.config.show_timestamps {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.show_timestamps = !this.config.show_timestamps;
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-dir",
                            "Dir",
                            if self.config.show_direction {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.show_direction = !this.config.show_direction;
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-ctrl-chars",
                            "Ctrl",
                            if self.config.show_control_tokens {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.show_control_tokens = !this.config.show_control_tokens;
                            this.display_dirty = true;
                            this.rebuild_display_rows_if_needed();
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-wrap",
                            "Wrap",
                            if self.config.word_wrap {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.word_wrap = !this.config.word_wrap;
                            this.display_dirty = true;
                            this.rebuild_display_rows_if_needed();
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-follow",
                            "Follow",
                            if self.config.auto_scroll {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.auto_scroll = !this.config.auto_scroll;
                            if this.config.auto_scroll && !this.display_rows.is_empty() {
                                this.log_scroll.scroll_to_item(
                                    this.display_rows.len() - 1,
                                    ScrollStrategy::Bottom,
                                );
                            }
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button(
                            "btn-pause",
                            pause_label,
                            if self.paused {
                                ButtonVariant::Warning
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .h(px(24.))
                        .text_size(px(11.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx))),
                    ),
            )
            // Right cluster: Filter + Copy + Save + Clear
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .w(px(136.))
                            .h(px(24.))
                            .child(self.filter_input.clone()),
                    )
                    .when(!self.filter_query.is_empty(), |el| {
                        el.child(
                            flat_button(
                                "btn-clear-filter",
                                "×",
                                ButtonVariant::Secondary,
                                false,
                                p,
                            )
                            .h(px(24.))
                            .px_1p5()
                            .on_click(cx.listener(|this, _, _, cx| this.clear_filter(cx))),
                        )
                    })
                    .child(
                        flat_button("btn-copy-all", "Copy", ButtonVariant::Secondary, false, p)
                            .h(px(24.))
                            .text_size(px(11.))
                            .on_click(cx.listener(|this, _, _, cx| this.copy_all_logs(cx))),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-save-menu",
                                    "Save ▾",
                                    if save_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .h(px(24.))
                                .text_size(px(11.))
                                .when(!save_open, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_menu(ActiveMenu::Save, cx);
                                    }))
                                }),
                            )
                            .when(save_open, |wrap| {
                                let list = div()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.active_menu = ActiveMenu::None;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .id("save-text-opt")
                                            .px_2p5()
                                            .py_1p5()
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .text_color(p.text_primary)
                                            .hover(move |s| s.bg(p.bg_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.prompt_save_log(false, cx);
                                            }))
                                            .child("Export Formatted Log (.log)"),
                                    )
                                    .child(
                                        div()
                                            .id("save-bin-opt")
                                            .px_2p5()
                                            .py_1p5()
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .text_color(p.text_primary)
                                            .hover(move |s| s.bg(p.bg_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.prompt_save_log(true, cx);
                                            }))
                                            .child("Export Raw RX Stream (.bin)"),
                                    );
                                wrap.child(
                                    div().absolute().left_0().top_full().child(floating_menu(
                                        "save-menu",
                                        205.,
                                        120.,
                                        false,
                                        p,
                                        list,
                                    )),
                                )
                            }),
                    )
                    .child(
                        flat_button("btn-clear-log", "Clear", ButtonVariant::Secondary, false, p)
                            .debug_selector(|| "btn-clear-log".to_string())
                            .h(px(24.))
                            .text_size(px(11.))
                            .on_click(cx.listener(|this, _, _, cx| this.clear_terminal(cx))),
                    ),
            )
    }

    fn render_terminal_log(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        self.rebuild_display_rows_if_needed();
        let p = self.palette();
        let row_count = self.display_rows.len();

        if row_count == 0 {
            let empty_hint = if !self.filter_query.is_empty() {
                format!("No frames match filter '{}'.", self.filter_query)
            } else if self.connection.is_open() {
                "Port open. Waiting for incoming or outgoing serial frames...".to_string()
            } else {
                "No frames captured yet. Select a port (or loopback://virtual) and click Open Port."
                    .to_string()
            };

            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .text_size(px(12.5))
                .text_color(p.text_muted)
                .child(empty_hint);
        }

        let show_ts = self.config.show_timestamps;
        let show_dir = self.config.show_direction;
        let selected_id = self.selected_entry_id;

        div().flex_1().min_h_0().bg(p.bg_app).py_1().child(
            uniform_list(
                "serial-terminal-rows",
                row_count,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    let mut elements = Vec::with_capacity(range.len());
                    for ix in range {
                        let Some(row) = this.display_rows.get(ix) else {
                            continue;
                        };
                        let entry_id = row.entry_id;
                        let is_selected = selected_id == Some(entry_id);
                        let (tag_color, tag_bg, body_color) = match row.kind {
                            EntryKind::Rx => (p.rx, p.rx_bg, p.text_primary),
                            EntryKind::Tx => (p.tx, p.tx_bg, p.tx),
                            EntryKind::System => (p.sys, gpui::transparent_black(), p.sys),
                        };

                        let row_el = div()
                            .id(("log-row", ix))
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .h(px(22.))
                            .px_3()
                            .overflow_hidden()
                            .font_family(platform_mono_font())
                            .text_size(px(12.))
                            .cursor_pointer()
                            .bg(if is_selected {
                                p.bg_selected
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(move |s| {
                                if is_selected {
                                    s.bg(p.bg_selected)
                                } else {
                                    s.bg(p.bg_hover)
                                }
                            })
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                if ws.selected_entry_id == Some(entry_id) {
                                    ws.selected_entry_id = None;
                                } else {
                                    ws.selected_entry_id = Some(entry_id);
                                }
                                cx.notify();
                            }))
                            .when(show_ts, |el| {
                                el.child(
                                    div()
                                        .w(px(88.))
                                        .text_size(px(11.))
                                        .text_color(p.text_muted)
                                        .whitespace_nowrap()
                                        .child(if row.is_continuation {
                                            "            ".to_string()
                                        } else {
                                            row.timestamp.clone()
                                        }),
                                )
                            })
                            .when(show_dir, |el| {
                                if row.is_continuation {
                                    el.child(
                                        div()
                                            .w(px(32.))
                                            .text_size(px(10.5))
                                            .text_color(p.text_muted)
                                            .child(" ↳"),
                                    )
                                } else {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(32.))
                                            .h(px(16.))
                                            .rounded(px(2.))
                                            .bg(tag_bg)
                                            .text_size(px(10.))
                                            .text_color(tag_color)
                                            .child(row.kind.tag()),
                                    )
                                }
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(body_color)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(row.text.clone()),
                            );

                        elements.push(row_el);
                    }
                    elements
                }),
            )
            .track_scroll(self.log_scroll.clone())
            .size_full(),
        )
    }

    fn render_selected_frame_inspector(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let selected_id = self.selected_entry_id?;
        let entry = self
            .log_buffer
            .entries()
            .iter()
            .find(|e| e.id == selected_id)?
            .clone();

        let p = self.palette();
        let hex_str = if entry.bytes.is_empty() {
            entry.note.clone().unwrap_or_default()
        } else {
            format_hex_upper(&entry.bytes)
        };
        let ascii_str = if entry.bytes.is_empty() {
            entry.note.clone().unwrap_or_default()
        } else {
            format_ascii_clean(&entry.bytes, true)
        };
        let hex_for_copy = hex_str.clone();
        let ascii_for_copy = ascii_str.clone();

        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_3()
                .h(px(30.))
                .bg(p.bg_header)
                .border_t_1()
                .border_color(p.border)
                .font_family(platform_mono_font())
                .text_size(px(11.5))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_color(p.accent_hover)
                                .whitespace_nowrap()
                                .child(format!(
                                    "#{} {} [{} · {} B]",
                                    entry.id,
                                    entry.kind.tag(),
                                    entry.format_time(),
                                    entry.bytes.len()
                                )),
                        )
                        .child(
                            div()
                                .text_color(p.text_secondary)
                                .truncate()
                                .child(format!("HEX: {hex_str}  |  ASCII: {ascii_str}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            flat_button(
                                "btn-copy-hex",
                                "Copy HEX",
                                ButtonVariant::Secondary,
                                false,
                                p,
                            )
                            .h(px(22.))
                            .text_size(px(10.5))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        hex_for_copy.clone(),
                                    ));
                                    this.set_status("Copied frame HEX to clipboard.", false);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            flat_button(
                                "btn-copy-ascii",
                                "Copy ASCII",
                                ButtonVariant::Secondary,
                                false,
                                p,
                            )
                            .h(px(22.))
                            .text_size(px(10.5))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        ascii_for_copy.clone(),
                                    ));
                                    this.set_status("Copied frame ASCII to clipboard.", false);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            flat_button("btn-close-insp", "×", ButtonVariant::Ghost, false, p)
                                .h(px(22.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_entry_id = None;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    fn render_tx_composer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let is_hex = self.config.tx_mode == TxMode::Hex;
        let crc_open = self.active_menu == ActiveMenu::Checksum;
        let hist_open = self.active_menu == ActiveMenu::History;

        let raw_tx = self.tx_input.read(cx).text().to_string();
        let preview_result = build_tx_payload(
            &raw_tx,
            self.config.tx_mode,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        );

        let (preview_text, preview_color) = match &preview_result {
            Ok(bytes) if raw_tx.is_empty() => (
                format!(
                    "Mode: {} · CRC: {}{}",
                    self.config.tx_mode.label(),
                    self.config.checksum.label(),
                    if is_hex {
                        String::new()
                    } else {
                        format!(" · EOL: {}", self.config.line_ending.short_label())
                    }
                ),
                p.text_muted,
            ),
            Ok(bytes) => {
                let hex_preview = if bytes.len() > 24 {
                    format!("{} ...", format_hex_upper(&bytes[..24]))
                } else {
                    format_hex_upper(bytes)
                };
                (
                    format!("Frame ready ({} B): {}", bytes.len(), hex_preview),
                    p.text_secondary,
                )
            }
            Err(err) => (format!("Validation: {err}"), p.danger_hover),
        };

        div()
            .flex()
            .flex_col()
            .bg(p.bg_panel)
            .border_t_1()
            .border_color(p.border)
            // Optional active file transfer progress strip
            .when_some(self.file_transfer.clone(), |el, ft| {
                let pct = if ft.total_bytes > 0 {
                    (ft.sent_bytes * 100) / ft.total_bytes
                } else {
                    100
                };
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .h(px(26.))
                        .bg(p.bg_selected)
                        .border_b_1()
                        .border_color(p.border)
                        .text_size(px(11.5))
                        .text_color(p.text_primary)
                        .child(format!(
                            "Sending '{}': {} / {} bytes ({pct}%)",
                            ft.file_name, ft.sent_bytes, ft.total_bytes
                        ))
                        .child(
                            flat_button(
                                "btn-cancel-file",
                                "Cancel",
                                ButtonVariant::Danger,
                                false,
                                p,
                            )
                            .h(px(20.))
                            .text_size(px(10.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_file_transfer(cx);
                            })),
                        ),
                )
            })
            // TX options toolbar
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_1p5()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1()
                            // ASCII | HEX
                            .children([TxMode::Ascii, TxMode::Hex].iter().enumerate().map(
                                |(ix, &m)| {
                                    let active = self.config.tx_mode == m;
                                    flat_button(
                                        ("tx-mode", ix),
                                        m.label(),
                                        if active {
                                            ButtonVariant::ActiveToggle
                                        } else {
                                            ButtonVariant::Secondary
                                        },
                                        false,
                                        p,
                                    )
                                    .h(px(24.))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.config.tx_mode = m;
                                            let ph = Self::tx_placeholder_for(m);
                                            this.tx_input
                                                .update(cx, |i, cx| i.set_placeholder(ph, cx));
                                            this.persist_config();
                                            cx.notify();
                                        },
                                    ))
                                },
                            ))
                            .child(div().w(px(1.)).h(px(14.)).mx_0p5().bg(p.border))
                            // Line ending pills (disabled in HEX mode so binary packets stay pure)
                            .children(LineEnding::ALL.iter().enumerate().map(|(ix, &le)| {
                                let active = !is_hex && self.config.line_ending == le;
                                flat_button(
                                    ("tx-eol", ix),
                                    le.short_label(),
                                    if active {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    is_hex,
                                    p,
                                )
                                .h(px(24.))
                                .text_size(px(11.))
                                .when(!is_hex, |b| {
                                    b.on_click(cx.listener(move |this, _, _, cx| {
                                        this.config.line_ending = le;
                                        this.persist_config();
                                        cx.notify();
                                    }))
                                })
                            }))
                            .child(
                                flat_button(
                                    "btn-tx-esc",
                                    "Esc",
                                    if !is_hex && self.config.unescape_ascii {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    is_hex,
                                    p,
                                )
                                .h(px(24.))
                                .text_size(px(11.))
                                .when(!is_hex, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.config.unescape_ascii = !this.config.unescape_ascii;
                                        this.persist_config();
                                        cx.notify();
                                    }))
                                }),
                            )
                            .child(div().w(px(1.)).h(px(14.)).mx_0p5().bg(p.border))
                            // Checksum / CRC dropdown (opens upward above TX composer)
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        flat_button(
                                            "btn-crc-menu",
                                            format!("{} ▾", self.config.checksum.short_label()),
                                            if crc_open
                                                || self.config.checksum != ChecksumAlgo::None
                                            {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            false,
                                            p,
                                        )
                                        .debug_selector(|| "btn-crc-menu".to_string())
                                        .h(px(24.))
                                        .text_size(px(11.))
                                        .when(
                                            !crc_open,
                                            |b| {
                                                b.on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_menu(ActiveMenu::Checksum, cx);
                                                }))
                                            },
                                        ),
                                    )
                                    .when(crc_open, |wrap| {
                                        let list = div()
                                            .flex()
                                            .flex_col()
                                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                                this.active_menu = ActiveMenu::None;
                                                cx.notify();
                                            }))
                                            .children(ChecksumAlgo::ALL.iter().enumerate().map(
                                                |(ix, &algo)| {
                                                    let selected = self.config.checksum == algo;
                                                    div()
                                                        .id(("crc-opt", ix))
                                                        .px_2p5()
                                                        .py_1()
                                                        .cursor_pointer()
                                                        .text_size(px(12.))
                                                        .text_color(p.text_primary)
                                                        .bg(if selected {
                                                            p.bg_selected
                                                        } else {
                                                            gpui::transparent_black()
                                                        })
                                                        .hover(move |s| s.bg(p.bg_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.config.checksum = algo;
                                                                this.active_menu = ActiveMenu::None;
                                                                this.persist_config();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(algo.label())
                                                },
                                            ));
                                        wrap.child(div().absolute().left_0().bottom_full().child(
                                            floating_menu("crc-menu", 190., 240., true, p, list),
                                        ))
                                    }),
                            ),
                    )
                    // Right side of TX options: Periodic Auto-Send + History + Send File
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .w(px(64.))
                                    .h(px(24.))
                                    .child(self.periodic_input.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.text_muted)
                                    .mr_0p5()
                                    .child("ms"),
                            )
                            .child(
                                flat_button(
                                    "btn-periodic",
                                    if self.periodic_active {
                                        "Stop Timer"
                                    } else {
                                        "Auto-Send"
                                    },
                                    if self.periodic_active {
                                        ButtonVariant::Warning
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .h(px(24.))
                                .text_size(px(11.))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.toggle_periodic_send(cx);
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        flat_button(
                                            "btn-history-menu",
                                            "History ▾",
                                            if hist_open {
                                                ButtonVariant::ActiveToggle
                                            } else {
                                                ButtonVariant::Secondary
                                            },
                                            self.config.tx_history.is_empty(),
                                            p,
                                        )
                                        .h(px(24.))
                                        .text_size(px(11.))
                                        .when(
                                            !self.config.tx_history.is_empty() && !hist_open,
                                            |b| {
                                                b.on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_menu(ActiveMenu::History, cx);
                                                }))
                                            },
                                        ),
                                    )
                                    .when(
                                        hist_open && !self.config.tx_history.is_empty(),
                                        |wrap| {
                                            let list = div()
                                                .flex()
                                                .flex_col()
                                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                                    this.active_menu = ActiveMenu::None;
                                                    cx.notify();
                                                }))
                                                .children(
                                                    self.config.tx_history.iter().enumerate().map(
                                                        |(ix, item)| {
                                                            let val = item.clone();
                                                            div()
                                                                .id(("hist-opt", ix))
                                                                .px_2p5()
                                                                .py_1()
                                                                .cursor_pointer()
                                                                .font_family(platform_mono_font())
                                                                .text_size(px(11.5))
                                                                .text_color(p.text_primary)
                                                                .truncate()
                                                                .hover(move |s| s.bg(p.bg_hover))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        let chosen = val.clone();
                                                                        this.tx_input.update(
                                                                            cx,
                                                                            |i, cx| {
                                                                                i.set_text(
                                                                                    chosen, cx,
                                                                                );
                                                                            },
                                                                        );
                                                                        this.active_menu =
                                                                            ActiveMenu::None;
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(item.clone())
                                                        },
                                                    ),
                                                );
                                            wrap.child(
                                                div().absolute().left_0().bottom_full().child(
                                                    floating_menu(
                                                        "hist-menu",
                                                        260.,
                                                        220.,
                                                        true,
                                                        p,
                                                        list,
                                                    ),
                                                ),
                                            )
                                        },
                                    ),
                            )
                            .child(
                                flat_button(
                                    "btn-send-file",
                                    "Send File…",
                                    ButtonVariant::Secondary,
                                    !self.connection.is_open() || self.file_transfer.is_some(),
                                    p,
                                )
                                .h(px(24.))
                                .text_size(px(11.))
                                .when(
                                    self.connection.is_open() && self.file_transfer.is_none(),
                                    |b| {
                                        b.on_click(cx.listener(|this, _, _, cx| {
                                            this.prompt_and_send_file(cx);
                                        }))
                                    },
                                ),
                            ),
                    ),
            )
            // TX Input Row + SEND button
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .child(div().flex_1().h(px(32.)).child(self.tx_input.clone()))
                    .child(
                        flat_button(
                            "btn-send-now",
                            "Send",
                            ButtonVariant::Primary,
                            !self.connection.is_open() || preview_result.is_err(),
                            p,
                        )
                        .debug_selector(|| "btn-send-now".to_string())
                        .w(px(76.))
                        .h(px(32.))
                        .text_size(px(12.5))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.transmit_composer_payload(cx);
                        })),
                    ),
            )
            // Live TX frame validation & byte preview strip
            .child(
                div()
                    .px_3()
                    .pb_1p5()
                    .font_family(platform_mono_font())
                    .text_size(px(11.))
                    .text_color(preview_color)
                    .truncate()
                    .child(preview_text),
            )
    }

    fn render_quick_commands_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let editing_idx = self.editing_quick_idx;

        div()
            .flex()
            .flex_col()
            .w(px(254.))
            .h_full()
            .bg(p.bg_panel)
            .border_l_1()
            .border_color(p.border)
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .h(px(36.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(section_title("QUICK COMMANDS", p))
                    .child(
                        flat_button("btn-add-quick", "+ New", ButtonVariant::Secondary, false, p)
                            .h(px(22.))
                            .text_size(px(11.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let next_n = this.config.quick_commands.len() + 1;
                                this.config.quick_commands.push(QuickCommand {
                                    name: format!("Preset {next_n}"),
                                    payload: "AT".to_string(),
                                    mode: TxMode::Ascii,
                                    line_ending: LineEnding::CrLf,
                                    checksum: ChecksumAlgo::None,
                                });
                                let new_idx = this.config.quick_commands.len() - 1;
                                this.persist_config();
                                this.editing_quick_idx = None;
                                this.open_quick_editor(new_idx, cx);
                            })),
                    ),
            )
            // Scrollable list of quick commands
            .child(
                div()
                    .id("quick-commands-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .children(
                        self.config
                            .quick_commands
                            .iter()
                            .enumerate()
                            .map(|(idx, cmd)| {
                                let is_editing = editing_idx == Some(idx);
                                let badge = if cmd.checksum != ChecksumAlgo::None {
                                    format!("{} · {}", cmd.mode.label(), cmd.checksum.label())
                                } else if cmd.mode == TxMode::Ascii {
                                    format!("ASCII · {}", cmd.line_ending.short_label())
                                } else {
                                    "HEX".to_string()
                                };

                                div()
                                    .id(("quick-card", idx))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .p_2()
                                    .rounded(px(3.))
                                    .border_1()
                                    .border_color(if is_editing {
                                        p.border_focus
                                    } else {
                                        p.border
                                    })
                                    .bg(p.bg_surface)
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(p.text_primary)
                                                    .truncate()
                                                    .child(cmd.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.))
                                                    .text_color(p.text_muted)
                                                    .whitespace_nowrap()
                                                    .child(badge),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_family(platform_mono_font())
                                            .text_size(px(11.))
                                            .text_color(p.text_secondary)
                                            .truncate()
                                            .child(if cmd.payload.is_empty() {
                                                "(empty)".to_string()
                                            } else {
                                                cmd.payload.clone()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_1()
                                            .mt_0p5()
                                            .child(
                                                flat_button(
                                                    ("q-send", idx),
                                                    "Send",
                                                    ButtonVariant::Primary,
                                                    false,
                                                    p,
                                                )
                                                .flex_1()
                                                .h(px(22.))
                                                .text_size(px(11.))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.execute_quick_command(idx, cx);
                                                })),
                                            )
                                            .child(
                                                flat_button(
                                                    ("q-edit", idx),
                                                    if is_editing { "Close" } else { "Edit" },
                                                    if is_editing {
                                                        ButtonVariant::ActiveToggle
                                                    } else {
                                                        ButtonVariant::Secondary
                                                    },
                                                    false,
                                                    p,
                                                )
                                                .h(px(22.))
                                                .text_size(px(11.))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_quick_editor(idx, cx);
                                                })),
                                            )
                                            .child(
                                                flat_button(
                                                    ("q-del", idx),
                                                    "×",
                                                    ButtonVariant::Ghost,
                                                    false,
                                                    p,
                                                )
                                                .h(px(22.))
                                                .px_1p5()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if idx < this.config.quick_commands.len() {
                                                        this.config.quick_commands.remove(idx);
                                                        if this.editing_quick_idx == Some(idx) {
                                                            this.editing_quick_idx = None;
                                                        } else if let Some(ed) =
                                                            this.editing_quick_idx
                                                            && ed > idx
                                                        {
                                                            this.editing_quick_idx = Some(ed - 1);
                                                        }
                                                        this.persist_config();
                                                        cx.notify();
                                                    }
                                                })),
                                            ),
                                    )
                            }),
                    ),
            )
            // Inline editor drawer when a Quick Command is selected for editing
            .when_some(editing_idx, |el, idx| {
                let Some(slot) = self.config.quick_commands.get(idx).cloned() else {
                    return el;
                };
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .p_2p5()
                        .bg(p.bg_header)
                        .border_t_1()
                        .border_color(p.border)
                        .child(section_title("EDIT MACRO SLOT", p))
                        .child(div().h(px(26.)).child(self.quick_name_input.clone()))
                        .child(div().h(px(26.)).child(self.quick_payload_input.clone()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    flat_button(
                                        "q-edit-mode",
                                        slot.mode.label(),
                                        ButtonVariant::Secondary,
                                        false,
                                        p,
                                    )
                                    .h(px(23.))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(s) = this.config.quick_commands.get_mut(idx)
                                            {
                                                s.mode = match s.mode {
                                                    TxMode::Ascii => TxMode::Hex,
                                                    TxMode::Hex => TxMode::Ascii,
                                                };
                                                this.persist_config();
                                                cx.notify();
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    flat_button(
                                        "q-edit-eol",
                                        format!("EOL: {}", slot.line_ending.short_label()),
                                        ButtonVariant::Secondary,
                                        slot.mode == TxMode::Hex,
                                        p,
                                    )
                                    .h(px(23.))
                                    .text_size(px(11.))
                                    .when(
                                        slot.mode == TxMode::Ascii,
                                        |b| {
                                            b.on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(s) =
                                                    this.config.quick_commands.get_mut(idx)
                                                {
                                                    let pos = LineEnding::ALL
                                                        .iter()
                                                        .position(|&x| x == s.line_ending)
                                                        .unwrap_or(0);
                                                    s.line_ending = LineEnding::ALL
                                                        [(pos + 1) % LineEnding::ALL.len()];
                                                    this.persist_config();
                                                    cx.notify();
                                                }
                                            }))
                                        },
                                    ),
                                )
                                .child(
                                    flat_button(
                                        "q-edit-crc",
                                        slot.checksum.label(),
                                        ButtonVariant::Secondary,
                                        false,
                                        p,
                                    )
                                    .flex_1()
                                    .h(px(23.))
                                    .text_size(px(10.5))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(s) = this.config.quick_commands.get_mut(idx)
                                            {
                                                let pos = ChecksumAlgo::ALL
                                                    .iter()
                                                    .position(|&x| x == s.checksum)
                                                    .unwrap_or(0);
                                                s.checksum = ChecksumAlgo::ALL
                                                    [(pos + 1) % ChecksumAlgo::ALL.len()];
                                                this.persist_config();
                                                cx.notify();
                                            }
                                        },
                                    )),
                                ),
                        ),
                )
            })
    }

    fn render_status_footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let status_fg = if self.status_is_error {
            p.danger_hover
        } else {
            p.text_secondary
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .h(px(26.))
            .bg(p.bg_header)
            .border_t_1()
            .border_color(p.border)
            .text_size(px(11.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(status_fg)
                    .truncate()
                    .child(self.status_message.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .font_family(platform_mono_font())
                    .text_color(p.text_secondary)
                    .whitespace_nowrap()
                    .child(format!(
                        "RX {} ({} B / {} pkt)",
                        format_rate(self.rx_rate_bps),
                        self.log_buffer.rx_bytes,
                        self.log_buffer.rx_frames
                    ))
                    .child(format!(
                        "TX {} ({} B / {} pkt)",
                        format_rate(self.tx_rate_bps),
                        self.log_buffer.tx_bytes,
                        self.log_buffer.tx_frames
                    ))
                    .child(
                        div()
                            .id("btn-reset-counters")
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(2.))
                            .cursor_pointer()
                            .text_color(p.text_muted)
                            .hover(move |s| s.bg(p.bg_hover).text_color(p.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.log_buffer.reset_counters();
                                this.last_rx_bytes_sample = 0;
                                this.last_tx_bytes_sample = 0;
                                this.rx_rate_bps = 0.0;
                                this.tx_rate_bps = 0.0;
                                this.set_status("Reset RX/TX byte and packet counters.", false);
                                cx.notify();
                            }))
                            .child("Reset"),
                    ),
            )
    }
}

impl Render for SerialWorkspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let inspector = self.render_selected_frame_inspector(cx);

        div()
            .id("serial-workspace-root")
            .key_context("SerialWorkspace")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.text_primary)
            // Keyboard actions
            .on_action(cx.listener(|this, _: &ToggleConnection, _, cx| {
                this.toggle_connection(cx);
            }))
            .on_action(cx.listener(|this, _: &ClearTerminal, _, cx| {
                this.clear_terminal(cx);
            }))
            .on_action(cx.listener(|this, _: &TransmitNow, _, cx| {
                this.transmit_composer_payload(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusFilterInput, window, cx| {
                window.focus(&this.filter_input.focus_handle(cx));
            }))
            .on_action(cx.listener(|this, _: &FocusTxInput, window, cx| {
                window.focus(&this.tx_input.focus_handle(cx));
            }))
            .on_action(cx.listener(|this, _: &RefreshPortList, _, cx| {
                this.refresh_ports(cx);
            }))
            .on_action(cx.listener(|this, _: &ExportTextLog, _, cx| {
                this.prompt_save_log(false, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleThemeMode, _, cx| {
                this.toggle_theme(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseActiveMenu, _, cx| {
                this.active_menu = ActiveMenu::None;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_this, _, _window, _cx| {}))
            // 1. Header bar
            .child(self.render_top_header(cx))
            // 2. Main 3-pane body
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(self.render_left_sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(self.render_monitor_toolbar(cx))
                            .child(self.render_terminal_log(cx))
                            .when_some(inspector, |el, insp| el.child(insp))
                            .child(self.render_tx_composer(cx)),
                    )
                    .when(self.config.show_quick_panel, |el| {
                        el.child(self.render_quick_commands_sidebar(cx))
                    }),
            )
            // 3. Bottom status bar
            .child(self.render_status_footer(cx))
    }
}
