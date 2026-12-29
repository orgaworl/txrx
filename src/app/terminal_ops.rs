//! Interactive terminal viewport scroll math, mouse selection, clipboard ops, and keyword search.

use super::{SelectionPane, SerialWorkspace, TERM_PAD_X, TERM_PAD_Y, TermPos, TerminalSelection};
use crate::config::WorkMode;
use crate::protocol::DisplayMode;
use crate::terminal::visual_col_to_char_idx;
use gpui::{ClipboardItem, Context, Pixels, Point, ScrollStrategy, Window};

impl SerialWorkspace {
    #[inline]
    pub(super) fn ui_scale(&self) -> f32 {
        crate::theme::effective_ui_scale(self.config.ui_scale_percent)
    }

    #[inline]
    pub(super) fn term_font_size_px(&self) -> f32 {
        (self.config.terminal_font_size.clamp(10, 18) as f32) * self.ui_scale()
    }

    #[inline]
    pub(super) fn term_row_height_px(&self) -> f32 {
        self.term_font_size_px() + 8.0 * self.ui_scale()
    }

    pub(super) fn terminal_max_vscroll(&self) -> f32 {
        let count = self.terminal_screen.total_lines(true).max(1) as f32;
        let row_h = self.term_row_height_px();
        let content_h = count * row_h + TERM_PAD_Y * 2.0 + 14.0;
        let active_bounds = if self.config.display_mode == DisplayMode::Hex {
            self.hex_pane_bounds.get()
        } else {
            self.tty_pane_bounds.get()
        };
        let raw_h = f32::from(active_bounds.size.height);
        let view_h = if raw_h > 20.0 { raw_h } else { 200.0 };
        (content_h - view_h).max(0.0)
    }

