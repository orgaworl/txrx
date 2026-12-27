//! Three-column, daylight-first GPUI serial debugging workbench powered by `gpui-component`.
//!
//! Layout:
//! - Left Column: Serial port parameters, encoding, hardware modem lines, and view settings.
//! - Center Column: Interactive VT100/ANSI Terminal (or Framed Log) on top + Manual Input & Send
//!   panel on bottom (with one-click / `Cmd+B` / `Ctrl+B` shortcut to save into Right Presets).
//! - Right Column: Predefined Quick-Send Presets supporting per-item Manual Send or Periodic Auto-Send.

use crate::config::{
    BAUD_RATE_PRESETS, DarkThemePreset, DataBitsSetting, FlowControlSetting, KeybindingsConfig,
    ParitySetting, QuickCommand, StopBitsSetting, ThemeMode, WorkMode, WorkspaceConfig,
};
use crate::framing::{EntryKind, FrameAccumulator, FramingMode, LogBuffer, LogEntry};
use crate::i18n::{I18n, UiLang};
use crate::protocol::{
    CharEncoding, ChecksumAlgo, DisplayMode, LineEnding, TxMode, build_tx_payload_encoded,
    encode_text_with_encoding, format_hex_upper, format_rate, format_text_encoded,
};
use crate::serial::{
    IoCommand, IoEvent, ModemLines, PortInfoEntry, SerialSession, VIRTUAL_LOOPBACK_PORT,
    discover_ports,
};
use crate::terminal::{ByteOrigin, TerminalMatch, TerminalScreen, visual_col_to_char_idx};
use crate::theme::{SerialPalette, platform_mono_font, sync_component_theme_and_locale};
use crate::ui_widgets::{DisplayRow, build_display_rows_encoded, signal_pill};
use gpui::{
    App, Bounds, ClipboardItem, Context, Corner, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId,
    InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, Keystroke, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, NoAction, ParentElement, PathPromptOptions,
    Pixels, Point, Render, ScrollDelta, ScrollStrategy, ScrollWheelEvent,
    StatefulInteractiveElement, Style, Styled, Subscription, Task, TextRun, UTF16Selection,
    UniformListScrollHandle, Window, actions, canvas, div, font, prelude::*, px, rgb, rgba, size,
    uniform_list,
};
use gpui_component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::progress::Progress;
use gpui_component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_component::switch::Switch;
use gpui_component::{Disableable, Icon, IconName, Sizable, h_flex, v_flex};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_PAUSED_QUEUE: usize = 5_000;
const MAX_SEND_FILE_BYTES: u64 = 32 * 1024 * 1024;
const WRAP_COLUMN_WIDTH: usize = 84;
const TERM_ROW_HEIGHT: f32 = 20.0;
const TERM_PAD_X: f32 = 10.0;
const TERM_PAD_Y: f32 = 4.0;
const TERM_DEFAULT_CHAR_W: f32 = 7.22;

actions!(
    serial_workspace,
    [
        ToggleConnection,
        ClearTerminal,
        TransmitNow,
        TxComposerSend,
        TxComposerNewline,
        AddComposerToPresets,
        FocusFilterInput,
        FocusTxInput,
        RefreshPortList,
        ExportTextLog,
        ToggleThemeMode,
        ToggleLanguage,
        SwitchWorkMode,
        OpenSettings,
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

/// Active section tab inside the centered Settings modal dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Shortcuts,
}

/// Identifies a customizable shortcut row in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutSlot {
    TxSend,
    TxNewline,
    ToggleConnection,
    AddToPresets,
    SwitchWorkMode,
    ClearTerminal,
    ExportLog,
    FindInLog,
    FocusTx,
    RefreshPorts,
    OpenSettings,
}

impl ShortcutSlot {
    pub const ALL: [Self; 11] = [
        Self::TxSend,
        Self::TxNewline,
        Self::ToggleConnection,
        Self::AddToPresets,
        Self::SwitchWorkMode,
        Self::ClearTerminal,
        Self::ExportLog,
        Self::FindInLog,
        Self::FocusTx,
        Self::RefreshPorts,
        Self::OpenSettings,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::TxSend => "tx_send",
            Self::TxNewline => "tx_newline",
            Self::ToggleConnection => "toggle_connection",
            Self::AddToPresets => "add_to_presets",
            Self::SwitchWorkMode => "switch_work_mode",
            Self::ClearTerminal => "clear_terminal",
            Self::ExportLog => "export_log",
            Self::FindInLog => "find_in_log",
            Self::FocusTx => "focus_tx",
            Self::RefreshPorts => "refresh_ports",
            Self::OpenSettings => "open_settings",
        }
    }

    pub fn label(self, t: I18n) -> &'static str {
        match self {
            Self::TxSend => t.kb_tx_send(),
            Self::TxNewline => t.kb_tx_newline(),
            Self::ToggleConnection => t.kb_toggle_connection(),
            Self::AddToPresets => t.kb_add_to_presets(),
            Self::SwitchWorkMode => t.kb_switch_work_mode(),
            Self::ClearTerminal => t.kb_clear_terminal(),
            Self::ExportLog => t.kb_export_log(),
            Self::FindInLog => t.kb_find_in_log(),
            Self::FocusTx => t.kb_focus_tx(),
            Self::RefreshPorts => t.kb_refresh_ports(),
            Self::OpenSettings => t.kb_open_settings(),
        }
    }

    pub fn get(self, kb: &KeybindingsConfig) -> &str {
        match self {
            Self::TxSend => &kb.tx_send,
            Self::TxNewline => &kb.tx_newline,
            Self::ToggleConnection => &kb.toggle_connection,
            Self::AddToPresets => &kb.add_to_presets,
            Self::SwitchWorkMode => &kb.switch_work_mode,
            Self::ClearTerminal => &kb.clear_terminal,
            Self::ExportLog => &kb.export_log,
            Self::FindInLog => &kb.find_in_log,
            Self::FocusTx => &kb.focus_tx,
            Self::RefreshPorts => &kb.refresh_ports,
            Self::OpenSettings => &kb.open_settings,
        }
    }

    pub fn set(self, kb: &mut KeybindingsConfig, spec: String) {
        match self {
            Self::TxSend => kb.tx_send = spec,
            Self::TxNewline => kb.tx_newline = spec,
            Self::ToggleConnection => kb.toggle_connection = spec,
            Self::AddToPresets => kb.add_to_presets = spec,
            Self::SwitchWorkMode => kb.switch_work_mode = spec,
            Self::ClearTerminal => kb.clear_terminal = spec,
            Self::ExportLog => kb.export_log = spec,
            Self::FindInLog => kb.find_in_log = spec,
            Self::FocusTx => kb.focus_tx = spec,
            Self::RefreshPorts => kb.refresh_ports = spec,
            Self::OpenSettings => kb.open_settings = spec,
        }
    }
}

/// Converts a GPUI `Keystroke` into a canonical keybinding string (e.g. `"shift-enter"`, `"cmd-b"`).
pub fn keystroke_to_binding_spec(ks: &Keystroke) -> Option<String> {
    let key = ks.key.trim().to_ascii_lowercase();
    if key.is_empty()
        || matches!(
            key.as_str(),
            "shift" | "control" | "ctrl" | "alt" | "option" | "platform" | "cmd" | "super" | "meta"
        )
    {
        return None;
    }

    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if ks.modifiers.control {
        parts.push("ctrl");
    }
    if ks.modifiers.alt {
        parts.push("alt");
    }
    if ks.modifiers.shift {
        parts.push("shift");
    }
    if ks.modifiers.platform {
        parts.push("cmd");
    }
    parts.push(&key);
    Some(parts.join("-"))
}

/// Returns `true` when `ks` matches a saved keybinding string such as `"enter"` or `"shift-enter"`.
pub fn keystroke_matches_spec(ks: &Keystroke, spec: &str) -> bool {
    let Some(actual) = keystroke_to_binding_spec(ks) else {
        return false;
    };
    normalize_binding_spec(&actual) == normalize_binding_spec(spec)
}

fn normalize_binding_spec(spec: &str) -> String {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut cmd = false;
    let mut key = String::new();

    for token in spec.trim().to_ascii_lowercase().split('-') {
        match token {
            "" => {}
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "cmd" | "platform" | "super" | "meta" => cmd = true,
            "secondary" => {
                if cfg!(target_os = "macos") {
                    cmd = true;
                } else {
                    ctrl = true;
                }
            }
            other => {
                key = if other == "return" {
                    "enter".to_string()
                } else {
                    other.to_string()
                };
            }
        }
    }

    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    if cmd {
        parts.push("cmd");
    }
    if !key.is_empty() {
        parts.push(&key);
    }
    parts.join("-")
}

