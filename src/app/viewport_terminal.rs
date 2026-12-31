//! Center Column header, keyword search bar, interactive TTY / HEX / Split viewport, mouse selection, and context menu.

use super::{
    ClearTerminal, FocusFilterInput, HScrollDrag, SelectionPane, SerialWorkspace, TERM_PAD_X,
    TERM_PAD_Y, TermPos, TerminalContextMenu, TerminalSelection, ToggleLeftPanel, ToggleRightPanel,
    VScrollDrag, format_keystroke_display,
};
use crate::config::WorkMode;
use crate::protocol::DisplayMode;
use crate::serial::VIRTUAL_LOOPBACK_PORT;
use crate::terminal::{ByteOrigin, TerminalMatch};
use crate::theme::{SerialPalette, platform_mono_font};
use gpui::{
    ClipboardItem, Context, Corner, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, Pixels, ScrollDelta, ScrollWheelEvent, Styled,
    Window, canvas, div, prelude::*, px, rems,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::Input;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::{Disableable, Icon, IconName, Sizable, h_flex, v_flex};

impl SerialWorkspace {
    pub(super) fn render_center_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let t = self.i18n();
        let ws = cx.entity().downgrade();
        let is_terminal = self.config.work_mode == WorkMode::Terminal;
        let show_left = self.config.show_left_panel;
        let show_right = self.config.show_right_panel;
        let view_badge = match (is_terminal, self.config.display_mode) {
            (true, DisplayMode::Ascii) => "TTY".to_string(),
            (true, DisplayMode::Hex) => "HEX".to_string(),
            (true, DisplayMode::Mixed) => "TTY | HEX".to_string(),
            (false, DisplayMode::Ascii) => format!("{} · {}", t.mode_direct(), t.view_text()),
            (false, DisplayMode::Hex) => format!("{} · HEX", t.mode_direct()),
            (false, DisplayMode::Mixed) => format!("{} · {}", t.mode_direct(), t.view_mix()),
        };
        let is_rec = self.is_live_logging();
        let rec_bytes = self.live_log_bytes();
        let rec_size_str = if rec_bytes >= 1024 * 1024 {
            format!("{:.1} MiB", rec_bytes as f64 / 1_048_576.0)
        } else if rec_bytes >= 1024 {
            format!("{:.1} KiB", rec_bytes as f64 / 1024.0)
        } else {
            format!("{rec_bytes} B")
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
            // 1. Focused Center Viewport Toolbar (32px): Sidebar toggles, View indicator, Search, Pause, Copy, Save, Clear
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .h(rems(2.0))
                    .bg(p.bg_header)
                    .border_b_1()
                    .border_color(p.border)
                    .text_size(rems(0.68))
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .min_w_0()
                            .child(
                                Button::new("btn-toggle-left-panel")
                                    .debug_selector(|| "btn-toggle-left-panel".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(if show_left {
                                        IconName::PanelLeftClose
                                    } else {
                                        IconName::PanelLeftOpen
                                    })
                                    .tooltip_with_action(
                                        t.tip_toggle_left_panel(),
                                        &ToggleLeftPanel,
                                        Some("SerialWorkspace"),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_left_panel(cx);
                                    })),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.))
                                    .bg(p.bg_panel)
                                    .border_1()
                                    .border_color(p.border)
                                    .font_family(platform_mono_font())
                                    .text_size(rems(0.64))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(p.text_secondary)
                                    .whitespace_nowrap()
                                    .child(view_badge),
                            )
                            .when(is_rec, |el| {
                                el.child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.))
                                        .bg(p.danger.opacity(0.12))
                                        .border_1()
                                        .border_color(p.danger.opacity(0.35))
                                        .font_family(platform_mono_font())
                                        .text_size(rems(0.62))
                                        .text_color(p.danger)
                                        .whitespace_nowrap()
                                        .child(div().size(px(5.)).rounded(px(2.5)).bg(p.danger))
                                        .child(format!("REC · {rec_size_str}")),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .when(!is_terminal, |el| {
                                el.child(
                                    div().w(rems(6.2)).child(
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
                                    .tooltip_with_action(
                                        t.tip_search(),
                                        &FocusFilterInput,
                                        Some("SerialWorkspace"),
                                    )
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
                                    .tooltip(t.tip_pause())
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
                                    .tooltip(t.tip_copy_all())
                                    .label(t.copy())
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_all_logs(cx))),
                            )
                            .child({
                                let save_btn = Button::new("btn-save-menu")
                                    .debug_selector(|| "btn-save-menu".to_string())
                                    .xsmall()
                                    .compact()
                                    .icon(IconName::File)
                                    .tooltip(t.tip_save_menu())
                                    .label(if is_rec { "REC" } else { t.save() });
                                let save_btn = if is_rec {
                                    save_btn.danger()
                                } else {
                                    save_btn.outline()
                                };
                                div().relative().child(save_btn.dropdown_menu_with_anchor(
                                    Corner::TopRight,
                                    {
                                        let save_txt = t.save_text_log().to_string();
                                        let save_bin = t.save_raw_bin().to_string();
                                        let live_label = if is_rec {
                                            format!("{} ({rec_size_str})", t.stop_live_log())
                                        } else {
                                            t.start_live_log().to_string()
                                        };
                                        move |menu, _, _| {
                                            let ws_txt = ws.clone();
                                            let ws_bin = ws.clone();
                                            let ws_live = ws.clone();
                                            menu.min_w(px(196.))
                                                .item(
                                                    PopupMenuItem::new(save_txt.clone()).on_click(
                                                        move |_, _, app| {
                                                            let _ =
                                                                ws_txt.update(app, |this, cx| {
                                                                    this.prompt_save_log(false, cx);
                                                                });
                                                        },
                                                    ),
                                                )
                                                .item(
                                                    PopupMenuItem::new(save_bin.clone()).on_click(
                                                        move |_, _, app| {
                                                            let _ =
                                                                ws_bin.update(app, |this, cx| {
                                                                    this.prompt_save_log(true, cx);
                                                                });
                                                        },
                                                    ),
                                                )
                                                .separator()
                                                .item(
                                                    PopupMenuItem::new(live_label.clone())
                                                        .on_click(move |_, _, app| {
                                                            let _ =
                                                                ws_live.update(app, |this, cx| {
                                                                    this.prompt_toggle_live_log(cx);
                                                                });
                                                        }),
                                                )
                                        }
                                    },
                                ))
                            })
                            .child(
                                Button::new("btn-clear-log")
                                    .debug_selector(|| "btn-clear-log".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(IconName::Delete)
                                    .tooltip_with_action(
                                        t.tip_clear_log(),
                                        &ClearTerminal,
                                        Some("SerialWorkspace"),
                                    )
                                    .label(t.clear())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.clear_terminal(cx)),
                                    ),
                            )
                            .child(
                                Button::new("btn-toggle-right-panel")
                                    .debug_selector(|| "btn-toggle-right-panel".to_string())
                                    .xsmall()
                                    .compact()
                                    .ghost()
                                    .icon(if show_right {
                                        IconName::PanelRightClose
                                    } else {
                                        IconName::PanelRightOpen
                                    })
                                    .tooltip_with_action(
                                        t.tip_toggle_right_panel(),
                                        &ToggleRightPanel,
                                        Some("SerialWorkspace"),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_right_panel(cx);
                                    })),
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

    pub(super) fn render_search_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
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
            .h(rems(2.0))
            .px_2p5()
            .gap_1p5()
            .items_center()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .max_w(rems(18.))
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
                            .flex_1()
                            .w_full()
                            .xsmall()
                            .cleanable(true)
                            .prefix(
                                Icon::new(IconName::Search)
                                    .xsmall()
                                    .text_color(p.text_muted),
                            ),
                    ),
            )
            .child(
                Button::new("btn-search-case")
                    .debug_selector(|| "btn-search-case".to_string())
                    .xsmall()
                    .compact()
                    .when(self.search_case_sensitive, |b| b.custom(soft))
                    .when(!self.search_case_sensitive, |b| b.outline())
                    .icon(IconName::CaseSensitive)
                    .tooltip(t.tip_search_case())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_case_sensitive = !this.search_case_sensitive;
                        this.search_cursor = 0;
                        this.recompute_search_matches();
                        if this.search_match_count() > 0 {
                            this.scroll_to_active_search_match();
                        }
                        cx.notify();
                    })),
            )
            .when(!badge.is_empty(), |el| {
                el.child(
                    div()
                        .font_family(platform_mono_font())
                        .text_size(rems(0.68))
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
                    .tooltip(t.tip_search_prev())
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
                    .tooltip(t.tip_search_next())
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

    pub(super) fn render_main_viewport(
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

    pub(super) fn render_interactive_terminal_viewport(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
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
            let kb = &self.config.keybindings;
            let k_conn = format_keystroke_display(&kb.toggle_connection);
            let k_find = format_keystroke_display(&kb.find_in_log);
            let k_clear = format_keystroke_display(&kb.clear_terminal);
            let k_set = format_keystroke_display(&kb.open_settings);
            let hint_chip = |key: String, label: &'static str| {
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(3.))
                            .bg(p.bg_panel)
                            .border_1()
                            .border_color(p.border)
                            .font_family(platform_mono_font())
                            .text_size(rems(0.62))
                            .text_color(p.text_primary)
                            .child(key),
                    )
                    .child(
                        div()
                            .text_size(rems(0.64))
                            .text_color(p.text_muted)
                            .child(label),
                    )
            };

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
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.focus_terminal(window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(self.terminal_capture.clone())
                .child(
                    v_flex()
                        .max_w(rems(26.))
                        .p_4()
                        .gap_3()
                        .items_center()
                        .rounded(px(8.))
                        .bg(p.bg_panel.opacity(0.65))
                        .border_1()
                        .border_color(p.border.opacity(0.75))
                        .child(
                            Icon::new(IconName::SquareTerminal)
                                .size(rems(1.6))
                                .text_color(p.primary),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(p.text_primary)
                                        .child(t.empty_state_title()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_center()
                                        .text_color(p.text_muted)
                                        .child(header_hint),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Button::new("btn-empty-open")
                                        .debug_selector(|| "btn-empty-open".to_string())
                                        .xsmall()
                                        .primary()
                                        .label(t.open())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.connect_port(cx);
                                        })),
                                )
                                .child(
                                    Button::new("btn-empty-loopback")
                                        .debug_selector(|| "btn-empty-loopback".to_string())
                                        .xsmall()
                                        .outline()
                                        .label(t.try_loopback())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.set_port_name(VIRTUAL_LOOPBACK_PORT, window, cx);
                                            this.connect_port(cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .justify_center()
                                .gap_2p5()
                                .pt_1()
                                .border_t_1()
                                .border_color(p.border.opacity(0.6))
                                .child(hint_chip(k_conn, t.short_connect()))
                                .child(hint_chip(k_find, t.short_search()))
                                .child(hint_chip(k_clear, t.clear()))
                                .child(hint_chip(k_set, t.settings_title())),
                        ),
                );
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

        let total_vrows = self.total_terminal_visual_rows().max(1);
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
                    total_vrows,
                    show_cursor,
                    max_tty_h,
                    0.0,
                    p,
                    cx,
                );
                let right_hex = self.render_terminal_text_pane(
                    SelectionPane::Hex,
                    total_vrows,
                    false,
                    max_hex_h,
                    max_v,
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
                                                .h(rems(1.4))
                                                .px_2p5()
                                                .items_center()
                                                .bg(p.bg_header)
                                                .border_b_1()
                                                .border_color(p.border)
                                                .text_size(rems(0.64))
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
                                                .h(rems(1.4))
                                                .px_2p5()
                                                .items_center()
                                                .bg(p.bg_header)
                                                .border_b_1()
                                                .border_color(p.border)
                                                .text_size(rems(0.64))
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
                .render_terminal_text_pane(
                    SelectionPane::Hex,
                    total_vrows,
                    false,
                    max_hex_h,
                    max_v,
                    p,
                    cx,
                )
                .into_any_element(),
            DisplayMode::Ascii => self
                .render_terminal_text_pane(
                    SelectionPane::Tty,
                    total_vrows,
                    show_cursor,
                    max_tty_h,
                    max_v,
                    p,
                    cx,
                )
                .into_any_element(),
        };

        let show_jump_bottom = !self.term_stick_to_bottom && max_v > 4.0;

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
            .when(show_jump_bottom, |el| {
                el.child(
                    div()
                        .absolute()
                        .right_4()
                        .bottom(if self.connection.is_open() {
                            rems(2.1)
                        } else {
                            rems(0.6)
                        })
                        .child(
                            Button::new("btn-jump-bottom")
                                .debug_selector(|| "btn-jump-bottom".to_string())
                                .xsmall()
                                .compact()
                                .primary()
                                .icon(IconName::ArrowDown)
                                .label(t.jump_to_bottom())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.jump_terminal_to_bottom(cx);
                                })),
                        ),
                )
            })
            .when(self.connection.is_open(), |el| {
                el.child(
                    div()
                        .absolute()
                        .right_4()
                        .bottom_2()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.))
                        .bg(if term_focused {
                            p.primary.opacity(0.12)
                        } else {
                            p.bg_panel
                        })
                        .text_size(rems(0.62))
                        .text_color(if term_focused {
                            p.primary
                        } else {
                            p.text_muted
                        })
                        .child(header_hint),
                )
            })
    }

    /// Renders a clipped, mouse-selectable terminal text pane with optional automatic word wrap
    /// (or horizontal scrolling when word wrap is off), used for full-width TTY mode as well as
    /// synchronized Left TTY and Right HEX split panes.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_terminal_text_pane(
        &mut self,
        pane: SelectionPane,
        total_vrows: usize,
        show_cursor: bool,
        max_hscroll: f32,
        max_vscroll: f32,
        p: SerialPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bounds_slot = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.clone(),
            SelectionPane::Hex => self.hex_pane_bounds.clone(),
        };
        let word_wrap = self.config.word_wrap;
        let hscroll_px = if word_wrap {
            0.0
        } else {
            match pane {
                SelectionPane::Tty => self.term_tty_hscroll_px,
                SelectionPane::Hex => self.term_hex_hscroll_px,
            }
        };
        let vscroll_px = self.term_vscroll_px;
        let view_h = f32::from(bounds_slot.get().size.height).max(280.0);
        let view_w = f32::from(bounds_slot.get().size.width).max(160.0);

        let font_sz = self.term_font_size_px();
        let row_h = self.term_row_height_px();
        let first_vrow = ((vscroll_px / row_h).floor() as usize).min(total_vrows - 1);
        let visible_rows = (view_h / row_h).ceil() as usize + 2;
        let end_vrow = (first_vrow + visible_rows).min(total_vrows);
        let sub_offset_y = -(vscroll_px - first_vrow as f32 * row_h);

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
        let line_count = self.terminal_screen.total_lines(true).max(1);
        let (mut cur_line, mut cur_sub) = self.visual_row_to_logical(first_vrow);

        // Cache per-logical-line materialization across wrapped sub-rows of the same line
        struct CachedLogicalLine {
            ix: usize,
            span: usize,
            line: String,
            chars: Vec<char>,
            origins: Vec<ByteOrigin>,
            ranges: Vec<(usize, usize)>,
            uniform_origin: Option<ByteOrigin>,
            row_has_sel: bool,
            row_has_hits: bool,
            hit_start: usize,
            hit_end: usize,
        }
        let mut cached: Option<CachedLogicalLine> = None;

        for vrow in first_vrow..end_vrow {
            if cur_line >= line_count {
                break;
            }
            if cached.as_ref().is_none_or(|c| c.ix != cur_line) {
                let ix = cur_line;
                let span = self.visual_row_span_for_line(ix);
                let line = match pane {
                    SelectionPane::Tty => self.terminal_screen.line_at(ix, show_cursor),
                    SelectionPane::Hex => self.terminal_screen.hex_line_at(ix),
                };
                let ranges = self.wrapped_char_ranges_for_line(pane, &line);
                let row_has_sel = sel_range.is_some_and(|(s, e)| ix >= s.row && ix <= e.row);
                let (hit_start, hit_end) =
                    if self.show_search_bar && !self.search_matches.is_empty() {
                        let s = self.search_matches.partition_point(|m| m.row < ix);
                        let e = self.search_matches[s..].partition_point(|m| m.row == ix) + s;
                        (s, e)
                    } else {
                        (0, 0)
                    };
                let row_has_hits = self.search_matches[hit_start..hit_end]
                    .iter()
                    .any(|m| m.in_hex == in_hex);
                let uniform_origin = if colorize {
                    self.terminal_screen
                        .uniform_origin_at(ix, show_cursor, in_hex)
                } else {
                    None
                };
                let need_chars = word_wrap
                    || row_has_sel
                    || row_has_hits
                    || (colorize && uniform_origin.is_none());
                let chars = if need_chars {
                    line.chars().collect()
                } else {
                    Vec::new()
                };
                let origins =
                    if colorize && (row_has_sel || row_has_hits || uniform_origin.is_none()) {
                        match pane {
                            SelectionPane::Tty => {
                                self.terminal_screen.tty_char_origins(ix, show_cursor)
                            }
                            SelectionPane::Hex => self.terminal_screen.hex_char_origins(ix),
                        }
                    } else {
                        Vec::new()
                    };
                cached = Some(CachedLogicalLine {
                    ix,
                    span,
                    line,
                    chars,
                    origins,
                    ranges,
                    uniform_origin,
                    row_has_sel,
                    row_has_hits,
                    hit_start,
                    hit_end,
                });
            }

            let c = cached.as_ref().expect("logical line cached");
            let ix = c.ix;
            let seg = c.ranges.get(cur_sub).copied();

            let row_content = if let Some((seg_lo, seg_hi)) = seg {
                if !c.row_has_sel && !c.row_has_hits && (!colorize || c.uniform_origin.is_some()) {
                    let fg = match c.uniform_origin {
                        Some(ByteOrigin::Rx) => p.rx,
                        Some(ByteOrigin::Tx) => p.tx,
                        None => text_color,
                    };
                    let seg_text = if !word_wrap || (seg_lo == 0 && seg_hi >= c.chars.len()) {
                        c.line.clone()
                    } else {
                        c.chars[seg_lo..seg_hi.min(c.chars.len())].iter().collect()
                    };
                    div()
                        .whitespace_nowrap()
                        .ml(px(-hscroll_px))
                        .text_color(fg)
                        .child(seg_text)
                        .into_any_element()
                } else {
                    let row_hits_slice: &[TerminalMatch] =
                        &self.search_matches[c.hit_start..c.hit_end];
                    let char_len = c.chars.len();
                    let (sel_lo, sel_hi) = if let Some((s_pos, e_pos)) = sel_range
                        && ix >= s_pos.row
                        && ix <= e_pos.row
                    {
                        let lo = if ix == s_pos.row {
                            s_pos.col.min(char_len)
                        } else {
                            0
                        };
                        let hi = if ix == e_pos.row {
                            e_pos.col.min(char_len)
                        } else {
                            char_len
                        };
                        (lo, hi)
                    } else {
                        (0, 0)
                    };

                    // Coalesce consecutive characters in [seg_lo..seg_hi] sharing identical (fg, bg)
                    let hi_clamped = seg_hi.min(char_len);
                    let mut spans: Vec<(String, gpui::Hsla, Option<gpui::Hsla>)> = Vec::new();
                    for ci in seg_lo..hi_clamped {
                        let ch = c.chars[ci];
                        let fg = if colorize {
                            match c.origins.get(ci).copied().unwrap_or(ByteOrigin::Rx) {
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
                        } else if row_hits_slice
                            .iter()
                            .any(|m| m.in_hex == in_hex && ci >= m.col_start && ci < m.col_end)
                        {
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
                }
            } else {
                // Split-mode vertical alignment padding row when sibling pane wrapped further
                div().into_any_element()
            };

            rows_col = rows_col.child(
                div()
                    .id((
                        if pane == SelectionPane::Tty {
                            "tty-line"
                        } else {
                            "hex-line"
                        },
                        vrow,
                    ))
                    .w_full()
                    .h(px(row_h))
                    .px(px(TERM_PAD_X))
                    .flex()
                    .items_center()
                    .font_family(platform_mono_font())
                    .text_size(px(font_sz))
                    .text_color(text_color)
                    .overflow_hidden()
                    .child(row_content),
            );

            let line_span = c.span;
            cur_sub += 1;
            if cur_sub >= line_span {
                cur_line += 1;
                cur_sub = 0;
            }
        }

        let pane_id = match pane {
            SelectionPane::Tty => "term-pane-tty",
            SelectionPane::Hex => "term-pane-hex",
        };
        let bounds_for_canvas = bounds_slot;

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

        // Sleek draggable vertical scrollbar on the right edge when buffer overflows vertically
        let vbar = if max_vscroll > 1.0 {
            let track_h = (view_h - 12.0).max(40.0);
            let total_h = view_h + max_vscroll;
            let thumb_h = ((view_h / total_h) * track_h).clamp(26.0, track_h);
            let max_thumb_y = (track_h - thumb_h).max(1.0);
            let thumb_y = (vscroll_px / max_vscroll).clamp(0.0, 1.0) * max_thumb_y;

            Some(
                div()
                    .id((pane_id, 998usize))
                    .debug_selector(|| "term-vscrollbar".to_string())
                    .w(px(10.))
                    .h_full()
                    .py_1()
                    .flex()
                    .justify_center()
                    .bg(p.bg_app)
                    .border_l_1()
                    .border_color(p.border.opacity(0.45))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.term_vscroll_drag = Some(VScrollDrag {
                                start_mouse_y: f32::from(ev.position.y),
                                start_scroll_y: this.term_vscroll_px,
                                track_height: max_thumb_y,
                                max_scroll: max_vscroll,
                            });
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .relative()
                            .w(px(5.))
                            .h_full()
                            .rounded(px(3.))
                            .bg(p.border.opacity(0.35))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(thumb_y))
                                    .left_0()
                                    .w(px(5.))
                                    .h(px(thumb_h))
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
            // Left mouse down: focus terminal + start character-accurate drag / double-click word / triple-click line selection
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.term_context_menu = None;
                    this.focus_terminal(window, cx);
                    let pos = this.point_to_term_pos(pane, ev.position);
                    if ev.click_count >= 3 {
                        // Triple-click selects the entire logical line
                        let line = match pane {
                            SelectionPane::Tty => this.terminal_screen.line_at(pos.row, false),
                            SelectionPane::Hex => this.terminal_screen.hex_line_at(pos.row),
                        };
                        this.terminal_selection = Some(TerminalSelection {
                            pane,
                            anchor: TermPos {
                                row: pos.row,
                                col: 0,
                            },
                            focus: TermPos {
                                row: pos.row,
                                col: line.chars().count(),
                            },
                        });
                        this.terminal_selecting = false;
                    } else if ev.click_count == 2 {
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
                    ScrollDelta::Lines(pt) => (pt.x * 24.0, pt.y * row_h * 2.0),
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
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(rows_col),
                    )
                    .children(vbar),
            )
            .children(hbar)
    }

    /// Floating right-click context menu for Terminal Mode (Copy / Paste / Select All / Clear).
    pub(super) fn render_terminal_context_menu(
        &mut self,
        menu: TerminalContextMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let t = self.i18n();
        let has_selection = self.selected_terminal_text().is_some();
        let has_clipboard = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|s| !s.is_empty());
        let vp = window.viewport_size();
        let menu_w = px(176.0);
        let menu_h = px(if has_selection { 216.0 } else { 142.0 });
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
                                    this.set_status(this.i18n().status_copied_selection(), false);
                                    cx.notify();
                                } else if pane == SelectionPane::Hex {
                                    let hex = this.terminal_screen.export_all_hex();
                                    cx.write_to_clipboard(ClipboardItem::new_string(hex));
                                    this.set_status(this.i18n().status_copied_hex(), false);
                                    cx.notify();
                                } else {
                                    this.copy_all_logs(cx);
                                }
                            })),
                    )
                    .when(has_selection && pane == SelectionPane::Tty, |el| {
                        el.child(
                            Button::new("ctx-term-copy-hex")
                                .debug_selector(|| "ctx-term-copy-hex".to_string())
                                .xsmall()
                                .ghost()
                                .w_full()
                                .justify_start()
                                .icon(IconName::Copy)
                                .label(t.copy_as_hex())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.term_context_menu = None;
                                    this.copy_selection_as_hex(cx);
                                })),
                        )
                    })
                    .when(has_selection, |el| {
                        el.child(
                            Button::new("ctx-term-to-composer")
                                .debug_selector(|| "ctx-term-to-composer".to_string())
                                .xsmall()
                                .ghost()
                                .w_full()
                                .justify_start()
                                .icon(IconName::ArrowDown)
                                .label(t.send_to_composer())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.term_context_menu = None;
                                    this.send_selection_to_composer(window, cx);
                                })),
                        )
                        .child(
                            Button::new("ctx-term-find")
                                .debug_selector(|| "ctx-term-find".to_string())
                                .xsmall()
                                .ghost()
                                .w_full()
                                .justify_start()
                                .icon(IconName::Search)
                                .label(t.find_selection())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.term_context_menu = None;
                                    this.find_selected_text(window, cx);
                                })),
                        )
                    })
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
}
