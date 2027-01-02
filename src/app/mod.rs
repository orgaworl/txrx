//! Three-column, daylight-first GPUI serial debugging workbench powered by `gpui-component`.
//!
//! Module layout:
//! - [`keybindings`]: GPUI actions, customizable shortcut slots, and live keymap rebinding.
//! - [`terminal_capture`]: Hidden IME/keyboard input capture entity for live Terminal Mode typing.
//! - [`session_io`]: Serial port lifecycle, async I/O event ingestion, auto-reconnect, modem lines, and log export.
//! - [`terminal_ops`]: Terminal viewport scroll math, character selection, clipboard ops, and keyword search.
//! - [`presets`]: Manual composer transmission, TX history, periodic loops, and quick-send presets.
//! - [`left_panel`]: Column 1 (Serial config, encoding, modem lines, view & colorize toggles).
//! - [`viewport_terminal`]: Column 2 top (Header, Search Bar, TTY / HEX / Split view, context menu).
//! - [`viewport_framed`]: Column 2 Framed Log Mode list and clickable Frame Inspector.
//! - [`composer`]: Column 2 bottom (Multi-line auto-grow input, Text/HEX, EOL, CRC, file streaming).
//! - [`right_panel`]: Column 3 (Quick-Send Presets with in-place editor & Manual/Timer switches).
//! - [`settings_modal`]: Centered Settings modal (Themes, Nord/One Dark, language, RX/TX colorize, shortcuts).

mod composer;
mod keybindings;
mod left_panel;
mod presets;
mod right_panel;
mod session_io;
mod settings_modal;
mod tabs;
mod terminal_capture;
mod terminal_ops;
mod viewport_framed;
mod viewport_terminal;

pub use keybindings::*;
pub use tabs::TabWorkbench;
pub use terminal_capture::*;

use crate::config::{QuickCommand, ThemeMode, WorkMode, WorkspaceConfig};
use crate::framing::{FrameAccumulator, LogBuffer, LogEntry};
use crate::i18n::I18n;
use crate::logger::SessionLogger;
use crate::protocol::{LineEnding, format_rate};
use crate::serial::{
    ModemLines, PortInfoEntry, SerialSession, VIRTUAL_LOOPBACK_PORT, discover_ports,
};
use crate::terminal::{ByteOrigin, TerminalMatch, TerminalScreen};
use crate::theme::{
    SerialPalette, apply_ui_scale, platform_mono_font, sync_component_theme_and_locale,
};
use crate::ui_widgets::DisplayRow;
use crate::updater::UpdateStatus;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::{IconName, Sizable, h_flex, v_flex};
use gpui_kit::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    Styled, Subscription, Task, TextRun, UniformListScrollHandle, Window, div, font, prelude::*,
    px, rems,
};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(crate) const MAX_PAUSED_QUEUE: usize = 5_000;
pub(crate) const MAX_SEND_FILE_BYTES: u64 = 32 * 1024 * 1024;
pub(crate) const WRAP_COLUMN_WIDTH: usize = 84;
pub(crate) const TERM_PAD_X: f32 = 10.0;
pub(crate) const TERM_PAD_Y: f32 = 4.0;
pub(crate) const TERM_DEFAULT_CHAR_W: f32 = 7.22;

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

