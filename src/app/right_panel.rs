//! Column 3 (Right): Quick-Send Presets list with in-place editing and per-card Manual/Periodic send controls.

use super::SerialWorkspace;
use crate::config::QuickCommand;
use crate::protocol::{ChecksumAlgo, LineEnding, TxMode};
use crate::theme::{SerialPalette, platform_mono_font};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::*, px,
};
use gpui_component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_component::input::Input;
use gpui_component::{IconName, Sizable, h_flex, v_flex};

impl SerialWorkspace {
    pub(super) fn render_right_presets_column(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = SerialPalette::from_cx(cx, self.config.light_preset, self.config.dark_preset);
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
