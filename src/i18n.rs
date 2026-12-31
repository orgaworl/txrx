//! Bilingual (Chinese / English) runtime localization strings with automatic OS language detection.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// UI display language preference (`System` auto-detects OS locale; `Zh` / `En` override explicitly).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLang {
    #[default]
    System,
    Zh,
    En,
}

/// Detects the user's preferred OS language once per process (`Zh` for Chinese locales, otherwise `En`).
pub fn detect_system_lang() -> UiLang {
    static DETECTED: OnceLock<UiLang> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(val) = std::env::var(var) {
                let low = val.trim().to_ascii_lowercase();
                if low.is_empty() || low == "c" || low == "posix" {
                    continue;
                }
                return if low.starts_with("zh") {
                    UiLang::Zh
                } else {
                    UiLang::En
                };
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("defaults")
                .args(["read", "-g", "AppleLanguages"])
                .output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
                for line in text.lines() {
                    let trimmed = line
                        .trim()
                        .trim_matches(|c| c == '"' || c == ',' || c == '(' || c == ')');
                    if trimmed.is_empty() {
                        continue;
                    }
                    return if trimmed.starts_with("zh") {
                        UiLang::Zh
                    } else {
                        UiLang::En
                    };
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetUserDefaultUILanguage() -> u16;
            }
            // Primary language ID 0x04 = LANG_CHINESE (Simplified & Traditional)
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            if (lang_id & 0x03FF) == 0x04 {
                return UiLang::Zh;
            }
        }

        UiLang::En
    })
}

impl UiLang {
    /// Resolves [`UiLang::System`] into concrete [`UiLang::Zh`] or [`UiLang::En`].
    pub fn resolved(self) -> Self {
        match self {
            Self::System => detect_system_lang(),
            Self::Zh => Self::Zh,
            Self::En => Self::En,
        }
    }

    pub fn toggle(self) -> Self {
        match self.resolved() {
            Self::Zh => Self::En,
            Self::En | Self::System => Self::Zh,
        }
    }

    /// Label shown on the quick language switch button.
    pub fn switch_label(self) -> &'static str {
        match self.resolved() {
            Self::Zh => "EN",
            Self::En | Self::System => "中",
        }
    }
}

/// Static localized string bundle for the given [`UiLang`].
#[derive(Debug, Clone, Copy)]
pub struct I18n {
    pub lang: UiLang,
}

impl I18n {
    pub fn new(lang: UiLang) -> Self {
        Self {
            lang: lang.resolved(),
        }
    }

