//! Interactive VT100/ANSI-lite serial terminal screen buffer for Terminal Mode.

use crate::protocol::{CharEncoding, decode_bytes_with_encoding, format_hex_upper};
use std::collections::VecDeque;

const DEFAULT_MAX_TERMINAL_LINES: usize = 5_000;
const MAX_LINE_CHARS: usize = 1024;
const MAX_LINE_RAW_BYTES: usize = 4096;

/// Direction of bytes rendered in the interactive terminal (used for RX/TX color coding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ByteOrigin {
    #[default]
    Rx,
    Tx,
}

/// A single keyword search hit in the terminal viewport (either TTY or HEX pane).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalMatch {
    pub row: usize,
    pub col_start: usize,
    pub col_end: usize,
    pub in_hex: bool,
}

#[derive(Debug, Clone, Default)]
struct TerminalLine {
    text: String,
    visual_cols: usize,
    char_origins: Vec<ByteOrigin>,
    uniform_tty_origin: Option<ByteOrigin>,
    raw_bytes: Vec<u8>,
    raw_origins: Vec<ByteOrigin>,
    uniform_hex_origin: Option<ByteOrigin>,
}

fn compute_uniform_origin(origins: &[ByteOrigin]) -> Option<ByteOrigin> {
    let first = *origins.first()?;
    origins.iter().all(|&o| o == first).then_some(first)
}

#[inline]
fn hex_visual_cols(byte_len: usize) -> usize {
    if byte_len == 0 { 0 } else { byte_len * 3 - 1 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnsiState {
    Ground,
    Escape,
    Csi,
}

/// Interactive line-oriented terminal emulator handling `\r`, `\n`, `\x08`, `\t`,
/// ANSI CSI SGR color stripping, `\x1b[2J` screen clear, `\x1b[K` erase-to-EOL,
/// exact 1-to-1 per-line raw wire bytes for synchronized TTY + HEX display,
/// per-character / per-byte RX/TX origin tracking, and O(1) cached width metrics.
#[derive(Debug)]
pub struct TerminalScreen {
    lines: VecDeque<TerminalLine>,
    active_line: Vec<char>,
    active_char_origins: Vec<ByteOrigin>,
    active_raw_bytes: Vec<u8>,
    active_raw_origins: Vec<ByteOrigin>,
    cached_max_tty_cols: usize,
    cached_max_hex_cols: usize,
    cursor_col: usize,
    max_lines: usize,
    ansi_state: AnsiState,
    csi_params: String,
    pending_multibyte: Vec<u8>,
    pending_origin: ByteOrigin,
}

impl Default for TerminalScreen {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_TERMINAL_LINES)
    }
}