    pub(super) fn terminal_max_hscroll(&self, pane: SelectionPane) -> f32 {
        let max_cols = self
            .terminal_screen
            .max_visual_cols(pane == SelectionPane::Hex) as f32;
        let content_w = max_cols * self.term_char_width_px + TERM_PAD_X * 2.0 + 24.0;
        let bounds = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.get(),
            SelectionPane::Hex => self.hex_pane_bounds.get(),
        };
        let view_w = f32::from(bounds.size.width).max(120.0);
        (content_w - view_w).max(0.0)
    }

    pub(super) fn scroll_terminal_to_bottom(&mut self) {
        if self.config.auto_scroll {
            self.term_stick_to_bottom = true;
            self.term_vscroll_px = self.terminal_max_vscroll();
        }
    }

    pub fn open_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search_bar = true;
        self.recompute_search_matches();
        self.search_input.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    pub fn close_search_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_search_bar = false;
        if self.config.work_mode == WorkMode::Terminal {
            self.focus_terminal(window, cx);
        } else {
            window.focus(&self.focus_handle);
        }
        cx.notify();
    }

    pub fn search_match_count(&self) -> usize {
        if self.config.work_mode == WorkMode::Terminal {
            self.search_matches.len()
        } else {
            self.framed_search_rows.len()
        }
    }

    pub fn recompute_search_matches(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_matches.clear();
            self.framed_search_rows.clear();
            self.search_cursor = 0;
            return;
        }
        if self.config.work_mode == WorkMode::Terminal {
            let show_tty = matches!(
                self.config.display_mode,
                DisplayMode::Ascii | DisplayMode::Mixed
            );
            let show_hex = matches!(
                self.config.display_mode,
                DisplayMode::Hex | DisplayMode::Mixed
            );
            self.search_matches = self.terminal_screen.find_matches(&q, show_tty, show_hex);
            if self.search_matches.is_empty() || self.search_cursor >= self.search_matches.len() {
                self.search_cursor = 0;
            }
        } else {
            self.rebuild_display_rows_if_needed();
            let q_low = q.to_lowercase();
            self.framed_search_rows = self
                .display_rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| r.text.to_lowercase().contains(&q_low).then_some(ix))
                .collect();
            if self.framed_search_rows.is_empty()
                || self.search_cursor >= self.framed_search_rows.len()
            {
                self.search_cursor = 0;
            }
        }
    }

    pub fn step_search_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.search_match_count();
        if count == 0 {
            return;
        }
        if forward {
            self.search_cursor = (self.search_cursor + 1) % count;
        } else {
            self.search_cursor = (self.search_cursor + count - 1) % count;
        }
        self.scroll_to_active_search_match();
        cx.notify();
    }

    pub(super) fn scroll_to_active_search_match(&mut self) {
        if self.config.work_mode == WorkMode::Terminal {
            let Some(&hit) = self.search_matches.get(self.search_cursor) else {
                return;
            };
            self.term_stick_to_bottom = false;
            let active_bounds = if hit.in_hex {
                self.hex_pane_bounds.get()
            } else {
                self.tty_pane_bounds.get()
            };
            let view_h = f32::from(active_bounds.size.height).max(200.0);
            let target_y = (hit.row as f32 * self.term_row_height_px() - view_h * 0.35)
                .clamp(0.0, self.terminal_max_vscroll());
            self.term_vscroll_px = target_y;

            let pane = if hit.in_hex {
                SelectionPane::Hex
            } else {
                SelectionPane::Tty
            };
            let view_w = f32::from(active_bounds.size.width).max(120.0);
            let target_x = (hit.col_start as f32 * self.term_char_width_px - view_w * 0.25)
                .clamp(0.0, self.terminal_max_hscroll(pane));
            match pane {
                SelectionPane::Tty => self.term_tty_hscroll_px = target_x,
                SelectionPane::Hex => self.term_hex_hscroll_px = target_x,
            }
        } else if let Some(&row_ix) = self.framed_search_rows.get(self.search_cursor) {
            self.log_scroll
                .scroll_to_item(row_ix, ScrollStrategy::Center);
        }
    }

    pub(super) fn point_to_term_pos(&self, pane: SelectionPane, pos: Point<Pixels>) -> TermPos {
        let bounds = match pane {
            SelectionPane::Tty => self.tty_pane_bounds.get(),
            SelectionPane::Hex => self.hex_pane_bounds.get(),
        };
        let hscroll = match pane {
            SelectionPane::Tty => self.term_tty_hscroll_px,
            SelectionPane::Hex => self.term_hex_hscroll_px,
        };
        let line_count = self.terminal_screen.total_lines(true).max(1);
        let rel_y = (f32::from(pos.y - bounds.top()) - TERM_PAD_Y + self.term_vscroll_px).max(0.0);
        let row = ((rel_y / self.term_row_height_px()).floor() as usize).min(line_count - 1);

        let rel_x = (f32::from(pos.x - bounds.left()) - TERM_PAD_X + hscroll).max(0.0);
        let target_col = rel_x / self.term_char_width_px.max(4.0);
        let line_str = match pane {
            SelectionPane::Tty => self.terminal_screen.line_at(row, false),
            SelectionPane::Hex => self.terminal_screen.hex_line_at(row),
        };
        let col = visual_col_to_char_idx(&line_str, target_col);
        TermPos { row, col }
    }

    pub fn selected_terminal_text(&self) -> Option<String> {
        let sel = self.terminal_selection?;
        if sel.is_empty() {
            return None;
        }
        let (start, end) = sel.normalized();
        let text = self.terminal_screen.extract_selection(
            start.row,
            start.col,
            end.row,
            end.col,
            sel.pane == SelectionPane::Hex,
        );
        if text.is_empty() { None } else { Some(text) }
    }

    pub fn copy_terminal_selection_or_all(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.selected_terminal_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
            self.set_status("Copied selection to clipboard.", false);
            cx.notify();
        } else {
            self.copy_all_logs(cx);
        }
    }

    pub fn select_all_in_pane(&mut self, pane: SelectionPane, cx: &mut Context<Self>) {
        let total = self.terminal_screen.total_lines(true);
        if total == 0 {
            return;
        }
        let last_row = total - 1;
        let last_text = match pane {
            SelectionPane::Tty => self.terminal_screen.line_at(last_row, false),
            SelectionPane::Hex => self.terminal_screen.hex_line_at(last_row),
        };
        self.terminal_selection = Some(TerminalSelection {
            pane,
            anchor: TermPos { row: 0, col: 0 },
            focus: TermPos {
                row: last_row,
                col: last_text.chars().count(),
            },
        });
        cx.notify();
    }

    pub fn paste_clipboard_to_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
            && !text.is_empty()
        {
            self.send_terminal_live_text(&text, cx);
        }
    }
}
