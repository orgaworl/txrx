//! Serial connection parameters, quick commands, and cross-platform JSON persistence.

use crate::framing::FramingMode;
use crate::i18n::UiLang;
use crate::protocol::{CharEncoding, ChecksumAlgo, DisplayMode, LineEnding, TxMode};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Common UART baud rates from 1200 bps up to 2 Mbps (including 74880 for ESP boot logs).
pub const BAUD_RATE_PRESETS: [u32; 16] = [
    1200, 2400, 4800, 9600, 14400, 19200, 38400, 57600, 74880, 115200, 230400, 460800, 921600,
    1_000_000, 1_500_000, 2_000_000,
];

pub const MAX_TX_HISTORY: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DataBitsSetting {
    Five,
    Six,
    Seven,
    #[default]
    Eight,
}

impl DataBitsSetting {
    pub const ALL: [Self; 4] = [Self::Five, Self::Six, Self::Seven, Self::Eight];

    pub fn label(self) -> &'static str {
        match self {
            Self::Five => "5",
            Self::Six => "6",
            Self::Seven => "7",
            Self::Eight => "8",
        }
    }

    pub fn to_serialport(self) -> serialport::DataBits {
        match self {
            Self::Five => serialport::DataBits::Five,
            Self::Six => serialport::DataBits::Six,
            Self::Seven => serialport::DataBits::Seven,
            Self::Eight => serialport::DataBits::Eight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StopBitsSetting {
    #[default]
    One,
    Two,
}

impl StopBitsSetting {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
        }
    }

    pub fn to_serialport(self) -> serialport::StopBits {
        match self {
            Self::One => serialport::StopBits::One,
            Self::Two => serialport::StopBits::Two,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ParitySetting {
    #[default]
    None,
    Odd,
    Even,
}

impl ParitySetting {
    pub const ALL: [Self; 3] = [Self::None, Self::Odd, Self::Even];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Odd => "Odd",
            Self::Even => "Even",
        }
    }

    pub fn short_code(self) -> char {
        match self {
            Self::None => 'N',
            Self::Odd => 'O',
            Self::Even => 'E',
        }
    }

    pub fn to_serialport(self) -> serialport::Parity {
        match self {
            Self::None => serialport::Parity::None,
            Self::Odd => serialport::Parity::Odd,
            Self::Even => serialport::Parity::Even,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FlowControlSetting {
    #[default]
    None,
    Software,
    Hardware,
}

impl FlowControlSetting {
    pub const ALL: [Self; 3] = [Self::None, Self::Software, Self::Hardware];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Software => "XON/XOFF",
            Self::Hardware => "RTS/CTS",
        }
    }

    pub fn to_serialport(self) -> serialport::FlowControl {
        match self {
            Self::None => serialport::FlowControl::None,
            Self::Software => serialport::FlowControl::Software,
            Self::Hardware => serialport::FlowControl::Hardware,
        }
    }
}

/// Color theme preference for the flat utilitarian UI (defaults to following the OS appearance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggle_from_dark(is_currently_dark: bool) -> Self {
        if is_currently_dark {
            Self::Light
        } else {
            Self::Dark
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Unified color palette family applied orthogonally to both Light and Dark modes
/// (`2 appearance modes × 3 palettes = 6 complete themes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemePalette {
    #[default]
    Default,
    Nord,
    OneDark,
}

impl ThemePalette {
    pub const ALL: [Self; 3] = [Self::Default, Self::Nord, Self::OneDark];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Nord => "Nord",
            Self::OneDark => "One Dark",
        }
    }
}

/// Primary interaction mode: interactive TTY Terminal (default) vs packet/frame Direct view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorkMode {
    Direct,
    #[default]
    Terminal,
}

/// Hardware UART configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SerialConfig {
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: DataBitsSetting,
    pub stop_bits: StopBitsSetting,
    pub parity: ParitySetting,
    pub flow_control: FlowControlSetting,
    pub dtr_on_open: bool,
    pub rts_on_open: bool,
    pub auto_reconnect: bool,
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud_rate: 115_200,
            data_bits: DataBitsSetting::Eight,
            stop_bits: StopBitsSetting::One,
            parity: ParitySetting::None,
            flow_control: FlowControlSetting::None,
            dtr_on_open: true,
            rts_on_open: false,
            auto_reconnect: true,
        }
    }
}