impl TerminalScreen {
    pub fn new(max_lines: usize) -> Self {
        Self {
            lines: VecDeque::with_capacity(512),
            active_line: Vec::with_capacity(128),
            active_char_origins: Vec::with_capacity(128),
            active_raw_bytes: Vec::with_capacity(256),
            active_raw_origins: Vec::with_capacity(256),
            cached_max_tty_cols: 0,
            cached_max_hex_cols: 0,
            cursor_col: 0,
            max_lines: max_lines.max(100),
            ansi_state: AnsiState::Ground,
            csi_params: String::with_capacity(16),
            pending_multibyte: Vec::with_capacity(8),
            pending_origin: ByteOrigin::Rx,
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.active_line.clear();
        self.active_char_origins.clear();
        self.active_raw_bytes.clear();
        self.active_raw_origins.clear();
        self.cached_max_tty_cols = 0;
        self.cached_max_hex_cols = 0;
        self.cursor_col = 0;
        self.ansi_state = AnsiState::Ground;
        self.csi_params.clear();
        self.pending_multibyte.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.active_line.is_empty() && self.active_raw_bytes.is_empty()
    }

    /// Feeds incoming raw UART bytes (defaulting to [`ByteOrigin::Rx`]).
    pub fn feed_bytes(&mut self, chunk: &[u8], encoding: CharEncoding) {
        self.feed_bytes_with_origin(chunk, encoding, ByteOrigin::Rx);
    }

    /// Feeds raw UART bytes tagged with [`ByteOrigin::Rx`] or [`ByteOrigin::Tx`],
    /// preserving split multi-byte fragments across OS read chunks and recording exact
    /// per-line raw bytes & per-character origins.
    pub fn feed_bytes_with_origin(
        &mut self,
        chunk: &[u8],
        encoding: CharEncoding,
        origin: ByteOrigin,
    ) {
        if chunk.is_empty() {
            return;
        }

        if !self.pending_multibyte.is_empty() && self.pending_origin != origin {
            let prev = std::mem::take(&mut self.pending_multibyte);
            let prev_origin = self.pending_origin;
            self.feed_complete_bytes(&prev, encoding, prev_origin);
        }
        self.pending_origin = origin;
        self.pending_multibyte.extend_from_slice(chunk);

        let split_at = complete_encoding_prefix_len(&self.pending_multibyte, encoding);
        if split_at == 0 {
            if self.pending_multibyte.len() >= 8 {
                let raw = std::mem::take(&mut self.pending_multibyte);
                self.feed_complete_bytes(&raw, encoding, origin);
            }
            return;
        }

        let complete: Vec<u8> = self.pending_multibyte.drain(..split_at).collect();
        self.feed_complete_bytes(&complete, encoding, origin);
    }

    fn feed_complete_bytes(&mut self, complete: &[u8], encoding: CharEncoding, origin: ByteOrigin) {
        for segment in split_encoded_line_segments(complete, encoding) {
            self.push_active_raw_bytes(segment, origin);
            let text = decode_bytes_with_encoding(segment, encoding);
            self.feed_str_with_origin(&text, origin);
        }
    }

    fn push_active_raw_bytes(&mut self, bytes: &[u8], origin: ByteOrigin) {
        let remaining = MAX_LINE_RAW_BYTES.saturating_sub(self.active_raw_bytes.len());
        if remaining > 0 {
            let take = bytes.len().min(remaining);
            self.active_raw_bytes.extend_from_slice(&bytes[..take]);
            self.active_raw_origins
                .resize(self.active_raw_bytes.len(), origin);
        }
    }

    pub fn feed_str(&mut self, text: &str) {
        self.feed_str_with_origin(text, ByteOrigin::Rx);
    }

    fn feed_str_with_origin(&mut self, text: &str, origin: ByteOrigin) {
        for ch in text.chars() {
            self.process_char(ch, origin);
        }
    }

    fn process_char(&mut self, ch: char, origin: ByteOrigin) {
        match self.ansi_state {
            AnsiState::Ground => match ch {
                '\x1b' => {
                    self.ansi_state = AnsiState::Escape;
                }
                '\r' => {
                    self.cursor_col = 0;
                }
                '\n' => {
                    self.commit_active_line();
                }
                '\x08' | '\x7f' => {
                    if self.cursor_col > 0 {
                        self.cursor_col -= 1;
                        if self.cursor_col < self.active_line.len() {
                            self.active_line.remove(self.cursor_col);
                            self.active_char_origins.remove(self.cursor_col);
                        }
                    }
                }
                '\t' => {
                    let spaces = 4 - (self.cursor_col % 4);
                    for _ in 0..spaces {
                        self.put_printable(' ', origin);
                    }
                }
                '\x07' | '\0' => {}
                c if c.is_control() => {}
                c => self.put_printable(c, origin),
            },
            AnsiState::Escape => {
                if ch == '[' {
                    self.ansi_state = AnsiState::Csi;
                    self.csi_params.clear();
                } else if ch == 'c' {
                    // ESC c = Full terminal reset (RIS)
                    self.clear();
                } else {
                    self.ansi_state = AnsiState::Ground;
                }
            }
            AnsiState::Csi => {
                if ('\x40'..='\x7e').contains(&ch) {
                    self.execute_csi(ch);
                    self.ansi_state = AnsiState::Ground;
                    self.csi_params.clear();
                } else if self.csi_params.len() < 32 {
                    self.csi_params.push(ch);
                } else {
                    self.ansi_state = AnsiState::Ground;
                    self.csi_params.clear();
                }
            }
        }
    }

    fn put_printable(&mut self, ch: char, origin: ByteOrigin) {
        if self.cursor_col >= MAX_LINE_CHARS {
            self.commit_active_line();
        }
        if self.cursor_col < self.active_line.len() {
            self.active_line[self.cursor_col] = ch;
            self.active_char_origins[self.cursor_col] = origin;
        } else {
            while self.active_line.len() < self.cursor_col {
                self.active_line.push(' ');
                self.active_char_origins.push(origin);
            }
            self.active_line.push(ch);
            self.active_char_origins.push(origin);
        }
        self.cursor_col += 1;
    }

    fn commit_active_line(&mut self) {
        let text: String = self.active_line.iter().collect();
        let visual_cols = str_visual_cols(&text);
        let char_origins = std::mem::take(&mut self.active_char_origins);
        let uniform_tty_origin = compute_uniform_origin(&char_origins);
        let raw_bytes = std::mem::take(&mut self.active_raw_bytes);
        let raw_origins = std::mem::take(&mut self.active_raw_origins);
        let uniform_hex_origin = compute_uniform_origin(&raw_origins);
        let hex_cols = hex_visual_cols(raw_bytes.len());

        self.cached_max_tty_cols = self.cached_max_tty_cols.max(visual_cols);
        self.cached_max_hex_cols = self.cached_max_hex_cols.max(hex_cols);

        self.lines.push_back(TerminalLine {
            text,
            visual_cols,
            char_origins,
            uniform_tty_origin,
            raw_bytes,
            raw_origins,
            uniform_hex_origin,
        });

        let mut recompute_tty = false;
        let mut recompute_hex = false;
        while self.lines.len() > self.max_lines {
            if let Some(evicted) = self.lines.pop_front() {
                if evicted.visual_cols >= self.cached_max_tty_cols {
                    recompute_tty = true;
                }
                if hex_visual_cols(evicted.raw_bytes.len()) >= self.cached_max_hex_cols {
                    recompute_hex = true;
                }
            }
        }
        if recompute_tty {
            self.cached_max_tty_cols = self.lines.iter().map(|l| l.visual_cols).max().unwrap_or(0);
        }
        if recompute_hex {
            self.cached_max_hex_cols = self
                .lines
                .iter()
                .map(|l| hex_visual_cols(l.raw_bytes.len()))
                .max()
                .unwrap_or(0);
        }

        self.active_line.clear();
        self.cursor_col = 0;
    }

    fn execute_csi(&mut self, final_byte: char) {
        match final_byte {
            'J' => {
                // Erase in Display: ESC[2J or ESC[3J clears screen
                if self.csi_params == "2" || self.csi_params == "3" {
                    self.lines.clear();
                    self.active_line.clear();
                    self.active_char_origins.clear();
                    self.active_raw_bytes.clear();
                    self.active_raw_origins.clear();
                    self.cached_max_tty_cols = 0;
                    self.cached_max_hex_cols = 0;
                    self.cursor_col = 0;
                }
            }
            'K' => {
                // Erase in Line: ESC[K or ESC[0K erases from cursor to end of line
                if self.csi_params.is_empty() || self.csi_params == "0" {
                    self.active_line.truncate(self.cursor_col);
                    self.active_char_origins.truncate(self.cursor_col);
                } else if self.csi_params == "2" {
                    self.active_line.clear();
                    self.active_char_origins.clear();
                    self.cursor_col = 0;
                }
            }
            'G' => {
                // Cursor Horizontal Absolute (1-based)
                let col = self
                    .csi_params
                    .parse::<usize>()
                    .unwrap_or(1)
                    .saturating_sub(1);
                self.cursor_col = col.min(self.active_line.len());
            }
            _ => {
                // SGR ('m') and other cursor sequences safely consumed
            }
        }
    }

    /// Total visual line count including the active cursor line when non-empty or connected.
    pub fn total_lines(&self, show_cursor_line: bool) -> usize {
        if show_cursor_line || !self.active_line.is_empty() || !self.active_raw_bytes.is_empty() {
            self.lines.len() + 1
        } else {
            self.lines.len()
        }
    }

    /// Renders line `index`, optionally inserting a block cursor glyph on the active bottom line.
    pub fn line_at(&self, index: usize, show_cursor: bool) -> String {
        if let Some(line) = self.lines.get(index) {
            return line.text.clone();
        }

        if !show_cursor {
            return self.active_line.iter().collect();
        }

        let mut out = String::with_capacity(self.active_line.len() + 4);
        for (i, &ch) in self.active_line.iter().enumerate() {
            if i == self.cursor_col {
                out.push('▋');
            }
            out.push(ch);
        }
        if self.cursor_col >= self.active_line.len() {
            out.push('▋');
        }
        out
    }

    /// Returns the exact raw wire bytes corresponding to terminal line `index`.
    pub fn raw_bytes_at(&self, index: usize) -> &[u8] {
        if let Some(line) = self.lines.get(index) {
            &line.raw_bytes
        } else if index == self.lines.len() {
            &self.active_raw_bytes
        } else {
            &[]
        }
    }

    /// Returns uppercase space-separated HEX bytes corresponding 1-to-1 with terminal line `index`.
    pub fn hex_line_at(&self, index: usize) -> String {
        let raw = self.raw_bytes_at(index);
        if raw.is_empty() {
            String::new()
        } else {
            format_hex_upper(raw)
        }
    }

    /// Returns per-character RX/TX origins for `line_at(index, show_cursor)`.
    pub fn tty_char_origins(&self, index: usize, show_cursor: bool) -> Vec<ByteOrigin> {
        if let Some(line) = self.lines.get(index) {
            return line.char_origins.clone();
        }
        if !show_cursor {
            return self.active_char_origins.clone();
        }
        let mut out = Vec::with_capacity(self.active_char_origins.len() + 1);
        for (i, &orig) in self.active_char_origins.iter().enumerate() {
            if i == self.cursor_col {
                out.push(ByteOrigin::Rx);
            }
            out.push(orig);
        }
        if self.cursor_col >= self.active_char_origins.len() {
            out.push(ByteOrigin::Rx);
        }
        out
    }

    /// Returns per-character RX/TX origins aligned with `hex_line_at(index)` (`"XX YY ..."`).
    pub fn hex_char_origins(&self, index: usize) -> Vec<ByteOrigin> {
        let raw_origs: &[ByteOrigin] = if let Some(line) = self.lines.get(index) {
            &line.raw_origins
        } else if index == self.lines.len() {
            &self.active_raw_origins
        } else {
            &[]
        };
        if raw_origs.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(raw_origs.len() * 3);
        for (i, &orig) in raw_origs.iter().enumerate() {
            if i > 0 {
                out.push(orig);
            }
            out.push(orig);
            out.push(orig);
        }
        out
    }

    /// Case-insensitive substring search across terminal lines (TTY and/or HEX panes).
    pub fn find_matches(
        &self,
        query: &str,
        include_tty: bool,
        include_hex: bool,
    ) -> Vec<TerminalMatch> {
        self.find_matches_with_case(query, include_tty, include_hex, false)
    }

    /// Substring search across terminal lines with configurable case sensitivity.
    pub fn find_matches_with_case(
        &self,
        query: &str,
        include_tty: bool,
        include_hex: bool,
        case_sensitive: bool,
    ) -> Vec<TerminalMatch> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let q_chars: Vec<char> = if case_sensitive {
            q.chars().collect()
        } else {
            q.to_lowercase().chars().collect()
        };
        let q_len = q_chars.len();
        if q_len == 0 {
            return Vec::new();
        }

        let total = self.total_lines(true);
        let mut hits = Vec::new();

        for row in 0..total {
            if include_tty {
                let line = self.line_at(row, false);
                find_char_matches_in_line(&line, &q_chars, row, false, case_sensitive, &mut hits);
            }
            if include_hex {
                let hex = self.hex_line_at(row);
                find_char_matches_in_line(&hex, &q_chars, row, true, case_sensitive, &mut hits);
            }
        }
        hits
    }

