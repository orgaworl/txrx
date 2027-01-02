//! Interactive terminal viewport scroll math, mouse selection, clipboard ops, and keyword search.

use super::{SelectionPane, SerialWorkspace, TERM_PAD_X, TERM_PAD_Y, TermPos, TerminalSelection};
use crate::config::WorkMode;
use crate::protocol::{DisplayMode, encode_text_with_encoding, format_hex_upper};
use crate::terminal::{visual_col_to_char_idx, wrap_hex_char_ranges, wrap_tty_char_ranges};
use gpui_kit::{ClipboardItem, Context, Pixels, Point, ScrollStrategy, Window};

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

    #[inline]
    pub(super) fn term_tty_wrap_cols(&self) -> usize {
        let raw_w = f32::from(self.tty_pane_bounds.get().size.width);
        let view_w = if raw_w > 40.0 { raw_w } else { 320.0 };
        let usable_w = (view_w - TERM_PAD_X * 2.0 - 4.0).max(24.0);
        ((usable_w / self.term_char_width_px.max(4.0)).floor() as usize).max(4)
    }

    #[inline]
    pub(super) fn term_hex_bytes_per_row(&self) -> usize {
        let raw_w = f32::from(self.hex_pane_bounds.get().size.width);
        let view_w = if raw_w > 40.0 { raw_w } else { 320.0 };
        let usable_w = (view_w - TERM_PAD_X * 2.0 - 4.0).max(24.0);
        let cols = (usable_w / self.term_char_width_px.max(4.0)).floor() as usize;
        ((cols + 1) / 3).max(1)
    }

    pub(super) fn wrapped_char_ranges_for_line(
        &self,
        pane: SelectionPane,
        line_str: &str,
    ) -> Vec<(usize, usize)> {
        if !self.config.word_wrap {
            return vec![(0, line_str.chars().count())];
        }
        match pane {
            SelectionPane::Tty => wrap_tty_char_ranges(line_str, self.term_tty_wrap_cols()),
            SelectionPane::Hex => {
                wrap_hex_char_ranges(line_str.len(), self.term_hex_bytes_per_row())
            }
        }
    }

    /// Number of visual rows occupied by logical terminal line `line_ix`.
    /// In `TTY | HEX` split mode, both panes share `max(tty_rows, hex_rows)` so every logical line
    /// remains strictly aligned 1-to-1 across both panes.
    pub(super) fn visual_row_span_for_line(&self, line_ix: usize) -> usize {
        if !self.config.word_wrap {
            return 1;
        }
        match self.config.display_mode {
            DisplayMode::Ascii => {
                self.terminal_screen
                    .tty_wrapped_row_count(line_ix, self.term_tty_wrap_cols(), true)
            }
            DisplayMode::Hex => self
                .terminal_screen
                .hex_wrapped_row_count(line_ix, self.term_hex_bytes_per_row()),
            DisplayMode::Mixed => {
                let tty = self.terminal_screen.tty_wrapped_row_count(
                    line_ix,
                    self.term_tty_wrap_cols(),
                    true,
                );
                let hex = self
                    .terminal_screen
                    .hex_wrapped_row_count(line_ix, self.term_hex_bytes_per_row());
                tty.max(hex)
            }
        }
    }

    pub fn total_terminal_visual_rows(&self) -> usize {
        let line_count = self.terminal_screen.total_lines(true).max(1);
        if !self.config.word_wrap {
            return line_count;
        }
        let tty_cols = self.term_tty_wrap_cols();
        let hex_bpr = self.term_hex_bytes_per_row();
        let disp = self.config.display_mode;
        let mut total = 0usize;
        for ix in 0..line_count {
            let span = match disp {
                DisplayMode::Ascii => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true),
                DisplayMode::Hex => self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr),
                DisplayMode::Mixed => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true)
                    .max(self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr)),
            };
            total += span;
        }
        total.max(1)
    }

    pub(super) fn visual_row_to_logical(&self, visual_row: usize) -> (usize, usize) {
        let line_count = self.terminal_screen.total_lines(true).max(1);
        if !self.config.word_wrap {
            return (visual_row.min(line_count - 1), 0);
        }
        let tty_cols = self.term_tty_wrap_cols();
        let hex_bpr = self.term_hex_bytes_per_row();
        let disp = self.config.display_mode;
        let mut acc = 0usize;
        for ix in 0..line_count {
            let span = match disp {
                DisplayMode::Ascii => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true),
                DisplayMode::Hex => self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr),
                DisplayMode::Mixed => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true)
                    .max(self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr)),
            };
            if visual_row < acc + span {
                return (ix, visual_row - acc);
            }
            acc += span;
        }
        (line_count - 1, 0)
    }

    pub(super) fn logical_to_visual_row(&self, logical_line: usize, sub_row: usize) -> usize {
        if !self.config.word_wrap {
            return logical_line;
        }
        let line_count = self.terminal_screen.total_lines(true).max(1);
        let target = logical_line.min(line_count - 1);
        let tty_cols = self.term_tty_wrap_cols();
        let hex_bpr = self.term_hex_bytes_per_row();
        let disp = self.config.display_mode;
        let mut acc = 0usize;
        for ix in 0..target {
            acc += match disp {
                DisplayMode::Ascii => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true),
                DisplayMode::Hex => self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr),
                DisplayMode::Mixed => self
                    .terminal_screen
                    .tty_wrapped_row_count(ix, tty_cols, true)
                    .max(self.terminal_screen.hex_wrapped_row_count(ix, hex_bpr)),
            };
        }
        acc + sub_row
    }

    pub(super) fn terminal_max_vscroll(&self) -> f32 {
        let count = self.total_terminal_visual_rows().max(1) as f32;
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
        if self.config.word_wrap {
            return 0.0;
        }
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

    pub fn jump_terminal_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.term_stick_to_bottom = true;
        self.term_vscroll_px = self.terminal_max_vscroll();
        cx.notify();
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
            window.focus(&self.focus_handle, cx);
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
            self.search_matches = self.terminal_screen.find_matches_with_case(
                &q,
                show_tty,
                show_hex,
                self.search_case_sensitive,
            );
            if self.search_matches.is_empty() || self.search_cursor >= self.search_matches.len() {
                self.search_cursor = 0;
            }
        } else {
            self.rebuild_display_rows_if_needed();
            let case_sensitive = self.search_case_sensitive;
            let q_low = q.to_lowercase();
            self.framed_search_rows = self
                .display_rows
                .iter()
                .enumerate()
                .filter_map(|(ix, r)| {
                    let matched = if case_sensitive {
                        r.text.contains(&q)
                    } else {
                        r.text.to_lowercase().contains(&q_low)
                    };
                    matched.then_some(ix)
                })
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
            let pane = if hit.in_hex {
                SelectionPane::Hex
            } else {
                SelectionPane::Tty
            };
            let sub_row = if self.config.word_wrap {
                let line_str = match pane {
                    SelectionPane::Tty => self.terminal_screen.line_at(hit.row, false),
                    SelectionPane::Hex => self.terminal_screen.hex_line_at(hit.row),
                };
                let ranges = self.wrapped_char_ranges_for_line(pane, &line_str);
                ranges
                    .iter()
                    .position(|&(_, hi)| hit.col_start < hi)
                    .unwrap_or(0)
            } else {
                0
            };
            let target_vrow = self.logical_to_visual_row(hit.row, sub_row);
            let view_h = f32::from(active_bounds.size.height).max(200.0);
            let target_y = (target_vrow as f32 * self.term_row_height_px() - view_h * 0.35)
                .clamp(0.0, self.terminal_max_vscroll());
            self.term_vscroll_px = target_y;

            if self.config.word_wrap {
                self.term_tty_hscroll_px = 0.0;
                self.term_hex_hscroll_px = 0.0;
            } else {
                let view_w = f32::from(active_bounds.size.width).max(120.0);
                let target_x = (hit.col_start as f32 * self.term_char_width_px - view_w * 0.25)
                    .clamp(0.0, self.terminal_max_hscroll(pane));
                match pane {
                    SelectionPane::Tty => self.term_tty_hscroll_px = target_x,
                    SelectionPane::Hex => self.term_hex_hscroll_px = target_x,
                }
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
        let hscroll = if self.config.word_wrap {
            0.0
        } else {
            match pane {
                SelectionPane::Tty => self.term_tty_hscroll_px,
                SelectionPane::Hex => self.term_hex_hscroll_px,
            }
        };
        let total_vrows = self.total_terminal_visual_rows().max(1);
        let rel_y = (f32::from(pos.y - bounds.top()) - TERM_PAD_Y + self.term_vscroll_px).max(0.0);
        let vrow = ((rel_y / self.term_row_height_px()).floor() as usize).min(total_vrows - 1);
        let (row, sub_row) = self.visual_row_to_logical(vrow);

        let rel_x = (f32::from(pos.x - bounds.left()) - TERM_PAD_X + hscroll).max(0.0);
        let target_col = rel_x / self.term_char_width_px.max(4.0);
        let line_str = match pane {
            SelectionPane::Tty => self.terminal_screen.line_at(row, false),
            SelectionPane::Hex => self.terminal_screen.hex_line_at(row),
        };
        let col = if self.config.word_wrap {
            let ranges = self.wrapped_char_ranges_for_line(pane, &line_str);
            if let Some(&(seg_lo, seg_hi)) = ranges.get(sub_row) {
                let seg_str: String = line_str
                    .chars()
                    .skip(seg_lo)
                    .take(seg_hi.saturating_sub(seg_lo))
                    .collect();
                seg_lo + visual_col_to_char_idx(&seg_str, target_col)
            } else {
                line_str.chars().count()
            }
        } else {
            visual_col_to_char_idx(&line_str, target_col)
        };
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
            self.set_status(self.i18n().status_copied_selection(), false);
            cx.notify();
        } else {
            self.copy_all_logs(cx);
        }
    }

    pub fn copy_selection_as_hex(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.terminal_selection else {
            return;
        };
        let Some(selected) = self.selected_terminal_text() else {
            return;
        };
        let hex = if sel.pane == SelectionPane::Hex {
            selected
        } else {
            match encode_text_with_encoding(&selected, self.config.encoding) {
                Ok(bytes) => format_hex_upper(&bytes),
                Err(_) => format_hex_upper(selected.as_bytes()),
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(hex));
        self.set_status(self.i18n().status_copied_hex(), false);
        cx.notify();
    }

    pub fn send_selection_to_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_terminal_text() else {
            return;
        };
        self.set_tx_text(selected, window, cx);
        self.tx_input.update(cx, |i, cx| i.focus(window, cx));
        self.set_status(self.i18n().status_loaded_composer(), false);
        cx.notify();
    }

    pub fn find_selected_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.selected_terminal_text() else {
            self.open_search_bar(window, cx);
            return;
        };
        let first_line = selected
            .lines()
            .next()
            .unwrap_or(&selected)
            .trim()
            .to_string();
        self.show_search_bar = true;
        self.search_query = first_line.clone();
        self.search_cursor = 0;
        self.search_input.update(cx, |i, cx| {
            i.set_value(first_line, window, cx);
            i.focus(window, cx);
        });
        self.recompute_search_matches();
        if self.search_match_count() > 0 {
            self.scroll_to_active_search_match();
        }
        cx.notify();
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
