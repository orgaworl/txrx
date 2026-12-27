//! Bilingual (Chinese / English) runtime localization strings for the compact UI.

use serde::{Deserialize, Serialize};

/// UI display language toggleable at runtime (`中文` / `EN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLang {
    #[default]
    Zh,
    En,
}

impl UiLang {
    pub fn toggle(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }

    /// Label shown on the language switch button (displays target or active language compactly).
    pub fn switch_label(self) -> &'static str {
        match self {
            Self::Zh => "EN",
            Self::En => "中",
        }
    }
}

/// Static localized string bundle for the given [`UiLang`].
#[derive(Debug, Clone, Copy)]
pub struct I18n {
    pub lang: UiLang,
}

impl I18n {
    pub const fn new(lang: UiLang) -> Self {
        Self { lang }
    }

    #[inline]
    const fn pick(self, zh: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            UiLang::Zh => zh,
            UiLang::En => en,
        }
    }

    // Top bar
    pub fn open(self) -> &'static str {
        self.pick("打开", "Open")
    }
    pub fn close(self) -> &'static str {
        self.pick("关闭", "Close")
    }
    pub fn connecting(self) -> &'static str {
        self.pick("连接中", "Opening")
    }
    pub fn cancel_reconnect(self) -> &'static str {
        self.pick("取消重连", "Cancel")
    }
    pub fn mode_direct(self) -> &'static str {
        self.pick("直接发送", "Direct")
    }
    pub fn mode_terminal(self) -> &'static str {
        self.pick("终端", "Terminal")
    }
    pub fn theme_light(self) -> &'static str {
        self.pick("白天", "Light")
    }
    pub fn theme_dark(self) -> &'static str {
        self.pick("夜间", "Dark")
    }
    pub fn port_placeholder(self) -> &'static str {
        self.pick("串口路径 / COMx", "Port / COMx")
    }
    pub fn baud_placeholder(self) -> &'static str {
        self.pick("波特率", "Baud")
    }

    // Serial config popover (8N1)
    pub fn data_bits(self) -> &'static str {
        self.pick("数据位", "Data")
    }
    pub fn parity(self) -> &'static str {
        self.pick("校验位", "Parity")
    }
    pub fn stop_bits(self) -> &'static str {
        self.pick("停止位", "Stop")
    }
    pub fn flow_ctrl(self) -> &'static str {
        self.pick("流控", "Flow")
    }
    pub fn auto_reconnect(self) -> &'static str {
        self.pick("断线自动重连", "Auto-Reconnect")
    }
    pub fn send_break(self) -> &'static str {
        self.pick("发送 BREAK", "Send BREAK")
    }

    // Sub-toolbar
    pub fn view_text(self) -> &'static str {
        self.pick("文本", "Text")
    }
    pub fn view_mix(self) -> &'static str {
        self.pick("混合", "Mix")
    }
    pub fn time(self) -> &'static str {
        self.pick("时间", "Time")
    }
    pub fn dir(self) -> &'static str {
        self.pick("收发", "Dir")
    }
    pub fn wrap(self) -> &'static str {
        self.pick("换行", "Wrap")
    }
    pub fn follow(self) -> &'static str {
        self.pick("跟随", "Follow")
    }
    pub fn local_echo(self) -> &'static str {
        self.pick("回显", "Echo")
    }
    pub fn pause(self) -> &'static str {
        self.pick("暂停", "Pause")
    }
    pub fn paused(self) -> &'static str {
        self.pick("已暂停", "Paused")
    }
    pub fn filter_placeholder(self) -> &'static str {
        self.pick("过滤...", "Filter...")
    }
    pub fn macros(self) -> &'static str {
        self.pick("快捷", "Macros")
    }
    pub fn copy(self) -> &'static str {
        self.pick("复制", "Copy")
    }
    pub fn save(self) -> &'static str {
        self.pick("保存", "Save")
    }
    pub fn save_text_log(self) -> &'static str {
        self.pick("保存文本日志 (.log)", "Save Text Log (.log)")
    }
    pub fn save_raw_bin(self) -> &'static str {
        self.pick("保存原始接收 (.bin)", "Save Raw RX (.bin)")
    }
    pub fn clear(self) -> &'static str {
        self.pick("清空", "Clear")
    }

    // Viewport empty hints
    pub fn empty_offline(self) -> &'static str {
        self.pick(
            "未连接串口 — 选择顶部端口（或 loopback://virtual）点击「打开」",
            "Offline — select a port (or loopback://virtual) and click Open",
        )
    }
    pub fn empty_online_direct(self) -> &'static str {
        self.pick(
            "串口已打开，等待收发数据...",
            "Port open. Waiting for serial data...",
        )
    }
    pub fn empty_online_terminal(self) -> &'static str {
        self.pick(
            "终端模式就绪 — 点击此处直接按键输入并实时发送至串口",
            "Terminal ready — click here and type directly to transmit live",
        )
    }
    pub fn empty_no_match(self) -> &'static str {
        self.pick("无匹配帧", "No matching frames")
    }

    // Bottom send & timer bar
    pub fn tx_ascii_placeholder(self) -> &'static str {
        self.pick(
            "输入发送文本（Enter 发送，↑/↓ 历史）...",
            "Enter text to send (Enter to transmit, Up/Down history)...",
        )
    }
    pub fn tx_hex_placeholder(self) -> &'static str {
        self.pick(
            "输入十六进制字节，如 01 03 00 00 00 02...",
            "Enter HEX bytes, e.g. 01 03 00 00 00 02...",
        )
    }
    pub fn timer_loop(self) -> &'static str {
        self.pick("定时", "Loop")
    }
    pub fn escapes(self) -> &'static str {
        self.pick("转义 (\\r \\n \\xHH)", "Escapes (\\r \\n \\xHH)")
    }
    pub fn history(self) -> &'static str {
        self.pick("历史", "Hist")
    }
    pub fn send_file(self) -> &'static str {
        self.pick("文件", "File")
    }
    pub fn cancel(self) -> &'static str {
        self.pick("取消", "Cancel")
    }
    pub fn send(self) -> &'static str {
        self.pick("发送", "Send")
    }
    pub fn reset(self) -> &'static str {
        self.pick("清零", "Reset")
    }
    pub fn ready(self) -> &'static str {
        self.pick("就绪", "Ready")
    }
    pub fn new_macro(self) -> &'static str {
        self.pick("+ 新建", "+ New")
    }
    pub fn done(self) -> &'static str {
        self.pick("完成", "Done")
    }
}