    /// Returns `Some(origin)` in O(1) if every character/byte on line `index` shares a single
    /// [`ByteOrigin`] (enabling zero-allocation single-span rendering on the hot path).
    pub fn uniform_origin_at(
        &self,
        index: usize,
        show_cursor: bool,
        hex_pane: bool,
    ) -> Option<ByteOrigin> {
        if let Some(line) = self.lines.get(index) {
            return if hex_pane {
                line.uniform_hex_origin
            } else {
                line.uniform_tty_origin
            };
        }
        if hex_pane {
            compute_uniform_origin(&self.active_raw_origins)
        } else if show_cursor {
            // Cursor block uses Rx origin; only uniform if active line is empty or all Rx
            if self
                .active_char_origins
                .iter()
                .all(|&o| o == ByteOrigin::Rx)
            {
                Some(ByteOrigin::Rx)
            } else {
                None
            }
        } else {
            compute_uniform_origin(&self.active_char_origins)
        }
    }

    /// Returns the maximum visual column width across all buffered lines in O(1) time.
    pub fn max_visual_cols(&self, hex_pane: bool) -> usize {
        if hex_pane {
            self.cached_max_hex_cols
                .max(hex_visual_cols(self.active_raw_bytes.len()))
        } else {
            let active_cols = self
                .active_line
                .iter()
                .map(|&ch| char_visual_width(ch))
                .sum::<usize>()
                + 1;
            self.cached_max_tty_cols.max(active_cols)
        }
    }