    #[inline]
    const fn pick(self, zh: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            UiLang::Zh => zh,
            UiLang::En | UiLang::System => en,
        }
    }

    // Column titles
    pub fn config_title(self) -> &'static str {
        self.pick("串口配置", "Serial Config")
    }
    pub fn view_section_title(self) -> &'static str {
        self.pick("终端与显示", "Terminal & View")
    }
    pub fn pins_section_title(self) -> &'static str {
        self.pick("硬件线", "Modem Lines")
    }
    pub fn presets_title(self) -> &'static str {
        self.pick("快捷发送", "Quick Send")
    }
    pub fn manual_send_title(self) -> &'static str {
        self.pick("手动发送", "Manual Input")
    }

    // Left config column
    pub fn port_label(self) -> &'static str {
        self.pick("端口", "Port")
    }
    pub fn baud_label(self) -> &'static str {
        self.pick("波特率", "Baud")
    }
    pub fn encoding_label(self) -> &'static str {
        self.pick("编码", "Charset")
    }
    pub fn framing_label(self) -> &'static str {
        self.pick("分帧", "Framing")
    }
    pub fn work_mode_label(self) -> &'static str {
        self.pick("模式", "Mode")
    }
    pub fn view_format_label(self) -> &'static str {
        self.pick("视图", "View")
    }
    pub fn open(self) -> &'static str {
        self.pick("打开串口", "Open Port")
    }
    pub fn close(self) -> &'static str {
        self.pick("关闭串口", "Close Port")
    }
    pub fn connecting(self) -> &'static str {
        self.pick("连接中...", "Opening...")
    }
    pub fn cancel_reconnect(self) -> &'static str {
        self.pick("取消重连", "Cancel Retry")
    }
    pub fn mode_direct(self) -> &'static str {
        self.pick("分帧", "Framed")
    }
    pub fn mode_terminal(self) -> &'static str {
        self.pick("终端", "Terminal")
    }
    pub fn port_placeholder(self) -> &'static str {
        self.pick("串口路径 / COMx", "Port / COMx")
    }
    pub fn baud_placeholder(self) -> &'static str {
        self.pick("波特率", "Baud")
    }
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
        self.pick("自动重连", "Auto-Reconnect")
    }
    pub fn send_break(self) -> &'static str {
        self.pick("BREAK", "BREAK")
    }

    // Center terminal & toolbar
    pub fn view_text(self) -> &'static str {
        self.pick("文本", "Text")
    }
    pub fn view_mix(self) -> &'static str {
        self.pick("混合", "Mix")
    }
    pub fn time(self) -> &'static str {
        self.pick("显示时间", "Timestamps")
    }
    pub fn wrap(self) -> &'static str {
        self.pick("自动换行", "Word Wrap")
    }
    pub fn follow(self) -> &'static str {
        self.pick("跟随", "Follow")
    }
    pub fn local_echo(self) -> &'static str {
        self.pick("本地回显", "Local Echo")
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
    pub fn copy(self) -> &'static str {
        self.pick("复制", "Copy")
    }
    pub fn copy_selection(self) -> &'static str {
        self.pick("复制选中", "Copy Selection")
    }
    pub fn copy_all(self) -> &'static str {
        self.pick("复制全部", "Copy All")
    }
    pub fn paste(self) -> &'static str {
        self.pick("粘贴", "Paste")
    }
    pub fn select_all(self) -> &'static str {
        self.pick("全选", "Select All")
    }
    pub fn tty_hex_split(self) -> &'static str {
        self.pick("TTY+HEX", "TTY+HEX")
    }
    pub fn colorize_rx_tx(self) -> &'static str {
        self.pick("区分收发 (RX/TX)", "Colorize RX / TX")
    }
    pub fn colorize_short(self) -> &'static str {
        self.pick("区分收发", "RX/TX")
    }
    pub fn search_placeholder(self) -> &'static str {
        self.pick("搜索日志关键词 / HEX...", "Search log / HEX...")
    }
    pub fn kb_find_in_log(self) -> &'static str {
        self.pick("搜索日志关键词", "Search in Log")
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
    pub fn start_live_log(self) -> &'static str {
        self.pick("开始实时落盘日志...", "Start Live Disk Log...")
    }
    pub fn stop_live_log(self) -> &'static str {
        self.pick("停止实时落盘日志", "Stop Live Disk Log")
    }
    pub fn clear(self) -> &'static str {
        self.pick("清空", "Clear")
    }

    // Viewport empty hints
    pub fn empty_offline(self) -> &'static str {
        self.pick(
            "在左侧选择端口并点击「打开串口」",
            "Select a port on the left and click Open Port",
        )
    }
    pub fn empty_online_direct(self) -> &'static str {
        self.pick("等待收发数据...", "Waiting for serial data...")
    }
    pub fn empty_online_terminal(self) -> &'static str {
        self.pick(
            "点击此处直接输入，或在下方发送",
            "Click here to type, or send from below",
        )
    }
    pub fn terminal_focused_badge(self) -> &'static str {
        self.pick("键盘输入就绪", "TTY Ready")
    }
    pub fn terminal_click_to_type(self) -> &'static str {
        self.pick("点击终端区直接输入", "Click terminal to type")
    }
    pub fn port_closed_hint(self) -> &'static str {
        self.pick(
            "串口未打开 — 请先在左侧点击「打开串口」",
            "Port closed — click Open Port on the left first",
        )
    }
    pub fn empty_no_match(self) -> &'static str {
        self.pick("无匹配帧", "No matching frames")
    }

    // Center bottom manual send panel
    pub fn tx_ascii_placeholder(self) -> &'static str {
        self.pick("输入发送内容...", "Enter payload...")
    }
    pub fn tx_hex_placeholder(self) -> &'static str {
        self.pick(
            "输入十六进制，如 01 03 00 00...",
            "Enter HEX bytes, e.g. 01 03 00 00...",
        )
    }
    pub fn status_closed(self) -> &'static str {
        self.pick("已断开", "Closed")
    }
    pub fn status_connected(self) -> &'static str {
        self.pick("已连接", "Connected")
    }
    pub fn add_to_presets(self) -> &'static str {
        self.pick("加入快捷", "Add Preset")
    }
    pub fn settings_title(self) -> &'static str {
        self.pick("设置", "Settings")
    }
    pub fn settings_tab_appearance(self) -> &'static str {
        self.pick("主题与常规", "Appearance")
    }
    pub fn settings_tab_shortcuts(self) -> &'static str {
        self.pick("快捷键", "Shortcuts")
    }
    pub fn settings_tab_about(self) -> &'static str {
        self.pick("关于", "About")
    }
    pub fn font_size_label(self) -> &'static str {
        self.pick("终端字号", "Terminal Font Size")
    }
    pub fn ui_scale_label(self) -> &'static str {
        self.pick("界面缩放", "UI Scale")
    }
    pub fn copy_config_path(self) -> &'static str {
        self.pick("复制配置路径", "Copy Config Path")
    }
    pub fn auto_check_updates(self) -> &'static str {
        self.pick("启动时自动检查更新", "Check for updates on launch")
    }
    pub fn check_for_updates(self) -> &'static str {
        self.pick("检查更新", "Check for Updates")
    }
    pub fn checking_updates(self) -> &'static str {
        self.pick("正在检查更新...", "Checking for updates...")
    }
    pub fn up_to_date(self) -> &'static str {
        self.pick("当前已是最新版本", "You're up to date")
    }
    pub fn update_available(self) -> &'static str {
        self.pick("发现新版本", "Update available")
    }
    pub fn update_now(self) -> &'static str {
        self.pick("立即更新", "Update Now")
    }
    pub fn downloading_update(self) -> &'static str {
        self.pick("正在下载更新...", "Downloading update...")
    }
    pub fn restart_to_apply(self) -> &'static str {
        self.pick(
            "更新已就绪，请重启应用",
            "Update installed — restart to apply",
        )
    }
    pub fn restart_now(self) -> &'static str {
        self.pick("立即重启", "Restart Now")
    }
    pub fn release_notes(self) -> &'static str {
        self.pick("查看发布页", "Release Notes")
    }
    pub fn about_desc(self) -> &'static str {
        self.pick(
            "基于 Rust + GPUI 构建的跨平台 GPU 加速串口调试工作台",
            "Cross-platform, GPU-accelerated serial debugging workbench built with Rust & GPUI",
        )
    }
    pub fn theme_system(self) -> &'static str {
        self.pick("跟随系统", "System")
    }
    pub fn color_palette_label(self) -> &'static str {
        self.pick("主题配色", "Color Palette")
    }
    pub fn palette_default(self) -> &'static str {
        self.pick("默认", "Default")
    }
    pub fn shortcuts_hint(self) -> &'static str {
        self.pick(
            "点击右侧按键栏后按下新组合键即可修改（Esc 取消）",
            "Click any keycap button and press a new shortcut (Esc to cancel)",
        )
    }
    pub fn press_keys_prompt(self) -> &'static str {
        self.pick("请按键...", "Press keys...")
    }
    pub fn reset_defaults(self) -> &'static str {
        self.pick("恢复默认", "Reset Defaults")
    }
    pub fn kb_tx_send(self) -> &'static str {
        self.pick("输入框发送", "Send Input")
    }
    pub fn kb_tx_newline(self) -> &'static str {
        self.pick("输入框换行", "Insert Newline")
    }
    pub fn kb_toggle_connection(self) -> &'static str {
        self.pick("打开 / 关闭串口", "Open / Close Port")
    }
    pub fn kb_add_to_presets(self) -> &'static str {
        self.pick("加入快捷发送", "Add to Quick Presets")
    }
    pub fn kb_switch_work_mode(self) -> &'static str {
        self.pick("切换终端 / 分帧模式", "Switch Terminal / Framed")
    }
    pub fn kb_clear_terminal(self) -> &'static str {
        self.pick("清空终端与日志", "Clear Terminal")
    }
    pub fn kb_export_log(self) -> &'static str {
        self.pick("保存日志", "Save Log")
    }
    pub fn kb_focus_tx(self) -> &'static str {
        self.pick("聚焦发送输入框", "Focus Send Input")
    }
    pub fn kb_refresh_ports(self) -> &'static str {
        self.pick("刷新串口列表", "Refresh Ports")
    }
    pub fn kb_open_settings(self) -> &'static str {
        self.pick("打开设置界面", "Open Settings")
    }
    pub fn theme_mode_label(self) -> &'static str {
        self.pick("外观模式", "Appearance")
    }
    pub fn theme_light(self) -> &'static str {
        self.pick("白天", "Light")
    }
    pub fn theme_dark(self) -> &'static str {
        self.pick("夜间", "Dark")
    }
    pub fn language_label(self) -> &'static str {
        self.pick("界面语言", "Language")
    }
    pub fn timer_loop(self) -> &'static str {
        self.pick("定时", "Loop")
    }
    pub fn escapes(self) -> &'static str {
        self.pick("转义 (\\r \\n \\xHH)", "Escapes (\\r \\n \\xHH)")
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

    // Right quick-send presets column
    pub fn new_preset(self) -> &'static str {
        self.pick("新建", "New")
    }
    pub fn manual_short(self) -> &'static str {
        self.pick("手动", "Manual")
    }
    pub fn periodic_short(self) -> &'static str {
        self.pick("定时", "Timer")
    }
    pub fn start_timer(self) -> &'static str {
        self.pick("启动", "Start")
    }
    pub fn stop_timer(self) -> &'static str {
        self.pick("停止", "Stop")
    }
    pub fn preset_name_placeholder(self) -> &'static str {
        self.pick("预设名称", "Preset name")
    }
    pub fn preset_payload_placeholder(self) -> &'static str {
        self.pick("发送内容 / HEX", "Payload / HEX")
    }
    pub fn empty_presets(self) -> &'static str {
        self.pick(
            "暂无快捷指令 — 点击右上角「新建」或在下方输入框按 ⌘B/Ctrl+B 添加",
            "No presets yet — click New or press Cmd/Ctrl+B in the input box",
        )
    }
    pub fn done(self) -> &'static str {
        self.pick("完成", "Done")
    }

    // Tooltips, Commercial UX, Status Bar, Presets Pro, Tabs & Settings General
    pub fn tip_refresh_ports(self) -> &'static str {
        self.pick("刷新串口列表", "Refresh serial ports")
    }
    pub fn tip_settings(self) -> &'static str {
        self.pick("打开设置", "Open Settings")
    }
    pub fn tip_toggle_theme(self) -> &'static str {
        self.pick("切换亮色 / 暗色主题", "Toggle Light / Dark theme")
    }
    pub fn tip_toggle_lang(self) -> &'static str {
        self.pick("切换界面语言 (中/EN)", "Switch language (EN/中文)")
    }
    pub fn tip_toggle_left_panel(self) -> &'static str {
        self.pick("折叠 / 展开左侧配置栏", "Toggle left config sidebar")
    }
    pub fn tip_toggle_right_panel(self) -> &'static str {
        self.pick("折叠 / 展开右侧快捷栏", "Toggle right quick-send sidebar")
    }
    pub fn tip_search(self) -> &'static str {
        self.pick("在日志中搜索关键词 / HEX", "Search in log / HEX")
    }
    pub fn tip_search_case(self) -> &'static str {
        self.pick("区分大小写", "Match Case")
    }
    pub fn tip_search_prev(self) -> &'static str {
        self.pick("上一个匹配 (Shift+Enter)", "Previous match (Shift+Enter)")
    }
    pub fn tip_search_next(self) -> &'static str {
        self.pick("下一个匹配 (Enter)", "Next match (Enter)")
    }
    pub fn tip_pause(self) -> &'static str {
        self.pick(
            "暂停 / 恢复接收显示（后台持续缓冲）",
            "Pause / resume display (buffers in background)",
        )
    }
    pub fn tip_copy_all(self) -> &'static str {
        self.pick("复制全部终端输出", "Copy all output to clipboard")
    }
    pub fn tip_save_menu(self) -> &'static str {
        self.pick(
            "导出日志或开关实时落盘记录",
            "Export log or toggle live disk recording",
        )
    }
    pub fn tip_clear_log(self) -> &'static str {
        self.pick("清空终端与缓冲区", "Clear terminal and log buffer")
    }
    pub fn tip_reset_counters(self) -> &'static str {
        self.pick("清零 RX / TX 字节统计", "Reset RX / TX byte counters")
    }
    pub fn tip_history(self) -> &'static str {
        self.pick(
            "发送历史记录（输入框按 ↑/↓ 快速翻阅）",
            "TX History (use ↑/↓ in composer)",
        )
    }
    pub fn tip_send_file(self) -> &'static str {
        self.pick("按分块流式发送本地文件", "Stream a local file in chunks")
    }
    pub fn tip_add_preset(self) -> &'static str {
        self.pick(
            "将当前发送内容保存到右侧快捷指令",
            "Save current payload to Quick Presets",
        )
    }
    pub fn tip_send_break(self) -> &'static str {
        self.pick("发送 50ms 串口 BREAK 信号", "Send 50ms UART BREAK signal")
    }
    pub fn tip_dtr(self) -> &'static str {
        self.pick(
            "点击切换 DTR (Data Terminal Ready) 电平",
            "Click to toggle DTR line level",
        )
    }
    pub fn tip_rts(self) -> &'static str {
        self.pick(
            "点击切换 RTS (Request to Send) 电平",
            "Click to toggle RTS line level",
        )
    }
    pub fn tip_new_tab(self) -> &'static str {
        self.pick(
            "新建独立串口会话标签页",
            "New independent serial session tab",
        )
    }
    pub fn tip_tab_rename(self) -> &'static str {
        self.pick(
            "双击重命名 · 中键关闭",
            "Double-click to rename · Middle-click to close",
        )
    }
    pub fn tip_load_to_composer(self) -> &'static str {
        self.pick("点击载入到下方输入框", "Click to load into composer")
    }
    pub fn tip_move_up(self) -> &'static str {
        self.pick("上移", "Move up")
    }
    pub fn tip_move_down(self) -> &'static str {
        self.pick("下移", "Move down")
    }
    pub fn tip_duplicate_preset(self) -> &'static str {
        self.pick("复制一份预设", "Duplicate preset")
    }
    pub fn tip_edit_preset(self) -> &'static str {
        self.pick("编辑预设", "Edit preset")
    }
    pub fn tip_delete_preset(self) -> &'static str {
        self.pick("删除预设", "Delete preset")
    }
    pub fn tip_preset_more(self) -> &'static str {
        self.pick(
            "导入 / 导出预设集或恢复默认",
            "Import / export presets or restore defaults",
        )
    }

    // Empty state & Jump to bottom
    pub fn empty_state_title(self) -> &'static str {
        self.pick("等待连接串口", "Ready to Connect")
    }
    pub fn short_connect(self) -> &'static str {
        self.pick("连接", "Connect")
    }
    pub fn short_search(self) -> &'static str {
        self.pick("搜索", "Search")
    }
    pub fn try_loopback(self) -> &'static str {
        self.pick("虚拟环回", "Loopback")
    }
    pub fn jump_to_bottom(self) -> &'static str {
        self.pick("回到底部", "Jump to Latest")
    }

    // Context menu additions
    pub fn copy_as_hex(self) -> &'static str {
        self.pick("复制为 HEX", "Copy as HEX")
    }
    pub fn send_to_composer(self) -> &'static str {
        self.pick("填入发送框", "Load to Composer")
    }
    pub fn find_selection(self) -> &'static str {
        self.pick("搜索选中内容", "Find Selection")
    }

    // Presets Pro & Undo
    pub fn preset_search_placeholder(self) -> &'static str {
        self.pick("筛选快捷指令...", "Filter presets...")
    }
    pub fn import_presets(self) -> &'static str {
        self.pick("导入预设集 (.json)...", "Import Presets (.json)...")
    }
    pub fn export_presets(self) -> &'static str {
        self.pick("导出预设集 (.json)...", "Export Presets (.json)...")
    }
    pub fn restore_default_presets(self) -> &'static str {
        self.pick("恢复默认预设", "Restore Default Presets")
    }
    pub fn undo(self) -> &'static str {
        self.pick("撤销", "Undo")
    }
    pub fn preset_deleted(self) -> &'static str {
        self.pick("已删除预设", "Deleted preset")
    }
    pub fn preset_restored(self) -> &'static str {
        self.pick("已恢复预设", "Preset restored")
    }

    // Settings General & Behavior
    pub fn settings_tab_general(self) -> &'static str {
        self.pick("行为与传输", "General")
    }
    pub fn clear_after_send_label(self) -> &'static str {
        self.pick("发送后清空输入框", "Clear composer after send")
    }
    pub fn clear_after_send_desc(self) -> &'static str {
        self.pick(
            "每次手动发送成功后自动清空底部输入框",
            "Automatically clear manual input after sending",
        )
    }
    pub fn file_chunk_size_label(self) -> &'static str {
        self.pick("文件发送分块大小", "File Stream Chunk Size")
    }
    pub fn file_chunk_delay_label(self) -> &'static str {
        self.pick("文件分块间隔延迟", "File Chunk Delay")
    }
    pub fn reset_layout_label(self) -> &'static str {
        self.pick("工作区布局", "Workspace Layout")
    }
    pub fn reset_layout_btn(self) -> &'static str {
        self.pick("重置侧边栏与列宽", "Reset Panels & Widths")
    }
    pub fn shortcut_conflict(self) -> &'static str {
        self.pick("快捷键冲突", "Conflict")
    }

    // Localized runtime status messages
    pub fn status_copied(self) -> &'static str {
        self.pick("已复制到剪贴板", "Copied to clipboard")
    }
    pub fn status_copied_selection(self) -> &'static str {
        self.pick("已复制选中内容", "Copied selection")
    }
    pub fn status_copied_hex(self) -> &'static str {
        self.pick("已复制 HEX 数据", "Copied HEX")
    }
    pub fn status_empty_payload(self) -> &'static str {
        self.pick("发送内容为空", "Empty payload")
    }
    pub fn status_port_closed(self) -> &'static str {
        self.pick("请先打开串口", "Open port first")
    }
    pub fn status_log_empty(self) -> &'static str {
        self.pick("暂无日志内容", "Log is empty")
    }
    pub fn status_timer_stopped(self) -> &'static str {
        self.pick("定时发送已停止", "Timer stopped")
    }
    pub fn status_loaded_composer(self) -> &'static str {
        self.pick("已载入到输入框", "Loaded into composer")
    }
    pub fn section_connection(self) -> &'static str {
        self.pick("连接参数", "Connection")
    }
}
