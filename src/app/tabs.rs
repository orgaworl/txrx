//! Multi-tab workbench hosting multiple independent [`SerialWorkspace`] sessions.

use super::{CloseTab, ConnectionState, NewTab, SerialWorkspace, SettingsTab, ToggleLiveLog};
use crate::cli::CliOptions;
use crate::config::{WorkMode, WorkspaceConfig};
use crate::protocol::DisplayMode;
use crate::theme::SerialPalette;
use crate::updater::UpdateStatus;
use gpui::{
    App, Context, Entity, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, Styled, Subscription, Window, div, prelude::*, px, rems,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{Icon, IconName, Sizable, h_flex, v_flex};

/// Top-level multi-tab container allowing concurrent connections to multiple serial ports.
pub struct TabWorkbench {
    pub tabs: Vec<Entity<SerialWorkspace>>,
    pub active_idx: usize,
    spawn_tickers: bool,
    persist_enabled: bool,
    _subscriptions: Vec<Subscription>,
}

impl TabWorkbench {
    /// Creates a new multi-tab workbench with a single initial session configured from disk + CLI.
    pub fn new(cli: &CliOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut cfg = WorkspaceConfig::load();
        let auto_connect = cli.port.is_some();
        if let Some(ref port) = cli.port {
            cfg.serial.port_name = port.clone();
        }
        if let Some(baud) = cli.baud {
            cfg.serial.baud_rate = baud;
        }
        if cli.hex_mode {
            cfg.display_mode = DisplayMode::Hex;
        }
        if cli.framed_mode {
            cfg.work_mode = WorkMode::Direct;
        }

        let initial = cx.new(|cx| SerialWorkspace::with_options(cfg, true, true, window, cx));
        if let Some(ref log_path) = cli.log_path {
            initial.update(cx, |ws, cx| ws.start_live_log(log_path, cx));
        }
        if auto_connect {
            initial.update(cx, |ws, cx| ws.connect_port(cx));
        }

        let mut bench = Self {
            tabs: vec![initial],
            active_idx: 0,
            spawn_tickers: true,
            persist_enabled: true,
            _subscriptions: Vec::new(),
        };
        bench.resubscribe_tabs(cx);
        bench
    }

    /// Creates a deterministic test workbench from an explicit config without disk persistence.
    pub fn with_config(
        config: WorkspaceConfig,
        spawn_tickers: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial =
            cx.new(|cx| SerialWorkspace::with_options(config, spawn_tickers, false, window, cx));
        let mut bench = Self {
            tabs: vec![initial],
            active_idx: 0,
            spawn_tickers,
            persist_enabled: false,
            _subscriptions: Vec::new(),
        };
        bench.resubscribe_tabs(cx);
        bench
    }

    /// Returns the currently active [`SerialWorkspace`] tab.
    pub fn active_workspace(&self) -> Entity<SerialWorkspace> {
        self.tabs[self.active_idx.min(self.tabs.len().saturating_sub(1))].clone()
    }

    /// Spawns a new independent serial tab inheriting current UI appearance & presets.
    pub fn add_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.active_workspace();
        let mut cfg = active.read(cx).config.clone();
        // If another hardware port is available that isn't already open in an existing tab, pick it.
        let used_ports: Vec<String> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let ws = tab.read(cx);
                ws.connection
                    .is_open()
                    .then(|| ws.config.serial.port_name.clone())
            })
            .collect();
        if used_ports.contains(&cfg.serial.port_name)
            && let Some(alt) = active
                .read(cx)
                .ports
                .iter()
                .find(|p| !used_ports.contains(&p.name))
        {
            cfg.serial.port_name = alt.name.clone();
        }

        let spawn_tickers = self.spawn_tickers;
        let persist_enabled = self.persist_enabled;
        let new_tab = cx.new(|cx| {
            SerialWorkspace::with_options(cfg, spawn_tickers, persist_enabled, window, cx)
        });
        self.tabs.push(new_tab);
        self.active_idx = self.tabs.len() - 1;
        self.resubscribe_tabs(cx);
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Switches to tab `idx` without disrupting background sessions.
    pub fn select_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx < self.tabs.len() && idx != self.active_idx {
            self.active_idx = idx;
            self.focus_active_tab(window, cx);
            cx.notify();
        }
    }

    /// Closes tab `idx` (disconnecting its serial port cleanly) if more than one tab exists.
    pub fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(idx);
        removed.update(cx, |ws, cx| {
            ws.stop_live_log(cx);
            ws.disconnect_port(cx);
        });
        if self.active_idx >= self.tabs.len() {
            self.active_idx = self.tabs.len() - 1;
        } else if idx < self.active_idx {
            self.active_idx -= 1;
        }
        self.resubscribe_tabs(cx);
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    fn focus_active_tab(&self, window: &mut Window, cx: &App) {
        let ws = self.active_workspace();
        let handle = if ws.read(cx).config.work_mode == WorkMode::Terminal {
            ws.read(cx).terminal_capture.focus_handle(cx)
        } else {
            ws.read(cx).tx_input.focus_handle(cx)
        };
        window.focus(&handle);
    }

    fn resubscribe_tabs(&mut self, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        for tab in &self.tabs {
            self._subscriptions
                .push(cx.observe(tab, |_, _, cx| cx.notify()));
        }
    }

    fn short_port_label(port: &str) -> &str {
        port.strip_prefix("/dev/cu.")
            .or_else(|| port.strip_prefix("/dev/tty."))
            .or_else(|| port.strip_prefix("/dev/"))
            .or_else(|| port.strip_prefix("loopback://"))
            .unwrap_or(port)
    }
}