    /// Returns the exact number of wrapped visual rows needed to display TTY line `index`
    /// within `max_cols` monospace columns (zero heap allocations).
    pub fn tty_wrapped_row_count(
        &self,
        index: usize,
        max_cols: usize,
        include_cursor: bool,
    ) -> usize {
        let max_cols = max_cols.max(2);
        if let Some(line) = self.lines.get(index) {
            if line.visual_cols <= max_cols {
                return 1;
            }
            if line.text.is_ascii() {
                return line.text.len().div_ceil(max_cols).max(1);
            }
            let mut rows = 1usize;
            let mut cur_cols = 0usize;
            for ch in line.text.chars() {
                let w = char_visual_width(ch);
                if cur_cols > 0 && cur_cols + w > max_cols {
                    rows += 1;
                    cur_cols = 0;
                }
                cur_cols += w;
            }
            return rows;
        }
        if index != self.lines.len() {
            return 1;
        }
        let mut rows = 1usize;
        let mut cur_cols = 0usize;
        let push_width = |w: usize, rows: &mut usize, cur_cols: &mut usize| {
            if *cur_cols > 0 && *cur_cols + w > max_cols {
                *rows += 1;
                *cur_cols = 0;
            }
            *cur_cols += w;
        };
        for (i, &ch) in self.active_line.iter().enumerate() {
            if include_cursor && i == self.cursor_col {
                push_width(1, &mut rows, &mut cur_cols);
            }
            push_width(char_visual_width(ch), &mut rows, &mut cur_cols);
        }
        if include_cursor && self.cursor_col >= self.active_line.len() {
            push_width(1, &mut rows, &mut cur_cols);
        }
        rows
    }