#[derive(Debug, Clone)]
pub struct FileTransferStatus {
    pub file_name: String,
    pub sent_bytes: usize,
    pub total_bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionPane {
    Tty,
    Hex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermPos {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSelection {
    pub pane: SelectionPane,
    pub anchor: TermPos,
    pub focus: TermPos,
}

impl TerminalSelection {
    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    pub fn normalized(&self) -> (TermPos, TermPos) {
        if (self.anchor.row, self.anchor.col) <= (self.focus.row, self.focus.col) {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TerminalContextMenu {
    pub position: Point<Pixels>,
    pub pane: SelectionPane,
}

#[derive(Debug, Clone, Copy)]
struct HScrollDrag {
    pane: SelectionPane,
    start_mouse_x: f32,
    start_scroll_x: f32,
    track_width: f32,
    max_scroll: f32,
}

#[derive(Debug, Clone, Copy)]
struct VScrollDrag {
    start_mouse_y: f32,
    start_scroll_y: f32,
    track_height: f32,
    max_scroll: f32,
}

pub struct SerialWorkspace {
    pub focus_handle: FocusHandle,
    pub config: WorkspaceConfig,
    pub ports: Vec<PortInfoEntry>,
    pub connection: ConnectionState,

    // Hardware pin levels
    pub dtr_level: bool,
    pub rts_level: bool,
    pub modem_lines: ModemLines,

    // Packet framing + ring buffer + display cache
    pub accumulator: FrameAccumulator,
    pub log_buffer: LogBuffer,
    pub paused: bool,
    pub paused_queue: VecDeque<LogEntry>,
    pub paused_terminal_chunks: Vec<(ByteOrigin, Vec<u8>)>,
    paused_terminal_total_bytes: usize,
    pub filter_query: String,
    pub display_rows: Vec<DisplayRow>,
    pub display_dirty: bool,
    pub selected_entry_id: Option<u64>,
    pub log_scroll: UniformListScrollHandle,

    // Interactive Terminal Mode screen buffer
    pub terminal_screen: TerminalScreen,
    pub terminal_capture: Entity<TerminalInputCapture>,
    pub columns_resize_state: Entity<ResizableState>,
    pub tty_hex_resize_state: Entity<ResizableState>,
    pub term_vscroll_px: f32,
    pub term_stick_to_bottom: bool,
    pub term_tty_hscroll_px: f32,
    pub term_hex_hscroll_px: f32,
    term_char_width_px: f32,
    term_measured_font_size: u8,
    term_measured_scale_pct: u16,
    tty_pane_bounds: Rc<Cell<Bounds<Pixels>>>,
    hex_pane_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub terminal_selection: Option<TerminalSelection>,
    pub terminal_selecting: bool,
    pub term_context_menu: Option<TerminalContextMenu>,
    term_hscroll_drag: Option<HScrollDrag>,
    term_vscroll_drag: Option<VScrollDrag>,
    pending_focus_terminal: bool,
    pub(super) pending_clear_tx: bool,

    // Keyword Search Bar state (works across Terminal TTY/HEX and Framed Log)
    pub show_search_bar: bool,
    pub search_case_sensitive: bool,
    pub search_query: String,
    pub search_matches: Vec<TerminalMatch>,
    pub framed_search_rows: Vec<usize>,
    pub search_cursor: usize,

    // Presets filter & undo stack + tab metadata
    pub show_preset_search: bool,
    pub preset_filter_query: String,
    pub last_deleted_preset: Option<(usize, QuickCommand)>,
    pub custom_tab_name: Option<String>,
    pub rx_event_seq: u64,
    window_size_dirty: bool,
    last_window_resize_at: Option<Instant>,

    // Live throughput meters
    last_rate_sample: Instant,
    last_rx_bytes_sample: u64,
    last_tx_bytes_sample: u64,
    pub rx_rate_bps: f64,
    pub tx_rate_bps: f64,

    // Status, validation & transfer state
    pub status_message: String,
    pub status_is_error: bool,
    pub baud_invalid: bool,
    pub tx_invalid: bool,
    pub tx_error_message: Option<String>,
    pub periodic_invalid: bool,
    pub quick_interval_invalid: bool,
    pub periodic_active: bool,
    pub file_transfer: Option<FileTransferStatus>,
    pub history_cursor: Option<usize>,
    pub editing_quick_idx: Option<usize>,
    pub show_settings: bool,
    pub settings_tab: SettingsTab,
    pub recording_shortcut: Option<ShortcutSlot>,
    pub update_status: UpdateStatus,
    pub persist_enabled: bool,
    suppress_tx_change: bool,
    suppress_quick_change: bool,

    // gpui-kit InputState / TextareaState Entities
    pub port_input: Entity<InputState>,
    pub baud_input: Entity<InputState>,
    pub filter_input: Entity<InputState>,
    pub search_input: Entity<InputState>,
    pub tx_input: Entity<TextareaState>,
    pub periodic_input: Entity<InputState>,
    pub quick_name_input: Entity<InputState>,
    pub quick_payload_input: Entity<InputState>,
    pub quick_interval_input: Entity<InputState>,
    pub preset_search_input: Entity<InputState>,

    // Active handles & tasks
    session: Option<SerialSession>,
    live_logger: Option<SessionLogger>,
    _io_task: Option<Task<()>>,
    _ticker_task: Option<Task<()>>,
    _periodic_task: Option<Task<()>>,
    active_preset_timers: BTreeMap<usize, Task<()>>,
    _reconnect_task: Option<Task<()>>,
    _update_task: Option<Task<()>>,
    _columns_resize_sub: Subscription,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for SerialWorkspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SerialWorkspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_options(WorkspaceConfig::load(), true, true, window, cx)
    }

    pub fn with_config(
        config: WorkspaceConfig,
        spawn_ticker: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_options(config, spawn_ticker, false, window, cx)
    }

    pub fn with_options(
        mut config: WorkspaceConfig,
        spawn_ticker: bool,
        persist_enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        config.sanitize();
        // Bind saved/default keyboard shortcuts and sync System/Daylight/Nord/One Dark theme + locale.
        bind_workspace_keys_with(&config.keybindings, cx);
        sync_component_theme_and_locale(
            config.theme,
            config.palette,
            config.lang,
            Some(window),
            cx,
        );
        apply_ui_scale(config.ui_scale_percent, Some(window), cx);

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

        let port_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.port_placeholder())
                .default_value(port_str)
        });
        let baud_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.baud_placeholder())
                .default_value(baud_str)
        });
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.filter_placeholder())
                .clean_on_escape()
        });
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.search_placeholder()));
        let tx_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .placeholder(tx_placeholder)
        });
        let periodic_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("ms")
                .default_value(periodic_str)
        });
        let quick_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.preset_name_placeholder()));
        let quick_payload_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t.preset_payload_placeholder()));
        let quick_interval_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("ms")
                .default_value("1000")
        });
        let preset_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t.preset_search_placeholder())
                .clean_on_escape()
        });
        let terminal_capture = cx.new(|cx| TerminalInputCapture::new(window, cx));
        let columns_resize_state = cx.new(|_| ResizableState::default());
        let tty_hex_resize_state = cx.new(|_| ResizableState::default());

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(&terminal_capture, |_, _, cx| cx.notify()));
        let columns_resize_sub = cx.observe(&columns_resize_state, |_, _, cx| cx.notify());
        subscriptions.push(cx.observe(&tty_hex_resize_state, |_, _, cx| cx.notify()));
        // React live when macOS/Windows/Linux switches between Light and Dark appearance
        subscriptions.push(cx.observe_window_appearance(window, |this, window, cx| {
            if this.config.theme == ThemeMode::System {
                this.sync_appearance(window, cx);
            }
        }));

        subscriptions.push(
            cx.subscribe(&port_input, |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    let val = state.read(cx).value();
                    let trimmed = val.trim();
                    if !trimmed.is_empty() && !this.connection.is_busy() {
                        this.config.serial.port_name = trimmed.to_string();
                        this.persist_config();
                        cx.notify();
                    }
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&baud_input, |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    let val = state.read(cx).value();
                    let trimmed = val.trim();
                    if let Ok(rate) = trimmed.parse::<u32>()
                        && (50..=20_000_000).contains(&rate)
                    {
                        this.config.serial.baud_rate = rate;
                        this.baud_invalid = false;
                        this.persist_config();
                    } else {
                        this.baud_invalid = true;
                    }
                    cx.notify();
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&filter_input, |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    this.filter_query = state.read(cx).value().trim().to_string();
                    this.display_dirty = true;
                    this.rebuild_display_rows_if_needed();
                    this.recompute_search_matches();
                    cx.notify();
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&search_input, |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.search_query = state.read(cx).value().to_string();
                    this.search_cursor = 0;
                    this.recompute_search_matches();
                    if this.search_match_count() > 0 {
                        this.scroll_to_active_search_match();
                    }
                    cx.notify();
                }
            }),
        );

        subscriptions.push(cx.subscribe(&tx_input, |this, state, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                if !this.suppress_tx_change {
                    this.history_cursor = None;
                }
                let txt = state.read(cx).value().to_string();
                this.sync_tx_validation_state(&txt);
                cx.notify();
            }
        }));

        subscriptions.push(
            cx.subscribe(&periodic_input, |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    let val = state.read(cx).value();
                    if let Ok(ms) = val.trim().parse::<u64>()
                        && (10..=3_600_000).contains(&ms)
                    {
                        this.config.periodic_interval_ms = ms;
                        this.periodic_invalid = false;
                        this.persist_config();
                        if this.periodic_active {
                            this.restart_periodic_timer(cx);
                        }
                    } else {
                        this.periodic_invalid = true;
                    }
                    cx.notify();
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&quick_name_input, |this, state, ev: &InputEvent, cx| {
                if !this.suppress_quick_change
                    && matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. })
                    && let Some(idx) = this.editing_quick_idx
                {
                    let val = state.read(cx).value().to_string();
                    if let Some(slot) = this.config.quick_commands.get_mut(idx) {
                        slot.name = val;
                        this.persist_config();
                        cx.notify();
                    }
                }
            }),
        );

        subscriptions.push(cx.subscribe(
            &quick_payload_input,
            |this, state, ev: &InputEvent, cx| {
                if !this.suppress_quick_change
                    && matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. })
                    && let Some(idx) = this.editing_quick_idx
                {
                    let val = state.read(cx).value().to_string();
                    if let Some(slot) = this.config.quick_commands.get_mut(idx) {
                        slot.payload = val;
                        this.persist_config();
                        cx.notify();
                    }
                }
            },
        ));

        subscriptions.push(cx.subscribe(
            &quick_interval_input,
            |this, state, ev: &InputEvent, cx| {
                if !this.suppress_quick_change
                    && matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. })
                    && let Some(idx) = this.editing_quick_idx
                {
                    let val = state.read(cx).value();
                    if let Ok(ms) = val.trim().parse::<u64>()
                        && (10..=3_600_000).contains(&ms)
                    {
                        this.quick_interval_invalid = false;
                        if let Some(slot) = this.config.quick_commands.get_mut(idx) {
                            slot.interval_ms = ms;
                            this.persist_config();
                        }
                        if this.is_preset_timer_running(idx) {
                            this.start_preset_timer(idx, cx);
                        }
                    } else {
                        this.quick_interval_invalid = true;
                    }
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe(
            &preset_search_input,
            |this, state, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    this.preset_filter_query = state.read(cx).value().trim().to_string();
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
                    this.copy_terminal_selection_or_all(cx);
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
        let update_task = if spawn_ticker && persist_enabled && config.auto_check_updates {
            Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, |ws, cx| {
                    if ws.config.auto_check_updates && ws.update_status == UpdateStatus::Idle {
                        ws.check_for_updates(true, cx);
                    }
                });
            }))
        } else {
            None
        };

        let ready_msg = t.ready().to_string();

        Self {
            focus_handle: cx.focus_handle(),
            config,
            ports,
            connection: ConnectionState::Disconnected,
            dtr_level: dtr,
            rts_level: rts,
            modem_lines: ModemLines::default(),
            accumulator: FrameAccumulator::new(framing),
            log_buffer: LogBuffer::default(),
            paused: false,
            paused_queue: VecDeque::new(),
            paused_terminal_chunks: Vec::new(),
            paused_terminal_total_bytes: 0,
            filter_query: String::new(),
            display_rows: Vec::new(),
            display_dirty: false,
            selected_entry_id: None,
            log_scroll: UniformListScrollHandle::new(),
            terminal_screen: TerminalScreen::default(),
            terminal_capture,
            columns_resize_state,
            tty_hex_resize_state,
            term_vscroll_px: 0.0,
            term_stick_to_bottom: true,
            term_tty_hscroll_px: 0.0,
            term_hex_hscroll_px: 0.0,
            term_char_width_px: TERM_DEFAULT_CHAR_W,
            term_measured_font_size: 0,
            term_measured_scale_pct: 0,
            tty_pane_bounds: Rc::new(Cell::new(Bounds::default())),
            hex_pane_bounds: Rc::new(Cell::new(Bounds::default())),
            terminal_selection: None,
            terminal_selecting: false,
            term_context_menu: None,
            term_hscroll_drag: None,
            term_vscroll_drag: None,
            pending_focus_terminal: false,
            pending_clear_tx: false,
            show_search_bar: false,
            search_case_sensitive: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            framed_search_rows: Vec::new(),
            search_cursor: 0,
            show_preset_search: false,
            preset_filter_query: String::new(),
            last_deleted_preset: None,
            custom_tab_name: None,
            rx_event_seq: 0,
            window_size_dirty: false,
            last_window_resize_at: None,
            last_rate_sample: Instant::now(),
            last_rx_bytes_sample: 0,
            last_tx_bytes_sample: 0,
            rx_rate_bps: 0.0,
            tx_rate_bps: 0.0,
            status_message: ready_msg,
            status_is_error: false,
            baud_invalid: false,
            tx_invalid: false,
            tx_error_message: None,
            periodic_invalid: false,
            quick_interval_invalid: false,
            periodic_active: false,
            file_transfer: None,
            history_cursor: None,
            editing_quick_idx: None,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,
            recording_shortcut: None,
            update_status: UpdateStatus::Idle,
            persist_enabled,
            suppress_tx_change: false,
            suppress_quick_change: false,
            port_input,
            baud_input,
            filter_input,
            search_input,
            tx_input,
            periodic_input,
            quick_name_input,
            quick_payload_input,
            quick_interval_input,
            preset_search_input,
            session: None,
            live_logger: None,
            _io_task: None,
            _ticker_task: ticker_task,
            _periodic_task: None,
            active_preset_timers: BTreeMap::new(),
            _reconnect_task: None,
            _update_task: update_task,
            _columns_resize_sub: columns_resize_sub,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for SerialWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_font_size = self.config.terminal_font_size;
        let cur_scale_pct = self.config.ui_scale_percent;
        if self.term_measured_font_size != cur_font_size
            || self.term_measured_scale_pct != cur_scale_pct
        {
            self.term_measured_font_size = cur_font_size;
            self.term_measured_scale_pct = cur_scale_pct;
            let effective_font_px = self.term_font_size_px();
            let run = TextRun {
                len: 10,
                font: font(platform_mono_font()),
                color: gpui_kit::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(
                "MMMMMMMMMM".into(),
                px(effective_font_px),
                &[run],
                None,
            );
            let measured = f32::from(shaped.width) / 10.0;
            if (4.0..=32.0).contains(&measured) {
                self.term_char_width_px = measured;
            }
        }

        // Remember window dimensions lazily when user resizes the window (debounced persist in ticker)
        let vp = window.viewport_size();
        let vp_w = (f32::from(vp.width).round() as u32).clamp(900, 3840);
        let vp_h = (f32::from(vp.height).round() as u32).clamp(580, 2160);
        if self.config.window_width != vp_w || self.config.window_height != vp_h {
            self.config.window_width = vp_w;
            self.config.window_height = vp_h;
            self.window_size_dirty = true;
            self.last_window_resize_at = Some(Instant::now());
        }

        if self.pending_focus_terminal {
            self.pending_focus_terminal = false;
            let handle = self.terminal_capture.focus_handle(cx);
            window.focus(&handle, cx);
            self.terminal_capture.update(cx, |_, cx| cx.notify());
        }
        if self.pending_clear_tx {
            self.pending_clear_tx = false;
            self.set_tx_text("", window, cx);
        }

        let p = SerialPalette::from_cx(cx, self.config.palette);
        let show_left = self.config.show_left_panel;
        let show_right = self.config.show_right_panel;
        let left_w = self.config.left_panel_width.clamp(214, 380) as f32;
        let right_w = self.config.right_panel_width.clamp(220, 420) as f32;
        let left_col = if show_left {
            Some(self.render_left_config_column(cx))
        } else {
            None
        };
        let center_col = self.render_center_column(window, cx);
        let right_col = if show_right {
            Some(self.render_right_presets_column(cx))
        } else {
            None
        };
        let status_bar = self.render_bottom_status_bar(cx);
        let settings_modal = if self.show_settings {
            Some(self.render_settings_modal(cx))
        } else {
            None
        };
        let term_ctx_menu = self
            .term_context_menu
            .map(|menu| self.render_terminal_context_menu(menu, window, cx));

        let ws_resize = cx.entity().downgrade();
        let mut cols = h_resizable("workspace-columns")
            .with_state(&self.columns_resize_state)
            .on_resize(move |state, _, app| {
                let sizes = state.read(app).sizes().clone();
                let _ = ws_resize.update(app, |this, _| {
                    let mut changed = false;
                    match (this.config.show_left_panel, this.config.show_right_panel) {
                        (true, true) if sizes.len() == 3 => {
                            let lw = (f32::from(sizes[0]).round() as u16).clamp(214, 380);
                            let rw = (f32::from(sizes[2]).round() as u16).clamp(220, 420);
                            if this.config.left_panel_width != lw {
                                this.config.left_panel_width = lw;
                                changed = true;
                            }
                            if this.config.right_panel_width != rw {
                                this.config.right_panel_width = rw;
                                changed = true;
                            }
                        }
                        (true, false) if sizes.len() == 2 => {
                            let lw = (f32::from(sizes[0]).round() as u16).clamp(214, 380);
                            if this.config.left_panel_width != lw {
                                this.config.left_panel_width = lw;
                                changed = true;
                            }
                        }
                        (false, true) if sizes.len() == 2 => {
                            let rw = (f32::from(sizes[1]).round() as u16).clamp(220, 420);
                            if this.config.right_panel_width != rw {
                                this.config.right_panel_width = rw;
                                changed = true;
                            }
                        }
                        _ => {}
                    }
                    if changed {
                        this.persist_config();
                    }
                });
            });
        if let Some(left) = left_col {
            cols = cols.child(
                resizable_panel()
                    .size(px(left_w))
                    .size_range(px(214.)..px(380.))
                    .child(left),
            );
        }
        cols = cols.child(
            resizable_panel()
                .size_range(px(320.)..Pixels::MAX)
                .child(center_col),
        );
        if let Some(right) = right_col {
            cols = cols.child(
                resizable_panel()
                    .size(px(right_w))
                    .size_range(px(220.)..px(420.))
                    .child(right),
            );
        }

        v_flex()
            .id("serial-workspace-root")
            .key_context(if self.recording_shortcut.is_some() {
                "ShortcutRecorder"
            } else {
                "SerialWorkspace"
            })
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.text_primary)
            // Global mouse drag tracking for terminal character selection & horizontal/vertical scrollbar drag
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(drag) = this.term_vscroll_drag {
                    let delta_mouse = f32::from(ev.position.y) - drag.start_mouse_y;
                    let ratio = delta_mouse / drag.track_height.max(1.0);
                    let next =
                        (drag.start_scroll_y + ratio * drag.max_scroll).clamp(0.0, drag.max_scroll);
                    this.term_vscroll_px = next;
                    this.term_stick_to_bottom = next >= drag.max_scroll - 4.0;
                    cx.notify();
                    return;
                }
                if let Some(drag) = this.term_hscroll_drag {
                    let delta_mouse = f32::from(ev.position.x) - drag.start_mouse_x;
                    let ratio = delta_mouse / drag.track_width.max(1.0);
                    let next =
                        (drag.start_scroll_x + ratio * drag.max_scroll).clamp(0.0, drag.max_scroll);
                    match drag.pane {
                        SelectionPane::Tty => this.term_tty_hscroll_px = next,
                        SelectionPane::Hex => this.term_hex_hscroll_px = next,
                    }
                    cx.notify();
                    return;
                }
                if this.terminal_selecting
                    && let Some(mut sel) = this.terminal_selection
                {
                    let next_focus = this.point_to_term_pos(sel.pane, ev.position);
                    if sel.focus != next_focus {
                        sel.focus = next_focus;
                        this.terminal_selection = Some(sel);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    let mut changed = false;
                    if this.term_vscroll_drag.is_some() {
                        this.term_vscroll_drag = None;
                        changed = true;
                    }
                    if this.term_hscroll_drag.is_some() {
                        this.term_hscroll_drag = None;
                        changed = true;
                    }
                    if this.terminal_selecting {
                        this.terminal_selecting = false;
                        if let Some(sel) = this.terminal_selection
                            && sel.is_empty()
                        {
                            this.terminal_selection = None;
                        }
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            // Intercept keystrokes when Settings modal, Inline Preset Editor, or Context Menu is open
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.term_context_menu.is_some()
                    && ev.keystroke.key == "escape"
                    && !ev.keystroke.modifiers.modified()
                {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.term_context_menu = None;
                    cx.notify();
                    return;
                }
                if !this.show_settings {
                    if this.editing_quick_idx.is_some()
                        && ev.keystroke.key == "escape"
                        && !ev.keystroke.modifiers.modified()
                    {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.editing_quick_idx = None;
                        cx.notify();
                    }
                    return;
                }
                if let Some(slot) = this.recording_shortcut {
                    cx.stop_propagation();
                    window.prevent_default();
                    if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                        this.recording_shortcut = None;
                        cx.notify();
                        return;
                    }
                    if let Some(spec) = keystroke_to_binding_spec(&ev.keystroke) {
                        this.recording_shortcut = None;
                        this.update_shortcut(slot, spec, cx);
                    }
                    return;
                }
                if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.show_settings = false;
                    cx.notify();
                }
            }))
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
            .on_action(cx.listener(|this, _: &AddComposerToPresets, window, cx| {
                this.add_composer_to_presets(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusFilterInput, window, cx| {
                this.open_search_bar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SearchNext, _, cx| {
                if this.show_search_bar {
                    this.step_search_match(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SearchPrev, _, cx| {
                if this.show_search_bar {
                    this.step_search_match(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusTxInput, window, cx| {
                this.tx_input.update(cx, |i, cx| i.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &RefreshPortList, window, cx| {
                this.refresh_ports(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportTextLog, _, cx| {
                this.prompt_save_log(false, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleThemeMode, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLanguage, window, cx| {
                this.toggle_language(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchWorkMode, window, cx| {
                let next = match this.config.work_mode {
                    WorkMode::Direct => WorkMode::Terminal,
                    WorkMode::Terminal => WorkMode::Direct,
                };
                this.set_work_mode(next, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.toggle_settings(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenShortcuts, _, cx| {
                this.show_settings = true;
                this.settings_tab = SettingsTab::Shortcuts;
                this.recording_shortcut = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLeftPanel, _, cx| {
                this.toggle_left_panel(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleRightPanel, _, cx| {
                this.toggle_right_panel(cx);
            }))
            .on_action(cx.listener(|this, _: &CheckUpdates, _, cx| {
                this.show_settings = true;
                this.settings_tab = SettingsTab::About;
                this.recording_shortcut = None;
                this.check_for_updates(false, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                let next = this.config.terminal_font_size.saturating_add(1);
                this.set_terminal_font_size(next, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                let next = this.config.terminal_font_size.saturating_sub(1);
                this.set_terminal_font_size(next, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| {
                this.set_terminal_font_size(12, cx);
            }))
            // Main 3-column (or 1/2-column when sidebars collapsed) resizable workbench
            .child(div().flex_1().min_h_0().w_full().child(cols))
            // Dedicated Commercial Bottom Status Bar
            .child(status_bar)
            .children(settings_modal)
            .children(term_ctx_menu)
    }
}

impl SerialWorkspace {
    fn reset_columns_resize_state(&mut self, cx: &mut Context<Self>) {
        self.columns_resize_state = cx.new(|_| ResizableState::default());
        self._columns_resize_sub = cx.observe(&self.columns_resize_state, |_, _, cx| cx.notify());
    }

    pub fn toggle_left_panel(&mut self, cx: &mut Context<Self>) {
        self.config.show_left_panel = !self.config.show_left_panel;
        self.reset_columns_resize_state(cx);
        self.persist_config();
        cx.notify();
    }

    pub fn toggle_right_panel(&mut self, cx: &mut Context<Self>) {
        self.config.show_right_panel = !self.config.show_right_panel;
        self.reset_columns_resize_state(cx);
        self.persist_config();
        cx.notify();
    }

    pub fn reset_workspace_layout(&mut self, cx: &mut Context<Self>) {
        self.config.show_left_panel = true;
        self.config.show_right_panel = true;
        self.config.left_panel_width = 244;
        self.config.right_panel_width = 258;
        self.reset_columns_resize_state(cx);
        self.persist_config();
        cx.notify();
    }

    /// Dedicated bottom status bar displaying connection state, port parameters, transient feedback,
    /// live RX/TX byte & throughput telemetry, active charset, and quick font/scale controls.
    fn render_bottom_status_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let t = self.i18n();
        let dot_color = match self.connection {
            ConnectionState::Connected => p.success,
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => p.warning,
            ConnectionState::Disconnected => p.text_muted.opacity(0.45),
        };
        let status_fg = if self.status_is_error {
            p.danger
        } else {
            p.text_secondary
        };
        let short_port = self
            .config
            .serial
            .port_name
            .strip_prefix("/dev/cu.")
            .or_else(|| self.config.serial.port_name.strip_prefix("/dev/tty."))
            .or_else(|| self.config.serial.port_name.strip_prefix("/dev/"))
            .unwrap_or(&self.config.serial.port_name);
        let uart_summary = format!("{short_port} · {}", self.config.serial.summary_badge());
        let has_undo_preset = self.last_deleted_preset.is_some();

        h_flex()
            .id("workspace-status-bar")
            .debug_selector(|| "workspace-status-bar".to_string())
            .w_full()
            .h(rems(1.6))
            .px_2p5()
            .gap_2()
            .justify_between()
            .items_center()
            .bg(p.bg_header)
            .border_t_1()
            .border_color(p.border)
            .text_size(rems(0.66))
            // Left: Live connection indicator + UART badge + feedback message + optional Undo
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .whitespace_nowrap()
                            .child(div().size(px(6.)).rounded(px(3.)).bg(dot_color))
                            .child(
                                div()
                                    .font_family(platform_mono_font())
                                    .text_color(p.text_primary)
                                    .child(uart_summary),
                            ),
                    )
                    .child(Separator::vertical().h(rems(0.75)))
                    .child(
                        div()
                            .text_color(status_fg)
                            .truncate()
                            .child(self.status_message.clone()),
                    )
                    .when(has_undo_preset, |el| {
                        el.child(
                            Button::new("btn-undo-preset-del")
                                .debug_selector(|| "btn-undo-preset-del".to_string())
                                .xsmall()
                                .compact()
                                .outline()
                                .icon(IconName::Undo2)
                                .label(t.undo())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.undo_delete_preset(cx);
                                })),
                        )
                    }),
            )
            // Right: RX / TX live counters + Reset + Charset + Font/Scale shortcut
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .whitespace_nowrap()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .font_family(platform_mono_font())
                            .child(div().text_color(p.rx).child(format!(
                                "RX {} ({})",
                                self.log_buffer.rx_bytes,
                                format_rate(self.rx_rate_bps)
                            )))
                            .child(div().text_color(p.text_muted).child("·"))
                            .child(
                                div()
                                    .text_color(p.tx)
                                    .child(format!("TX {}", self.log_buffer.tx_bytes)),
                            ),
                    )
                    .child(
                        Button::new("btn-reset-counters")
                            .xsmall()
                            .compact()
                            .ghost()
                            .tooltip(t.tip_reset_counters())
                            .label(t.reset())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.log_buffer.reset_counters();
                                this.last_rx_bytes_sample = 0;
                                this.last_tx_bytes_sample = 0;
                                this.rx_rate_bps = 0.0;
                                this.tx_rate_bps = 0.0;
                                cx.notify();
                            })),
                    )
                    .child(Separator::vertical().h(rems(0.75)))
                    .child(
                        div()
                            .font_family(platform_mono_font())
                            .text_color(p.text_secondary)
                            .child(self.config.encoding.label()),
                    )
                    .child(Separator::vertical().h(rems(0.75)))
                    .child(
                        Button::new("btn-status-appearance")
                            .xsmall()
                            .compact()
                            .ghost()
                            .tooltip(t.tip_settings())
                            .label(format!(
                                "{}px · {}%",
                                self.config.terminal_font_size, self.config.ui_scale_percent
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_settings = true;
                                this.settings_tab = SettingsTab::Appearance;
                                this.recording_shortcut = None;
                                cx.notify();
                            })),
                    ),
            )
    }
}
