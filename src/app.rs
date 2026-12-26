//! Ultra-compact, daylight-first GPUI workspace supporting Direct Send Mode and interactive Terminal Mode,
//! runtime Chinese/English switching, Light/Dark monochrome themes, and 10 character encodings.

use crate::config::{
    BAUD_RATE_PRESETS, DataBitsSetting, FlowControlSetting, ParitySetting, QuickCommand,
    StopBitsSetting, WorkMode, WorkspaceConfig,
};
use crate::framing::{EntryKind, FrameAccumulator, FramingMode, LogBuffer, LogEntry};
use crate::i18n::I18n;
use crate::protocol::{
    CharEncoding, ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload_encoded,
    encode_text_with_encoding, format_hex_upper, format_rate, format_text_encoded,
};
use crate::serial::{
    IoCommand, IoEvent, ModemLines, PortInfoEntry, SerialSession, VIRTUAL_LOOPBACK_PORT,
    discover_ports,
};
use crate::terminal::TerminalScreen;
use crate::text_input::{FlatTextInput, TextInputEvent, platform_mono_font};
use crate::theme::Palette;
use crate::ui_widgets::{
    ButtonVariant, DisplayRow, build_display_rows_encoded, flat_button, floating_menu,
    segmented_item, segmented_track, signal_pill,
};
use gpui::{
    App, Bounds, ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    InteractiveElement, IntoElement, KeyBinding, LayoutId, MouseButton, ParentElement,
    PathPromptOptions, Pixels, Point, Render, ScrollStrategy, StatefulInteractiveElement, Style,
    Styled, Subscription, Task, UTF16Selection, UniformListScrollHandle, Window, actions, div,
    prelude::*, px, size, uniform_list,
};
use std::collections::VecDeque;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_PAUSED_QUEUE: usize = 5_000;
const MAX_SEND_FILE_BYTES: u64 = 32 * 1024 * 1024;
const WRAP_COLUMN_WIDTH: usize = 96;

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
        ToggleLanguage,
        SwitchWorkMode,
        CloseActiveMenu,
        QuitApp,
    ]
);

actions!(
    terminal_capture,
    [
        TermEnter,
        TermBackspace,
        TermTab,
        TermUp,
        TermDown,
        TermLeft,
        TermRight,
        TermCtrlC,
        TermCtrlD,
        TermCtrlZ,
        TermPaste,
        TermCopyAll,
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
        KeyBinding::new("cmd-t", SwitchWorkMode, Some("SerialWorkspace")),
        KeyBinding::new("cmd-q", QuitApp, None),
        // Windows & Linux shortcuts
        KeyBinding::new("ctrl-enter", TransmitNow, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-k", ClearTerminal, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-d", ToggleConnection, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-f", FocusFilterInput, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-l", FocusTxInput, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-r", RefreshPortList, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-s", ExportTextLog, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-t", SwitchWorkMode, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-q", QuitApp, None),
        // Interactive Terminal Mode keystrokes
        KeyBinding::new("enter", TermEnter, Some("TerminalCapture")),
        KeyBinding::new("backspace", TermBackspace, Some("TerminalCapture")),
        KeyBinding::new("delete", TermBackspace, Some("TerminalCapture")),
        KeyBinding::new("tab", TermTab, Some("TerminalCapture")),
        KeyBinding::new("up", TermUp, Some("TerminalCapture")),
        KeyBinding::new("down", TermDown, Some("TerminalCapture")),
        KeyBinding::new("left", TermLeft, Some("TerminalCapture")),
        KeyBinding::new("right", TermRight, Some("TerminalCapture")),
        KeyBinding::new("ctrl-c", TermCtrlC, Some("TerminalCapture")),
        KeyBinding::new("ctrl-d", TermCtrlD, Some("TerminalCapture")),
        KeyBinding::new("ctrl-z", TermCtrlZ, Some("TerminalCapture")),
        KeyBinding::new("cmd-v", TermPaste, Some("TerminalCapture")),
        KeyBinding::new("ctrl-v", TermPaste, Some("TerminalCapture")),
        KeyBinding::new("ctrl-shift-v", TermPaste, Some("TerminalCapture")),
        KeyBinding::new("cmd-c", TermCopyAll, Some("TerminalCapture")),
        KeyBinding::new("ctrl-shift-c", TermCopyAll, Some("TerminalCapture")),
    ]);
}

/// Hidden IME/keyboard capture entity powering real-time keystroke transmission in Terminal Mode.
#[derive(Debug, Clone)]
pub enum TerminalInputEvent {
    SendText(String),
    SendRaw(&'static [u8]),
    SendEnter,
    CopyTranscript,
}

pub struct TerminalInputCapture {
    focus_handle: FocusHandle,
    marked_text: String,
}

impl EventEmitter<TerminalInputEvent> for TerminalInputCapture {}

impl Focusable for TerminalInputCapture {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalInputCapture {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            marked_text: String::new(),
        }
    }
}