impl Render for TabWorkbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active_workspace();
        let (palette, theme_mode, lang, font_size, ui_scale_pct) = {
            let ws = active.read(cx);
            (
                ws.config.palette,
                ws.config.theme,
                ws.config.lang,
                ws.config.terminal_font_size,
                ws.config.ui_scale_percent,
            )
        };

        // Keep global appearance/language/font/scale preferences synchronized across all open tabs.
        for (i, tab) in self.tabs.iter().enumerate() {
            if i != self.active_idx {
                let needs_sync = {
                    let ws = tab.read(cx);
                    ws.config.palette != palette
                        || ws.config.theme != theme_mode
                        || ws.config.lang != lang
                        || ws.config.terminal_font_size != font_size
                        || ws.config.ui_scale_percent != ui_scale_pct
                };
                if needs_sync {
                    tab.update(cx, |ws, _| {
                        ws.config.palette = palette;
                        ws.config.theme = theme_mode;
                        ws.config.lang = lang;
                        ws.config.terminal_font_size = font_size;
                        ws.config.ui_scale_percent = ui_scale_pct;
                    });
                }
            }
        }

        let p = SerialPalette::from_cx(cx, palette);
        let tab_count = self.tabs.len();

        let mut tab_strip = h_flex()
            .id("workbench-tab-bar")
            .debug_selector(|| "workbench-tab-bar".to_string())
            .w_full()
            .h(rems(1.75))
            .px_2()
            .gap_1()
            .items_center()
            .bg(p.bg_header)
            .border_b_1()
            .border_color(p.border)
            .overflow_x_hidden();

        for (idx, tab) in self.tabs.iter().enumerate() {
            let is_active = idx == self.active_idx;
            let (conn, port_name, baud_rate, is_recording) = {
                let ws = tab.read(cx);
                (
                    ws.connection.clone(),
                    ws.config.serial.port_name.clone(),
                    ws.config.serial.baud_rate,
                    ws.is_live_logging(),
                )
            };
            let dot_color = match conn {
                ConnectionState::Connected => p.success,
                ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => p.warning,
                ConnectionState::Disconnected => p.text_muted.opacity(0.45),
            };
            let short_name = Self::short_port_label(&port_name);
            let title = format!("{short_name} · {baud_rate}");

            tab_strip = tab_strip.child(
                h_flex()
                    .id(("workbench-tab", idx))
                    .debug_selector(move || format!("tab-session-{idx}"))
                    .h(rems(1.375))
                    .px_2()
                    .gap_1p5()
                    .items_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if is_active {
                        p.border
                    } else {
                        gpui::transparent_black()
                    })
                    .bg(if is_active { p.bg_app } else { p.bg_header })
                    .hover(|s| s.bg(if is_active { p.bg_app } else { p.bg_hover }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.select_tab(idx, window, cx);
                        }),
                    )
                    .child(div().size(px(6.)).rounded(px(3.)).bg(dot_color))
                    .child(
                        div()
                            .max_w(rems(10.5))
                            .truncate()
                            .text_size(rems(0.7))
                            .font_weight(if is_active {
                                gpui::FontWeight::MEDIUM
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(if is_active {
                                p.text_primary
                            } else {
                                p.text_secondary
                            })
                            .child(title),
                    )
                    .when(is_recording, |el| {
                        el.child(div().size(px(5.)).rounded(px(3.)).bg(p.danger))
                    })
                    .when(tab_count > 1, |el| {
                        el.child(
                            div()
                                .id(("tab-close-btn", idx))
                                .debug_selector(move || format!("btn-close-tab-{idx}"))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(14.))
                                .rounded(px(3.))
                                .hover(|s| s.bg(p.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_tab(idx, window, cx);
                                    }),
                                )
                                .child(
                                    Icon::new(IconName::Close)
                                        .size(px(10.))
                                        .text_color(p.text_muted),
                                ),
                        )
                    }),
            );
        }

        tab_strip = tab_strip.child(
            Button::new("btn-new-tab")
                .debug_selector(|| "btn-new-tab".to_string())
                .xsmall()
                .compact()
                .ghost()
                .icon(IconName::Plus)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.add_tab(window, cx);
                })),
        );

        let update_pill = match &active.read(cx).update_status {
            UpdateStatus::Available(info) => Some((format!("↑ {}", info.tag_name), p.primary)),
            UpdateStatus::ReadyToRestart { tag, .. } => Some((format!("↻ {tag}"), p.success)),
            _ => None,
        };
        if let Some((badge_text, badge_color)) = update_pill {
            tab_strip = tab_strip.child(div().flex_1()).child(
                div()
                    .id("btn-tab-update-badge")
                    .debug_selector(|| "btn-tab-update-badge".to_string())
                    .px_2()
                    .py_0p5()
                    .rounded(px(10.))
                    .bg(badge_color.opacity(0.14))
                    .border_1()
                    .border_color(badge_color.opacity(0.35))
                    .text_size(rems(0.66))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(badge_color)
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            let ws = this.active_workspace();
                            ws.update(cx, |w, cx| {
                                w.show_settings = true;
                                w.settings_tab = SettingsTab::About;
                                w.recording_shortcut = None;
                                cx.notify();
                            });
                        }),
                    )
                    .child(badge_text),
            );
        }

        v_flex()
            .size_full()
            .bg(p.bg_app)
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.add_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                let idx = this.active_idx;
                this.close_tab(idx, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLiveLog, _, cx| {
                let ws = this.active_workspace();
                ws.update(cx, |w, cx| w.prompt_toggle_live_log(cx));
            }))
            .child(tab_strip)
            .child(v_flex().flex_1().min_h_0().w_full().child(active))
    }
}