    /// Returns the exact number of wrapped visual rows needed to display HEX line `index`
    /// with `bytes_per_row` bytes per visual row in O(1) time.
    pub fn hex_wrapped_row_count(&self, index: usize, bytes_per_row: usize) -> usize {
        let bytes_per_row = bytes_per_row.max(1);
        let byte_len = self.raw_bytes_at(index).len();
        if byte_len == 0 {
            1
        } else {
            byte_len.div_ceil(bytes_per_row)
        }
    }

    /// Extracts selected text across `[start_row..=end_row]` using character indices in either
    /// the TTY pane (`hex_pane = false`) or the synchronized HEX pane (`hex_pane = true`).
    pub fn extract_selection(
        &self,
        start_row: usize,
        start_col: usize,
        end_row: usize,
        end_col: usize,
        hex_pane: bool,
    ) -> String {
        let total = self.total_lines(true);
        if total == 0 {
            return String::new();
        }
        let s_row = start_row.min(total - 1);
        let e_row = end_row.min(total - 1);
        let (r0, c0, r1, c1) = if (s_row, start_col) <= (e_row, end_col) {
            (s_row, start_col, e_row, end_col)
        } else {
            (e_row, end_col, s_row, start_col)
        };

        let mut out = String::new();
        for row in r0..=r1 {
            let line = if hex_pane {
                self.hex_line_at(row)
            } else {
                self.line_at(row, false)
            };
            let chars: Vec<char> = line.chars().collect();
            let lo = if row == r0 { c0.min(chars.len()) } else { 0 };
            let hi = if row == r1 {
                c1.min(chars.len())
            } else {
                chars.len()
            };
            if lo < hi {
                for &ch in &chars[lo..hi] {
                    out.push(ch);
                }
            }
            if row < r1 {
                out.push('\n');
            }
        }
        out
    }

    pub fn export_all_text(&self) -> String {
        let mut out = String::with_capacity(self.lines.len() * 40);
        for line in &self.lines {
            out.push_str(&line.text);
            out.push('\n');
        }
        if !self.active_line.is_empty() {
            let tail: String = self.active_line.iter().collect();
            out.push_str(&tail);
            out.push('\n');
        }
        out
    }

    pub fn export_all_hex(&self) -> String {
        let total = self.total_lines(false);
        let mut out = String::with_capacity(total * 48);
        for row in 0..total {
            out.push_str(&self.hex_line_at(row));
            out.push('\n');
        }
        out
    }
}

/// Finds all non-overlapping char-index occurrences of `needle` inside `line`.
fn find_char_matches_in_line(
    line: &str,
    needle: &[char],
    row: usize,
    in_hex: bool,
    case_sensitive: bool,
    out: &mut Vec<TerminalMatch>,
) {
    let hay: Vec<char> = if case_sensitive {
        line.chars().collect()
    } else {
        line.to_lowercase().chars().collect()
    };
    let n = needle.len();
    if n == 0 || hay.len() < n {
        return;
    }
    let mut i = 0;
    while i + n <= hay.len() {
        if hay[i..i + n] == *needle {
            out.push(TerminalMatch {
                row,
                col_start: i,
                col_end: i + n,
                in_hex,
            });
            i += n;
        } else {
            i += 1;
        }
    }
}