impl SerialConfig {
    /// Returns standard shorthand notation such as `115200 8N1`.
    pub fn summary_badge(&self) -> String {
        format!(
            "{} {}{}{}",
            self.baud_rate,
            self.data_bits.label(),
            self.parity.short_code(),
            self.stop_bits.label()
        )
    }

    /// Returns compact frame format code such as `8N1`.
    pub fn format_code(&self) -> String {
        format!(
            "{}{}{}",
            self.data_bits.label(),
            self.parity.short_code(),
            self.stop_bits.label()
        )
    }
}

/// A reusable preset command slot in the right-hand quick-send sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCommand {
    pub name: String,
    pub payload: String,
    pub mode: TxMode,
    pub line_ending: LineEnding,
    pub checksum: ChecksumAlgo,
    /// `false` = Manual one-shot send, `true` = Periodic auto-send at `interval_ms`.
    pub periodic: bool,
    pub interval_ms: u64,
}

impl Default for QuickCommand {
    fn default() -> Self {
        Self {
            name: "Command".to_string(),
            payload: String::new(),
            mode: TxMode::Ascii,
            line_ending: LineEnding::CrLf,
            checksum: ChecksumAlgo::None,
            periodic: false,
            interval_ms: 1000,
        }
    }
}

pub fn default_quick_commands() -> Vec<QuickCommand> {
    vec![
        QuickCommand {
            name: "AT Probe".to_string(),
            payload: "AT".to_string(),
            mode: TxMode::Ascii,
            line_ending: LineEnding::CrLf,
            checksum: ChecksumAlgo::None,
            periodic: false,
            interval_ms: 1000,
        },
        QuickCommand {
            name: "Firmware Info".to_string(),
            payload: "AT+GMR".to_string(),
            mode: TxMode::Ascii,
            line_ending: LineEnding::CrLf,
            checksum: ChecksumAlgo::None,
            periodic: false,
            interval_ms: 1000,
        },
        QuickCommand {
            name: "Heartbeat Ping".to_string(),
            payload: "PING".to_string(),
            mode: TxMode::Ascii,
            line_ending: LineEnding::CrLf,
            checksum: ChecksumAlgo::None,
            periodic: true,
            interval_ms: 1000,
        },
        QuickCommand {
            name: "Modbus Read Regs".to_string(),
            payload: "01 03 00 00 00 02".to_string(),
            mode: TxMode::Hex,
            line_ending: LineEnding::None,
            checksum: ChecksumAlgo::Crc16Modbus,
            periodic: false,
            interval_ms: 500,
        },
        QuickCommand {
            name: "Sync Header".to_string(),
            payload: "AA 55 01 00".to_string(),
            mode: TxMode::Hex,
            line_ending: LineEnding::None,
            checksum: ChecksumAlgo::Xor8,
            periodic: false,
            interval_ms: 500,
        },
        QuickCommand {
            name: "Soft Reboot".to_string(),
            payload: "reboot".to_string(),
            mode: TxMode::Ascii,
            line_ending: LineEnding::Lf,
            checksum: ChecksumAlgo::None,
            periodic: false,
            interval_ms: 1000,
        },
    ]
}

/// Customizable keyboard shortcuts persisted in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindingsConfig {
    /// Keystroke in the bottom manual input that transmits the payload (default: `"enter"`).
    pub tx_send: String,
    /// Keystroke in the bottom manual input that inserts a newline (default: `"shift-enter"`).
    pub tx_newline: String,
    /// Open or close the serial port.
    pub toggle_connection: String,
    /// Save current manual input into Right Quick-Send Presets.
    pub add_to_presets: String,
    /// Toggle Terminal Mode vs Framed Log Mode.
    pub switch_work_mode: String,
    /// Clear terminal screen and log buffer.
    pub clear_terminal: String,
    /// Save formatted log to disk.
    pub export_log: String,
    /// Open keyword search bar in terminal / log viewport.
    pub find_in_log: String,
    /// Focus the bottom manual input box.
    pub focus_tx: String,
    /// Rescan hardware serial ports.
    pub refresh_ports: String,
    /// Open or close the Settings dialog.
    pub open_settings: String,
}

