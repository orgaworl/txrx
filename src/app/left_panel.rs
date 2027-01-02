//! Column 1 (Left): Serial parameters, encoding, hardware modem lines, and terminal/view options.

use super::{
    ConnectionState, OpenSettings, RefreshPortList, SerialWorkspace, ToggleLanguage,
    ToggleThemeMode,
};
use crate::config::{
    BAUD_RATE_PRESETS, DataBitsSetting, FlowControlSetting, ParitySetting, StopBitsSetting,
    WorkMode,
};
use crate::framing::FramingMode;
use crate::protocol::{CharEncoding, DisplayMode};
use crate::theme::{SerialPalette, platform_mono_font};
use crate::ui_widgets::signal_pill;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputGroup, InputGroupAddon, InputGroupAddonAlignment};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::*, px, rems,
};

impl SerialWorkspace {
    /// Column 1 (Left, `216px`): Serial Configuration, Encoding, Modem Pins, and Terminal/View Options.
    pub(super) fn render_left_config_column(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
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
                    .gap_1()
                    .px_2()
                    .h(rems(2.0))
                    .bg(p.bg_header)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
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
                                    .icon(IconName::RefreshCw)
                                    .tooltip_with_action(
                                        t.tip_refresh_ports(),
                                        &RefreshPortList,
                                        Some("SerialWorkspace"),
                                    )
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
                                    .tooltip_with_action(
                                        t.tip_settings(),
                                        &OpenSettings,
                                        Some("SerialWorkspace"),
                                    )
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
                                    .tooltip_with_action(
                                        t.tip_toggle_theme(),
                                        &ToggleThemeMode,
                                        Some("SerialWorkspace"),
                                    )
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
                                    .tooltip_with_action(
                                        t.tip_toggle_lang(),
                                        &ToggleLanguage,
                                        Some("SerialWorkspace"),
                                    )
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
                    .px_2p5()
                    .py_2()
                    .gap_1p5()
                    .text_xs()
                    // 1. Port Combo (Unified GPUI Kit InputGroup)
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().text_color(p.text_secondary).child(t.port_label()))
                            .child(
                                InputGroup::new("port-input-group")
                                    .xsmall()
                                    .bg(p.bg_app)
                                    .disabled(busy)
                                    .input(Input::new(&self.port_input))
                                    .addon(
                                        InputGroupAddon::new("port-dd-addon")
                                            .align(InputGroupAddonAlignment::InlineEnd)
                                            .child(
                                                div().relative().child(
                                                    Button::new("port-trigger")
                                                        .debug_selector(|| {
                                                            "port-trigger".to_string()
                                                        })
                                                        .xsmall()
                                                        .compact()
                                                        .ghost()
                                                        .icon(IconName::ChevronsUpDown)
                                                        .disabled(busy)
                                                        .dropdown_menu({
                                                            let ws = ws.clone();
                                                            move |mut menu, _, _| {
                                                                menu = menu
                                                                    .scrollable(true)
                                                                    .max_h(px(280.))
                                                                    .min_w(px(230.));
                                                                for entry in &ports_snapshot {
                                                                    let port_name =
                                                                        entry.name.clone();
                                                                    let checked =
                                                                        port_name == current_port;
                                                                    let label = if entry
                                                                        .subtitle
                                                                        .is_empty()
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
                            ),
                    )
                    // 2. Baud Rate Combo (Unified GPUI Kit InputGroup)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_1()
                            .child(div().text_color(p.text_secondary).child(t.baud_label()))
                            .child(
                                div().w(rems(8.2)).child(
                                    InputGroup::new("baud-input-group")
                                        .xsmall()
                                        .bg(p.bg_app)
                                        .disabled(busy)
                                        .invalid(self.baud_invalid)
                                        .input(Input::new(&self.baud_input))
                                        .addon(
                                            InputGroupAddon::new("baud-dd-addon")
                                                .align(InputGroupAddonAlignment::InlineEnd)
                                                .child(
                                                    div().relative().child(
                                                        Button::new("baud-trigger")
                                                            .debug_selector(|| {
                                                                "baud-trigger".to_string()
                                                            })
                                                            .xsmall()
                                                            .compact()
                                                            .ghost()
                                                            .icon(IconName::ChevronsUpDown)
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
                                                                            PopupMenuItem::new(
                                                                                format!(
                                                                                    "{rate} bps"
                                                                                ),
                                                                            )
                                                                            .checked(
                                                                                rate == current_baud,
                                                                            )
                                                                            .on_click(
                                                                                move |_,
                                                                                      window,
                                                                                      app| {
                                                                                    let _ = ws_item
                                                                                        .update(
                                                                                            app,
                                                                                            |this,
                                                                                             cx| {
                                                                                                this.set_baud_rate(
                                                                                                    rate,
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
                                TabBar::new("grp-data-bits")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(
                                        DataBitsSetting::ALL
                                            .iter()
                                            .position(|&db| db == ser.data_bits)
                                            .unwrap_or(3),
                                    )
                                    .children(DataBitsSetting::ALL.into_iter().map(|db| {
                                        Tab::new().label(db.label()).disabled(busy)
                                    }))
                                    .on_click(cx.listener(|this, &ix: &usize, _, cx| {
                                        if !this.connection.is_busy()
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
                                TabBar::new("grp-parity")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(
                                        ParitySetting::ALL
                                            .iter()
                                            .position(|&par| par == ser.parity)
                                            .unwrap_or(0),
                                    )
                                    .children(ParitySetting::ALL.into_iter().enumerate().map(
                                        |(ix, par)| {
                                            Tab::new()
                                                .debug_selector(move || format!("par-opt-{ix}"))
                                                .label(par.label())
                                                .disabled(busy)
                                        },
                                    ))
                                    .on_click(cx.listener(|this, &ix: &usize, _, cx| {
                                        if !this.connection.is_busy()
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
                                TabBar::new("grp-stop-bits")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(
                                        StopBitsSetting::ALL
                                            .iter()
                                            .position(|&sb| sb == ser.stop_bits)
                                            .unwrap_or(0),
                                    )
                                    .children(StopBitsSetting::ALL.into_iter().map(|sb| {
                                        Tab::new().label(sb.label()).disabled(busy)
                                    }))
                                    .on_click(cx.listener(|this, &ix: &usize, _, cx| {
                                        if !this.connection.is_busy()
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
                                TabBar::new("grp-flow")
                                    .segmented()
                                    .xsmall()
                                    .selected_index(
                                        FlowControlSetting::ALL
                                            .iter()
                                            .position(|&fl| fl == ser.flow_control)
                                            .unwrap_or(0),
                                    )
                                    .children(FlowControlSetting::ALL.into_iter().map(|fl| {
                                        let short = match fl {
                                            FlowControlSetting::None => "None",
                                            FlowControlSetting::Software => "XON",
                                            FlowControlSetting::Hardware => "RTS",
                                        };
                                        Tab::new().label(short).disabled(busy)
                                    }))
                                    .on_click(cx.listener(|this, &ix: &usize, _, cx| {
                                        if !this.connection.is_busy()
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
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(p.text_secondary).child(t.auto_reconnect()))
                            .child(
                                Switch::new("sw-auto-reconn")
                                    .small()
                                    .checked(ser.auto_reconnect)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.config.serial.auto_reconnect = *checked;
                                        this.persist_config();
                                        cx.notify();
                                    })),
                            ),
                    )
                    // 9. Full-width Open / Close Port Primary Button
                    .child(div().pt_1().w_full().child(open_btn))
                    // 10. Modem Lines Section Card (DTR / RTS / BREAK + live CTS / DSR)
                    .child(
                        v_flex()
                            .w_full()
                            .p_2()
                            .gap_1p5()
                            .rounded(px(8.))
                            .bg(p.bg_app)
                            .border_1()
                            .border_color(p.border)
                            .shadow_2xs()
                            .child(
                                div()
                                    .text_size(rems(0.66))
                                    .text_color(p.text_muted)
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(t.pins_section_title()),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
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
                                            .tooltip(t.tip_send_break())
                                            .label(t.send_break())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.send_break_signal(cx);
                                            })),
                                    ),
                            ),
                    )
                    // 11. Terminal & View Settings Card
                    .child(
                        v_flex()
                            .w_full()
                            .p_2()
                            .gap_1p5()
                            .rounded(px(8.))
                            .bg(p.bg_app)
                            .border_1()
                            .border_color(p.border)
                            .shadow_2xs()
                            .child(
                                div()
                                    .text_size(rems(0.66))
                                    .text_color(p.text_muted)
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(t.view_section_title()),
                            )
                            // Mode Row: Label + [ 终端 | 分帧 ] segmented control
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_color(p.text_secondary)
                                            .child(t.work_mode_label()),
                                    )
                                    .child(
                                        TabBar::new("work-mode-tabs")
                                            .segmented()
                                            .xsmall()
                                            .selected_index(usize::from(!is_terminal))
                                            .child(
                                                Tab::new()
                                                    .debug_selector(|| "mode-terminal".to_string())
                                                    .label(t.mode_terminal()),
                                            )
                                            .child(
                                                Tab::new()
                                                    .debug_selector(|| "mode-direct".to_string())
                                                    .label(t.mode_direct()),
                                            )
                                            .on_click(cx.listener(
                                                |this, &ix: &usize, window, cx| {
                                                    let mode = if ix == 0 {
                                                        WorkMode::Terminal
                                                    } else {
                                                        WorkMode::Direct
                                                    };
                                                    this.set_work_mode(mode, window, cx);
                                                },
                                            )),
                                    ),
                            )
                            // Display Format Row: Label + independent multi-select [TTY] [HEX]
                            // At least one pane always stays enabled; selecting both shows TTY | HEX split!
                            .child({
                                let disp = self.config.display_mode;
                                let tty_on =
                                    matches!(disp, DisplayMode::Ascii | DisplayMode::Mixed);
                                let hex_on = matches!(disp, DisplayMode::Hex | DisplayMode::Mixed);
                                let first_label = if is_terminal { "TTY" } else { t.view_text() };

                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_color(p.text_secondary)
                                            .child(t.view_format_label()),
                                    )
                                    .child(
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
                                                                DisplayMode::Ascii => {
                                                                    DisplayMode::Ascii
                                                                }
                                                                DisplayMode::Hex => {
                                                                    DisplayMode::Mixed
                                                                }
                                                                DisplayMode::Mixed => {
                                                                    DisplayMode::Hex
                                                                }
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
                                                                DisplayMode::Hex => {
                                                                    DisplayMode::Hex
                                                                }
                                                                DisplayMode::Ascii => {
                                                                    DisplayMode::Mixed
                                                                }
                                                                DisplayMode::Mixed => {
                                                                    DisplayMode::Ascii
                                                                }
                                                            };
                                                        this.terminal_selection = None;
                                                        this.term_context_menu = None;
                                                        this.display_dirty = true;
                                                        this.rebuild_display_rows_if_needed();
                                                        this.recompute_search_matches();
                                                        this.persist_config();
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                            })
                            // Framing selector when in Framed Log mode
                            .when(!is_terminal, |el| {
                                el.child(
                                    h_flex()
                                        .w_full()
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
                                                                        preset == current_framing,
                                                                    )
                                                                    .on_click(
                                                                        move |_, _, app| {
                                                                            let _ = ws_item.update(
                                                                                app,
                                                                                |this, cx| {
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
                            })
                            // Local Echo switch row
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_color(p.text_secondary)
                                            .child(t.local_echo()),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| "tog-echo".to_string())
                                            .child(
                                                Switch::new("tog-echo")
                                                    .small()
                                                    .checked(self.config.terminal_local_echo)
                                                    .on_click(cx.listener(
                                                        |this, checked: &bool, _, cx| {
                                                            this.config.terminal_local_echo =
                                                                *checked;
                                                            this.persist_config();
                                                            cx.notify();
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            // RX/TX Color Distinction row with live RX/TX swatch legend
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_color(p.text_secondary)
                                                    .child(t.colorize_short()),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .child(
                                                        Tag::custom(
                                                            p.rx.opacity(0.14),
                                                            p.rx,
                                                            p.rx.opacity(0.32),
                                                        )
                                                        .xsmall()
                                                        .font_family(platform_mono_font())
                                                        .child("RX"),
                                                    )
                                                    .child(
                                                        Tag::custom(
                                                            p.tx.opacity(0.14),
                                                            p.tx,
                                                            p.tx.opacity(0.32),
                                                        )
                                                        .xsmall()
                                                        .font_family(platform_mono_font())
                                                        .child("TX"),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .debug_selector(|| "tog-colorize-rx-tx".to_string())
                                            .child(
                                                Switch::new("tog-colorize-rx-tx")
                                                    .small()
                                                    .checked(self.config.colorize_rx_tx)
                                                    .on_click(cx.listener(
                                                        |this, checked: &bool, _, cx| {
                                                            this.config.colorize_rx_tx = *checked;
                                                            this.persist_config();
                                                            cx.notify();
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            // Word Wrap switch row (applies to both Terminal and Framed Log modes)
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(div().text_color(p.text_secondary).child(t.wrap()))
                                    .child(
                                        div().debug_selector(|| "tog-wrap".to_string()).child(
                                            Switch::new("tog-wrap")
                                                .small()
                                                .checked(self.config.word_wrap)
                                                .on_click(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        this.config.word_wrap = *checked;
                                                        if *checked {
                                                            this.term_tty_hscroll_px = 0.0;
                                                            this.term_hex_hscroll_px = 0.0;
                                                        }
                                                        if this.term_stick_to_bottom {
                                                            this.scroll_terminal_to_bottom();
                                                        }
                                                        this.display_dirty = true;
                                                        this.rebuild_display_rows_if_needed();
                                                        this.persist_config();
                                                        cx.notify();
                                                    },
                                                )),
                                        ),
                                    ),
                            )
                            // Framed Log extra switch row (Timestamps)
                            .when(!is_terminal, |el| {
                                el.child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_color(p.text_secondary)
                                                .child(t.time()),
                                        )
                                        .child(
                                            div()
                                                .debug_selector(|| "tog-time".to_string())
                                                .child(
                                                    Switch::new("tog-time")
                                                        .small()
                                                        .checked(self.config.show_timestamps)
                                                        .on_click(cx.listener(
                                                            |this, checked: &bool, _, cx| {
                                                                this.config.show_timestamps =
                                                                    *checked;
                                                                this.persist_config();
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        ),
                                )
                            }),
                    ),
            )
    }
}