impl EntityInputHandler for TerminalInputCapture {
    fn text_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let len = self.marked_text.encode_utf16().count();
        actual_range.replace(0..len);
        Some(self.marked_text.clone())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self.marked_text.encode_utf16().count();
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if self.marked_text.is_empty() {
            None
        } else {
            Some(0..self.marked_text.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_text.clear();
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text.clear();
        if !new_text.is_empty() {
            cx.emit(TerminalInputEvent::SendText(new_text.to_string()));
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = new_text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, size(px(2.), px(16.))))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

struct TerminalInputHook {
    capture: Entity<TerminalInputCapture>,
}

impl IntoElement for TerminalInputHook {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TerminalInputHook {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(1.).into();
        style.size.height = px(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.capture.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.capture.clone()),
            cx,
        );
    }
}

impl Render for TerminalInputCapture {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("TerminalCapture")
            .track_focus(&self.focus_handle)
            .size(px(1.))
            .on_action(cx.listener(|_, _: &TermEnter, _, cx| {
                cx.emit(TerminalInputEvent::SendEnter);
            }))
            .on_action(cx.listener(|_, _: &TermBackspace, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x08]));
            }))
            .on_action(cx.listener(|_, _: &TermTab, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\t"));
            }))
            .on_action(cx.listener(|_, _: &TermUp, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[A"));
            }))
            .on_action(cx.listener(|_, _: &TermDown, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[B"));
            }))
            .on_action(cx.listener(|_, _: &TermLeft, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[D"));
            }))
            .on_action(cx.listener(|_, _: &TermRight, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[C"));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlC, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x03]));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlD, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x04]));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlZ, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x1a]));
            }))
            .on_action(cx.listener(|_, _: &TermPaste, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text())
                    && !text.is_empty()
                {
                    cx.emit(TerminalInputEvent::SendText(text));
                }
            }))
            .on_action(cx.listener(|_, _: &TermCopyAll, _, cx| {
                cx.emit(TerminalInputEvent::CopyTranscript);
            }))
            .child(TerminalInputHook {
                capture: cx.entity(),
            })
    }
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
    SerialParams,
    Encoding,
    Framing,
    Save,
    LineEnding,
    Checksum,
    History,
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

    // Hardware pin levels
    pub dtr_level: bool,
    pub rts_level: bool,
    pub modem_lines: ModemLines,

    // Direct Mode framing + ring buffer + display cache
    pub accumulator: FrameAccumulator,
    pub log_buffer: LogBuffer,
    pub paused: bool,
    pub paused_queue: VecDeque<LogEntry>,
    pub paused_terminal_bytes: Vec<u8>,
    pub filter_query: String,
    pub display_rows: Vec<DisplayRow>,
    pub display_dirty: bool,
    pub selected_entry_id: Option<u64>,
    pub log_scroll: UniformListScrollHandle,

    // Interactive Terminal Mode screen buffer
    pub terminal_screen: TerminalScreen,
    pub terminal_scroll: UniformListScrollHandle,
    pub terminal_capture: Entity<TerminalInputCapture>,

    // Live throughput meters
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
        let t = I18n::new(config.lang);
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
        let tx_placeholder = Self::tx_placeholder_for(config.tx_mode, t);

        let port_input =
            cx.new(|cx| FlatTextInput::new(cx, t.port_placeholder(), port_str, true, palette));
        let baud_input =
            cx.new(|cx| FlatTextInput::new(cx, t.baud_placeholder(), baud_str, true, palette));
        let filter_input =
            cx.new(|cx| FlatTextInput::new(cx, t.filter_placeholder(), "", false, palette));
        let tx_input = cx.new(|cx| FlatTextInput::new(cx, tx_placeholder, "", true, palette));
        let periodic_input = cx.new(|cx| FlatTextInput::new(cx, "ms", periodic_str, true, palette));
        let quick_name_input = cx.new(|cx| FlatTextInput::new(cx, "Name", "", false, palette));
        let quick_payload_input = cx.new(|cx| FlatTextInput::new(cx, "Payload", "", true, palette));
        let terminal_capture = cx.new(TerminalInputCapture::new);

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
                        this.baud_input.update(cx, |i, cx| i.set_invalid(false, cx));
                        this.persist_config();
                    } else {
                        this.baud_input.update(cx, |i, cx| i.set_invalid(true, cx));
                    }
                    cx.notify();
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
                TextInputEvent::Changed(txt) => {
                    this.history_cursor = None;
                    this.sync_tx_validation_border(txt, cx);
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
                if let TextInputEvent::Changed(text) | TextInputEvent::Submitted(text) = ev {
                    if let Ok(ms) = text.trim().parse::<u64>()
                        && (10..=3_600_000).contains(&ms)
                    {
                        this.config.periodic_interval_ms = ms;
                        this.periodic_input
                            .update(cx, |i, cx| i.set_invalid(false, cx));
                        this.persist_config();
                        if this.periodic_active {
                            this.restart_periodic_timer(cx);
                        }
                    } else {
                        this.periodic_input
                            .update(cx, |i, cx| i.set_invalid(true, cx));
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

        subscriptions.push(cx.subscribe(
            &terminal_capture,
            |this, _, ev: &TerminalInputEvent, cx| match ev {
                TerminalInputEvent::SendText(txt) => {
                    this.send_terminal_live_text(txt, cx);
                }
                TerminalInputEvent::SendRaw(raw) => {
                    this.send_terminal_raw_bytes(raw, cx);
                }
                TerminalInputEvent::SendEnter => {
                    let eol = if this.config.line_ending == LineEnding::None {
                        &b"\r"[..]
                    } else {
                        this.config.line_ending.bytes()
                    };
                    this.send_terminal_raw_bytes(eol, cx);
                }
                TerminalInputEvent::CopyTranscript => {
                    this.copy_all_logs(cx);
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
        let ready_msg = t.ready().to_string();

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
            paused_terminal_bytes: Vec::new(),
            filter_query: String::new(),
            display_rows: Vec::new(),
            display_dirty: false,
            selected_entry_id: None,
            log_scroll: UniformListScrollHandle::new(),
            terminal_screen: TerminalScreen::default(),
            terminal_scroll: UniformListScrollHandle::new(),
            terminal_capture,
            last_rate_sample: Instant::now(),
            last_rx_bytes_sample: 0,
            last_tx_bytes_sample: 0,
            rx_rate_bps: 0.0,
            tx_rate_bps: 0.0,
            status_message: ready_msg,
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

    pub fn i18n(&self) -> I18n {
        I18n::new(self.config.lang)
    }

    fn tx_placeholder_for(mode: TxMode, t: I18n) -> &'static str {
        match mode {
            TxMode::Ascii => t.tx_ascii_placeholder(),
            TxMode::Hex => t.tx_hex_placeholder(),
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

    fn sync_tx_validation_border(&mut self, raw: &str, cx: &mut Context<Self>) {
        let invalid = !raw.is_empty()
            && build_tx_payload_encoded(
                raw,
                self.config.tx_mode,
                self.config.encoding,
                self.config.line_ending,
                self.config.checksum,
                self.config.unescape_ascii,
            )
            .is_err();
        self.tx_input.update(cx, |i, cx| i.set_invalid(invalid, cx));
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.config.theme = self.config.theme.toggle();
        let palette = self.palette();
        for input in [
            &self.port_input,
            &self.baud_input,
            &self.filter_input,
            &self.tx_input,
            &self.periodic_input,
            &self.quick_name_input,
            &self.quick_payload_input,
        ] {
            input.update(cx, |i, cx| i.set_palette(palette, cx));
        }
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_language(&mut self, cx: &mut Context<Self>) {
        self.config.lang = self.config.lang.toggle();
        let t = self.i18n();
        let tx_ph = Self::tx_placeholder_for(self.config.tx_mode, t);
        self.port_input
            .update(cx, |i, cx| i.set_placeholder(t.port_placeholder(), cx));
        self.baud_input
            .update(cx, |i, cx| i.set_placeholder(t.baud_placeholder(), cx));
        self.filter_input
            .update(cx, |i, cx| i.set_placeholder(t.filter_placeholder(), cx));
        self.tx_input
            .update(cx, |i, cx| i.set_placeholder(tx_ph, cx));
        self.persist_config();
        cx.notify();
    }

    pub fn set_work_mode(&mut self, mode: WorkMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.work_mode != mode {
            self.config.work_mode = mode;
            self.persist_config();
        }
        if mode == WorkMode::Terminal {
            window.focus(&self.terminal_capture.focus_handle(cx));
        } else {
            window.focus(&self.tx_input.focus_handle(cx));
        }
        cx.notify();
    }

    pub fn set_encoding(&mut self, encoding: CharEncoding, cx: &mut Context<Self>) {
        self.config.encoding = encoding;
        self.active_menu = ActiveMenu::None;
        self.display_dirty = true;
        self.rebuild_display_rows_if_needed();
        let raw_tx = self.tx_input.read(cx).text().to_string();
        self.sync_tx_validation_border(&raw_tx, cx);
        self.persist_config();
        cx.notify();
    }

    pub fn send_terminal_live_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.connection.is_open() {
            self.set_status("Port closed.", true);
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
        if !self.connection.is_open() || raw.is_empty() {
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
        self.active_menu = ActiveMenu::None;
        let baud_txt = self.baud_input.read(cx).text().trim().to_string();
        match baud_txt.parse::<u32>() {
            Ok(rate) if (50..=20_000_000).contains(&rate) => {
                self.config.serial.baud_rate = rate;
                self.baud_input.update(cx, |i, cx| i.set_invalid(false, cx));
            }
            _ => {
                self.baud_input.update(cx, |i, cx| i.set_invalid(true, cx));
                self.set_status(
                    format!("Invalid baud rate '{baud_txt}' (50..20000000)"),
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
            self.set_status("Offline", false);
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
                self.set_status(format!("{port_name}: {error}"), true);
            }
            IoEvent::Rx { bytes, timestamp } => {
                if self.paused {
                    if self.paused_terminal_bytes.len() < 1024 * 1024 {
                        self.paused_terminal_bytes.extend_from_slice(&bytes);
                    }
                } else {
                    self.terminal_screen
                        .feed_bytes(&bytes, self.config.encoding);
                    self.scroll_terminal_to_bottom();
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
                if self.config.terminal_local_echo && !bytes.is_empty() && !self.paused {
                    self.terminal_screen
                        .feed_bytes(&bytes, self.config.encoding);
                    self.scroll_terminal_to_bottom();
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

    fn scroll_terminal_to_bottom(&mut self) {
        if self.config.auto_scroll {
            let count = self.terminal_screen.total_lines(true);
            if count > 0 {
                self.terminal_scroll
                    .scroll_to_item(count - 1, ScrollStrategy::Bottom);
            }
        }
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
                dirty = true;
            }
            self.rx_rate_bps = new_rx_rate;
            self.tx_rate_bps = new_tx_rate;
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
        if !self.paused {
            if !self.paused_terminal_bytes.is_empty() {
                let pending = std::mem::take(&mut self.paused_terminal_bytes);
                self.terminal_screen
                    .feed_bytes(&pending, self.config.encoding);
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
                self.rebuild_display_rows_if_needed();
                if self.config.auto_scroll && !self.display_rows.is_empty() {
                    self.log_scroll
                        .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
                }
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

        if self.config.auto_scroll && !self.display_rows.is_empty() {
            self.log_scroll
                .scroll_to_item(self.display_rows.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn entry_matches_filter(&self, entry: &LogEntry) -> bool {
        if self.filter_query.is_empty() {
            return true;
        }
        let q = self.filter_query.to_lowercase();
        let body = entry
            .render_body_encoded(
                self.config.display_mode,
                self.config.encoding,
                self.config.show_control_tokens,
            )
            .to_lowercase();
        if body.contains(&q) {
            return true;
        }
        format_hex_upper(&entry.bytes).to_lowercase().contains(&q)
    }

    pub fn rebuild_display_rows_if_needed(&mut self) {
        if !self.display_dirty {
            return;
        }
        self.display_rows.clear();
        for entry in self.log_buffer.entries() {
            if self.entry_matches_filter(entry) {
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
        self.paused_terminal_bytes.clear();
        self.display_rows.clear();
        self.display_dirty = false;
        self.selected_entry_id = None;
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
            self.set_status("BREAK (50 ms)", false);
        } else {
            self.set_status("Port closed.", true);
        }
        cx.notify();
    }

    pub fn transmit_composer_payload(&mut self, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).text().to_string();
        if raw.is_empty()
            && (self.config.tx_mode == TxMode::Hex || self.config.line_ending == LineEnding::None)
        {
            self.set_status("Empty payload.", true);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Port closed.", true);
            cx.notify();
            return;
        }

        match build_tx_payload_encoded(
            &raw,
            self.config.tx_mode,
            self.config.encoding,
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
                    self.tx_input.update(cx, |i, cx| i.set_invalid(false, cx));
                }
            }
            Err(err) => {
                self.tx_input.update(cx, |i, cx| i.set_invalid(true, cx));
                self.set_status(format!("{err}"), true);
            }
        }
        cx.notify();
    }

    pub fn execute_quick_command(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
            self.load_quick_into_composer(&cmd, cx);
            self.set_status(format!("Loaded '{}'", cmd.name), true);
            cx.notify();
            return;
        }

        match build_tx_payload_encoded(
            &cmd.payload,
            cmd.mode,
            self.config.encoding,
            cmd.line_ending,
            cmd.checksum,
            false,
        ) {
            Ok(bytes) => {
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    self.set_status(format!("Sent '{}'", cmd.name), false);
                }
            }
            Err(err) => {
                self.set_status(format!("{}: {err}", cmd.name), true);
            }
        }
        cx.notify();
    }

    fn load_quick_into_composer(&mut self, cmd: &QuickCommand, cx: &mut Context<Self>) {
        self.config.tx_mode = cmd.mode;
        self.config.line_ending = cmd.line_ending;
        self.config.checksum = cmd.checksum;
        let placeholder = Self::tx_placeholder_for(cmd.mode, self.i18n());
        let payload = cmd.payload.clone();
        self.tx_input.update(cx, |i, cx| {
            i.set_placeholder(placeholder, cx);
            i.set_text(payload, cx);
            i.set_invalid(false, cx);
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
            input.set_text(text.clone(), cx);
        });
        self.sync_tx_validation_border(&text, cx);
        cx.notify();
    }

    pub fn toggle_periodic_send(&mut self, cx: &mut Context<Self>) {
        if self.periodic_active {
            self.stop_periodic_send();
            self.set_status("Timer stopped.", false);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Open port first.", true);
            cx.notify();
            return;
        }

        let raw = self.tx_input.read(cx).text().to_string();
        if raw.is_empty() {
            self.set_status("Enter payload for timer.", true);
            cx.notify();
            return;
        }
        if let Err(err) = build_tx_payload_encoded(
            &raw,
            self.config.tx_mode,
            self.config.encoding,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        ) {
            self.tx_input.update(cx, |i, cx| i.set_invalid(true, cx));
            self.set_status(format!("{err}"), true);
            cx.notify();
            return;
        }

        let ms_txt = self.periodic_input.read(cx).text().trim().to_string();
        let Ok(ms) = ms_txt.parse::<u64>() else {
            self.periodic_input
                .update(cx, |i, cx| i.set_invalid(true, cx));
            self.set_status("Invalid interval (10..3600000 ms)", true);
            cx.notify();
            return;
        };
        if !(10..=3_600_000).contains(&ms) {
            self.periodic_input
                .update(cx, |i, cx| i.set_invalid(true, cx));
            self.set_status("Interval must be 10..3600000 ms", true);
            cx.notify();
            return;
        }

        self.config.periodic_interval_ms = ms;
        self.periodic_active = true;
        self.restart_periodic_timer(cx);
        self.set_status(format!("Loop: {ms} ms"), false);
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
        self.active_menu = ActiveMenu::None;
        let is_empty = if self.config.work_mode == WorkMode::Terminal && !raw_binary {
            self.terminal_screen.is_empty() && self.log_buffer.is_empty()
        } else {
            self.log_buffer.is_empty()
        };
        if is_empty {
            self.set_status("Log is empty.", true);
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
                self.set_status("Empty.", true);
                cx.notify();
                return;
            };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.set_status("Copied to clipboard.", false);
        cx.notify();
    }

    fn toggle_menu(&mut self, menu: ActiveMenu, cx: &mut Context<Self>) {
        self.active_menu = if self.active_menu == menu {
            ActiveMenu::None
        } else {
            menu
        };
        cx.notify();
    }

    fn open_quick_editor(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.editing_quick_idx == Some(idx) {
            self.editing_quick_idx = None;
            cx.notify();
            return;
        }
        if let Some(cmd) = self.config.quick_commands.get(idx).cloned() {
            self.editing_quick_idx = None;
            self.quick_name_input
                .update(cx, |i, cx| i.set_text(cmd.name, cx));
            self.quick_payload_input
                .update(cx, |i, cx| i.set_text(cmd.payload, cx));
            self.editing_quick_idx = Some(idx);
            cx.notify();
        }
    }

    // =========================================================================
    // COMPACT UI RENDERERS
    // =========================================================================

    /// Row 1: Single 34px Top Control Bar (Port, Baud, 8N1 Popover, Open/Close | Mode, Encoding, Theme, Lang)
    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let locked = self.connection.is_busy();
        let port_open = self.active_menu == ActiveMenu::Port;
        let baud_open = self.active_menu == ActiveMenu::Baud;
        let cfg_open = self.active_menu == ActiveMenu::SerialParams;
        let enc_open = self.active_menu == ActiveMenu::Encoding;

        let (conn_label, conn_variant) = match &self.connection {
            ConnectionState::Disconnected => (t.open(), ButtonVariant::Primary),
            ConnectionState::Connecting => (t.connecting(), ButtonVariant::Warning),
            ConnectionState::Connected => (t.close(), ButtonVariant::Danger),
            ConnectionState::Reconnecting { .. } => (t.cancel_reconnect(), ButtonVariant::Warning),
        };

        let theme_label = match self.config.theme {
            crate::config::ThemeMode::Light => t.theme_dark(),
            crate::config::ThemeMode::Dark => t.theme_light(),
        };

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(5.))
            .px_2()
            .py(px(5.))
            .bg(p.bg_header)
            .border_b_1()
            .border_color(p.border)
            // Left cluster: Port + Refresh + Baud + 8N1 + Open/Close
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    // Port combo-box
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .h(px(24.))
                            .when(locked, |el| el.opacity(0.6))
                            .child(div().w(px(142.)).h_full().child(self.port_input.clone()))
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
                                            .w(px(22.))
                                            .h_full()
                                            .rounded(px(3.))
                                            .border_1()
                                            .border_color(if port_open {
                                                p.border_focus
                                            } else {
                                                p.border
                                            })
                                            .bg(p.bg_surface)
                                            .text_size(px(10.))
                                            .text_color(p.text_secondary)
                                            .when(!locked, |el| {
                                                el.cursor_pointer().hover(move |s| s.bg(p.bg_hover))
                                            })
                                            .when(!locked && !port_open, |el| {
                                                el.on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_menu(ActiveMenu::Port, cx);
                                                }))
                                            })
                                            .child("▾"),
                                    )
                                    .when(port_open && !locked, |wrap| {
                                        let list = div()
                                            .flex()
                                            .flex_col()
                                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                                this.active_menu = ActiveMenu::None;
                                                cx.notify();
                                            }))
                                            .children(self.ports.iter().enumerate().map(
                                                |(ix, port)| {
                                                    let name = port.name.clone();
                                                    let sub = port.subtitle.clone();
                                                    let sel = name == self.config.serial.port_name;
                                                    div()
                                                        .id(("port-opt", ix))
                                                        .flex()
                                                        .flex_col()
                                                        .px_2()
                                                        .py_1()
                                                        .cursor_pointer()
                                                        .bg(if sel {
                                                            p.bg_selected
                                                        } else {
                                                            gpui::transparent_black()
                                                        })
                                                        .hover(move |s| s.bg(p.bg_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.config.serial.port_name =
                                                                    name.clone();
                                                                this.port_input.update(
                                                                    cx,
                                                                    |i, cx| {
                                                                        i.set_text(name.clone(), cx)
                                                                    },
                                                                );
                                                                this.active_menu = ActiveMenu::None;
                                                                this.persist_config();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(
                                                            div()
                                                                .font_family(platform_mono_font())
                                                                .text_size(px(11.5))
                                                                .text_color(p.text_primary)
                                                                .truncate()
                                                                .child(port.name.clone()),
                                                        )
                                                        .when(!sub.is_empty(), |r| {
                                                            r.child(
                                                                div()
                                                                    .text_size(px(10.))
                                                                    .text_color(p.text_muted)
                                                                    .truncate()
                                                                    .child(sub),
                                                            )
                                                        })
                                                },
                                            ));
                                        wrap.child(div().absolute().left_0().top_full().child(
                                            floating_menu("port-menu", 260., 260., false, p, list),
                                        ))
                                    }),
                            ),
                    )
                    // Compact refresh icon button
                    .child(
                        flat_button("btn-refresh", "↻", ButtonVariant::Secondary, locked, p)
                            .w(px(24.))
                            .h(px(24.))
                            .px_0()
                            .when(!locked, |b| {
                                b.on_click(cx.listener(|this, _, _, cx| this.refresh_ports(cx)))
                            }),
                    )
                    // Baud rate combo-box
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .h(px(24.))
                            .when(locked, |el| el.opacity(0.6))
                            .child(div().w(px(72.)).h_full().child(self.baud_input.clone()))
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
                                            .w(px(20.))
                                            .h_full()
                                            .rounded(px(3.))
                                            .border_1()
                                            .border_color(if baud_open {
                                                p.border_focus
                                            } else {
                                                p.border
                                            })
                                            .bg(p.bg_surface)
                                            .text_size(px(10.))
                                            .text_color(p.text_secondary)
                                            .when(!locked, |el| {
                                                el.cursor_pointer().hover(move |s| s.bg(p.bg_hover))
                                            })
                                            .when(!locked && !baud_open, |el| {
                                                el.on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_menu(ActiveMenu::Baud, cx);
                                                }))
                                            })
                                            .child("▾"),
                                    )
                                    .when(baud_open && !locked, |wrap| {
                                        let list = div()
                                            .flex()
                                            .flex_col()
                                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                                this.active_menu = ActiveMenu::None;
                                                cx.notify();
                                            }))
                                            .children(BAUD_RATE_PRESETS.iter().enumerate().map(
                                                |(ix, &rate)| {
                                                    let sel = rate == self.config.serial.baud_rate;
                                                    div()
                                                        .id(("baud-opt", ix))
                                                        .px_2()
                                                        .py(px(3.))
                                                        .cursor_pointer()
                                                        .font_family(platform_mono_font())
                                                        .text_size(px(11.5))
                                                        .text_color(p.text_primary)
                                                        .bg(if sel {
                                                            p.bg_selected
                                                        } else {
                                                            gpui::transparent_black()
                                                        })
                                                        .hover(move |s| s.bg(p.bg_hover))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.config.serial.baud_rate = rate;
                                                                this.baud_input.update(
                                                                    cx,
                                                                    |i, cx| {
                                                                        i.set_text(
                                                                            rate.to_string(),
                                                                            cx,
                                                                        );
                                                                        i.set_invalid(false, cx);
                                                                    },
                                                                );
                                                                this.active_menu = ActiveMenu::None;
                                                                this.persist_config();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(format!("{rate}"))
                                                },
                                            ));
                                        wrap.child(div().absolute().left_0().top_full().child(
                                            floating_menu("baud-menu", 120., 250., false, p, list),
                                        ))
                                    }),
                            ),
                    )
                    // Compact 8N1 UART format & hardware control popover trigger
                    .child(self.render_serial_params_button(cfg_open, locked, cx))
                    // Primary Open / Close button
                    .child(
                        flat_button("btn-open-close", conn_label, conn_variant, false, p)
                            .debug_selector(|| "btn-open-close".to_string())
                            .h(px(24.))
                            .px_2p5()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_connection(cx))),
                    ),
            )
            // Right cluster: [Direct | Terminal] + Encoding + Theme + Language
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    // Mode segmented switch: Direct | Terminal
                    .child(
                        segmented_track(p)
                            .child(
                                segmented_item(
                                    "mode-direct",
                                    t.mode_direct(),
                                    self.config.work_mode == WorkMode::Direct,
                                    false,
                                    p,
                                )
                                .debug_selector(|| "mode-direct".to_string())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.set_work_mode(WorkMode::Direct, window, cx);
                                    },
                                )),
                            )
                            .child(
                                segmented_item(
                                    "mode-terminal",
                                    t.mode_terminal(),
                                    self.config.work_mode == WorkMode::Terminal,
                                    false,
                                    p,
                                )
                                .debug_selector(|| "mode-terminal".to_string())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.set_work_mode(WorkMode::Terminal, window, cx);
                                    },
                                )),
                            ),
                    )
                    // Character Encoding dropdown (UTF-8, GBK, GB18030, Big5, Shift_JIS, UTF-16, Latin-1...)
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-encoding-menu",
                                    format!("{} ▾", self.config.encoding.label()),
                                    if enc_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .debug_selector(|| "btn-encoding-menu".to_string())
                                .h(px(24.))
                                .when(!enc_open, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_menu(ActiveMenu::Encoding, cx);
                                    }))
                                }),
                            )
                            .when(enc_open, |wrap| {
                                let list = div()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.active_menu = ActiveMenu::None;
                                        cx.notify();
                                    }))
                                    .children(CharEncoding::ALL.iter().enumerate().map(
                                        |(ix, &enc)| {
                                            let sel = self.config.encoding == enc;
                                            div()
                                                .id(("enc-opt", ix))
                                                .px_2p5()
                                                .py_1()
                                                .cursor_pointer()
                                                .font_family(platform_mono_font())
                                                .text_size(px(11.5))
                                                .text_color(p.text_primary)
                                                .bg(if sel {
                                                    p.bg_selected
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .hover(move |s| s.bg(p.bg_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.set_encoding(enc, cx);
                                                }))
                                                .child(enc.label())
                                        },
                                    ));
                                wrap.child(
                                    div().absolute().right_0().top_full().child(floating_menu(
                                        "enc-menu", 125., 260., false, p, list,
                                    )),
                                )
                            }),
                    )
                    // Light / Dark monochrome theme toggle
                    .child(
                        flat_button("btn-theme", theme_label, ButtonVariant::Secondary, false, p)
                            .debug_selector(|| "btn-theme".to_string())
                            .h(px(24.))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
                    )
                    // Chinese / English runtime language toggle
                    .child(
                        flat_button(
                            "btn-lang",
                            self.config.lang.switch_label(),
                            ButtonVariant::Secondary,
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-lang".to_string())
                        .h(px(24.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_language(cx))),
                    ),
            )
    }

    /// Compact `8N1 ▾` popover replacing the bulky permanent left sidebar.
    fn render_serial_params_button(
        &self,
        cfg_open: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let badge = format!("{} ▾", self.config.serial.format_code());

        div()
            .relative()
            .child(
                flat_button(
                    "btn-serial-cfg",
                    badge,
                    if cfg_open {
                        ButtonVariant::ActiveToggle
                    } else {
                        ButtonVariant::Secondary
                    },
                    false,
                    p,
                )
                .debug_selector(|| "btn-serial-cfg".to_string())
                .h(px(24.))
                .font_family(platform_mono_font())
                .when(!cfg_open, |b| {
                    b.on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_menu(ActiveMenu::SerialParams, cx);
                    }))
                }),
            )
            .when(cfg_open, |wrap| {
                let panel = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .text_size(px(11.))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.active_menu = ActiveMenu::None;
                        cx.notify();
                    }))
                    // Data bits
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_color(p.text_secondary).child(t.data_bits()))
                            .child(segmented_track(p).children(
                                DataBitsSetting::ALL.iter().enumerate().map(|(ix, &db)| {
                                    segmented_item(
                                        ("cfg-db", ix),
                                        db.label(),
                                        self.config.serial.data_bits == db,
                                        locked,
                                        p,
                                    )
                                    .when(!locked, |b| {
                                        b.on_click(cx.listener(move |this, _, _, cx| {
                                            this.config.serial.data_bits = db;
                                            this.persist_config();
                                            cx.notify();
                                        }))
                                    })
                                }),
                            )),
                    )
                    // Parity
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_color(p.text_secondary).child(t.parity()))
                            .child(segmented_track(p).children(
                                ParitySetting::ALL.iter().enumerate().map(|(ix, &par)| {
                                    segmented_item(
                                        ("cfg-par", ix),
                                        par.label(),
                                        self.config.serial.parity == par,
                                        locked,
                                        p,
                                    )
                                    .when(!locked, |b| {
                                        b.on_click(cx.listener(move |this, _, _, cx| {
                                            this.config.serial.parity = par;
                                            this.persist_config();
                                            cx.notify();
                                        }))
                                    })
                                }),
                            )),
                    )
                    // Stop bits
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_color(p.text_secondary).child(t.stop_bits()))
                            .child(segmented_track(p).children(
                                StopBitsSetting::ALL.iter().enumerate().map(|(ix, &sb)| {
                                    segmented_item(
                                        ("cfg-sb", ix),
                                        sb.label(),
                                        self.config.serial.stop_bits == sb,
                                        locked,
                                        p,
                                    )
                                    .when(!locked, |b| {
                                        b.on_click(cx.listener(move |this, _, _, cx| {
                                            this.config.serial.stop_bits = sb;
                                            this.persist_config();
                                            cx.notify();
                                        }))
                                    })
                                }),
                            )),
                    )
                    // Flow control
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_color(p.text_secondary).child(t.flow_ctrl()))
                            .child(segmented_track(p).children(
                                FlowControlSetting::ALL.iter().enumerate().map(|(ix, &fc)| {
                                    segmented_item(
                                        ("cfg-fc", ix),
                                        fc.label(),
                                        self.config.serial.flow_control == fc,
                                        locked,
                                        p,
                                    )
                                    .when(!locked, |b| {
                                        b.on_click(cx.listener(move |this, _, _, cx| {
                                            this.config.serial.flow_control = fc;
                                            this.persist_config();
                                            cx.notify();
                                        }))
                                    })
                                }),
                            )),
                    )
                    // Auto-Reconnect + BREAK row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .pt_1()
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                flat_button(
                                    "cfg-autoreconn",
                                    format!(
                                        "{} {}",
                                        if self.config.serial.auto_reconnect {
                                            "✓"
                                        } else {
                                            "○"
                                        },
                                        t.auto_reconnect()
                                    ),
                                    ButtonVariant::Secondary,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.serial.auto_reconnect =
                                            !this.config.serial.auto_reconnect;
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                flat_button(
                                    "cfg-break",
                                    t.send_break(),
                                    ButtonVariant::Secondary,
                                    !self.connection.is_open(),
                                    p,
                                )
                                .when(
                                    self.connection.is_open(),
                                    |b| {
                                        b.on_click(cx.listener(|this, _, _, cx| {
                                            this.send_break_signal(cx);
                                        }))
                                    },
                                ),
                            ),
                    );
                wrap.child(div().absolute().left_0().top_full().child(floating_menu(
                    "serial-cfg-menu",
                    248.,
                    280.,
                    false,
                    p,
                    panel,
                )))
            })
    }

    /// Row 2: Slim 28px Sub-Toolbar (Display Mode, Framing/Echo, Time/Wrap/Pause | Filter, Macros, Save, Clear)
    fn render_sub_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let is_terminal = self.config.work_mode == WorkMode::Terminal;
        let framing_open = self.active_menu == ActiveMenu::Framing;
        let save_open = self.active_menu == ActiveMenu::Save;

        let pause_label = if self.paused {
            if self.paused_queue.is_empty() {
                t.paused().to_string()
            } else {
                format!("{}+{}", t.paused(), self.paused_queue.len())
            }
        } else {
            t.pause().to_string()
        };

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .px_2()
            .py(px(3.))
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            // Left view controls
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    // Text / HEX / Mix segmented control
                    .child(if is_terminal {
                        segmented_track(p)
                            .h(px(21.))
                            .child(
                                segmented_item(
                                    "term-view-tty",
                                    "TTY",
                                    self.config.display_mode != DisplayMode::Hex,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.display_mode = DisplayMode::Ascii;
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                segmented_item(
                                    "term-view-hex",
                                    "HEX",
                                    self.config.display_mode == DisplayMode::Hex,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.display_mode = DisplayMode::Hex;
                                        this.display_dirty = true;
                                        this.rebuild_display_rows_if_needed();
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                    } else {
                        segmented_track(p)
                            .h(px(21.))
                            .child(
                                segmented_item(
                                    "view-txt",
                                    t.view_text(),
                                    self.config.display_mode == DisplayMode::Ascii,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.display_mode = DisplayMode::Ascii;
                                        this.display_dirty = true;
                                        this.rebuild_display_rows_if_needed();
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                segmented_item(
                                    "view-hex",
                                    "HEX",
                                    self.config.display_mode == DisplayMode::Hex,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.display_mode = DisplayMode::Hex;
                                        this.display_dirty = true;
                                        this.rebuild_display_rows_if_needed();
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                segmented_item(
                                    "view-mix",
                                    t.view_mix(),
                                    self.config.display_mode == DisplayMode::Mixed,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.config.display_mode = DisplayMode::Mixed;
                                        this.display_dirty = true;
                                        this.rebuild_display_rows_if_needed();
                                        this.persist_config();
                                        cx.notify();
                                    },
                                )),
                            )
                    })
                    .when(!is_terminal, |row| {
                        let fm_short = match self.config.framing_mode {
                            FramingMode::NewlineWithIdle { .. } => "Line ▾".to_string(),
                            FramingMode::PacketTimeout { timeout_ms } => {
                                format!("{timeout_ms}ms ▾")
                            }
                            FramingMode::Immediate => "Raw ▾".to_string(),
                        };
                        row.child(
                            div()
                                .relative()
                                .child(
                                    flat_button(
                                        "btn-framing-menu",
                                        fm_short,
                                        if framing_open {
                                            ButtonVariant::ActiveToggle
                                        } else {
                                            ButtonVariant::Secondary
                                        },
                                        false,
                                        p,
                                    )
                                    .debug_selector(|| "btn-framing-menu".to_string())
                                    .h(px(21.))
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
                                                let sel = self.config.framing_mode == fm;
                                                div()
                                                    .id(("fm-opt", ix))
                                                    .px_2p5()
                                                    .py_1()
                                                    .cursor_pointer()
                                                    .text_size(px(11.5))
                                                    .text_color(p.text_primary)
                                                    .bg(if sel {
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
                                        floating_menu("framing-menu", 190., 210., false, p, list),
                                    ))
                                }),
                        )
                        .child(
                            flat_button(
                                "btn-ts",
                                t.time(),
                                if self.config.show_timestamps {
                                    ButtonVariant::ActiveToggle
                                } else {
                                    ButtonVariant::Secondary
                                },
                                false,
                                p,
                            )
                            .h(px(21.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.show_timestamps = !this.config.show_timestamps;
                                this.persist_config();
                                cx.notify();
                            })),
                        )
                        .child(
                            flat_button(
                                "btn-wrap",
                                t.wrap(),
                                if self.config.word_wrap {
                                    ButtonVariant::ActiveToggle
                                } else {
                                    ButtonVariant::Secondary
                                },
                                false,
                                p,
                            )
                            .h(px(21.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.word_wrap = !this.config.word_wrap;
                                this.display_dirty = true;
                                this.rebuild_display_rows_if_needed();
                                this.persist_config();
                                cx.notify();
                            })),
                        )
                    })
                    .when(is_terminal, |row| {
                        row.child(
                            flat_button(
                                "btn-echo",
                                t.local_echo(),
                                if self.config.terminal_local_echo {
                                    ButtonVariant::ActiveToggle
                                } else {
                                    ButtonVariant::Secondary
                                },
                                false,
                                p,
                            )
                            .h(px(21.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.terminal_local_echo = !this.config.terminal_local_echo;
                                this.persist_config();
                                cx.notify();
                            })),
                        )
                    })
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
                        .h(px(21.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx))),
                    ),
            )
            // Right log utilities: Filter + Macros + Copy + Save + Clear
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(
                        !is_terminal || self.config.display_mode == DisplayMode::Hex,
                        |r| {
                            r.child(
                                div()
                                    .w(px(116.))
                                    .h(px(21.))
                                    .child(self.filter_input.clone()),
                            )
                            .when(
                                !self.filter_query.is_empty(),
                                |el| {
                                    el.child(
                                        flat_button(
                                            "btn-clear-filter",
                                            "×",
                                            ButtonVariant::Secondary,
                                            false,
                                            p,
                                        )
                                        .h(px(21.))
                                        .px_1()
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.clear_filter(cx)),
                                        ),
                                    )
                                },
                            )
                        },
                    )
                    .child(
                        flat_button(
                            "btn-toggle-macros",
                            t.macros(),
                            if self.config.show_quick_panel {
                                ButtonVariant::ActiveToggle
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-toggle-macros".to_string())
                        .h(px(21.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.config.show_quick_panel = !this.config.show_quick_panel;
                            if !this.config.show_quick_panel {
                                this.editing_quick_idx = None;
                            }
                            this.persist_config();
                            cx.notify();
                        })),
                    )
                    .child(
                        flat_button("btn-copy-all", t.copy(), ButtonVariant::Secondary, false, p)
                            .h(px(21.))
                            .on_click(cx.listener(|this, _, _, cx| this.copy_all_logs(cx))),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-save-menu",
                                    format!("{} ▾", t.save()),
                                    if save_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .debug_selector(|| "btn-save-menu".to_string())
                                .h(px(21.))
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
                                            .py_1()
                                            .cursor_pointer()
                                            .text_size(px(11.5))
                                            .text_color(p.text_primary)
                                            .hover(move |s| s.bg(p.bg_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.prompt_save_log(false, cx);
                                            }))
                                            .child(t.save_text_log()),
                                    )
                                    .child(
                                        div()
                                            .id("save-bin-opt")
                                            .px_2p5()
                                            .py_1()
                                            .cursor_pointer()
                                            .text_size(px(11.5))
                                            .text_color(p.text_primary)
                                            .hover(move |s| s.bg(p.bg_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.prompt_save_log(true, cx);
                                            }))
                                            .child(t.save_raw_bin()),
                                    );
                                wrap.child(
                                    div().absolute().right_0().top_full().child(floating_menu(
                                        "save-menu",
                                        190.,
                                        110.,
                                        false,
                                        p,
                                        list,
                                    )),
                                )
                            }),
                    )
                    .child(
                        flat_button(
                            "btn-clear-log",
                            t.clear(),
                            ButtonVariant::Secondary,
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-clear-log".to_string())
                        .h(px(21.))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_terminal(cx))),
                    ),
            )
    }

    /// Optional slim 1-row horizontal macro chip strip (replaces the fat 254px vertical sidebar!).
    fn render_macro_chip_strip(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let editing_idx = self.editing_quick_idx;

        div()
            .flex()
            .flex_col()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .px_2()
                    .py(px(3.))
                    .children(
                        self.config
                            .quick_commands
                            .iter()
                            .enumerate()
                            .map(|(idx, cmd)| {
                                let is_ed = editing_idx == Some(idx);
                                div()
                                    .id(("macro-chip", idx))
                                    .flex()
                                    .items_center()
                                    .h(px(21.))
                                    .rounded(px(3.))
                                    .border_1()
                                    .border_color(if is_ed { p.border_focus } else { p.border })
                                    .bg(p.bg_surface)
                                    .text_size(px(11.))
                                    .child(
                                        div()
                                            .id(("m-fire", idx))
                                            .px_1p5()
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .text_color(p.text_primary)
                                            .hover(move |s| s.bg(p.bg_hover))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.execute_quick_command(idx, cx);
                                            }))
                                            .child(cmd.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(("m-edit", idx))
                                            .px_1()
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .border_l_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .text_size(px(10.))
                                            .text_color(p.text_muted)
                                            .hover(move |s| {
                                                s.bg(p.bg_hover).text_color(p.text_primary)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_quick_editor(idx, cx);
                                            }))
                                            .child("✎"),
                                    )
                            }),
                    )
                    .child(
                        flat_button(
                            "btn-add-macro",
                            t.new_macro(),
                            ButtonVariant::Ghost,
                            false,
                            p,
                        )
                        .h(px(21.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let n = this.config.quick_commands.len() + 1;
                            this.config.quick_commands.push(QuickCommand {
                                name: format!("M{n}"),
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
            // Compact 1-row inline editor when a macro chip's `✎` is clicked
            .when_some(editing_idx, |el, idx| {
                let Some(slot) = self.config.quick_commands.get(idx).cloned() else {
                    return el;
                };
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px_2()
                        .py(px(3.))
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .w(px(110.))
                                .h(px(22.))
                                .child(self.quick_name_input.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(120.))
                                .h(px(22.))
                                .child(self.quick_payload_input.clone()),
                        )
                        .child(
                            flat_button(
                                "q-ed-mode",
                                slot.mode.label(),
                                ButtonVariant::Secondary,
                                false,
                                p,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(s) = this.config.quick_commands.get_mut(idx) {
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
                                "q-ed-crc",
                                slot.checksum.short_label(),
                                ButtonVariant::Secondary,
                                false,
                                p,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(s) = this.config.quick_commands.get_mut(idx) {
                                        let pos = ChecksumAlgo::ALL
                                            .iter()
                                            .position(|&x| x == s.checksum)
                                            .unwrap_or(0);
                                        s.checksum =
                                            ChecksumAlgo::ALL[(pos + 1) % ChecksumAlgo::ALL.len()];
                                        this.persist_config();
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                        .child(
                            flat_button("q-ed-del", "×", ButtonVariant::Danger, false, p)
                                .px_1p5()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if idx < this.config.quick_commands.len() {
                                        this.config.quick_commands.remove(idx);
                                        this.editing_quick_idx = None;
                                        this.persist_config();
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            flat_button("q-ed-done", t.done(), ButtonVariant::Primary, false, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editing_quick_idx = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    /// Main viewport: switches cleanly between interactive TTY Terminal Mode and framed Direct Mode.
    fn render_main_viewport(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        if self.config.work_mode == WorkMode::Terminal
            && self.config.display_mode != DisplayMode::Hex
        {
            return self.render_interactive_terminal_viewport(window, cx);
        }
        self.render_framed_log_viewport(cx)
    }

    fn render_interactive_terminal_viewport(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let t = self.i18n();
        let term_focused = self.terminal_capture.focus_handle(cx).is_focused(window);
        let show_cursor = self.connection.is_open() && term_focused;

        if self.terminal_screen.is_empty() && !self.connection.is_open() {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .text_size(px(12.))
                .text_color(p.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.focus(&this.terminal_capture.focus_handle(cx));
                    }),
                )
                .child(self.terminal_capture.clone())
                .child(t.empty_offline());
        }

        if self.terminal_screen.is_empty() && self.connection.is_open() && !term_focused {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .text_size(px(12.))
                .text_color(p.text_muted)
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        window.focus(&this.terminal_capture.focus_handle(cx));
                        cx.notify();
                    }),
                )
                .child(self.terminal_capture.clone())
                .child(t.empty_online_terminal());
        }

        let line_count = self.terminal_screen.total_lines(true).max(1);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(p.bg_app)
            .py_1()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.terminal_capture.focus_handle(cx));
                    cx.notify();
                }),
            )
            .child(self.terminal_capture.clone())
            .child(
                uniform_list(
                    "tty-terminal-lines",
                    line_count,
                    cx.processor(move |this, range: Range<usize>, _window, _cx| {
                        let mut rows = Vec::with_capacity(range.len());
                        for ix in range {
                            let line = this.terminal_screen.line_at(ix, show_cursor);
                            rows.push(
                                div()
                                    .id(("tty-line", ix))
                                    .w_full()
                                    .h(px(19.))
                                    .px_2p5()
                                    .flex()
                                    .items_center()
                                    .font_family(platform_mono_font())
                                    .text_size(px(12.))
                                    .text_color(p.text_primary)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(line),
                            );
                        }
                        rows
                    }),
                )
                .track_scroll(self.terminal_scroll.clone())
                .size_full(),
            )
    }

    fn render_framed_log_viewport(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        self.rebuild_display_rows_if_needed();
        let p = self.palette();
        let t = self.i18n();
        let row_count = self.display_rows.len();

        if row_count == 0 {
            let hint = if !self.filter_query.is_empty() {
                t.empty_no_match()
            } else if self.connection.is_open() {
                t.empty_online_direct()
            } else {
                t.empty_offline()
            };

            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .text_size(px(12.))
                .text_color(p.text_muted)
                .child(hint);
        }

        let show_ts = self.config.show_timestamps;
        let show_dir = self.config.show_direction;
        let selected_id = self.selected_entry_id;

        div().flex_1().min_h_0().bg(p.bg_app).py_0p5().child(
            uniform_list(
                "serial-terminal-rows",
                row_count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut elements = Vec::with_capacity(range.len());
                    for ix in range {
                        let Some(row) = this.display_rows.get(ix) else {
                            continue;
                        };
                        let entry_id = row.entry_id;
                        let is_selected = selected_id == Some(entry_id);
                        let (tag_color, body_color) = match row.kind {
                            EntryKind::Rx => (p.rx, p.text_primary),
                            EntryKind::Tx => (p.tx, p.tx),
                            EntryKind::System => (p.sys, p.sys),
                        };

                        elements.push(
                            div()
                                .id(("log-row", ix))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .w_full()
                                .h(px(19.))
                                .px_2p5()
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
                                    ws.selected_entry_id = if ws.selected_entry_id == Some(entry_id)
                                    {
                                        None
                                    } else {
                                        Some(entry_id)
                                    };
                                    cx.notify();
                                }))
                                .when(show_ts, |el| {
                                    el.child(
                                        div()
                                            .w(px(82.))
                                            .text_size(px(10.5))
                                            .text_color(p.text_muted)
                                            .whitespace_nowrap()
                                            .child(if row.is_continuation {
                                                String::new()
                                            } else {
                                                row.timestamp.clone()
                                            }),
                                    )
                                })
                                .when(show_dir, |el| {
                                    el.child(
                                        div()
                                            .w(px(26.))
                                            .text_size(px(10.5))
                                            .text_color(if row.is_continuation {
                                                p.text_muted
                                            } else {
                                                tag_color
                                            })
                                            .whitespace_nowrap()
                                            .child(if row.is_continuation {
                                                "↳"
                                            } else {
                                                row.kind.tag()
                                            }),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(body_color)
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .child(row.text.clone()),
                                ),
                        );
                    }
                    elements
                }),
            )
            .track_scroll(self.log_scroll.clone())
            .size_full(),
        )
    }

    fn render_selected_frame_inspector(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.config.work_mode == WorkMode::Terminal
            && self.config.display_mode != DisplayMode::Hex
        {
            return None;
        }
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
        let txt_str = if entry.bytes.is_empty() {
            entry.note.clone().unwrap_or_default()
        } else {
            format_text_encoded(&entry.bytes, self.config.encoding, true)
        };
        let hex_cp = hex_str.clone();
        let txt_cp = txt_str.clone();

        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2p5()
                .h(px(25.))
                .bg(p.bg_panel)
                .border_t_1()
                .border_color(p.border)
                .font_family(platform_mono_font())
                .text_size(px(11.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .whitespace_nowrap()
                                .child(format!(
                                    "#{} {} ({} B)",
                                    entry.id,
                                    entry.kind.tag(),
                                    entry.bytes.len()
                                )),
                        )
                        .child(
                            div()
                                .text_color(p.text_secondary)
                                .truncate()
                                .child(format!("{hex_str}  |  {txt_str}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            flat_button("insp-cp-hex", "HEX", ButtonVariant::Secondary, false, p)
                                .h(px(19.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        hex_cp.clone(),
                                    ));
                                    this.set_status("Copied HEX.", false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            flat_button("insp-cp-txt", "TXT", ButtonVariant::Secondary, false, p)
                                .h(px(19.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        txt_cp.clone(),
                                    ));
                                    this.set_status("Copied text.", false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            flat_button("insp-close", "×", ButtonVariant::Ghost, false, p)
                                .h(px(19.))
                                .px_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_entry_id = None;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    /// Row 3: Single 34px Compact Send & Periodic Timer Bar
    fn render_compact_send_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let is_hex = self.config.tx_mode == TxMode::Hex;
        let eol_open = self.active_menu == ActiveMenu::LineEnding;
        let crc_open = self.active_menu == ActiveMenu::Checksum;
        let hist_open = self.active_menu == ActiveMenu::History;

        let raw_tx = self.tx_input.read(cx).text().to_string();
        let valid_payload = build_tx_payload_encoded(
            &raw_tx,
            self.config.tx_mode,
            self.config.encoding,
            self.config.line_ending,
            self.config.checksum,
            self.config.unescape_ascii,
        )
        .is_ok();

        div()
            .flex()
            .flex_col()
            .bg(p.bg_header)
            .border_t_1()
            .border_color(p.border)
            // Active file transfer slim progress strip (only while transferring)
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
                        .px_2p5()
                        .h(px(22.))
                        .bg(p.bg_selected)
                        .border_b_1()
                        .border_color(p.border)
                        .text_size(px(11.))
                        .text_color(p.text_primary)
                        .child(format!(
                            "{}: {} / {} B ({pct}%)",
                            ft.file_name, ft.sent_bytes, ft.total_bytes
                        ))
                        .child(
                            flat_button(
                                "btn-cancel-file",
                                t.cancel(),
                                ButtonVariant::Danger,
                                false,
                                p,
                            )
                            .h(px(18.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_file_transfer(cx);
                            })),
                        ),
                )
            })
            // Single-row compact send + periodic timer bar
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .px_2()
                    .py(px(5.))
                    // [Text | HEX]
                    .child(
                        segmented_track(p)
                            .child(
                                segmented_item("tx-txt", t.view_text(), !is_hex, false, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.tx_mode = TxMode::Ascii;
                                        let ph =
                                            Self::tx_placeholder_for(TxMode::Ascii, this.i18n());
                                        let cur = this.tx_input.read(cx).text().to_string();
                                        this.tx_input.update(cx, |i, cx| i.set_placeholder(ph, cx));
                                        this.sync_tx_validation_border(&cur, cx);
                                        this.persist_config();
                                        cx.notify();
                                    })),
                            )
                            .child(segmented_item("tx-hex", "HEX", is_hex, false, p).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.config.tx_mode = TxMode::Hex;
                                    let ph = Self::tx_placeholder_for(TxMode::Hex, this.i18n());
                                    let cur = this.tx_input.read(cx).text().to_string();
                                    this.tx_input.update(cx, |i, cx| i.set_placeholder(ph, cx));
                                    this.sync_tx_validation_border(&cur, cx);
                                    this.persist_config();
                                    cx.notify();
                                }),
                            )),
                    )
                    // Main single-line TX input
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .h(px(24.))
                            .child(self.tx_input.clone()),
                    )
                    // EOL dropdown (compact pill instead of 4 separate buttons!)
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-eol-menu",
                                    format!("{} ▾", self.config.line_ending.short_label()),
                                    if eol_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    is_hex,
                                    p,
                                )
                                .debug_selector(|| "btn-eol-menu".to_string())
                                .h(px(24.))
                                .when(!is_hex && !eol_open, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_menu(ActiveMenu::LineEnding, cx);
                                    }))
                                }),
                            )
                            .when(eol_open && !is_hex, |wrap| {
                                let list = div()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.active_menu = ActiveMenu::None;
                                        cx.notify();
                                    }))
                                    .children(LineEnding::ALL.iter().enumerate().map(
                                        |(ix, &le)| {
                                            let sel = self.config.line_ending == le;
                                            div()
                                                .id(("eol-opt", ix))
                                                .px_2p5()
                                                .py_1()
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .text_color(p.text_primary)
                                                .bg(if sel {
                                                    p.bg_selected
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .hover(move |s| s.bg(p.bg_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.config.line_ending = le;
                                                    this.active_menu = ActiveMenu::None;
                                                    this.persist_config();
                                                    cx.notify();
                                                }))
                                                .child(le.label())
                                        },
                                    ));
                                wrap.child(
                                    div().absolute().left_0().bottom_full().child(floating_menu(
                                        "eol-menu", 120., 160., true, p, list,
                                    )),
                                )
                            }),
                    )
                    // CRC dropdown (opens upward)
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-crc-menu",
                                    format!("{} ▾", self.config.checksum.short_label()),
                                    if crc_open || self.config.checksum != ChecksumAlgo::None {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    false,
                                    p,
                                )
                                .debug_selector(|| "btn-crc-menu".to_string())
                                .h(px(24.))
                                .when(!crc_open, |b| {
                                    b.on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_menu(ActiveMenu::Checksum, cx);
                                    }))
                                }),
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
                                            let sel = self.config.checksum == algo;
                                            div()
                                                .id(("crc-opt", ix))
                                                .px_2p5()
                                                .py_1()
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .text_color(p.text_primary)
                                                .bg(if sel {
                                                    p.bg_selected
                                                } else {
                                                    gpui::transparent_black()
                                                })
                                                .hover(move |s| s.bg(p.bg_hover))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.config.checksum = algo;
                                                    this.active_menu = ActiveMenu::None;
                                                    this.persist_config();
                                                    cx.notify();
                                                }))
                                                .child(algo.label())
                                        },
                                    ));
                                wrap.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom_full()
                                        .child(floating_menu(
                                            "crc-menu", 185., 230., true, p, list,
                                        )),
                                )
                            }),
                    )
                    // Periodic Auto-Send: [Loop/定时] + [1000] ms
                    .child(
                        flat_button(
                            "btn-periodic",
                            t.timer_loop(),
                            if self.periodic_active {
                                ButtonVariant::Warning
                            } else {
                                ButtonVariant::Secondary
                            },
                            false,
                            p,
                        )
                        .debug_selector(|| "btn-periodic".to_string())
                        .h(px(24.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_periodic_send(cx))),
                    )
                    .child(
                        div()
                            .w(px(50.))
                            .h(px(24.))
                            .child(self.periodic_input.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(p.text_muted)
                            .child("ms"),
                    )
                    // History upward menu
                    .child(
                        div()
                            .relative()
                            .child(
                                flat_button(
                                    "btn-history-menu",
                                    format!("{} ▾", t.history()),
                                    if hist_open {
                                        ButtonVariant::ActiveToggle
                                    } else {
                                        ButtonVariant::Secondary
                                    },
                                    self.config.tx_history.is_empty(),
                                    p,
                                )
                                .h(px(24.))
                                .when(
                                    !self.config.tx_history.is_empty() && !hist_open,
                                    |b| {
                                        b.on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_menu(ActiveMenu::History, cx);
                                        }))
                                    },
                                ),
                            )
                            .when(hist_open && !self.config.tx_history.is_empty(), |wrap| {
                                let list = div()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        this.active_menu = ActiveMenu::None;
                                        cx.notify();
                                    }))
                                    .children(self.config.tx_history.iter().enumerate().map(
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
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let chosen = val.clone();
                                                    this.tx_input.update(cx, |i, cx| {
                                                        i.set_text(chosen.clone(), cx);
                                                    });
                                                    this.sync_tx_validation_border(&chosen, cx);
                                                    this.active_menu = ActiveMenu::None;
                                                    cx.notify();
                                                }))
                                                .child(item.clone())
                                        },
                                    ));
                                wrap.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom_full()
                                        .child(floating_menu(
                                            "hist-menu",
                                            240.,
                                            210.,
                                            true,
                                            p,
                                            list,
                                        )),
                                )
                            }),
                    )
                    // Send File button
                    .child(
                        flat_button(
                            "btn-send-file",
                            t.send_file(),
                            ButtonVariant::Secondary,
                            !self.connection.is_open() || self.file_transfer.is_some(),
                            p,
                        )
                        .h(px(24.))
                        .when(
                            self.connection.is_open() && self.file_transfer.is_none(),
                            |b| {
                                b.on_click(cx.listener(|this, _, _, cx| {
                                    this.prompt_and_send_file(cx);
                                }))
                            },
                        ),
                    )
                    // Primary SEND button
                    .child(
                        flat_button(
                            "btn-send-now",
                            t.send(),
                            ButtonVariant::Primary,
                            !self.connection.is_open() || !valid_payload,
                            p,
                        )
                        .debug_selector(|| "btn-send-now".to_string())
                        .h(px(24.))
                        .px_3()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.transmit_composer_payload(cx);
                        })),
                    ),
            )
    }

    /// Row 4: Ultra-slim 21px Status & Micro-Signal Footer
    fn render_micro_footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let t = self.i18n();
        let status_fg = if self.status_is_error {
            p.danger
        } else {
            p.text_secondary
        };

        let dot_color = match self.connection {
            ConnectionState::Connected => p.success,
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => p.warning,
            ConnectionState::Disconnected => p.text_muted.opacity(0.45),
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2p5()
            .h(px(21.))
            .bg(p.bg_header)
            .border_t_1()
            .border_color(p.border)
            .text_size(px(10.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .min_w_0()
                    .flex_1()
                    .child(div().size(px(6.)).rounded(px(3.)).bg(dot_color))
                    .child(
                        div()
                            .text_color(status_fg)
                            .truncate()
                            .child(self.status_message.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .font_family(platform_mono_font())
                    .text_color(p.text_secondary)
                    .whitespace_nowrap()
                    // Clickable DTR / RTS + live CTS / DSR micro dots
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
                    .child(div().w(px(1.)).h(px(11.)).bg(p.border))
                    .child(format!(
                        "RX {} ({})",
                        self.log_buffer.rx_bytes,
                        format_rate(self.rx_rate_bps)
                    ))
                    .child(format!("TX {}", self.log_buffer.tx_bytes))
                    .child(
                        div()
                            .id("btn-reset-counters")
                            .px_1()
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
                                cx.notify();
                            }))
                            .child(t.reset()),
                    ),
            )
    }
}

