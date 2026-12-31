//! Center Column bottom manual payload composer (Text/HEX, EOL, CRC, periodic loop, file streaming, multi-line input).

use super::{
    AddComposerToPresets, SerialWorkspace, TxComposerNewline, TxComposerSend,
    format_keystroke_display,
};
use crate::protocol::{ChecksumAlgo, LineEnding, TxMode, build_tx_payload_encoded};
use crate::theme::{SerialPalette, platform_mono_font};
use gpui::{
    Context, Corner, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Styled, div,
    prelude::*, px, rems,
};
use gpui_component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_component::input::Input;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::progress::Progress;
use gpui_component::switch::Switch;
use gpui_component::{Disableable, IconName, Sizable, h_flex, v_flex};

impl SerialWorkspace {
    pub(super) fn render_manual_send_panel(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.palette);
        let soft = p.soft_toggle_variant(cx);
        let t = self.i18n();
        let ws = cx.entity().downgrade();
        let is_hex_tx = self.config.tx_mode == TxMode::Hex;
        let current_eol = self.config.line_ending;
        let current_crc = self.config.checksum;
        let unescape = self.config.unescape_ascii;
        let history_snapshot = self.config.tx_history.clone();
        let raw_tx = self.tx_input.read(cx).value().to_string();
        let tx_byte_preview = if raw_tx.is_empty() {
            None
        } else {
            build_tx_payload_encoded(
                &raw_tx,
                self.config.tx_mode,
                self.config.encoding,
                current_eol,
                current_crc,
                unescape,
            )
            .ok()
            .map(|b| b.len())
        };
        let send_tip = format!(
            "{} ({} · {} {})",
            t.send(),
            format_keystroke_display(&self.config.keybindings.tx_send),
            format_keystroke_display(&self.config.keybindings.tx_newline),
            t.kb_tx_newline(),
        );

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
            .w_full()
            .px_2p5()
            .py_2()
            .gap_1p5()
            .bg(p.bg_panel)
            .border_t_1()
            .border_color(p.border)
            // Row A: Format, EOL, CRC, Manual Periodic Loop, History, File
            .child(
                h_flex()
                    .flex_wrap()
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
                                div().w(rems(3.5)).child(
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
                                        .tooltip(t.tip_history())
                                        .disabled(history_snapshot.is_empty())
                                        .dropdown_menu_with_anchor(Corner::BottomRight, {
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
                                    .tooltip(t.tip_send_file())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prompt_and_send_file(cx);
                                    }))
                                    .into_any_element()
                            })
                            .when_some(tx_byte_preview, |el, len| {
                                el.child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.))
                                        .bg(p.bg_app)
                                        .border_1()
                                        .border_color(p.border)
                                        .font_family(platform_mono_font())
                                        .text_size(rems(0.62))
                                        .text_color(p.text_muted)
                                        .whitespace_nowrap()
                                        .child(format!("{len} B")),
                                )
                            })
                            .child(
                                Button::new("btn-add-preset")
                                    .debug_selector(|| "btn-add-preset".to_string())
                                    .xsmall()
                                    .compact()
                                    .outline()
                                    .icon(IconName::Plus)
                                    .tooltip_with_action(
                                        t.tip_add_preset(),
                                        &AddComposerToPresets,
                                        Some("SerialWorkspace"),
                                    )
                                    .label(t.add_to_presets())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_composer_to_presets(window, cx);
                                    })),
                            ),
                    ),
            )
            // Optional inline validation error explanation when HEX/payload is malformed
            .when_some(self.tx_error_message.clone(), |el, err_msg| {
                el.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .text_size(rems(0.64))
                        .text_color(p.danger)
                        .child(div().truncate().child(err_msg)),
                )
            })
            // Row B: Multi-Line Auto-Grow Payload Input (Enter = Send, Shift+Enter = Newline) + Send Button
            .child(
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .items_end()
                    .child(
                        h_flex()
                            .key_context("TxComposer")
                            .debug_selector(|| "tx-composer-wrap".to_string())
                            .flex_1()
                            .min_w_0()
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
                                    .flex_1()
                                    .w_full()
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
                            .tooltip(send_tip)
                            .label(t.send())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.transmit_composer_payload(cx);
                            })),
                    ),
            )
    }
}
