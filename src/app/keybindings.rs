//! GPUI actions, customizable shortcut slots, keystroke formatting, and live keymap rebinding.

use crate::config::KeybindingsConfig;
use crate::i18n::I18n;
use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, Keystroke, NoAction, actions};
use std::rc::Rc;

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
        OpenShortcuts,
        ToggleLeftPanel,
        ToggleRightPanel,
        SearchNext,
        SearchPrev,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        ToggleLiveLog,
        CheckUpdates,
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
    General,
    Shortcuts,
    About,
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

pub(super) fn normalize_binding_spec(spec: &str) -> String {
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

fn dynamic_binding(
    spec: &str,
    action: &impl Action,
    context: Option<&str>,
    cx: &App,
) -> Option<KeyBinding> {
    let predicate = context.and_then(|c| KeyBindingContextPredicate::parse(c).ok().map(Rc::new));
    KeyBinding::load(spec, action.boxed_clone(), predicate, false, None, cx).ok()
}

pub fn bind_workspace_keys_with(kb: &KeybindingsConfig, cx: &mut App) {
    let mut bindings = vec![
        // Standard fixed helpers
        KeyBinding::new("cmd-=", ZoomIn, Some("SerialWorkspace")),
        KeyBinding::new("cmd-+", ZoomIn, Some("SerialWorkspace")),
        KeyBinding::new("cmd--", ZoomOut, Some("SerialWorkspace")),
        KeyBinding::new("cmd-0", ZoomReset, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-=", ZoomIn, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-+", ZoomIn, Some("SerialWorkspace")),
        KeyBinding::new("ctrl--", ZoomOut, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-0", ZoomReset, Some("SerialWorkspace")),
        KeyBinding::new("cmd-\\", ToggleLeftPanel, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-\\", ToggleLeftPanel, Some("SerialWorkspace")),
        KeyBinding::new("cmd-shift-\\", ToggleRightPanel, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-shift-\\", ToggleRightPanel, Some("SerialWorkspace")),
        KeyBinding::new("cmd-g", SearchNext, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-g", SearchNext, Some("SerialWorkspace")),
        KeyBinding::new("cmd-shift-g", SearchPrev, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-shift-g", SearchPrev, Some("SerialWorkspace")),
        KeyBinding::new("cmd-/", OpenShortcuts, Some("SerialWorkspace")),
        KeyBinding::new("ctrl-/", OpenShortcuts, Some("SerialWorkspace")),
        KeyBinding::new("cmd-shift-t", NewTab, None),
        KeyBinding::new("ctrl-shift-t", NewTab, None),
        KeyBinding::new("cmd-w", CloseTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("cmd-shift-]", NextTab, None),
        KeyBinding::new("cmd-shift-[", PrevTab, None),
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
    ];

    // Bottom manual input box overrides (`TxComposer > Input` takes precedence over `Input`'s Enter)
    // and customizable SerialWorkspace shortcuts loaded dynamically from user config.
    let dynamic_specs: [(&str, Box<dyn Action>, Option<&str>); 11] = [
        (
            &kb.tx_send,
            TxComposerSend.boxed_clone(),
            Some("TxComposer > Input"),
        ),
        (
            &kb.tx_newline,
            TxComposerNewline.boxed_clone(),
            Some("TxComposer > Input"),
        ),
        (
            &kb.toggle_connection,
            ToggleConnection.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.add_to_presets,
            AddComposerToPresets.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.switch_work_mode,
            SwitchWorkMode.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.clear_terminal,
            ClearTerminal.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.export_log,
            ExportTextLog.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.find_in_log,
            FocusFilterInput.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.focus_tx,
            FocusTxInput.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.refresh_ports,
            RefreshPortList.boxed_clone(),
            Some("SerialWorkspace"),
        ),
        (
            &kb.open_settings,
            OpenSettings.boxed_clone(),
            Some("SerialWorkspace"),
        ),
    ];
    for (spec, action, ctx) in dynamic_specs {
        let predicate = ctx.and_then(|c| KeyBindingContextPredicate::parse(c).ok().map(Rc::new));
        if let Ok(binding) = KeyBinding::load(spec, action, predicate, false, None, cx) {
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
}

/// Unbinds old workspace shortcut specs and installs the updated keymap live.
pub fn rebind_workspace_keys(old: &KeybindingsConfig, new: &KeybindingsConfig, cx: &mut App) {
    let unbind_specs = [
        (old.tx_send.as_str(), Some("TxComposer > Input")),
        (old.tx_newline.as_str(), Some("TxComposer > Input")),
        (old.toggle_connection.as_str(), Some("SerialWorkspace")),
        (old.add_to_presets.as_str(), Some("SerialWorkspace")),
        (old.switch_work_mode.as_str(), Some("SerialWorkspace")),
        (old.clear_terminal.as_str(), Some("SerialWorkspace")),
        (old.export_log.as_str(), Some("SerialWorkspace")),
        (old.find_in_log.as_str(), Some("SerialWorkspace")),
        (old.focus_tx.as_str(), Some("SerialWorkspace")),
        (old.refresh_ports.as_str(), Some("SerialWorkspace")),
        (old.open_settings.as_str(), Some("SerialWorkspace")),
    ];
    let unbinds: Vec<KeyBinding> = unbind_specs
        .into_iter()
        .filter_map(|(spec, ctx)| dynamic_binding(spec, &NoAction, ctx, cx))
        .collect();
    cx.bind_keys(unbinds);
    bind_workspace_keys_with(new, cx);
}