impl Render for SerialWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let inspector = self.render_selected_frame_inspector(cx);
        let viewport = self.render_main_viewport(window, cx);

        div()
            .id("serial-workspace-root")
            .key_context("SerialWorkspace")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.text_primary)
            // Global keyboard actions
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
            .on_action(cx.listener(|this, _: &ToggleLanguage, _, cx| {
                this.toggle_language(cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchWorkMode, window, cx| {
                let next = match this.config.work_mode {
                    WorkMode::Direct => WorkMode::Terminal,
                    WorkMode::Terminal => WorkMode::Direct,
                };
                this.set_work_mode(next, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseActiveMenu, _, cx| {
                this.active_menu = ActiveMenu::None;
                cx.notify();
            }))
            // 1. Compact 34px Top Control Bar
            .child(self.render_top_bar(cx))
            // 2. Slim 28px Sub-Toolbar
            .child(self.render_sub_toolbar(cx))
            // 3. Optional 1-line Quick Macro Chip Strip
            .when(self.config.show_quick_panel, |el| {
                el.child(self.render_macro_chip_strip(cx))
            })
            // 4. Full-width Serial Viewport (Terminal TTY or Framed Log)
            .child(viewport)
            // 5. Optional Selected Frame Inspector Strip
            .when_some(inspector, |el, insp| el.child(insp))
            // 6. Compact 34px Send & Periodic Timer Bar
            .child(self.render_compact_send_bar(cx))
            // 7. Micro 21px Status Footer
            .child(self.render_micro_footer(cx))
    }
}