/// Visual monospace column width of a character (`2` for wide CJK glyphs, `1` otherwise).
pub fn char_visual_width(ch: char) -> usize {
    let cp = ch as u32;
    let wide = (0x1100..=0x115F).contains(&cp)
        || (0x2E80..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE19).contains(&cp)
        || (0xFE30..=0xFE6F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x20000..=0x2FFFD).contains(&cp)
        || (0x30000..=0x3FFFD).contains(&cp);
    if wide { 2 } else { 1 }
}

/// Total visual monospace column width of `text`.
pub fn str_visual_cols(text: &str) -> usize {
    text.chars().map(char_visual_width).sum()
}

/// Wraps a TTY line into visual sub-row char-index ranges `[char_start..char_end]`
/// such that each sub-row's visual monospace column width stays `<= max_cols`.
pub fn wrap_tty_char_ranges(line: &str, max_cols: usize) -> Vec<(usize, usize)> {
    let max_cols = max_cols.max(2);
    let mut ranges = Vec::new();
    let mut seg_start = 0usize;
    let mut cur_cols = 0usize;
    let mut char_idx = 0usize;

    for ch in line.chars() {
        let w = char_visual_width(ch);
        if cur_cols > 0 && cur_cols + w > max_cols {
            ranges.push((seg_start, char_idx));
            seg_start = char_idx;
            cur_cols = 0;
        }
        cur_cols += w;
        char_idx += 1;
    }

    if ranges.is_empty() || seg_start < char_idx {
        ranges.push((seg_start, char_idx));
    }
    ranges
}

/// Wraps a space-separated uppercase HEX string (`"AA BB CC ..."`) into visual sub-row
/// char-index ranges `[char_start..char_end]` aligned strictly on byte boundaries so a
/// two-digit hex byte is never split across lines and no wrapped continuation begins with a space.
pub fn wrap_hex_char_ranges(hex_len: usize, bytes_per_row: usize) -> Vec<(usize, usize)> {
    if hex_len == 0 {
        return vec![(0, 0)];
    }
    let step = bytes_per_row.max(1) * 3;
    let mut ranges = Vec::with_capacity(hex_len.div_ceil(step).max(1));
    let mut start = 0usize;
    while start < hex_len {
        let end = (start + step - 1).min(hex_len);
        ranges.push((start, end));
        start += step;
    }
    ranges
}

/// Maps a floating-point monospace column offset back to a character index in `text`.
pub fn visual_col_to_char_idx(text: &str, target_col: f32) -> usize {
    if target_col <= 0.0 {
        return 0;
    }
    let mut acc = 0.0f32;
    for (idx, ch) in text.chars().enumerate() {
        let w = char_visual_width(ch) as f32;
        if target_col < acc + w * 0.5 {
            return idx;
        }
        acc += w;
    }
    text.chars().count()
}

/// Splits an encoded byte slice right after each newline code unit so each line's
/// raw bytes map 1-to-1 to its rendered `TerminalLine`.
fn split_encoded_line_segments(buf: &[u8], encoding: CharEncoding) -> Vec<&[u8]> {
    if buf.is_empty() {
        return Vec::new();
    }
    let mut segments = Vec::new();
    match encoding {
        CharEncoding::Utf16Le => {
            let mut start = 0usize;
            let mut i = 0usize;
            while i + 1 < buf.len() {
                if buf[i] == 0x0A && buf[i + 1] == 0x00 {
                    segments.push(&buf[start..i + 2]);
                    start = i + 2;
                }
                i += 2;
            }
            if start < buf.len() {
                segments.push(&buf[start..]);
            }
        }
        CharEncoding::Utf16Be => {
            let mut start = 0usize;
            let mut i = 0usize;
            while i + 1 < buf.len() {
                if buf[i] == 0x00 && buf[i + 1] == 0x0A {
                    segments.push(&buf[start..i + 2]);
                    start = i + 2;
                }
                i += 2;
            }
            if start < buf.len() {
                segments.push(&buf[start..]);
            }
        }
        _ => {
            let mut start = 0usize;
            for (i, &b) in buf.iter().enumerate() {
                if b == b'\n' {
                    segments.push(&buf[start..=i]);
                    start = i + 1;
                }
            }
            if start < buf.len() {
                segments.push(&buf[start..]);
            }
        }
    }
    segments
}