/// Formats a keybinding spec for compact human-readable display (e.g. `Shift+Enter`, `⌘B`, `Ctrl+B`).
pub fn format_keystroke_display(spec: &str) -> String {
    let norm = normalize_binding_spec(spec);
    let mut out: Vec<String> = Vec::new();
    for tok in norm.split('-') {
        let pretty = match tok {
            "cmd" => {
                if cfg!(target_os = "macos") {
                    "⌘".to_string()
                } else {
                    "Cmd".to_string()
                }
            }
            "ctrl" => "Ctrl".to_string(),
            "alt" => {
                if cfg!(target_os = "macos") {
                    "⌥".to_string()
                } else {
                    "Alt".to_string()
                }
            }
            "shift" => "Shift".to_string(),
            "enter" => "Enter".to_string(),
            "space" => "Space".to_string(),
            "escape" => "Esc".to_string(),
            "backspace" => "Backspace".to_string(),
            "tab" => "Tab".to_string(),
            other if other.len() == 1 => other.to_ascii_uppercase(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        };
        if !pretty.is_empty() {
            out.push(pretty);
        }
    }
    out.join("+")
}

pub fn bind_workspace_keys(cx: &mut App) {
    bind_workspace_keys_with(&KeybindingsConfig::default(), cx);
}

pub fn bind_workspace_keys_with(kb: &KeybindingsConfig, cx: &mut App) {
    cx.bind_keys([
        // Bottom manual input box overrides (`TxComposer > Input` takes precedence over `Input`'s Enter)
        KeyBinding::new(
            kb.tx_send.as_str(),
            TxComposerSend,
            Some("TxComposer > Input"),
        ),
        KeyBinding::new(
            kb.tx_newline.as_str(),
            TxComposerNewline,
            Some("TxComposer > Input"),
        ),
        // Customizable SerialWorkspace shortcuts
        KeyBinding::new(
            kb.toggle_connection.as_str(),
            ToggleConnection,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.add_to_presets.as_str(),
            AddComposerToPresets,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.switch_work_mode.as_str(),
            SwitchWorkMode,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.clear_terminal.as_str(),
            ClearTerminal,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.export_log.as_str(),
            ExportTextLog,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.find_in_log.as_str(),
            FocusFilterInput,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(kb.focus_tx.as_str(), FocusTxInput, Some("SerialWorkspace")),
        KeyBinding::new(
            kb.refresh_ports.as_str(),
            RefreshPortList,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            kb.open_settings.as_str(),
            OpenSettings,
            Some("SerialWorkspace"),
        ),
        // Standard fixed helpers
        KeyBinding::new("cmd-q", QuitApp, None),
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

/// Unbinds old workspace shortcut specs and installs the updated keymap live.
pub fn rebind_workspace_keys(old: &KeybindingsConfig, new: &KeybindingsConfig, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(old.tx_send.as_str(), NoAction, Some("TxComposer > Input")),
        KeyBinding::new(
            old.tx_newline.as_str(),
            NoAction,
            Some("TxComposer > Input"),
        ),
        KeyBinding::new(
            old.toggle_connection.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            old.add_to_presets.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            old.switch_work_mode.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            old.clear_terminal.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(old.export_log.as_str(), NoAction, Some("SerialWorkspace")),
        KeyBinding::new(old.find_in_log.as_str(), NoAction, Some("SerialWorkspace")),
        KeyBinding::new(old.focus_tx.as_str(), NoAction, Some("SerialWorkspace")),
        KeyBinding::new(
            old.refresh_ports.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
        KeyBinding::new(
            old.open_settings.as_str(),
            NoAction,
            Some("SerialWorkspace"),
        ),
    ]);
    bind_workspace_keys_with(new, cx);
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
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TerminalInputEvent> for TerminalInputCapture {}

impl Focusable for TerminalInputCapture {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalInputCapture {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        // Critical: notify on focus/blur so GPUI repaints TerminalInputHook and registers
        // `window.handle_input(&focus_handle, ...)` with macOS/Linux/Windows text input immediately.
        let _subscriptions = vec![
            cx.on_focus(&focus_handle, window, |_, _, cx| cx.notify()),
            cx.on_blur(&focus_handle, window, |_, _, cx| cx.notify()),
        ];
        Self {
            focus_handle,
            marked_text: String::new(),
            _subscriptions,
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
    pub columns_resize_state: Entity<ResizableState>,
    pub tty_hex_resize_state: Entity<ResizableState>,
    pub term_vscroll_px: f32,
    pub term_stick_to_bottom: bool,
    pub term_tty_hscroll_px: f32,
    pub term_hex_hscroll_px: f32,
    term_char_width_px: f32,
    term_char_width_measured: bool,
    tty_pane_bounds: Rc<Cell<Bounds<Pixels>>>,
    hex_pane_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub terminal_selection: Option<TerminalSelection>,
    pub terminal_selecting: bool,
    pub term_context_menu: Option<TerminalContextMenu>,
    term_hscroll_drag: Option<HScrollDrag>,
    pending_focus_terminal: bool,

    // Keyword Search Bar state (works across Terminal TTY/HEX and Framed Log)
    pub show_search_bar: bool,
    pub search_query: String,
    pub search_matches: Vec<TerminalMatch>,
    pub framed_search_rows: Vec<usize>,
    pub search_cursor: usize,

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
    pub periodic_invalid: bool,
    pub quick_interval_invalid: bool,
    pub periodic_active: bool,
    pub file_transfer: Option<FileTransferStatus>,
    pub history_cursor: Option<usize>,
    pub editing_quick_idx: Option<usize>,
    pub show_settings: bool,
    pub settings_tab: SettingsTab,
    pub recording_shortcut: Option<ShortcutSlot>,
    pub persist_enabled: bool,
    suppress_tx_change: bool,
    suppress_quick_change: bool,

    // gpui-component InputState Entities
    pub port_input: Entity<InputState>,
    pub baud_input: Entity<InputState>,
    pub filter_input: Entity<InputState>,
    pub search_input: Entity<InputState>,
    pub tx_input: Entity<InputState>,
    pub periodic_input: Entity<InputState>,
    pub quick_name_input: Entity<InputState>,
    pub quick_payload_input: Entity<InputState>,
    pub quick_interval_input: Entity<InputState>,

    // Active handles & tasks
    session: Option<SerialSession>,
    _io_task: Option<Task<()>>,
    _ticker_task: Option<Task<()>>,
    _periodic_task: Option<Task<()>>,
    active_preset_timers: BTreeMap<usize, Task<()>>,
    _reconnect_task: Option<Task<()>>,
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
        // Bind saved/default keyboard shortcuts and sync Daylight / Nord / One Dark theme + locale.
        bind_workspace_keys_with(&config.keybindings, cx);
        sync_component_theme_and_locale(
            config.theme,
            config.dark_preset,
            config.lang,
            Some(window),
            cx,
        );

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
            InputState::new(window, cx)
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
        let terminal_capture = cx.new(|cx| TerminalInputCapture::new(window, cx));
        let columns_resize_state = cx.new(|_| ResizableState::default());
        let tty_hex_resize_state = cx.new(|_| ResizableState::default());

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(&terminal_capture, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&columns_resize_state, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&tty_hex_resize_state, |_, _, cx| cx.notify()));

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
            paused_terminal_bytes: Vec::new(),
            filter_query: String::new(),
            display_rows: Vec::new(),
            display_dirty: false,
            selected_entry_id: None,
            log_scroll: UniformListScrollHandle::new(),
            terminal_screen: TerminalScreen::default(),
            terminal_scroll: UniformListScrollHandle::new(),
            terminal_capture,
            columns_resize_state,
            tty_hex_resize_state,
            term_vscroll_px: 0.0,
            term_stick_to_bottom: true,
            term_tty_hscroll_px: 0.0,
            term_hex_hscroll_px: 0.0,
            term_char_width_px: TERM_DEFAULT_CHAR_W,
            term_char_width_measured: false,
            tty_pane_bounds: Rc::new(Cell::new(Bounds::default())),
            hex_pane_bounds: Rc::new(Cell::new(Bounds::default())),
            terminal_selection: None,
            terminal_selecting: false,
            term_context_menu: None,
            term_hscroll_drag: None,
            pending_focus_terminal: false,
            show_search_bar: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            framed_search_rows: Vec::new(),
            search_cursor: 0,
            last_rate_sample: Instant::now(),
            last_rx_bytes_sample: 0,
            last_tx_bytes_sample: 0,
            rx_rate_bps: 0.0,
            tx_rate_bps: 0.0,
            status_message: ready_msg,
            status_is_error: false,
            baud_invalid: false,
            tx_invalid: false,
            periodic_invalid: false,
            quick_interval_invalid: false,
            periodic_active: false,
            file_transfer: None,
            history_cursor: None,
            editing_quick_idx: None,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,
            recording_shortcut: None,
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
            session: None,
            _io_task: None,
            _ticker_task: ticker_task,
            _periodic_task: None,
            active_preset_timers: BTreeMap::new(),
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

    fn persist_config(&self) {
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

    fn sync_tx_validation_state(&mut self, raw: &str) {
        self.tx_invalid = !raw.is_empty()
            && build_tx_payload_encoded(
                raw,
                self.config.tx_mode,
                self.config.encoding,
                self.config.line_ending,
                self.config.checksum,
                self.config.unescape_ascii,
            )
            .is_err();
    }

    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_theme_mode(self.config.theme.toggle(), window, cx);
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme = mode;
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.dark_preset,
            self.config.lang,
            Some(window),
            cx,
        );
        self.persist_config();
        cx.notify();
    }

    pub fn set_dark_preset(
        &mut self,
        preset: DarkThemePreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.dark_preset = preset;
        self.config.theme = ThemeMode::Dark;
        sync_component_theme_and_locale(
            self.config.theme,
            self.config.dark_preset,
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
            self.config.dark_preset,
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
        window.focus(&handle);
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
                if self.paused {
                    if self.paused_terminal_bytes.len() < 1024 * 1024 {
                        self.paused_terminal_bytes.extend_from_slice(&bytes);
                    }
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
                if self.config.terminal_local_echo && !bytes.is_empty() && !self.paused {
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

    fn terminal_max_vscroll(&self) -> f32 {
        let count = self.terminal_screen.total_lines(true).max(1) as f32;
        let content_h = count * TERM_ROW_HEIGHT + TERM_PAD_Y * 2.0 + 14.0;
        let active_bounds = if self.config.display_mode == DisplayMode::Hex {
            self.hex_pane_bounds.get()
        } else {
            self.tty_pane_bounds.get()
        };
        let raw_h = f32::from(active_bounds.size.height);
        let view_h = if raw_h > 20.0 { raw_h } else { 200.0 };
        (content_h - view_h).max(0.0)
    }

    fn terminal_max_hscroll(&self, pane: SelectionPane) -> f32 {
        let max_cols = self
            .terminal_screen
            .max_visual_cols(pane == SelectionPane::Hex) as f32;
        let content_w = max_cols * self.term_char_width_px + TERM_PAD_X * 2.0 + 24.0;
        let bounds = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.get(),
            SelectionPane::Hex => self.hex_pane_bounds.get(),
        };
        let view_w = f32::from(bounds.size.width).max(120.0);
        (content_w - view_w).max(0.0)
    }

    fn scroll_terminal_to_bottom(&mut self) {
        if self.config.auto_scroll {
            self.term_stick_to_bottom = true;
            self.term_vscroll_px = self.terminal_max_vscroll();
            let count = self.terminal_screen.total_lines(true);
            if count > 0 {
                self.terminal_scroll
                    .scroll_to_item(count - 1, ScrollStrategy::Bottom);
            }
        }
    }

    pub fn open_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search_bar = true;
        self.recompute_search_matches();
        self.search_input.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    pub fn close_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search_bar = false;
        if self.config.work_mode == WorkMode::Terminal {
            self.focus_terminal(window, cx);
        } else {
            window.focus(&self.focus_handle);
        }
        cx.notify();
    }

    pub fn search_match_count(&self) -> usize {
        if self.config.work_mode == WorkMode::Terminal {
            self.search_matches.len()
        } else {
            self.framed_search_rows.len()
        }
    }

    pub fn recompute_search_matches(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_matches.clear();
            self.framed_search_rows.clear();
            self.search_cursor = 0;
            return;
        }
        if self.config.work_mode == WorkMode::Terminal {
            let show_tty = matches!(
                self.config.display_mode,
                DisplayMode::Ascii | DisplayMode::Mixed
            );
            let show_hex = matches!(
                self.config.display_mode,
                DisplayMode::Hex | DisplayMode::Mixed
            );
            self.search_matches = self.terminal_screen.find_matches(&q, show_tty, show_hex);
            if self.search_matches.is_empty() || self.search_cursor >= self.search_matches.len() {
                self.search_cursor = 0;
            }
        } else {
            self.rebuild_display_rows_if_needed();
            let q_low = q.to_lowercase();
            self.framed_search_rows = self
                .display_rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| r.text.to_lowercase().contains(&q_low).then_some(ix))
                .collect();
            if self.framed_search_rows.is_empty()
                || self.search_cursor >= self.framed_search_rows.len()
            {
                self.search_cursor = 0;
            }
        }
    }

    pub fn step_search_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.search_match_count();
        if count == 0 {
            return;
        }
        if forward {
            self.search_cursor = (self.search_cursor + 1) % count;
        } else {
            self.search_cursor = (self.search_cursor + count - 1) % count;
        }
        self.scroll_to_active_search_match();
        cx.notify();
    }

    fn scroll_to_active_search_match(&mut self) {
        if self.config.work_mode == WorkMode::Terminal {
            let Some(&hit) = self.search_matches.get(self.search_cursor) else {
                return;
            };
            self.term_stick_to_bottom = false;
            let active_bounds = if hit.in_hex {
                self.hex_pane_bounds.get()
            } else {
                self.tty_pane_bounds.get()
            };
            let view_h = f32::from(active_bounds.size.height).max(200.0);
            let target_y = (hit.row as f32 * TERM_ROW_HEIGHT - view_h * 0.35)
                .clamp(0.0, self.terminal_max_vscroll());
            self.term_vscroll_px = target_y;

            let pane = if hit.in_hex {
                SelectionPane::Hex
            } else {
                SelectionPane::Tty
            };
            let view_w = f32::from(active_bounds.size.width).max(120.0);
            let target_x = (hit.col_start as f32 * self.term_char_width_px - view_w * 0.25)
                .clamp(0.0, self.terminal_max_hscroll(pane));
            match pane {
                SelectionPane::Tty => self.term_tty_hscroll_px = target_x,
                SelectionPane::Hex => self.term_hex_hscroll_px = target_x,
            }
        } else if let Some(&row_ix) = self.framed_search_rows.get(self.search_cursor) {
            self.log_scroll
                .scroll_to_item(row_ix, ScrollStrategy::Center);
        }
    }

    fn point_to_term_pos(&self, pane: SelectionPane, pos: Point<Pixels>) -> TermPos {
        let bounds = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.get(),
            SelectionPane::Hex => self.hex_pane_bounds.get(),
        };
        let hscroll = match pane {
            SelectionPane::Tty => self.term_tty_hscroll_px,
            SelectionPane::Hex => self.term_hex_hscroll_px,
        };
        let line_count = self.terminal_screen.total_lines(true).max(1);
        let rel_y = (f32::from(pos.y - bounds.top()) - TERM_PAD_Y + self.term_vscroll_px).max(0.0);
        let row = ((rel_y / TERM_ROW_HEIGHT).floor() as usize).min(line_count - 1);

        let rel_x = (f32::from(pos.x - bounds.left()) - TERM_PAD_X + hscroll).max(0.0);
        let target_col = rel_x / self.term_char_width_px.max(4.0);
        let line_str = match pane {
            SelectionPane::Tty => self.terminal_screen.line_at(row, false),
            SelectionPane::Hex => self.terminal_screen.hex_line_at(row),
        };
        let col = visual_col_to_char_idx(&line_str, target_col);
        TermPos { row, col }
    }

    pub fn selected_terminal_text(&self) -> Option<String> {
        let sel = self.terminal_selection?;
        if sel.is_empty() {
            return None;
        }
        let (start, end) = sel.normalized();
        let text = self.terminal_screen.extract_selection(
            start.row,
            start.col,
            end.row,
            end.col,
            sel.pane == SelectionPane::Hex,
        );
        if text.is_empty() { None } else { Some(text) }
    }

    pub fn copy_terminal_selection_or_all(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.selected_terminal_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
            self.set_status("Copied selection to clipboard.", false);
            cx.notify();
        } else {
            self.copy_all_logs(cx);
        }
    }

    pub fn select_all_in_pane(&mut self, pane: SelectionPane, cx: &mut Context<Self>) {
        let total = self.terminal_screen.total_lines(true);
        if total == 0 {
            return;
        }
        let last_row = total - 1;
        let last_text = match pane {
            SelectionPane::Tty => self.terminal_screen.line_at(last_row, false),
            SelectionPane::Hex => self.terminal_screen.hex_line_at(last_row),
        };
        self.terminal_selection = Some(TerminalSelection {
            pane,
            anchor: TermPos { row: 0, col: 0 },
            focus: TermPos {
                row: last_row,
                col: last_text.chars().count(),
            },
        });
        cx.notify();
    }

    pub fn paste_clipboard_to_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
            && !text.is_empty()
        {
            self.send_terminal_live_text(&text, cx);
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

    pub fn transmit_composer_payload(&mut self, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).value().to_string();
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
                    self.tx_invalid = false;
                }
            }
            Err(err) => {
                self.tx_invalid = true;
                self.set_status(format!("{err}"), true);
            }
        }
        cx.notify();
    }

    /// Saves the current bottom manual composer value (and mode/EOL/CRC/interval) into the right-hand presets column.
    pub fn add_composer_to_presets(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.tx_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            self.set_status("Enter payload before adding to presets.", true);
            cx.notify();
            return;
        }

        let clean_title: String = raw.trim().chars().take(16).collect();
        let default_name = if clean_title.is_empty() {
            format!("Preset {}", self.config.quick_commands.len() + 1)
        } else {
            clean_title
        };

        let new_cmd = QuickCommand {
            name: default_name.clone(),
            payload: raw,
            mode: self.config.tx_mode,
            line_ending: self.config.line_ending,
            checksum: self.config.checksum,
            periodic: self.periodic_active,
            interval_ms: self.config.periodic_interval_ms.clamp(10, 3_600_000),
        };

        self.config.quick_commands.push(new_cmd);
        self.persist_config();
        self.editing_quick_idx = None;
        self.set_status(format!("Added preset '{default_name}'"), false);
        cx.notify();
    }

    /// Manual one-shot execution of a right-column preset.
    pub fn execute_quick_command(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
            self.load_quick_into_composer(&cmd, window, cx);
            self.set_status(format!("Port closed — loaded '{}'", cmd.name), true);
            cx.notify();
            return;
        }
        self.transmit_preset_now(idx, false, cx);
    }

    fn transmit_preset_now(&mut self, idx: usize, silent_status: bool, cx: &mut Context<Self>) {
        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if !self.connection.is_open() {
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
                if bytes.is_empty() {
                    if !silent_status {
                        self.set_status(format!("{}: empty payload", cmd.name), true);
                    }
                    return;
                }
                if let Some(session) = &self.session {
                    session.send_command(IoCommand::Write { bytes, note: None });
                    if !silent_status {
                        self.set_status(format!("Sent '{}'", cmd.name), false);
                    }
                }
            }
            Err(err) => {
                self.stop_preset_timer(idx);
                self.set_status(format!("{}: {err}", cmd.name), true);
            }
        }
        cx.notify();
    }

    pub fn is_preset_timer_running(&self, idx: usize) -> bool {
        self.active_preset_timers.contains_key(&idx)
    }

    pub fn toggle_preset_timer(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_preset_timer_running(idx) {
            self.stop_preset_timer(idx);
            self.set_status("Preset timer stopped.", false);
            cx.notify();
            return;
        }

        if !self.connection.is_open() {
            self.set_status("Open serial port first.", true);
            cx.notify();
            return;
        }

        let Some(cmd) = self.config.quick_commands.get(idx).cloned() else {
            return;
        };
        if cmd.payload.trim().is_empty() && cmd.mode == TxMode::Hex {
            self.set_status(format!("{}: empty payload", cmd.name), true);
            cx.notify();
            return;
        }
        if let Err(err) = build_tx_payload_encoded(
            &cmd.payload,
            cmd.mode,
            self.config.encoding,
            cmd.line_ending,
            cmd.checksum,
            false,
        ) {
            self.set_status(format!("{}: {err}", cmd.name), true);
            cx.notify();
            return;
        }

        // Ensure preset is marked in Periodic mode
        if let Some(slot) = self.config.quick_commands.get_mut(idx) {
            slot.periodic = true;
        }
        self.persist_config();
        self.start_preset_timer(idx, cx);
        self.set_status(
            format!("Preset '{}' looping ({} ms)", cmd.name, cmd.interval_ms),
            false,
        );
        cx.notify();
    }

    fn start_preset_timer(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(cmd) = self.config.quick_commands.get(idx) else {
            return;
        };
        let interval = Duration::from_millis(cmd.interval_ms.clamp(10, 3_600_000));
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let keep_going = this
                    .update(cx, |ws, cx| {
                        if !ws.connection.is_open() || !ws.active_preset_timers.contains_key(&idx) {
                            ws.active_preset_timers.remove(&idx);
                            cx.notify();
                            return false;
                        }
                        ws.transmit_preset_now(idx, true, cx);
                        ws.active_preset_timers.contains_key(&idx)
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self.active_preset_timers.insert(idx, task);
    }

    pub fn stop_preset_timer(&mut self, idx: usize) {
        self.active_preset_timers.remove(&idx);
    }

    pub fn stop_all_preset_timers(&mut self) {
        self.active_preset_timers.clear();
    }

    fn delete_preset(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.config.quick_commands.len() {
            return;
        }
        // Snapshot running indices other than `idx`, shifted after removal
        let running_shifted: Vec<usize> = self
            .active_preset_timers
            .keys()
            .copied()
            .filter(|&k| k != idx)
            .map(|k| if k > idx { k - 1 } else { k })
            .collect();
        self.active_preset_timers.clear();

        self.config.quick_commands.remove(idx);
        self.editing_quick_idx = match self.editing_quick_idx {
            Some(cur) if cur == idx => None,
            Some(cur) if cur > idx => Some(cur - 1),
            other => other,
        };
        self.persist_config();

        for new_ix in running_shifted {
            self.start_preset_timer(new_ix, cx);
        }
        cx.notify();
    }

    fn load_quick_into_composer(
        &mut self,
        cmd: &QuickCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.config.tx_mode = cmd.mode;
        self.config.line_ending = cmd.line_ending;
        self.config.checksum = cmd.checksum;
        let placeholder = Self::tx_placeholder_for(cmd.mode, self.i18n());
        let payload = cmd.payload.clone();
        self.suppress_tx_change = true;
        self.tx_input.update(cx, |i, cx| {
            i.set_placeholder(placeholder, window, cx);
            i.set_value(payload, window, cx);
        });
        self.suppress_tx_change = false;
        self.tx_invalid = false;
    }

    fn recall_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        self.set_tx_text(text, window, cx);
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

        let raw = self.tx_input.read(cx).value().to_string();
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
            self.tx_invalid = true;
            self.set_status(format!("{err}"), true);
            cx.notify();
            return;
        }

        let ms_txt = self.periodic_input.read(cx).value().trim().to_string();
        let Ok(ms) = ms_txt.parse::<u64>() else {
            self.periodic_invalid = true;
            self.set_status("Invalid interval (10..3600000 ms)", true);
            cx.notify();
            return;
        };
        if !(10..=3_600_000).contains(&ms) {
            self.periodic_invalid = true;
            self.set_status("Interval must be 10..3600000 ms", true);
            cx.notify();
            return;
        }

        self.periodic_invalid = false;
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

    fn load_editor_fields_for(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = self.config.quick_commands.get(idx).cloned() {
            self.suppress_quick_change = true;
            self.quick_name_input
                .update(cx, |i, cx| i.set_value(cmd.name, window, cx));
            self.quick_payload_input
                .update(cx, |i, cx| i.set_value(cmd.payload, window, cx));
            self.quick_interval_input.update(cx, |i, cx| {
                i.set_value(cmd.interval_ms.to_string(), window, cx)
            });
            self.suppress_quick_change = false;
            self.quick_interval_invalid = false;
            self.editing_quick_idx = Some(idx);
        }
    }

    fn toggle_quick_editor(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_quick_idx == Some(idx) {
            self.editing_quick_idx = None;
            cx.notify();
            return;
        }
        self.load_editor_fields_for(idx, window, cx);
        cx.notify();
    }

    // =========================================================================
    // THREE-COLUMN GPUI-COMPONENT WORKBENCH RENDERERS
    // =========================================================================

    /// Column 1 (Left, `216px`): Serial Configuration, Encoding, Modem Pins, and Terminal/View Options.
    fn render_left_config_column(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let busy = self.connection.is_busy();
        let is_open = self.connection.is_open();
        let is_dark = p.is_dark;
        let ws = cx.entity().downgrade();

        let ports_snapshot = self.ports.clone();
        let current_port = self.config.serial.port_name.clone();
        let current_baud = self.config.serial.baud_rate;
        let ser = self.config.serial.clone();
        let current_enc = self.config.encoding;
        let current_framing = self.config.framing_mode;
        let is_terminal = self.config.work_mode == WorkMode::Terminal;

        let open_btn = match &self.connection {
            ConnectionState::Disconnected => Button::new("btn-open-close")
                .debug_selector(|| "btn-open-close".to_string())
                .small()
                .w_full()
                .primary()
                .label(t.open()),
            ConnectionState::Connecting => Button::new("btn-open-close")
                .debug_selector(|| "btn-open-close".to_string())
                .small()
                .w_full()
                .warning()
                .label(t.connecting()),
            ConnectionState::Connected => Button::new("btn-open-close")
                .debug_selector(|| "btn-open-close".to_string())
                .small()
                .w_full()
                .danger()
                .label(t.close()),
            ConnectionState::Reconnecting { attempt } => Button::new("btn-open-close")
                .debug_selector(|| "btn-open-close".to_string())
                .small()
                .w_full()
                .warning()
                .label(format!("{} #{attempt}", t.cancel_reconnect())),
        }
        .on_click(cx.listener(|this, _, _, cx| this.toggle_connection(cx)));

        let framing_short = match current_framing {
            FramingMode::NewlineWithIdle { .. } => "LF+40ms",
            FramingMode::PacketTimeout { timeout_ms: 10 } => "10ms",
            FramingMode::PacketTimeout { timeout_ms: 20 } => "20ms",
            FramingMode::PacketTimeout { timeout_ms: 50 } => "50ms",
            FramingMode::PacketTimeout { .. } => "Idle",
            FramingMode::Immediate => "Raw",
        };

        v_flex()
            .id("col-left-config")
            .debug_selector(|| "col-left-config".to_string())
            .size_full()
            .bg(p.bg_panel)
            // Column Header (32px)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .px_2p5()
                    .h(px(32.))
                    .bg(p.bg_header)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child(t.config_title()),
                    )
                    .child(
                        h_flex()
                            .gap_0p5()
                            .child(
                                Button::new("btn-refresh")
                                    .debug_selector(|| "btn-refresh".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::Redo2)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.refresh_ports(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-settings")
                                    .debug_selector(|| "btn-settings".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::Settings2)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_settings(cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-theme")
                                    .debug_selector(|| "btn-theme".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(if is_dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("btn-lang")
                                    .debug_selector(|| "btn-lang".to_string())
                                    .xsmall()
                                    .compact()
                                    .outline()
                                    .label(self.config.lang.switch_label())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_language(window, cx);
                                    })),
                            ),
                    ),
            )
            // Scrollable Configuration Form Body
            .child(
                v_flex()
                    .id("left-config-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2p5()
                    .gap_2()
                    .text_xs()
                    // 1. Port Combo
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().text_color(p.text_secondary).child(t.port_label()))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Input::new(&self.port_input).xsmall().disabled(busy),
                                        ),
                                    )
                                    .child(
                                        div().relative().child(
                                            Button::new("port-trigger")
                                                .debug_selector(|| "port-trigger".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .icon(IconName::ChevronDown)
                                                .disabled(busy)
                                                .dropdown_menu({
                                                    let ws = ws.clone();
                                                    move |mut menu, _, _| {
                                                        menu = menu
                                                            .scrollable(true)
                                                            .max_h(px(280.))
                                                            .min_w(px(230.));
                                                        for entry in &ports_snapshot {
                                                            let port_name = entry.name.clone();
                                                            let checked = port_name == current_port;
                                                            let label = if entry.subtitle.is_empty()
                                                            {
                                                                port_name.clone()
                                                            } else {
                                                                format!(
                                                                    "{port_name}  ({})",
                                                                    entry.subtitle
                                                                )
                                                            };
                                                            let ws_item = ws.clone();
                                                            menu = menu.item(
                                                                PopupMenuItem::new(label)
                                                                    .checked(checked)
                                                                    .on_click(
                                                                        move |_, window, app| {
                                                                            let _ = ws_item.update(
                                                                                app,
                                                                                |this, cx| {
                                                                                    this.set_port_name(
                                                                                        port_name.clone(),
                                                                                        window,
                                                                                        cx,
                                                                                    );
                                                                                },
                                                                            );
                                                                        },
                                                                    ),
                                                            );
                                                        }
                                                        menu
                                                    }
                                                }),
                                        ),
                                    ),
                            ),
                    )
                    // 2. Baud Rate Combo
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_1()
                            .child(div().text_color(p.text_secondary).child(t.baud_label()))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        div().w(px(106.)).child(
                                            Input::new(&self.baud_input)
                                                .xsmall()
                                                .disabled(busy)
                                                .when(self.baud_invalid, |el| {
                                                    el.border_color(p.danger)
                                                }),
                                        ),
                                    )
                                    .child(
                                        div().relative().child(
                                            Button::new("baud-trigger")
                                                .debug_selector(|| "baud-trigger".to_string())
                                                .xsmall()
                                                .compact()
                                                .outline()
                                                .icon(IconName::ChevronDown)
                                                .disabled(busy)
                                                .dropdown_menu({
                                                    let ws = ws.clone();
                                                    move |mut menu, _, _| {
                                                        menu = menu
                                                            .scrollable(true)
                                                            .max_h(px(260.))
                                                            .min_w(px(128.));
                                                        for rate in BAUD_RATE_PRESETS {
                                                            let ws_item = ws.clone();
                                                            menu = menu.item(
                                                                PopupMenuItem::new(format!(
                                                                    "{rate} bps"
                                                                ))
                                                                .checked(rate == current_baud)
                                                                .on_click(move |_, window, app| {
                                                                    let _ = ws_item.update(
                                                                        app,
                                                                        |this, cx| {
                                                                            this.set_baud_rate(
                                                                                rate, window, cx,
                                                                            );
                                                                        },
                                                                    );
                                                                }),
                                                            );
                                                        }
                                                        menu
                                                    }
                                                }),
                                        ),
                                    ),
                            ),
                    )
                    // 3. Data Bits (5 / 6 / 7 / 8)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.data_bits()))
                            .child(
                                ButtonGroup::new("grp-data-bits")
                                    .xsmall()
                                    .compact()
                                    .disabled(busy)
                                    .children(DataBitsSetting::ALL.into_iter().enumerate().map(
                                        |(ix, db)| {
                                            let active = ser.data_bits == db;
                                            Button::new(("db", ix))
                                                .label(db.label())
                                                .when(active, |b| b.custom(soft))
                                                .when(!active, |b| b.outline())
                                        },
                                    ))
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                        if let Some(&ix) = ixs.first()
                                            && let Some(&db) = DataBitsSetting::ALL.get(ix)
                                        {
                                            this.config.serial.data_bits = db;
                                            this.persist_config();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    // 4. Parity (None / Odd / Even)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.parity()))
                            .child(
                                ButtonGroup::new("grp-parity")
                                    .xsmall()
                                    .compact()
                                    .disabled(busy)
                                    .children(ParitySetting::ALL.into_iter().enumerate().map(
                                        |(ix, par)| {
                                            let active = ser.parity == par;
                                            Button::new(("par", ix))
                                                .debug_selector(move || format!("par-opt-{ix}"))
                                                .label(par.label())
                                                .when(active, |b| b.custom(soft))
                                                .when(!active, |b| b.outline())
                                        },
                                    ))
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                        if let Some(&ix) = ixs.first()
                                            && let Some(&par) = ParitySetting::ALL.get(ix)
                                        {
                                            this.config.serial.parity = par;
                                            this.persist_config();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    // 5. Stop Bits (1 / 2)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.stop_bits()))
                            .child(
                                ButtonGroup::new("grp-stop-bits")
                                    .xsmall()
                                    .compact()
                                    .disabled(busy)
                                    .children(StopBitsSetting::ALL.into_iter().enumerate().map(
                                        |(ix, sb)| {
                                            let active = ser.stop_bits == sb;
                                            Button::new(("sb", ix))
                                                .label(sb.label())
                                                .when(active, |b| b.custom(soft))
                                                .when(!active, |b| b.outline())
                                        },
                                    ))
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                        if let Some(&ix) = ixs.first()
                                            && let Some(&sb) = StopBitsSetting::ALL.get(ix)
                                        {
                                            this.config.serial.stop_bits = sb;
                                            this.persist_config();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    // 6. Flow Control (None / XON / RTS)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.flow_ctrl()))
                            .child(
                                ButtonGroup::new("grp-flow")
                                    .xsmall()
                                    .compact()
                                    .disabled(busy)
                                    .children(FlowControlSetting::ALL.into_iter().enumerate().map(
                                        |(ix, fl)| {
                                            let short = match fl {
                                                FlowControlSetting::None => "None",
                                                FlowControlSetting::Software => "XON",
                                                FlowControlSetting::Hardware => "RTS",
                                            };
                                            let active = ser.flow_control == fl;
                                            Button::new(("fl", ix))
                                                .label(short)
                                                .when(active, |b| b.custom(soft))
                                                .when(!active, |b| b.outline())
                                        },
                                    ))
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                        if let Some(&ix) = ixs.first()
                                            && let Some(&fl) = FlowControlSetting::ALL.get(ix)
                                        {
                                            this.config.serial.flow_control = fl;
                                            this.persist_config();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    // 7. Character Encoding (10 encodings)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.encoding_label()))
                            .child(
                                div().relative().child(
                                    Button::new("btn-encoding-menu")
                                        .debug_selector(|| "btn-encoding-menu".to_string())
                                        .xsmall()
                                        .compact()
                                        .outline()
                                        .icon(IconName::Globe)
                                        .label(current_enc.label())
                                        .dropdown_menu({
                                            let ws = ws.clone();
                                            move |mut menu, _, _| {
                                                menu = menu
                                                    .scrollable(true)
                                                    .max_h(px(300.))
                                                    .min_w(px(210.));
                                                for enc in CharEncoding::ALL {
                                                    let ws_item = ws.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(format!(
                                                            "{} — {}",
                                                            enc.label(),
                                                            enc.subtitle()
                                                        ))
                                                        .checked(enc == current_enc)
                                                        .on_click(move |_, _, app| {
                                                            let _ =
                                                                ws_item.update(app, |this, cx| {
                                                                    this.set_encoding(enc, cx);
                                                                });
                                                        }),
                                                    );
                                                }
                                                menu
                                            }
                                        }),
                                ),
                            ),
                    )
                    // 8. Auto-Reconnect Switch
                    .child(
                        Switch::new("sw-auto-reconn")
                            .small()
                            .checked(ser.auto_reconnect)
                            .label(t.auto_reconnect())
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.config.serial.auto_reconnect = *checked;
                                this.persist_config();
                                cx.notify();
                            })),
                    )
                    // 9. Full-width Open / Close Port Primary Button
                    .child(open_btn)
                    // 10. Modem Lines Section (DTR / RTS / BREAK + live CTS / DSR)
                    .child(
                        v_flex()
                            .pt_2()
                            .gap_1p5()
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .text_color(p.text_secondary)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(t.pins_section_title()),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .gap_1()
                                    .child(
                                        signal_pill("pin-dtr", "DTR", self.dtr_level, true, p)
                                            .debug_selector(|| "pin-dtr".to_string())
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.toggle_dtr(cx)),
                                            ),
                                    )
                                    .child(
                                        signal_pill("pin-rts", "RTS", self.rts_level, true, p)
                                            .debug_selector(|| "pin-rts".to_string())
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.toggle_rts(cx)),
                                            ),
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
                                    .child(
                                        Button::new("btn-send-break")
                                            .debug_selector(|| "btn-send-break".to_string())
                                            .xsmall()
                                            .compact()
                                            .outline()
                                            .disabled(!is_open)
                                            .label(t.send_break())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.send_break_signal(cx);
                                            })),
                                    ),
                            ),
                    )
                    // 11. Terminal & View Settings Section
                    .child(
                        v_flex()
                            .pt_2()
                            .gap_2()
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .text_color(p.text_secondary)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(t.view_section_title()),
                            )
                            // Mode Switch: [ 终端模式 | 分帧日志 ] (calm soft-slate active fill)
                            .child(
                                ButtonGroup::new("work-mode-tabs")
                                    .xsmall()
                                    .compact()
                                    .child(
                                        Button::new("mode-term-btn")
                                            .debug_selector(|| "mode-terminal".to_string())
                                            .label(t.mode_terminal())
                                            .when(is_terminal, |b| b.custom(soft))
                                            .when(!is_terminal, |b| b.outline()),
                                    )
                                    .child(
                                        Button::new("mode-dir-btn")
                                            .debug_selector(|| "mode-direct".to_string())
                                            .label(t.mode_direct())
                                            .when(!is_terminal, |b| b.custom(soft))
                                            .when(is_terminal, |b| b.outline()),
                                    )
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                        if let Some(&ix) = ixs.first() {
                                            let mode = if ix == 0 {
                                                WorkMode::Terminal
                                            } else {
                                                WorkMode::Direct
                                            };
                                            this.set_work_mode(mode, window, cx);
                                        }
                                    })),
                            )
                            // Display Format: Independent multi-select [TTY] + [HEX] (or [文本] + [HEX])
                            // At least one pane always stays enabled; selecting both shows TTY | HEX split!
                            .child({
                                let disp = self.config.display_mode;
                                let tty_on =
                                    matches!(disp, DisplayMode::Ascii | DisplayMode::Mixed);
                                let hex_on = matches!(disp, DisplayMode::Hex | DisplayMode::Mixed);
                                let first_label = if is_terminal { "TTY" } else { t.view_text() };

                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("tty-ascii-btn")
                                            .debug_selector(|| "mode-tty-only".to_string())
                                            .xsmall()
                                            .compact()
                                            .label(first_label)
                                            .when(tty_on, |b| b.custom(soft))
                                            .when(!tty_on, |b| b.outline())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.display_mode =
                                                    match this.config.display_mode {
                                                        DisplayMode::Ascii => DisplayMode::Ascii,
                                                        DisplayMode::Hex => DisplayMode::Mixed,
                                                        DisplayMode::Mixed => DisplayMode::Hex,
                                                    };
                                                this.terminal_selection = None;
                                                this.term_context_menu = None;
                                                this.display_dirty = true;
                                                this.rebuild_display_rows_if_needed();
                                                this.recompute_search_matches();
                                                this.persist_config();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("tty-hex-btn")
                                            .debug_selector(|| "mode-hex-only".to_string())
                                            .xsmall()
                                            .compact()
                                            .label("HEX")
                                            .when(hex_on, |b| b.custom(soft))
                                            .when(!hex_on, |b| b.outline())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.display_mode =
                                                    match this.config.display_mode {
                                                        DisplayMode::Hex => DisplayMode::Hex,
                                                        DisplayMode::Ascii => DisplayMode::Mixed,
                                                        DisplayMode::Mixed => DisplayMode::Ascii,
                                                    };
                                                this.terminal_selection = None;
                                                this.term_context_menu = None;
                                                this.display_dirty = true;
                                                this.rebuild_display_rows_if_needed();
                                                this.recompute_search_matches();
                                                this.persist_config();
                                                cx.notify();
                                            })),
                                    )
                            })
                            // Framing selector when in Framed Log mode
                            .when(!is_terminal, |el| {
                                    el.child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_color(p.text_secondary)
                                                    .child(t.framing_label()),
                                            )
                                            .child(
                                                div().relative().child(
                                                    Button::new("btn-framing")
                                                        .xsmall()
                                                        .compact()
                                                        .outline()
                                                        .label(framing_short)
                                                        .dropdown_menu({
                                                            let ws = ws.clone();
                                                            move |mut menu, _, _| {
                                                                for preset in FramingMode::PRESETS {
                                                                    let ws_item = ws.clone();
                                                                    menu = menu.item(
                                                                        PopupMenuItem::new(
                                                                            preset.label(),
                                                                        )
                                                                        .checked(
                                                                            preset
                                                                                == current_framing,
                                                                        )
                                                                        .on_click(
                                                                            move |_, _, app| {
                                                                                let _ = ws_item
                                                                                    .update(
                                                                                        app,
                                                                                        |this,
                                                                                         cx| {
                                                                                            this.flush_pending_rx_now();
                                                                                            this.config.framing_mode = preset;
                                                                                            this.accumulator.set_mode(preset);
                                                                                            this.persist_config();
                                                                                            cx.notify();
                                                                                        },
                                                                                    );
                                                                            },
                                                                        ),
                                                                    );
                                                                }
                                                                menu
                                                            }
                                                        }),
                                                ),
                                            ),
                                    )
                                },
                            )
                            // Compact View Toggle Buttons
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(
                                        Button::new("tog-echo")
                                            .xsmall()
                                            .compact()
                                            .when(self.config.terminal_local_echo, |b| {
                                                b.custom(soft)
                                            })
                                            .when(!self.config.terminal_local_echo, |b| b.outline())
                                            .label(t.local_echo())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.terminal_local_echo =
                                                    !this.config.terminal_local_echo;
                                                this.persist_config();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("tog-follow")
                                            .xsmall()
                                            .compact()
                                            .when(self.config.auto_scroll, |b| b.custom(soft))
                                            .when(!self.config.auto_scroll, |b| b.outline())
                                            .label(t.follow())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.auto_scroll = !this.config.auto_scroll;
                                                if this.config.auto_scroll {
                                                    this.scroll_terminal_to_bottom();
                                                }
                                                this.persist_config();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("tog-colorize-rx-tx")
                                            .debug_selector(|| "tog-colorize-rx-tx".to_string())
                                            .xsmall()
                                            .compact()
                                            .when(self.config.colorize_rx_tx, |b| b.custom(soft))
                                            .when(!self.config.colorize_rx_tx, |b| b.outline())
                                            .label(t.colorize_short())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.colorize_rx_tx =
                                                    !this.config.colorize_rx_tx;
                                                this.persist_config();
                                                cx.notify();
                                            })),
                                    )
                                    .when(!is_terminal, |el| {
                                            el.child(
                                                Button::new("tog-time")
                                                    .xsmall()
                                                    .compact()
                                                    .when(self.config.show_timestamps, |b| {
                                                        b.custom(soft)
                                                    })
                                                    .when(!self.config.show_timestamps, |b| {
                                                        b.outline()
                                                    })
                                                    .label(t.time())
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.config.show_timestamps =
                                                            !this.config.show_timestamps;
                                                        this.persist_config();
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new("tog-wrap")
                                                    .xsmall()
                                                    .compact()
                                                    .when(self.config.word_wrap, |b| b.custom(soft))
                                                    .when(!self.config.word_wrap, |b| b.outline())
                                                    .label(t.wrap())
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.config.word_wrap =
                                                            !this.config.word_wrap;
                                                        this.display_dirty = true;
                                                        this.rebuild_display_rows_if_needed();
                                                        this.persist_config();
                                                        cx.notify();
                                                    })),
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.show_settings = !self.show_settings;
        if !self.show_settings {
            self.recording_shortcut = None;
        }
        cx.notify();
    }

    pub fn update_shortcut(&mut self, slot: ShortcutSlot, spec: String, cx: &mut Context<Self>) {
        let old = self.config.keybindings.clone();
        slot.set(&mut self.config.keybindings, spec);
        self.config.keybindings.sanitize();
        let new = self.config.keybindings.clone();
        rebind_workspace_keys(&old, &new, cx);
        self.persist_config();
        cx.notify();
    }

    pub fn reset_keybindings(&mut self, cx: &mut Context<Self>) {
        let old = self.config.keybindings.clone();
        self.config.keybindings = KeybindingsConfig::default();
        self.recording_shortcut = None;
        rebind_workspace_keys(&old, &self.config.keybindings, cx);
        self.persist_config();
        cx.notify();
    }

    /// Centered Settings Dialog Modal: Theme / Nord & One Dark / Language / Local Echo + Custom Keyboard Shortcuts.
    fn render_settings_modal(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let tab = self.settings_tab;
        let theme_mode = self.config.theme;
        let dark_preset = self.config.dark_preset;
        let lang = self.config.lang;
        let local_echo = self.config.terminal_local_echo;
        let colorize_rx_tx = self.config.colorize_rx_tx;
        let recording = self.recording_shortcut;
        let kb = self.config.keybindings.clone();
        let is_enter_send = normalize_binding_spec(&kb.tx_send) == "enter"
            && normalize_binding_spec(&kb.tx_newline) == "shift-enter";

        let body = if tab == SettingsTab::Appearance {
            v_flex()
                .flex_1()
                .p_4()
                .gap_3()
                .text_xs()
                // 1. Theme Mode: [Light | Dark]
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.theme_mode_label()),
                        )
                        .child(
                            ButtonGroup::new("set-theme-mode")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-light")
                                        .debug_selector(|| "btn-set-light".to_string())
                                        .label(t.theme_light())
                                        .when(theme_mode == ThemeMode::Light, |b| b.custom(soft))
                                        .when(theme_mode != ThemeMode::Light, |b| b.outline()),
                                )
                                .child(
                                    Button::new("set-dark")
                                        .debug_selector(|| "btn-set-dark".to_string())
                                        .label(t.theme_dark())
                                        .when(theme_mode == ThemeMode::Dark, |b| b.custom(soft))
                                        .when(theme_mode != ThemeMode::Dark, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let mode = if ix == 1 {
                                            ThemeMode::Dark
                                        } else {
                                            ThemeMode::Light
                                        };
                                        this.set_theme_mode(mode, window, cx);
                                    }
                                })),
                        ),
                )
                // 2. Dark Palette: [Nord | One Dark] with subtle color swatches
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(t.dark_palette_label()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x2E3440)
                                            } else {
                                                rgb(0x282C34)
                                            },
                                        ))
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x5E81AC)
                                            } else {
                                                rgb(0x528BFF)
                                            },
                                        ))
                                        .child(div().size(px(8.)).rounded(px(4.)).bg(
                                            if dark_preset == DarkThemePreset::Nord {
                                                rgb(0x88C0D0)
                                            } else {
                                                rgb(0x98C379)
                                            },
                                        )),
                                ),
                        )
                        .child(
                            ButtonGroup::new("set-dark-palette")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-nord")
                                        .debug_selector(|| "btn-dark-nord".to_string())
                                        .label(DarkThemePreset::Nord.label())
                                        .when(dark_preset == DarkThemePreset::Nord, |b| {
                                            b.custom(soft)
                                        })
                                        .when(dark_preset != DarkThemePreset::Nord, |b| {
                                            b.outline()
                                        }),
                                )
                                .child(
                                    Button::new("set-onedark")
                                        .debug_selector(|| "btn-dark-onedark".to_string())
                                        .label(DarkThemePreset::OneDark.label())
                                        .when(dark_preset == DarkThemePreset::OneDark, |b| {
                                            b.custom(soft)
                                        })
                                        .when(dark_preset != DarkThemePreset::OneDark, |b| {
                                            b.outline()
                                        }),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let preset = if ix == 1 {
                                            DarkThemePreset::OneDark
                                        } else {
                                            DarkThemePreset::Nord
                                        };
                                        this.set_dark_preset(preset, window, cx);
                                    }
                                })),
                        ),
                )
                // 3. Language: [中文 | EN]
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.language_label()),
                        )
                        .child(
                            ButtonGroup::new("set-lang-grp")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("set-zh")
                                        .label("中文")
                                        .when(lang == UiLang::Zh, |b| b.custom(soft))
                                        .when(lang != UiLang::Zh, |b| b.outline()),
                                )
                                .child(
                                    Button::new("set-en")
                                        .label("EN")
                                        .when(lang == UiLang::En, |b| b.custom(soft))
                                        .when(lang != UiLang::En, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        let next = if ix == 1 { UiLang::En } else { UiLang::Zh };
                                        this.set_language(next, window, cx);
                                    }
                                })),
                        ),
                )
                // 4. Terminal Local Echo Switch
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .pt_2()
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_color(p.text_primary)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(t.local_echo()),
                        )
                        .child(
                            Switch::new("sw-set-echo")
                                .small()
                                .checked(local_echo)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.config.terminal_local_echo = *checked;
                                    this.persist_config();
                                    cx.notify();
                                })),
                        ),
                )
                // 5. Colorize RX vs TX Switch
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(p.text_primary)
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(t.colorize_rx_tx()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .font_family(platform_mono_font())
                                        .text_size(px(10.))
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(3.))
                                                .bg(p.rx.opacity(0.14))
                                                .text_color(p.rx)
                                                .child("RX"),
                                        )
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(3.))
                                                .bg(p.tx.opacity(0.14))
                                                .text_color(p.tx)
                                                .child("TX"),
                                        ),
                                ),
                        )
                        .child(
                            Switch::new("sw-set-colorize")
                                .small()
                                .checked(colorize_rx_tx)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.config.colorize_rx_tx = *checked;
                                    this.persist_config();
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element()
        } else {
            let mut rows = v_flex()
                .id("settings-shortcuts-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_4()
                .py_2p5()
                .gap_1p5()
                .text_xs()
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.text_muted)
                        .pb_1()
                        .child(t.shortcuts_hint()),
                )
                // Quick composer Enter-mode preset toggle
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .p_2()
                        .mb_1()
                        .rounded(px(5.))
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            ButtonGroup::new("kb-enter-preset")
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new("kb-preset-enter")
                                        .label(if lang == UiLang::Zh {
                                            "Enter 发送 · Shift+Enter 换行"
                                        } else {
                                            "Enter Send · Shift+Enter Newline"
                                        })
                                        .when(is_enter_send, |b| b.custom(soft))
                                        .when(!is_enter_send, |b| b.outline()),
                                )
                                .child(
                                    Button::new("kb-preset-mod-enter")
                                        .label(if lang == UiLang::Zh {
                                            "⌘/Ctrl+Enter 发送 · Enter 换行"
                                        } else {
                                            "Mod+Enter Send · Enter Newline"
                                        })
                                        .when(!is_enter_send, |b| b.custom(soft))
                                        .when(is_enter_send, |b| b.outline()),
                                )
                                .on_click(cx.listener(|this, ixs: &Vec<usize>, _, cx| {
                                    if let Some(&ix) = ixs.first() {
                                        if ix == 0 {
                                            this.update_shortcut(
                                                ShortcutSlot::TxSend,
                                                "enter".to_string(),
                                                cx,
                                            );
                                            this.update_shortcut(
                                                ShortcutSlot::TxNewline,
                                                "shift-enter".to_string(),
                                                cx,
                                            );
                                        } else {
                                            let mod_enter = if cfg!(target_os = "macos") {
                                                "cmd-enter"
                                            } else {
                                                "ctrl-enter"
                                            };
                                            this.update_shortcut(
                                                ShortcutSlot::TxSend,
                                                mod_enter.to_string(),
                                                cx,
                                            );
                                            this.update_shortcut(
                                                ShortcutSlot::TxNewline,
                                                "enter".to_string(),
                                                cx,
                                            );
                                        }
                                    }
                                })),
                        ),
                );

            for (slot_ix, slot) in ShortcutSlot::ALL.into_iter().enumerate() {
                let is_rec = recording == Some(slot);
                let display = if is_rec {
                    t.press_keys_prompt().to_string()
                } else {
                    format_keystroke_display(slot.get(&kb))
                };
                let slot_id = slot.id();

                rows = rows.child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .py_1()
                        .px_2()
                        .rounded(px(4.))
                        .bg(if is_rec { p.bg_selected } else { p.bg_app })
                        .border_b_1()
                        .border_color(p.border.opacity(0.6))
                        .child(div().text_color(p.text_primary).child(slot.label(t)))
                        .child(
                            Button::new(("kb-btn", slot_ix))
                                .debug_selector(move || format!("kb-btn-{slot_id}"))
                                .xsmall()
                                .compact()
                                .when(is_rec, |b| b.primary())
                                .when(!is_rec, |b| b.outline())
                                .label(display)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if this.recording_shortcut == Some(slot) {
                                        this.recording_shortcut = None;
                                    } else {
                                        this.recording_shortcut = Some(slot);
                                        window.focus(&this.focus_handle);
                                    }
                                    cx.notify();
                                })),
                        ),
                );
            }

            rows.into_any_element()
        };

        // Full-viewport dimmed backdrop + centered crisp Settings Modal
        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000048))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.show_settings = false;
                    this.recording_shortcut = None;
                    cx.notify();
                }),
            )
            .child(
                v_flex()
                    .id("settings-overlay")
                    .debug_selector(|| "settings-overlay".to_string())
                    .w(px(500.))
                    .max_h(px(450.))
                    .rounded(px(8.))
                    .bg(p.bg_app)
                    .border_1()
                    .border_color(p.border)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Modal Header: Title + Tabs + Close
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .px_4()
                            .h(px(40.))
                            .bg(p.bg_header)
                            .border_b_1()
                            .border_color(p.border)
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                Icon::new(IconName::Settings2)
                                                    .xsmall()
                                                    .text_color(p.text_secondary),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(p.text_primary)
                                                    .child(t.settings_title()),
                                            ),
                                    )
                                    .child(
                                        ButtonGroup::new("settings-tabs")
                                            .xsmall()
                                            .compact()
                                            .child(
                                                Button::new("tab-appearance")
                                                    .debug_selector(|| {
                                                        "tab-settings-appearance".to_string()
                                                    })
                                                    .label(t.settings_tab_appearance())
                                                    .when(tab == SettingsTab::Appearance, |b| {
                                                        b.custom(soft)
                                                    })
                                                    .when(tab != SettingsTab::Appearance, |b| {
                                                        b.outline()
                                                    }),
                                            )
                                            .child(
                                                Button::new("tab-shortcuts")
                                                    .debug_selector(|| {
                                                        "tab-settings-shortcuts".to_string()
                                                    })
                                                    .label(t.settings_tab_shortcuts())
                                                    .when(tab == SettingsTab::Shortcuts, |b| {
                                                        b.custom(soft)
                                                    })
                                                    .when(tab != SettingsTab::Shortcuts, |b| {
                                                        b.outline()
                                                    }),
                                            )
                                            .on_click(cx.listener(
                                                |this, ixs: &Vec<usize>, _, cx| {
                                                    if let Some(&ix) = ixs.first() {
                                                        this.settings_tab = if ix == 1 {
                                                            SettingsTab::Shortcuts
                                                        } else {
                                                            SettingsTab::Appearance
                                                        };
                                                        this.recording_shortcut = None;
                                                        cx.notify();
                                                    }
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                Button::new("btn-close-settings")
                                    .debug_selector(|| "btn-close-settings".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_settings = false;
                                        this.recording_shortcut = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    // Modal Body
                    .child(body)
                    // Modal Footer
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .px_4()
                            .h(px(40.))
                            .bg(p.bg_header)
                            .border_t_1()
                            .border_color(p.border)
                            .child(if tab == SettingsTab::Shortcuts {
                                Button::new("btn-reset-keybindings")
                                    .debug_selector(|| "btn-reset-keybindings".to_string())
                                    .xsmall()
                                    .compact()
                                    .outline()
                                    .label(t.reset_defaults())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reset_keybindings(cx);
                                    }))
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            })
                            .child(
                                Button::new("btn-done-settings")
                                    .debug_selector(|| "btn-done-settings".to_string())
                                    .xsmall()
                                    .compact()
                                    .primary()
                                    .label(t.done())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_settings = false;
                                        this.recording_shortcut = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    /// Column 2 (Center, `flex-1`): Terminal Serial Data Display on Top + Manual Input & Send Panel on Bottom.
    fn render_center_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let t = self.i18n();
        let ws = cx.entity().downgrade();
        let is_terminal = self.config.work_mode == WorkMode::Terminal;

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

        let pause_label = if self.paused {
            format!("{} ({})", t.paused(), self.paused_queue.len())
        } else {
            t.pause().to_string()
        };

        let viewport = self.render_main_viewport(window, cx);
        let search_bar = if self.show_search_bar {
            Some(self.render_search_bar(cx))
        } else {
            None
        };
        let inspector = self.render_selected_frame_inspector(cx);
        let manual_panel = self.render_manual_send_panel(cx);

        v_flex()
            .id("col-center-terminal")
            .debug_selector(|| "col-center-terminal".to_string())
            .size_full()
            .min_w_0()
            .bg(p.bg_app)
            // 1. Slim Center Header Bar (32px): Status, Counters, Filter, Pause, Save, Clear
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .px_2p5()
                    .h(px(32.))
                    .bg(p.bg_header)
                    .border_b_1()
                    .border_color(p.border)
                    .text_size(px(11.))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .min_w_0()
                            .flex_1()
                            .child(div().size(px(6.)).rounded(px(3.)).bg(dot_color))
                            .child(
                                div()
                                    .text_color(status_fg)
                                    .truncate()
                                    .child(self.status_message.clone()),
                            )
                            .child(div().w(px(1.)).h(px(11.)).bg(p.border))
                            .child(
                                div()
                                    .font_family(platform_mono_font())
                                    .text_size(px(10.5))
                                    .text_color(p.text_secondary)
                                    .whitespace_nowrap()
                                    .child(format!(
                                        "RX {} ({}) · TX {}",
                                        self.log_buffer.rx_bytes,
                                        format_rate(self.rx_rate_bps),
                                        self.log_buffer.tx_bytes
                                    )),
                            )
                            .child(
                                Button::new("btn-reset-counters")
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .label(t.reset())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.log_buffer.reset_counters();
                                        this.last_rx_bytes_sample = 0;
                                        this.last_tx_bytes_sample = 0;
                                        this.rx_rate_bps = 0.0;
                                        this.tx_rate_bps = 0.0;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .when(!is_terminal, |el| {
                                el.child(
                                    div().w(px(108.)).child(
                                        Input::new(&self.filter_input)
                                            .xsmall()
                                            .cleanable(true)
                                            .prefix(
                                                Icon::new(IconName::Search)
                                                    .xsmall()
                                                    .text_color(p.text_muted),
                                            ),
                                    ),
                                )
                            })
                            .child({
                                let soft = p.soft_toggle_variant(cx);
                                Button::new("btn-open-search")
                                    .debug_selector(|| "btn-open-search".to_string())
                                    .xsmall()
                                    .compact()
                                    .when(self.show_search_bar, |b| b.custom(soft))
                                    .when(!self.show_search_bar, |b| b.ghost())
                                    .icon(IconName::Search)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if this.show_search_bar {
                                            this.close_search_bar(window, cx);
                                        } else {
                                            this.open_search_bar(window, cx);
                                        }
                                    }))
                            })
                            .child({
                                let btn = Button::new("tog-pause")
                                    .xsmall()
                                    .compact()
                                    .label(pause_label);
                                let btn = if self.paused {
                                    btn.warning()
                                } else {
                                    btn.outline()
                                };
                                btn.on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx)))
                            })
                            .child(
                                Button::new("btn-copy-all")
                                    .debug_selector(|| "btn-copy-all".to_string())
                                    .xsmall()
                                    .compact()
                                    .outline()
                                    .icon(IconName::Copy)
                                    .label(t.copy())
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_all_logs(cx))),
                            )
                            .child(
                                div().relative().child(
                                    Button::new("btn-save-menu")
                                        .debug_selector(|| "btn-save-menu".to_string())
                                        .xsmall()
                                        .compact()
                                        .outline()
                                        .icon(IconName::File)
                                        .label(t.save())
                                        .dropdown_menu_with_anchor(Corner::TopRight, {
                                            let ws = ws.clone();
                                            let save_txt = t.save_text_log().to_string();
                                            let save_bin = t.save_raw_bin().to_string();
                                            move |menu, _, _| {
                                                let ws_txt = ws.clone();
                                                let ws_bin = ws.clone();
                                                menu.min_w(px(176.))
                                                    .item(
                                                        PopupMenuItem::new(save_txt.clone())
                                                            .on_click(move |_, _, app| {
                                                                let _ = ws_txt.update(
                                                                    app,
                                                                    |this, cx| {
                                                                        this.prompt_save_log(
                                                                            false, cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                                    .item(
                                                        PopupMenuItem::new(save_bin.clone())
                                                            .on_click(move |_, _, app| {
                                                                let _ = ws_bin.update(
                                                                    app,
                                                                    |this, cx| {
                                                                        this.prompt_save_log(
                                                                            true, cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    )
                                            }
                                        }),
                                ),
                            )
                            .child(
                                Button::new("btn-clear-log")
                                    .debug_selector(|| "btn-clear-log".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::Delete)
                                    .label(t.clear())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.clear_terminal(cx)),
                                    ),
                            ),
                    ),
            )
            // 1b. Optional Keyword Search Bar (opened via Cmd/Ctrl+F or Search button)
            .children(search_bar)
            // 2. Center Upper Area: Terminal Serial Data Viewport
            .child(viewport)
            // 3. Optional Frame Inspector Strip (when a frame is clicked in Framed/HEX mode)
            .when_some(inspector, |el, insp| el.child(insp))
            // 4. Center Lower Area: Manual Input & Send Panel (with Add-to-Presets button/shortcut)
            .child(manual_panel)
    }

    fn render_search_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let total = self.search_match_count();
        let has_query = !self.search_query.trim().is_empty();
        let badge = if !has_query {
            String::new()
        } else if total == 0 {
            "0 / 0".to_string()
        } else {
            format!("{} / {}", self.search_cursor + 1, total)
        };

        h_flex()
            .id("log-search-bar")
            .debug_selector(|| "log-search-bar".to_string())
            .h(px(32.))
            .px_2p5()
            .gap_1p5()
            .items_center()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex_1()
                    .max_w(px(320.))
                    .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                            window.prevent_default();
                            this.close_search_bar(window, cx);
                        } else if ev.keystroke.key == "enter" {
                            cx.stop_propagation();
                            window.prevent_default();
                            this.step_search_match(!ev.keystroke.modifiers.shift, cx);
                        }
                    }))
                    .child(
                        Input::new(&self.search_input)
                            .xsmall()
                            .cleanable(true)
                            .prefix(
                                Icon::new(IconName::Search)
                                    .xsmall()
                                    .text_color(p.text_muted),
                            ),
                    ),
            )
            .when(!badge.is_empty(), |el| {
                el.child(
                    div()
                        .font_family(platform_mono_font())
                        .text_size(px(11.))
                        .text_color(if total == 0 {
                            p.danger
                        } else {
                            p.text_secondary
                        })
                        .child(badge),
                )
            })
            .child(
                Button::new("btn-search-prev")
                    .debug_selector(|| "btn-search-prev".to_string())
                    .xsmall()
                    .compact()
                    .outline()
                    .disabled(total == 0)
                    .icon(IconName::ChevronUp)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.step_search_match(false, cx);
                    })),
            )
            .child(
                Button::new("btn-search-next")
                    .debug_selector(|| "btn-search-next".to_string())
                    .xsmall()
                    .compact()
                    .outline()
                    .disabled(total == 0)
                    .icon(IconName::ChevronDown)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.step_search_match(true, cx);
                    })),
            )
            .child(
                Button::new("btn-search-close")
                    .debug_selector(|| "btn-search-close".to_string())
                    .xsmall()
                    .compact()
                    .ghost()
                    .icon(IconName::Close)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_search_bar(window, cx);
                    })),
            )
    }

    fn render_main_viewport(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if self.config.work_mode == WorkMode::Terminal {
            return self
                .render_interactive_terminal_viewport(window, cx)
                .into_any_element();
        }
        self.render_framed_log_viewport(cx).into_any_element()
    }

    fn render_interactive_terminal_viewport(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let t = self.i18n();
        let term_focused = self.terminal_capture.focus_handle(cx).is_focused(window);
        let show_cursor = term_focused;
        let border_col = if term_focused {
            p.ring
        } else {
            gpui::transparent_black()
        };

        let header_hint = if self.connection.is_open() {
            if term_focused {
                t.terminal_focused_badge()
            } else {
                t.terminal_click_to_type()
            }
        } else {
            t.empty_offline()
        };

        if self.terminal_screen.is_empty() && !self.connection.is_open() {
            return div()
                .id("terminal-viewport")
                .debug_selector(|| "terminal-viewport".to_string())
                .flex_1()
                .min_h_0()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .border_1()
                .border_color(border_col)
                .text_size(px(12.))
                .text_color(p.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.focus_terminal(window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(self.terminal_capture.clone())
                .child(header_hint);
        }

        if self.terminal_screen.is_empty() && self.connection.is_open() && !term_focused {
            return div()
                .id("terminal-viewport")
                .debug_selector(|| "terminal-viewport".to_string())
                .flex_1()
                .min_h_0()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.bg_app)
                .border_1()
                .border_color(border_col)
                .text_size(px(12.))
                .text_color(p.text_muted)
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.focus_terminal(window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(self.terminal_capture.clone())
                .child(t.empty_online_terminal());
        }

        let line_count = self.terminal_screen.total_lines(true).max(1);
        let disp = self.config.display_mode;

        // Keep vertical scroll pinned to bottom when auto_scroll is armed, else clamped cleanly
        let max_v = self.terminal_max_vscroll();
        if (self.config.auto_scroll && self.term_stick_to_bottom) || self.term_vscroll_px > max_v {
            self.term_vscroll_px = max_v;
        }
        let max_tty_h = self.terminal_max_hscroll(SelectionPane::Tty);
        if self.term_tty_hscroll_px > max_tty_h {
            self.term_tty_hscroll_px = max_tty_h;
        }
        let max_hex_h = self.terminal_max_hscroll(SelectionPane::Hex);
        if self.term_hex_hscroll_px > max_hex_h {
            self.term_hex_hscroll_px = max_hex_h;
        }

        let body = match disp {
            DisplayMode::Mixed => {
                let left_tty = self.render_terminal_text_pane(
                    SelectionPane::Tty,
                    line_count,
                    show_cursor,
                    max_tty_h,
                    p,
                    cx,
                );
                let right_hex = self.render_terminal_text_pane(
                    SelectionPane::Hex,
                    line_count,
                    false,
                    max_hex_h,
                    p,
                    cx,
                );
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        h_resizable("tty-hex-split")
                            .with_state(&self.tty_hex_resize_state)
                            .child(
                                resizable_panel().size_range(px(120.)..Pixels::MAX).child(
                                    v_flex()
                                        .id("tty-split-left")
                                        .debug_selector(|| "tty-split-left".to_string())
                                        .size_full()
                                        .min_w_0()
                                        .child(
                                            h_flex()
                                                .h(px(22.))
                                                .px_2p5()
                                                .items_center()
                                                .bg(p.bg_header)
                                                .border_b_1()
                                                .border_color(p.border)
                                                .text_size(px(10.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(p.text_muted)
                                                .child("TTY"),
                                        )
                                        .child(left_tty),
                                ),
                            )
                            .child(
                                resizable_panel().size_range(px(120.)..Pixels::MAX).child(
                                    v_flex()
                                        .id("tty-split-right")
                                        .debug_selector(|| "tty-split-right".to_string())
                                        .size_full()
                                        .min_w_0()
                                        .child(
                                            h_flex()
                                                .h(px(22.))
                                                .px_2p5()
                                                .items_center()
                                                .bg(p.bg_header)
                                                .border_b_1()
                                                .border_color(p.border)
                                                .text_size(px(10.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(p.text_muted)
                                                .child("HEX"),
                                        )
                                        .child(right_hex),
                                ),
                            ),
                    )
                    .into_any_element()
            }
            DisplayMode::Hex => self
                .render_terminal_text_pane(SelectionPane::Hex, line_count, false, max_hex_h, p, cx)
                .into_any_element(),
            DisplayMode::Ascii => self
                .render_terminal_text_pane(
                    SelectionPane::Tty,
                    line_count,
                    show_cursor,
                    max_tty_h,
                    p,
                    cx,
                )
                .into_any_element(),
        };

        div()
            .id("terminal-viewport")
            .debug_selector(|| "terminal-viewport".to_string())
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(p.bg_app)
            .border_1()
            .border_color(border_col)
            .child(self.terminal_capture.clone())
            .child(body)
            .when(self.connection.is_open(), |el| {
                el.child(
                    div()
                        .absolute()
                        .right_2()
                        .bottom_2()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.))
                        .bg(if term_focused {
                            p.primary.opacity(0.12)
                        } else {
                            p.bg_panel
                        })
                        .text_size(px(10.))
                        .text_color(if term_focused {
                            p.primary
                        } else {
                            p.text_muted
                        })
                        .child(header_hint),
                )
            })
    }

    /// Renders a clipped, horizontally-scrollable, mouse-selectable terminal text pane
    /// (used for full-width TTY mode as well as both Left TTY and Right HEX split panes).
    fn render_terminal_text_pane(
        &mut self,
        pane: SelectionPane,
        line_count: usize,
        show_cursor: bool,
        max_hscroll: f32,
        p: SerialPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bounds_slot = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.clone(),
            SelectionPane::Hex => self.hex_pane_bounds.clone(),
        };
        let hscroll_px = match pane {
            SelectionPane::Tty => self.term_tty_hscroll_px,
            SelectionPane::Hex => self.term_hex_hscroll_px,
        };
        let vscroll_px = self.term_vscroll_px;
        let view_h = f32::from(bounds_slot.get().size.height).max(280.0);
        let view_w = f32::from(bounds_slot.get().size.width).max(160.0);

        let first_row = ((vscroll_px / TERM_ROW_HEIGHT).floor() as usize).min(line_count - 1);
        let visible_rows = (view_h / TERM_ROW_HEIGHT).ceil() as usize + 2;
        let end_row = (first_row + visible_rows).min(line_count);
        let sub_offset_y = -(vscroll_px - first_row as f32 * TERM_ROW_HEIGHT);

        let sel_range = self.terminal_selection.and_then(|s| {
            if s.pane == pane && !s.is_empty() {
                Some(s.normalized())
            } else {
                None
            }
        });

        let text_color = match pane {
            SelectionPane::Tty => p.text_primary,
            SelectionPane::Hex => p.text_secondary,
        };
        let colorize = self.config.colorize_rx_tx;
        let in_hex = pane == SelectionPane::Hex;
        let active_search_hit = if self.show_search_bar {
            self.search_matches.get(self.search_cursor).copied()
        } else {
            None
        };
        let sel_bg = p.primary.opacity(if p.is_dark { 0.36 } else { 0.24 });
        let hit_bg = p.warning.opacity(if p.is_dark { 0.30 } else { 0.32 });
        let active_hit_bg = p.warning.opacity(if p.is_dark { 0.62 } else { 0.68 });

        let mut rows_col = v_flex().w_full().pt(px(TERM_PAD_Y)).mt(px(sub_offset_y));

        for ix in first_row..end_row {
            let line = match pane {
                SelectionPane::Tty => self.terminal_screen.line_at(ix, show_cursor),
                SelectionPane::Hex => self.terminal_screen.hex_line_at(ix),
            };
            let origins = if colorize {
                match pane {
                    SelectionPane::Tty => self.terminal_screen.tty_char_origins(ix, show_cursor),
                    SelectionPane::Hex => self.terminal_screen.hex_char_origins(ix),
                }
            } else {
                Vec::new()
            };

            let row_has_sel = sel_range.is_some_and(|(s, e)| ix >= s.row && ix <= e.row);
            let row_hits: Vec<TerminalMatch> = if self.show_search_bar {
                self.search_matches
                    .iter()
                    .copied()
                    .filter(|m| m.row == ix && m.in_hex == in_hex)
                    .collect()
            } else {
                Vec::new()
            };

            let row_content = if !row_has_sel && row_hits.is_empty() && !colorize {
                div()
                    .whitespace_nowrap()
                    .ml(px(-hscroll_px))
                    .child(line)
                    .into_any_element()
            } else {
                let chars: Vec<char> = line.chars().collect();
                let (sel_lo, sel_hi) = if let Some((s_pos, e_pos)) = sel_range
                    && ix >= s_pos.row
                    && ix <= e_pos.row
                {
                    let lo = if ix == s_pos.row {
                        s_pos.col.min(chars.len())
                    } else {
                        0
                    };
                    let hi = if ix == e_pos.row {
                        e_pos.col.min(chars.len())
                    } else {
                        chars.len()
                    };
                    (lo, hi)
                } else {
                    (0, 0)
                };

                // Coalesce consecutive characters sharing identical (fg, bg) into minimal spans
                let mut spans: Vec<(String, gpui::Hsla, Option<gpui::Hsla>)> = Vec::new();
                for (ci, &ch) in chars.iter().enumerate() {
                    let fg = if colorize {
                        match origins.get(ci).copied().unwrap_or(ByteOrigin::Rx) {
                            ByteOrigin::Rx => p.rx,
                            ByteOrigin::Tx => p.tx,
                        }
                    } else {
                        text_color
                    };

                    let bg = if ci >= sel_lo && ci < sel_hi {
                        Some(sel_bg)
                    } else if let Some(act) = active_search_hit
                        && act.row == ix
                        && act.in_hex == in_hex
                        && ci >= act.col_start
                        && ci < act.col_end
                    {
                        Some(active_hit_bg)
                    } else if row_hits.iter().any(|m| ci >= m.col_start && ci < m.col_end) {
                        Some(hit_bg)
                    } else {
                        None
                    };

                    if let Some(last) = spans.last_mut()
                        && last.1 == fg
                        && last.2 == bg
                    {
                        last.0.push(ch);
                    } else {
                        let mut s = String::with_capacity(16);
                        s.push(ch);
                        spans.push((s, fg, bg));
                    }
                }

                let mut flex = h_flex().whitespace_nowrap().ml(px(-hscroll_px));
                for (txt, fg, bg) in spans {
                    flex = flex.child(
                        div()
                            .text_color(fg)
                            .when_some(bg, |el, col| el.bg(col).rounded(px(2.)))
                            .child(txt),
                    );
                }
                flex.into_any_element()
            };

            rows_col = rows_col.child(
                div()
                    .id((
                        if pane == SelectionPane::Tty {
                            "tty-line"
                        } else {
                            "hex-line"
                        },
                        ix,
                    ))
                    .w_full()
                    .h(px(TERM_ROW_HEIGHT))
                    .px(px(TERM_PAD_X))
                    .flex()
                    .items_center()
                    .font_family(platform_mono_font())
                    .text_size(px(12.))
                    .text_color(text_color)
                    .overflow_hidden()
                    .child(row_content),
            );
        }

        let pane_id = match pane {
            SelectionPane::Tty => "term-pane-tty",
            SelectionPane::Hex => "term-pane-hex",
        };
        let bounds_for_canvas = bounds_slot.clone();

        // Optional sleek horizontal scrollbar when text overflows pane width
        let hbar = if max_hscroll > 1.0 {
            let track_w = (view_w - 16.0).max(40.0);
            let total_w = view_w + max_hscroll;
            let thumb_w = ((view_w / total_w) * track_w).clamp(28.0, track_w);
            let max_thumb_x = (track_w - thumb_w).max(1.0);
            let thumb_x = (hscroll_px / max_hscroll).clamp(0.0, 1.0) * max_thumb_x;

            Some(
                div()
                    .id((pane_id, 999usize))
                    .h(px(10.))
                    .w_full()
                    .px_2()
                    .flex()
                    .items_center()
                    .bg(p.bg_app)
                    .border_t_1()
                    .border_color(p.border.opacity(0.5))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let cur = match pane {
                                SelectionPane::Tty => this.term_tty_hscroll_px,
                                SelectionPane::Hex => this.term_hex_hscroll_px,
                            };
                            this.term_hscroll_drag = Some(HScrollDrag {
                                pane,
                                start_mouse_x: f32::from(ev.position.x),
                                start_scroll_x: cur,
                                track_width: max_thumb_x,
                                max_scroll: max_hscroll,
                            });
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(5.))
                            .rounded(px(3.))
                            .bg(p.border.opacity(0.45))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(thumb_x))
                                    .top_0()
                                    .h(px(5.))
                                    .w(px(thumb_w))
                                    .rounded(px(3.))
                                    .bg(p.text_muted.opacity(0.65)),
                            ),
                    ),
            )
        } else {
            None
        };

        v_flex()
            .id(pane_id)
            .debug_selector(move || pane_id.to_string())
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .overflow_hidden()
            .bg(p.bg_app)
            .cursor_text()
            // Capture exact pane bounds on every frame for accurate selection & scroll math
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_for_canvas.set(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            // Left mouse down: focus terminal + start character-accurate drag selection
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.term_context_menu = None;
                    this.focus_terminal(window, cx);
                    let pos = this.point_to_term_pos(pane, ev.position);
                    if ev.click_count >= 2 {
                        // Double-click selects word (or hex byte token) under cursor
                        let line = match pane {
                            SelectionPane::Tty => this.terminal_screen.line_at(pos.row, false),
                            SelectionPane::Hex => this.terminal_screen.hex_line_at(pos.row),
                        };
                        let chars: Vec<char> = line.chars().collect();
                        let idx = pos.col.min(chars.len());
                        let is_word = |c: char| !c.is_whitespace();
                        let mut lo = idx;
                        while lo > 0 && is_word(chars[lo - 1]) {
                            lo -= 1;
                        }
                        let mut hi = idx;
                        while hi < chars.len() && is_word(chars[hi]) {
                            hi += 1;
                        }
                        this.terminal_selection = Some(TerminalSelection {
                            pane,
                            anchor: TermPos {
                                row: pos.row,
                                col: lo,
                            },
                            focus: TermPos {
                                row: pos.row,
                                col: hi,
                            },
                        });
                        this.terminal_selecting = false;
                    } else {
                        this.terminal_selection = Some(TerminalSelection {
                            pane,
                            anchor: pos,
                            focus: pos,
                        });
                        this.terminal_selecting = true;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            // Right mouse down: open terminal context menu (Copy / Paste / Select All / Clear)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.terminal_selecting = false;
                    this.focus_terminal(window, cx);
                    this.term_context_menu = Some(TerminalContextMenu {
                        position: ev.position,
                        pane,
                    });
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            // Scroll wheel: synchronized vertical scrolling + independent per-pane horizontal scrolling
            .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
                let (mut dx, mut dy) = match ev.delta {
                    ScrollDelta::Pixels(pt) => (f32::from(pt.x), f32::from(pt.y)),
                    ScrollDelta::Lines(pt) => (pt.x * 24.0, pt.y * TERM_ROW_HEIGHT * 2.0),
                };
                // Shift + vertical mouse wheel scrolls horizontally on mice without horizontal tilt
                if ev.modifiers.shift && dx.abs() < 0.01 && dy.abs() > 0.01 {
                    dx = dy;
                    dy = 0.0;
                }
                if dy.abs() > 0.01 {
                    let max_v = this.terminal_max_vscroll();
                    this.term_vscroll_px = (this.term_vscroll_px - dy).clamp(0.0, max_v);
                    if dy > 0.01 {
                        this.term_stick_to_bottom = false;
                    } else if this.term_vscroll_px >= max_v - 4.0 {
                        this.term_stick_to_bottom = true;
                    }
                }
                if dx.abs() > 0.01 {
                    let max_h = this.terminal_max_hscroll(pane);
                    match pane {
                        SelectionPane::Tty => {
                            this.term_tty_hscroll_px =
                                (this.term_tty_hscroll_px - dx).clamp(0.0, max_h);
                        }
                        SelectionPane::Hex => {
                            this.term_hex_hscroll_px =
                                (this.term_hex_hscroll_px - dx).clamp(0.0, max_h);
                        }
                    }
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(rows_col),
            )
            .children(hbar)
    }

    /// Floating right-click context menu for Terminal Mode (Copy / Paste / Select All / Clear).
    fn render_terminal_context_menu(
        &mut self,
        menu: TerminalContextMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let t = self.i18n();
        let has_selection = self.selected_terminal_text().is_some();
        let has_clipboard = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|s| !s.is_empty());
        let vp = window.viewport_size();
        let menu_w = px(152.0);
        let menu_h = px(136.0);
        let x = menu
            .position
            .x
            .min((vp.width - menu_w - px(8.)).max(px(8.)))
            .max(px(8.));
        let y = menu
            .position
            .y
            .min((vp.height - menu_h - px(8.)).max(px(8.)))
            .max(px(8.));
        let pane = menu.pane;

        div()
            .id("term-ctx-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.term_context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.term_context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                v_flex()
                    .id("terminal-context-menu")
                    .debug_selector(|| "terminal-context-menu".to_string())
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(menu_w)
                    .p_1()
                    .gap_0p5()
                    .rounded(px(6.))
                    .bg(p.bg_app)
                    .border_1()
                    .border_color(p.border)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(
                        Button::new("ctx-term-copy")
                            .debug_selector(|| "ctx-term-copy".to_string())
                            .xsmall()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Copy)
                            .label(if has_selection {
                                t.copy_selection()
                            } else {
                                t.copy_all()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.term_context_menu = None;
                                if let Some(sel) = this.selected_terminal_text() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(sel));
                                    this.set_status("Copied selection to clipboard.", false);
                                    cx.notify();
                                } else if pane == SelectionPane::Hex {
                                    let hex = this.terminal_screen.export_all_hex();
                                    cx.write_to_clipboard(ClipboardItem::new_string(hex));
                                    this.set_status("Copied HEX to clipboard.", false);
                                    cx.notify();
                                } else {
                                    this.copy_all_logs(cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("ctx-term-paste")
                            .debug_selector(|| "ctx-term-paste".to_string())
                            .xsmall()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .disabled(!has_clipboard)
                            .icon(IconName::File)
                            .label(t.paste())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.term_context_menu = None;
                                this.paste_clipboard_to_terminal(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("ctx-term-select-all")
                            .debug_selector(|| "ctx-term-select-all".to_string())
                            .xsmall()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Check)
                            .label(t.select_all())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.term_context_menu = None;
                                this.select_all_in_pane(pane, cx);
                            })),
                    )
                    .child(div().my_0p5().h(px(1.)).w_full().bg(p.border))
                    .child(
                        Button::new("ctx-term-clear")
                            .debug_selector(|| "ctx-term-clear".to_string())
                            .xsmall()
                            .ghost()
                            .w_full()
                            .justify_start()
                            .icon(IconName::Delete)
                            .label(t.clear())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.term_context_menu = None;
                                this.clear_terminal(cx);
                            })),
                    ),
            )
    }

    fn render_framed_log_viewport(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        self.rebuild_display_rows_if_needed();
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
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
                .px_4()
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
        let colorize = self.config.colorize_rx_tx;
        let selected_id = self.selected_entry_id;
        let active_search_row = if self.show_search_bar {
            self.framed_search_rows.get(self.search_cursor).copied()
        } else {
            None
        };
        let search_rows = if self.show_search_bar {
            self.framed_search_rows.clone()
        } else {
            Vec::new()
        };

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
                        let is_active_hit = active_search_row == Some(ix);
                        let is_hit = !is_active_hit && search_rows.binary_search(&ix).is_ok();
                        let (tag_color, body_color) = match row.kind {
                            EntryKind::Rx => {
                                if colorize {
                                    (p.rx, p.rx)
                                } else {
                                    (p.text_muted, p.text_primary)
                                }
                            }
                            EntryKind::Tx => {
                                if colorize {
                                    (p.tx, p.tx)
                                } else {
                                    (p.text_muted, p.text_primary)
                                }
                            }
                            EntryKind::System => (p.sys, p.sys),
                        };
                        let row_bg = if is_active_hit {
                            p.warning.opacity(0.32)
                        } else if is_hit {
                            p.warning.opacity(0.14)
                        } else if is_selected {
                            p.bg_selected
                        } else {
                            gpui::transparent_black()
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
                                .bg(row_bg)
                                .hover(move |s| {
                                    if is_selected || is_active_hit {
                                        s.bg(row_bg)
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

        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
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
            h_flex()
                .justify_between()
                .gap_2()
                .px_2p5()
                .h(px(26.))
                .bg(p.bg_panel)
                .border_t_1()
                .border_color(p.border)
                .font_family(platform_mono_font())
                .text_size(px(11.))
                .child(
                    h_flex()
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
                    h_flex()
                        .gap_1()
                        .child(
                            Button::new("insp-cp-hex")
                                .xsmall()
                                .compact()
                                .outline()
                                .icon(IconName::Copy)
                                .label("HEX")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        hex_cp.clone(),
                                    ));
                                    this.set_status("Copied HEX.", false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("insp-cp-txt")
                                .xsmall()
                                .compact()
                                .outline()
                                .icon(IconName::Copy)
                                .label("TXT")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        txt_cp.clone(),
                                    ));
                                    this.set_status("Copied text.", false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("insp-close")
                                .xsmall()
                                .compact()
                                .ghost()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selected_entry_id = None;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    /// Center Bottom Area: Manual Input & Send Panel + One-Click / Shortcut Add-to-Presets.
    fn render_manual_send_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let ws = cx.entity().downgrade();
        let is_hex_tx = self.config.tx_mode == TxMode::Hex;
        let current_eol = self.config.line_ending;
        let current_crc = self.config.checksum;
        let unescape = self.config.unescape_ascii;
        let history_snapshot = self.config.tx_history.clone();

        let crc_badge = match current_crc {
            ChecksumAlgo::None => "No CRC",
            ChecksumAlgo::Sum8 => "SUM8",
            ChecksumAlgo::Xor8 => "XOR8",
            ChecksumAlgo::Lrc8 => "LRC8",
            ChecksumAlgo::Crc8 => "CRC8",
            ChecksumAlgo::Crc16Modbus => "MB16",
            ChecksumAlgo::Crc16Ccitt => "CC16",
            ChecksumAlgo::Crc32 => "CRC32",
        };

        v_flex()
            .id("panel-manual-send")
            .debug_selector(|| "panel-manual-send".to_string())
            .px_2p5()
            .py_2()
            .gap_1p5()
            .bg(p.bg_panel)
            .border_t_1()
            .border_color(p.border)
            // Row A: Format, EOL, CRC, Manual Periodic Loop, History, File
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                ButtonGroup::new("tx-mode-tabs")
                                    .xsmall()
                                    .compact()
                                    .child(
                                        Button::new("tx-mode-ascii")
                                            .debug_selector(|| "tx-mode-ascii".to_string())
                                            .label(t.view_text())
                                            .when(!is_hex_tx, |b| b.custom(soft))
                                            .when(is_hex_tx, |b| b.outline()),
                                    )
                                    .child(
                                        Button::new("tx-mode-hex")
                                            .debug_selector(|| "tx-mode-hex".to_string())
                                            .label("HEX")
                                            .when(is_hex_tx, |b| b.custom(soft))
                                            .when(!is_hex_tx, |b| b.outline()),
                                    )
                                    .on_click(cx.listener(|this, ixs: &Vec<usize>, window, cx| {
                                        if let Some(&ix) = ixs.first() {
                                            let mode = if ix == 1 {
                                                TxMode::Hex
                                            } else {
                                                TxMode::Ascii
                                            };
                                            this.config.tx_mode = mode;
                                            let ph = Self::tx_placeholder_for(mode, this.i18n());
                                            this.tx_input.update(cx, |i, cx| {
                                                i.set_placeholder(ph, window, cx)
                                            });
                                            let raw = this.tx_input.read(cx).value().to_string();
                                            this.sync_tx_validation_state(&raw);
                                            this.persist_config();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div().relative().child(
                                    Button::new("btn-eol-menu")
                                        .debug_selector(|| "btn-eol-menu".to_string())
                                        .xsmall()
                                        .compact()
                                        .outline()
                                        .label(current_eol.short_label())
                                        .dropdown_menu_with_anchor(Corner::BottomLeft, {
                                            let ws = ws.clone();
                                            move |mut menu, _, _| {
                                                for eol in LineEnding::ALL {
                                                    let ws_item = ws.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(format!(
                                                            "{} ({})",
                                                            eol.label(),
                                                            eol.short_label()
                                                        ))
                                                        .checked(eol == current_eol)
                                                        .on_click(move |_, _, app| {
                                                            let _ =
                                                                ws_item.update(app, |this, cx| {
                                                                    this.config.line_ending = eol;
                                                                    let raw = this
                                                                        .tx_input
                                                                        .read(cx)
                                                                        .value()
                                                                        .to_string();
                                                                    this.sync_tx_validation_state(
                                                                        &raw,
                                                                    );
                                                                    this.persist_config();
                                                                    cx.notify();
                                                                });
                                                        }),
                                                    );
                                                }
                                                menu
                                            }
                                        }),
                                ),
                            )
                            .child(
                                div().relative().child(
                                    Button::new("btn-crc-menu")
                                        .debug_selector(|| "btn-crc-menu".to_string())
                                        .xsmall()
                                        .compact()
                                        .when(current_crc != ChecksumAlgo::None, |b| b.custom(soft))
                                        .when(current_crc == ChecksumAlgo::None, |b| b.outline())
                                        .label(crc_badge)
                                        .dropdown_menu_with_anchor(Corner::BottomLeft, {
                                            let ws = ws.clone();
                                            let esc_label = t.escapes();
                                            move |mut menu, _, _| {
                                                menu = menu.min_w(px(176.));
                                                for algo in ChecksumAlgo::ALL {
                                                    let ws_item = ws.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(algo.label())
                                                            .checked(algo == current_crc)
                                                            .on_click(move |_, _, app| {
                                                                let _ = ws_item.update(
                                                                    app,
                                                                    |this, cx| {
                                                                        this.config.checksum = algo;
                                                                        let raw = this
                                                                            .tx_input
                                                                            .read(cx)
                                                                            .value()
                                                                            .to_string();
                                                                        this.sync_tx_validation_state(
                                                                            &raw,
                                                                        );
                                                                        this.persist_config();
                                                                        cx.notify();
                                                                    },
                                                                );
                                                            }),
                                                    );
                                                }
                                                let ws_esc = ws.clone();
                                                menu.separator().item(
                                                    PopupMenuItem::new(esc_label)
                                                        .checked(unescape)
                                                        .on_click(move |_, _, app| {
                                                            let _ =
                                                                ws_esc.update(app, |this, cx| {
                                                                    this.config.unescape_ascii =
                                                                        !this.config.unescape_ascii;
                                                                    let raw = this
                                                                        .tx_input
                                                                        .read(cx)
                                                                        .value()
                                                                        .to_string();
                                                                    this.sync_tx_validation_state(
                                                                        &raw,
                                                                    );
                                                                    this.persist_config();
                                                                    cx.notify();
                                                                });
                                                        }),
                                                )
                                            }
                                        }),
                                ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "btn-periodic".to_string())
                                    .flex()
                                    .items_center()
                                    .pl_1()
                                    .child(
                                        Switch::new("sw-periodic")
                                            .small()
                                            .checked(self.periodic_active)
                                            .label(t.timer_loop())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_periodic_send(cx);
                                            })),
                                    ),
                            )
                            .child(
                                div().w(px(52.)).child(
                                    Input::new(&self.periodic_input)
                                        .xsmall()
                                        .disabled(self.periodic_active)
                                        .when(self.periodic_invalid, |el| {
                                            el.border_color(p.danger)
                                        }),
                                ),
                            )
                            .child(div().text_size(px(10.5)).text_color(p.text_muted).child("ms")),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                div().relative().child(
                                    Button::new("btn-history-menu")
                                        .xsmall()
                                        .compact()
                                        .ghost()
                                        .icon(IconName::GalleryVerticalEnd)
                                        .disabled(history_snapshot.is_empty())
                                        .dropdown_menu_with_anchor(Corner::BottomRight, {
                                            let ws = ws.clone();
                                            move |mut menu, _, _| {
                                                menu = menu
                                                    .scrollable(true)
                                                    .max_h(px(220.))
                                                    .min_w(px(200.));
                                                for item in history_snapshot.iter().take(20) {
                                                    let payload = item.clone();
                                                    let ws_item = ws.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(payload.clone())
                                                            .on_click(move |_, window, app| {
                                                                let _ = ws_item.update(
                                                                    app,
                                                                    |this, cx| {
                                                                        this.set_tx_text(
                                                                            payload.clone(),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                );
                                                            }),
                                                    );
                                                }
                                                menu
                                            }
                                        }),
                                ),
                            )
                            .child(if let Some(ft) = &self.file_transfer {
                                let pct =
                                    (ft.sent_bytes as f32 / ft.total_bytes.max(1) as f32) * 100.0;
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(div().w(px(48.)).child(Progress::new().value(pct)))
                                    .child(
                                        Button::new("btn-cancel-file")
                                            .xsmall()
                                            .compact()
                                            .danger()
                                            .icon(IconName::Close)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cancel_file_transfer(cx);
                                            })),
                                    )
                                    .into_any_element()
                            } else {
                                Button::new("btn-send-file")
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::FolderOpen)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prompt_and_send_file(cx);
                                    }))
                                    .into_any_element()
                            })
                            .child(
                                Button::new("btn-add-preset")
                                    .debug_selector(|| "btn-add-preset".to_string())
                                    .xsmall()
                                    .compact()
                                    .outline()
                                    .icon(IconName::Plus)
                                    .label(t.add_to_presets())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_composer_to_presets(window, cx);
                                    })),
                            ),
                    ),
            )
            // Row B: Multi-Line Auto-Grow Payload Input (Enter = Send, Shift+Enter = Newline) + Send Button
            .child(
                h_flex()
                    .gap_1p5()
                    .items_end()
                    .child(
                        div()
                            .key_context("TxComposer")
                            .flex_1()
                            .min_w(px(80.))
                            .on_action(cx.listener(|this, _: &TxComposerSend, _, cx| {
                                if !this.show_settings {
                                    this.transmit_composer_payload(cx);
                                }
                            }))
                            .on_action(cx.listener(|this, _: &TxComposerNewline, window, cx| {
                                if !this.show_settings {
                                    this.tx_input.update(cx, |input, cx| {
                                        input.insert("\n", window, cx);
                                    });
                                }
                            }))
                            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                                if this.show_settings {
                                    return;
                                }
                                if !ev.keystroke.modifiers.modified()
                                    && !this.tx_input.read(cx).value().contains('\n')
                                {
                                    if ev.keystroke.key == "up" {
                                        this.recall_history(true, window, cx);
                                    } else if ev.keystroke.key == "down" {
                                        this.recall_history(false, window, cx);
                                    }
                                }
                            }))
                            .child(
                                Input::new(&self.tx_input)
                                    .small()
                                    .cleanable(true)
                                    .when(is_hex_tx, |el| {
                                        el.prefix(
                                            div()
                                                .px_1()
                                                .rounded(px(3.))
                                                .bg(p.primary.opacity(0.14))
                                                .font_family(platform_mono_font())
                                                .text_size(px(10.))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(p.primary)
                                                .child("HEX"),
                                        )
                                    })
                                    .when(self.tx_invalid, |el| el.border_color(p.danger)),
                            ),
                    )
                    .child(
                        Button::new("btn-send-now")
                            .debug_selector(|| "btn-send-now".to_string())
                            .small()
                            .compact()
                            .primary()
                            .label(t.send())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.transmit_composer_payload(cx);
                            })),
                    ),
            )
    }

    /// Column 3 (Right, `254px`): Predefined Quick-Send Presets with Manual Send or Periodic Auto-Send.
    fn render_right_presets_column(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let editing_idx = self.editing_quick_idx;
        let count = self.config.quick_commands.len();

        let mut list = v_flex()
            .id("right-presets-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .gap_1p5();

        if self.config.quick_commands.is_empty() {
            list = list.child(
                div()
                    .p_3()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(t.empty_presets()),
            );
        }

        for (idx, cmd) in self.config.quick_commands.iter().cloned().enumerate() {
            let is_editing = editing_idx == Some(idx);
            let is_running = self.is_preset_timer_running(idx);

            if is_editing {
                // Render the inline editor directly IN PLACE inside this preset card!
                let editor_card = v_flex()
                    .id(("preset-editor-card", idx))
                    .debug_selector(|| "preset-inline-editor".to_string())
                    .p_2()
                    .gap_1p5()
                    .rounded(px(5.))
                    .bg(p.bg_app)
                    .border_1()
                    .border_color(p.primary)
                    .text_xs()
                    .child(Input::new(&self.quick_name_input).xsmall())
                    .child(Input::new(&self.quick_payload_input).xsmall())
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("qe-mode", idx))
                                            .xsmall()
                                            .compact()
                                            .when(cmd.mode == TxMode::Hex, |b| b.primary())
                                            .when(cmd.mode != TxMode::Hex, |b| b.outline())
                                            .label(cmd.mode.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(slot) =
                                                    this.config.quick_commands.get_mut(idx)
                                                {
                                                    slot.mode = match slot.mode {
                                                        TxMode::Ascii => TxMode::Hex,
                                                        TxMode::Hex => TxMode::Ascii,
                                                    };
                                                    this.persist_config();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new(("qe-eol", idx))
                                            .xsmall()
                                            .compact()
                                            .outline()
                                            .label(cmd.line_ending.short_label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(slot) =
                                                    this.config.quick_commands.get_mut(idx)
                                                {
                                                    slot.line_ending = match slot.line_ending {
                                                        LineEnding::CrLf => LineEnding::Lf,
                                                        LineEnding::Lf => LineEnding::Cr,
                                                        LineEnding::Cr => LineEnding::None,
                                                        LineEnding::None => LineEnding::CrLf,
                                                    };
                                                    this.persist_config();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new(("qe-crc", idx))
                                            .xsmall()
                                            .compact()
                                            .outline()
                                            .label(cmd.checksum.short_label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(slot) =
                                                    this.config.quick_commands.get_mut(idx)
                                                {
                                                    let all = ChecksumAlgo::ALL;
                                                    let pos = all
                                                        .iter()
                                                        .position(|&a| a == slot.checksum)
                                                        .unwrap_or(0);
                                                    slot.checksum = all[(pos + 1) % all.len()];
                                                    this.persist_config();
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            )
                            .child(
                                Button::new(("qe-done", idx))
                                    .debug_selector(|| "btn-preset-editor-done".to_string())
                                    .xsmall()
                                    .compact()
                                    .primary()
                                    .icon(IconName::Check)
                                    .label(t.done())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.editing_quick_idx = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_1()
                            .child(div().text_color(p.text_secondary).child(t.timer_loop()))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div().w(px(72.)).child(
                                            Input::new(&self.quick_interval_input)
                                                .xsmall()
                                                .when(self.quick_interval_invalid, |el| {
                                                    el.border_color(p.danger)
                                                }),
                                        ),
                                    )
                                    .child(div().text_color(p.text_muted).child("ms")),
                            ),
                    );
                list = list.child(editor_card);
                continue;
            }

            let fmt_badge = match cmd.mode {
                TxMode::Hex => {
                    if cmd.checksum == ChecksumAlgo::None {
                        "HEX".to_string()
                    } else {
                        format!("HEX·{}", cmd.checksum.short_label())
                    }
                }
                TxMode::Ascii => {
                    if cmd.line_ending == LineEnding::None {
                        "TXT".to_string()
                    } else {
                        format!("TXT·{}", cmd.line_ending.short_label())
                    }
                }
            };

            let card = v_flex()
                .id(("preset-card", idx))
                .debug_selector(move || format!("preset-card-{idx}"))
                .p_2()
                .gap_1p5()
                .rounded(px(5.))
                .bg(p.bg_app)
                .border_1()
                .border_color(if is_running { p.success } else { p.border })
                // Line 1: Preset Name + Format Tag + Edit & Delete buttons
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_1()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(p.text_primary)
                                        .truncate()
                                        .child(cmd.name.clone()),
                                )
                                .child(
                                    div()
                                        .px_1()
                                        .rounded(px(2.))
                                        .bg(p.bg_panel)
                                        .font_family(platform_mono_font())
                                        .text_size(px(9.5))
                                        .text_color(p.text_muted)
                                        .whitespace_nowrap()
                                        .child(fmt_badge),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_0p5()
                                .child(
                                    Button::new(("preset-edit", idx))
                                        .debug_selector(move || format!("preset-edit-{idx}"))
                                        .xsmall()
                                        .compact()
                                        .ghost()
                                        .icon(IconName::Settings)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.toggle_quick_editor(idx, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new(("preset-del", idx))
                                        .xsmall()
                                        .compact()
                                        .ghost()
                                        .icon(IconName::Delete)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.delete_preset(idx, cx);
                                        })),
                                ),
                        ),
                )
                // Line 2: Monospace Payload Preview
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.))
                        .bg(p.bg_panel)
                        .font_family(platform_mono_font())
                        .text_size(px(11.))
                        .text_color(p.text_secondary)
                        .truncate()
                        .child(if cmd.payload.is_empty() {
                            "<empty>".to_string()
                        } else {
                            cmd.payload.clone()
                        }),
                )
                // Line 3: [手动 | 定时] Mode Selector (calm soft active fill) + Action Button
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_1()
                        .child(
                            ButtonGroup::new(("preset-mode-grp", idx))
                                .xsmall()
                                .compact()
                                .child(
                                    Button::new(("pm-man", idx))
                                        .debug_selector(move || format!("preset-manual-{idx}"))
                                        .label(t.manual_short())
                                        .when(!cmd.periodic, |b| b.custom(soft))
                                        .when(cmd.periodic, |b| b.outline()),
                                )
                                .child(
                                    Button::new(("pm-per", idx))
                                        .debug_selector(move || format!("preset-periodic-{idx}"))
                                        .label(t.periodic_short())
                                        .when(cmd.periodic, |b| b.custom(soft))
                                        .when(!cmd.periodic, |b| b.outline()),
                                )
                                .on_click(cx.listener(move |this, ixs: &Vec<usize>, _, cx| {
                                    if let Some(&choice) = ixs.first() {
                                        let want_periodic = choice == 1;
                                        if !want_periodic {
                                            this.stop_preset_timer(idx);
                                        }
                                        if let Some(slot) = this.config.quick_commands.get_mut(idx)
                                        {
                                            slot.periodic = want_periodic;
                                            this.persist_config();
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(if !cmd.periodic {
                            Button::new(("preset-send", idx))
                                .debug_selector(move || format!("preset-send-{idx}"))
                                .xsmall()
                                .compact()
                                .primary()
                                .label(t.send())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.execute_quick_command(idx, window, cx);
                                }))
                                .into_any_element()
                        } else {
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    Button::new(("preset-ms", idx))
                                        .xsmall()
                                        .compact()
                                        .ghost()
                                        .label(format!("{}ms", cmd.interval_ms))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.load_editor_fields_for(idx, window, cx);
                                            cx.notify();
                                        })),
                                )
                                .child({
                                    let btn = Button::new(("preset-timer-run", idx))
                                        .debug_selector(move || format!("preset-timer-run-{idx}"))
                                        .xsmall()
                                        .compact();
                                    let btn = if is_running {
                                        btn.danger().label(t.stop_timer())
                                    } else {
                                        btn.primary().label(t.start_timer())
                                    };
                                    btn.on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_preset_timer(idx, cx);
                                    }))
                                })
                                .into_any_element()
                        }),
                );

            list = list.child(card);
        }

        v_flex()
            .id("col-right-presets")
            .debug_selector(|| "col-right-presets".to_string())
            .size_full()
            .bg(p.bg_panel)
            // Column Header (32px)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .px_2p5()
                    .h(px(32.))
                    .bg(p.bg_header)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child(format!("{} ({count})", t.presets_title())),
                    )
                    .child(
                        Button::new("btn-new-preset")
                            .debug_selector(|| "btn-new-preset".to_string())
                            .xsmall()
                            .compact()
                            .outline()
                            .icon(IconName::Plus)
                            .label(t.new_preset())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let next_num = this.config.quick_commands.len() + 1;
                                this.config.quick_commands.push(QuickCommand {
                                    name: format!("Preset {next_num}"),
                                    payload: "AT".to_string(),
                                    mode: TxMode::Ascii,
                                    line_ending: LineEnding::CrLf,
                                    checksum: ChecksumAlgo::None,
                                    periodic: false,
                                    interval_ms: 1000,
                                });
                                let idx = this.config.quick_commands.len() - 1;
                                this.persist_config();
                                this.load_editor_fields_for(idx, window, cx);
                                cx.notify();
                            })),
                    ),
            )
            // Scrollable Predefined Preset Cards (editing expands in place on the edited card!)
            .child(list)
    }
}