impl Default for KeybindingsConfig {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let m = "cmd";
        #[cfg(not(target_os = "macos"))]
        let m = "ctrl";

        Self {
            tx_send: "enter".to_string(),
            tx_newline: "shift-enter".to_string(),
            toggle_connection: format!("{m}-d"),
            add_to_presets: format!("{m}-b"),
            switch_work_mode: format!("{m}-t"),
            clear_terminal: format!("{m}-k"),
            export_log: format!("{m}-s"),
            find_in_log: format!("{m}-f"),
            focus_tx: format!("{m}-l"),
            refresh_ports: format!("{m}-r"),
            open_settings: format!("{m}-,"),
        }
    }
}

impl KeybindingsConfig {
    /// Ensures no shortcut field is empty after loading user JSON.
    pub fn sanitize(&mut self) {
        let def = Self::default();
        for (slot, fallback) in [
            (&mut self.tx_send, def.tx_send),
            (&mut self.tx_newline, def.tx_newline),
            (&mut self.toggle_connection, def.toggle_connection),
            (&mut self.add_to_presets, def.add_to_presets),
            (&mut self.switch_work_mode, def.switch_work_mode),
            (&mut self.clear_terminal, def.clear_terminal),
            (&mut self.export_log, def.export_log),
            (&mut self.find_in_log, def.find_in_log),
            (&mut self.focus_tx, def.focus_tx),
            (&mut self.refresh_ports, def.refresh_ports),
            (&mut self.open_settings, def.open_settings),
        ] {
            let trimmed = slot.trim().to_ascii_lowercase();
            if trimmed.is_empty() {
                *slot = fallback;
            } else {
                *slot = trimmed;
            }
        }
    }
}

/// Complete persisted application state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub serial: SerialConfig,
    pub work_mode: WorkMode,
    pub encoding: CharEncoding,
    pub lang: UiLang,
    pub terminal_local_echo: bool,
    pub colorize_rx_tx: bool,
    pub display_mode: DisplayMode,
    pub framing_mode: FramingMode,
    pub show_timestamps: bool,
    pub show_direction: bool,
    pub show_control_tokens: bool,
    pub auto_scroll: bool,
    pub word_wrap: bool,
    pub tx_mode: TxMode,
    pub line_ending: LineEnding,
    pub checksum: ChecksumAlgo,
    pub unescape_ascii: bool,
    pub periodic_interval_ms: u64,
    pub file_chunk_size: usize,
    pub file_chunk_delay_ms: u64,
    pub theme: ThemeMode,
    pub palette: ThemePalette,
    pub terminal_font_size: u8,
    pub ui_scale_percent: u16,
    pub auto_check_updates: bool,
    pub clear_input_after_send: bool,
    pub show_left_panel: bool,
    pub show_right_panel: bool,
    pub left_panel_width: u16,
    pub right_panel_width: u16,
    pub window_width: u32,
    pub window_height: u32,
    pub keybindings: KeybindingsConfig,
    pub show_quick_panel: bool,
    pub quick_commands: Vec<QuickCommand>,
    pub tx_history: Vec<String>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            serial: SerialConfig::default(),
            work_mode: WorkMode::Terminal,
            encoding: CharEncoding::Utf8,
            lang: UiLang::System,
            terminal_local_echo: true,
            colorize_rx_tx: true,
            display_mode: DisplayMode::Ascii,
            framing_mode: FramingMode::default(),
            show_timestamps: true,
            show_direction: true,
            show_control_tokens: false,
            auto_scroll: true,
            word_wrap: true,
            tx_mode: TxMode::Ascii,
            line_ending: LineEnding::CrLf,
            checksum: ChecksumAlgo::None,
            unescape_ascii: false,
            periodic_interval_ms: 1000,
            file_chunk_size: 256,
            file_chunk_delay_ms: 5,
            theme: ThemeMode::System,
            palette: ThemePalette::Default,
            terminal_font_size: 12,
            ui_scale_percent: 100,
            auto_check_updates: true,
            clear_input_after_send: false,
            show_left_panel: true,
            show_right_panel: true,
            left_panel_width: 244,
            right_panel_width: 258,
            window_width: 1240,
            window_height: 760,
            keybindings: KeybindingsConfig::default(),
            show_quick_panel: false,
            quick_commands: default_quick_commands(),
            tx_history: Vec::new(),
        }
    }
}