/// Computes the byte index up to which `buf` ends on a complete character boundary for `encoding`.
fn complete_encoding_prefix_len(buf: &[u8], encoding: CharEncoding) -> usize {
    match encoding {
        CharEncoding::Utf16Le | CharEncoding::Utf16Be => buf.len() & !1,
        CharEncoding::Utf8 => match std::str::from_utf8(buf) {
            Ok(_) => buf.len(),
            Err(err) => {
                if err.error_len().is_none() {
                    // Incomplete multi-byte UTF-8 sequence at end of chunk; wait for next bytes
                    err.valid_up_to()
                } else {
                    buf.len()
                }
            }
        },
        CharEncoding::Gbk | CharEncoding::Gb18030 | CharEncoding::Big5 | CharEncoding::EucKr => {
            // CJK lead bytes are >= 0x81; if an odd trailing lead byte sits at end, hold 1 byte
            if let Some(&last) = buf.last()
                && last >= 0x81
            {
                // Count consecutive high bytes at tail
                let high_tail = buf.iter().rev().take_while(|&&b| b >= 0x81).count();
                if !high_tail.is_multiple_of(2) {
                    return buf.len() - 1;
                }
            }
            buf.len()
        }
        CharEncoding::ShiftJis => {
            if let Some(&last) = buf.last()
                && ((0x81..=0x9F).contains(&last) || (0xE0..=0xFC).contains(&last))
            {
                return buf.len() - 1;
            }
            buf.len()
        }
        CharEncoding::Latin1 | CharEncoding::AsciiStrict => buf.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_carriage_return_overwrite_ansi_colors_and_backspace() {
        let mut term = TerminalScreen::new(100);
        term.feed_bytes(
            b"\x1b[0;32mBooting...\x1b[0m\r\nProgress: 10%\rProgress: 100%\r\nroot@mcu:~# lsx\x08",
            CharEncoding::Utf8,
        );

        assert_eq!(term.total_lines(true), 3);
        assert_eq!(term.line_at(0, false), "Booting...");
        assert_eq!(term.line_at(1, false), "Progress: 100%");
        assert_eq!(term.line_at(2, false), "root@mcu:~# ls");
        assert_eq!(term.line_at(2, true), "root@mcu:~# ls▋");
    }

    #[test]
    fn reassembles_split_multibyte_utf8_and_gbk_across_chunks() {
        let mut term = TerminalScreen::new(100);
        // "串口" in GBK = B4 AE BF DA
        term.feed_bytes(&[0xB4], CharEncoding::Gbk);
        term.feed_bytes(&[0xAE, 0xBF], CharEncoding::Gbk);
        term.feed_bytes(&[0xDA, b'\n'], CharEncoding::Gbk);
        assert_eq!(term.line_at(0, false), "串口");
        assert_eq!(term.hex_line_at(0), "B4 AE BF DA 0A");
    }

    #[test]
    fn preserves_exact_one_to_one_line_hex_correspondence_and_selection() {
        let mut term = TerminalScreen::new(100);
        term.feed_bytes(b"whoami\r\nls\r\nprompt>", CharEncoding::Utf8);

        assert_eq!(term.total_lines(true), 3);
        assert_eq!(term.line_at(0, false), "whoami");
        assert_eq!(term.hex_line_at(0), "77 68 6F 61 6D 69 0D 0A");
        assert_eq!(term.line_at(1, false), "ls");
        assert_eq!(term.hex_line_at(1), "6C 73 0D 0A");
        assert_eq!(term.line_at(2, false), "prompt>");
        assert_eq!(term.hex_line_at(2), "70 72 6F 6D 70 74 3E");

        // Single-line and multi-line selection extraction across both TTY and HEX panes
        assert_eq!(term.extract_selection(0, 0, 0, 6, false), "whoami");
        assert_eq!(term.extract_selection(0, 3, 1, 2, false), "ami\nls");
        assert_eq!(term.extract_selection(1, 0, 1, 5, true), "6C 73");
    }

    #[test]
    fn tracks_rx_tx_origins_per_char_and_finds_keyword_matches() {
        let mut term = TerminalScreen::new(100);
        term.feed_bytes_with_origin(b"uart:~$ ", CharEncoding::Utf8, ByteOrigin::Rx);
        term.feed_bytes_with_origin(b"AT+GMR\r\n", CharEncoding::Utf8, ByteOrigin::Tx);
        term.feed_bytes_with_origin(b"OK v1.0\r\n", CharEncoding::Utf8, ByteOrigin::Rx);

        let origs = term.tty_char_origins(0, false);
        assert_eq!(origs.len(), "uart:~$ AT+GMR".len());
        assert_eq!(origs[0], ByteOrigin::Rx);
        assert_eq!(origs[8], ByteOrigin::Tx);

        let hex_origs = term.hex_char_origins(0);
        assert_eq!(hex_origs.len(), term.hex_line_at(0).len());
        assert_eq!(hex_origs[0], ByteOrigin::Rx);
        assert_eq!(*hex_origs.last().unwrap(), ByteOrigin::Tx);

        // Search across TTY & HEX (case-insensitive)
        let hits = term.find_matches("gmr", true, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].row, 0);
        assert_eq!(hits[0].col_start, 11);
        assert_eq!(hits[0].col_end, 14);

        let hex_hits = term.find_matches("0d 0a", false, true);
        assert_eq!(hex_hits.len(), 2);

        // Verify O(1) uniform_origin_at fast path & O(1) max_visual_cols eviction recomputation
        assert_eq!(term.uniform_origin_at(0, false, false), None); // mixed RX + TX on row 0
        assert_eq!(
            term.uniform_origin_at(1, false, false),
            Some(ByteOrigin::Rx)
        );

        let mut capped = TerminalScreen::new(100);
        capped.feed_bytes_with_origin(&b"X".repeat(120), CharEncoding::Utf8, ByteOrigin::Tx);
        capped.feed_bytes_with_origin(b"\n", CharEncoding::Utf8, ByteOrigin::Tx);
        assert_eq!(
            capped.uniform_origin_at(0, false, false),
            Some(ByteOrigin::Tx)
        );
        assert!(capped.max_visual_cols(false) >= 120);
        for _ in 0..105 {
            capped.feed_bytes_with_origin(b"short\n", CharEncoding::Utf8, ByteOrigin::Rx);
        }
        assert!(
            capped.max_visual_cols(false) < 20,
            "Cached max width must recompute downward when longest line is evicted"
        );
    }

    #[test]
    fn wraps_tty_cjk_and_hex_on_byte_boundaries_consistently() {
        let mut term = TerminalScreen::default();
        term.feed_bytes(b"0123456789\r\n", CharEncoding::Utf8);
        term.feed_bytes("你好世界AB\r\n".as_bytes(), CharEncoding::Utf8);
        term.feed_bytes(b"abcd", CharEncoding::Utf8); // active line (exact 4 cols)

        // ASCII 10 chars with max_cols = 4 -> 3 rows: "0123", "4567", "89"
        let r0 = wrap_tty_char_ranges(&term.line_at(0, false), 4);
        assert_eq!(r0, vec![(0, 4), (4, 8), (8, 10)]);
        assert_eq!(term.tty_wrapped_row_count(0, 4, true), r0.len());

        // CJK "你好世界AB" with max_cols = 5 -> "你好" (4 cols), "世界A" (5 cols), "B" (1 col)
        let r1 = wrap_tty_char_ranges(&term.line_at(1, false), 5);
        assert_eq!(r1, vec![(0, 2), (2, 5), (5, 6)]);
        assert_eq!(term.tty_wrapped_row_count(1, 5, true), r1.len());

        // Active line "abcd" (4 cols) + cursor '▋' (1 col) at max_cols = 4 -> wraps to 2 rows!
        let r2_cursor = wrap_tty_char_ranges(&term.line_at(2, true), 4);
        assert_eq!(r2_cursor, vec![(0, 4), (4, 5)]);
        assert_eq!(term.tty_wrapped_row_count(2, 4, true), r2_cursor.len());
        assert_eq!(term.tty_wrapped_row_count(2, 4, false), 1);

        // HEX wrapping: 12 bytes ("30 31 ... 0D 0A", len = 35) at 4 bytes/row -> 3 clean byte-aligned rows
        let hex0 = term.hex_line_at(0);
        let hr0 = wrap_hex_char_ranges(hex0.len(), 4);
        assert_eq!(hr0, vec![(0, 11), (12, 23), (24, 35)]);
        assert_eq!(term.hex_wrapped_row_count(0, 4), hr0.len());
        for &(lo, hi) in &hr0 {
            let slice = &hex0[lo..hi];
            assert!(!slice.starts_with(' ') && !slice.ends_with(' '));
            assert_eq!((slice.len() + 1) % 3, 0);
        }
    }
}