impl Render for SerialWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.term_char_width_measured {
            self.term_char_width_measured = true;
            let run = TextRun {
                len: 10,
                font: font(platform_mono_font()),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped =
                window
                    .text_system()
                    .shape_line("MMMMMMMMMM".into(), px(12.), &[run], None);
            let measured = f32::from(shaped.width) / 10.0;
            if (4.0..=16.0).contains(&measured) {
                self.term_char_width_px = measured;
            }
        }

        if self.pending_focus_terminal {
            self.pending_focus_terminal = false;
            let handle = self.terminal_capture.focus_handle(cx);
            window.focus(&handle);
            self.terminal_capture.update(cx, |_, cx| cx.notify());
        }

        let p = SerialPalette::from_cx(cx, self.config.dark_preset);
        let left_col = self.render_left_config_column(cx);
        let center_col = self.render_center_column(window, cx);
        let right_col = self.render_right_presets_column(cx);
        let settings_modal = if self.show_settings {
            Some(self.render_settings_modal(cx))
        } else {
            None
        };
        let term_ctx_menu = self
            .term_context_menu
            .map(|menu| self.render_terminal_context_menu(menu, window, cx));

        div()
            .id("serial-workspace-root")
            .key_context(if self.recording_shortcut.is_some() {
                "ShortcutRecorder"
            } else {
                "SerialWorkspace"
            })
            .track_focus(&self.focus_handle)
            .relative()
            .flex()
            .flex_row()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.text_primary)
            // Global mouse drag tracking for terminal character selection & horizontal scrollbar drag
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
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
            // Intercept keystrokes when Settings modal or Context Menu is open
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
            // Resizable 3-column split workbench (drag either boundary to adjust widths)
            .child(
                h_resizable("workspace-columns")
                    .with_state(&self.columns_resize_state)
                    .child(
                        resizable_panel()
                            .size(px(236.))
                            .size_range(px(196.)..px(380.))
                            .child(left_col),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(320.)..Pixels::MAX)
                            .child(center_col),
                    )
                    .child(
                        resizable_panel()
                            .size(px(266.))
                            .size_range(px(210.)..px(440.))
                            .child(right_col),
                    ),
            )
            .children(settings_modal)
            .children(term_ctx_menu)
    }
}
