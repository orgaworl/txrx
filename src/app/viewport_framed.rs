//! Framed Log Mode virtualized packet list and clickable Frame Inspector strip.

use super::SerialWorkspace;
use crate::config::WorkMode;
use crate::framing::EntryKind;
use crate::protocol::{DisplayMode, format_hex_upper, format_text_encoded};
use crate::theme::{SerialPalette, platform_mono_font};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::{Icon, IconName, Sizable, h_flex};
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::*, px, rems, uniform_list,
};
use std::ops::Range;

impl SerialWorkspace {
    pub(super) fn render_framed_log_viewport(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        self.rebuild_display_rows_if_needed();
        let p = SerialPalette::from_cx(cx, self.config.palette);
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
                .child(
                    Empty::new().header(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(
                                        Icon::new(IconName::SquareTerminal)
                                            .text_color(p.text_muted),
                                    ),
                            )
                            .title(EmptyTitle::new().child(t.mode_direct()))
                            .description(EmptyDescription::new().child(hint)),
                    ),
                );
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

        let font_sz = self.term_font_size_px();
        let row_h = (font_sz + 7.0).max(18.0);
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
                            gpui_kit::transparent_black()
                        };

                        elements.push(
                            div()
                                .id(("log-row", ix))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .w_full()
                                .h(px(row_h))
                                .px_2p5()
                                .overflow_hidden()
                                .font_family(platform_mono_font())
                                .text_size(px(font_sz))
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
                                            .w(rems(5.2))
                                            .text_size(rems(0.68))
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
                                            .w(rems(1.75))
                                            .text_size(rems(0.68))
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
            .track_scroll(&self.log_scroll)
            .size_full(),
        )
    }

    pub(super) fn render_selected_frame_inspector(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::Div> {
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

        let p = SerialPalette::from_cx(cx, self.config.palette);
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
                .h(rems(1.75))
                .bg(p.bg_panel)
                .border_t_1()
                .border_color(p.border)
                .font_family(platform_mono_font())
                .text_size(rems(0.7))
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
}