impl WorkspaceConfig {
    fn config_path_for(dir_name: &str) -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                return Some(PathBuf::from(appdata).join(dir_name).join("config.json"));
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return Some(
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                        .join(dir_name)
                        .join("config.json"),
                );
            }
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                return Some(PathBuf::from(xdg).join(dir_name).join("config.json"));
            }
            if let Some(home) = std::env::var_os("HOME") {
                return Some(
                    PathBuf::from(home)
                        .join(".config")
                        .join(dir_name)
                        .join("config.json"),
                );
            }
        }

        None
    }

    /// Returns the OS-appropriate user configuration file path.
    pub fn default_path() -> Option<PathBuf> {
        Self::config_path_for("txrx")
    }

    pub fn load() -> Self {
        if let Some(path) = Self::default_path()
            && path.exists()
        {
            return Self::load_from(&path);
        }
        // Seamless migration from legacy `gpui-serial` config path if present
        if let Some(legacy) = Self::config_path_for("gpui-serial")
            && legacy.exists()
        {
            return Self::load_from(&legacy);
        }
        Self::default()
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        cfg.sanitize();
        cfg
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = Self::default_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes())?;
        if fs::rename(&tmp_path, path).is_err() {
            fs::write(path, json.as_bytes())?;
            let _ = fs::remove_file(&tmp_path);
        }
        Ok(())
    }

    pub fn record_history(&mut self, item: &str) {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            return;
        }
        self.tx_history.retain(|existing| existing != trimmed);
        self.tx_history.insert(0, trimmed.to_string());
        if self.tx_history.len() > MAX_TX_HISTORY {
            self.tx_history.truncate(MAX_TX_HISTORY);
        }
    }

    pub fn sanitize(&mut self) {
        if self.serial.baud_rate == 0 || self.serial.baud_rate > 20_000_000 {
            self.serial.baud_rate = 115_200;
        }
        self.periodic_interval_ms = self.periodic_interval_ms.clamp(10, 3_600_000);
        for cmd in &mut self.quick_commands {
            if cmd.interval_ms == 0 {
                cmd.interval_ms = 1000;
            }
            cmd.interval_ms = cmd.interval_ms.clamp(10, 3_600_000);
        }
        self.file_chunk_size = self.file_chunk_size.clamp(16, 16_384);
        self.file_chunk_delay_ms = self.file_chunk_delay_ms.min(5_000);
        self.auto_scroll = true;
        self.terminal_font_size = self.terminal_font_size.clamp(10, 18);
        self.ui_scale_percent = self.ui_scale_percent.clamp(80, 150);
        self.left_panel_width = self.left_panel_width.clamp(214, 380);
        self.right_panel_width = self.right_panel_width.clamp(220, 420);
        self.window_width = self.window_width.clamp(900, 3840);
        self.window_height = self.window_height.clamp(580, 2160);
        self.keybindings.sanitize();
        if self.tx_history.len() > MAX_TX_HISTORY {
            self.tx_history.truncate(MAX_TX_HISTORY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_and_sanitizes_config_safely() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.json");

        let mut cfg = WorkspaceConfig::default();
        cfg.serial.port_name = "COM12".to_string();
        cfg.serial.baud_rate = 921_600;
        cfg.record_history("AT+GMR");
        cfg.record_history("AT+RST");
        cfg.record_history("AT+GMR"); // should deduplicate and move to front
        cfg.save_to(&path).unwrap();

        let loaded = WorkspaceConfig::load_from(&path);
        assert_eq!(loaded.serial.port_name, "COM12");
        assert_eq!(loaded.serial.baud_rate, 921_600);
        assert_eq!(loaded.tx_history, vec!["AT+GMR", "AT+RST"]);

        // Malformed JSON falls back cleanly without panicking
        fs::write(&path, "{ invalid json").unwrap();
        let fallback = WorkspaceConfig::load_from(&path);
        assert_eq!(fallback.serial.baud_rate, 115_200);
    }
}
