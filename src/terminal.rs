//! Interactive VT100/ANSI-lite serial terminal screen buffer for Terminal Mode.

use crate::protocol::{CharEncoding, decode_bytes_with_encoding};
use std::collections::VecDeque;

const DEFAULT_MAX_TERMINAL_LINES: usize = 5_000;
const MAX_LINE_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnsiState {
    Ground,
    Escape,
    Csi,
}

/// Interactive line-oriented terminal emulator handling `\r`, `\n`, `\x08`, `\t`,
/// ANSI CSI SGR color stripping, `\x1b[2J` screen clear, and `\x1b[K` erase-to-EOL.
#[derive(Debug)]
pub struct TerminalScreen {
    lines: VecDeque<String>,
    active_line: Vec<char>,
    cursor_col: usize,
    max_lines: usize,
    ansi_state: AnsiState,
    csi_params: String,
    pending_multibyte: Vec<u8>,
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
            cursor_col: 0,
            max_lines: max_lines.max(100),
            ansi_state: AnsiState::Ground,
            csi_params: String::with_capacity(16),
            pending_multibyte: Vec::with_capacity(8),
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.active_line.clear();
        self.cursor_col = 0;
        self.ansi_state = AnsiState::Ground;
        self.csi_params.clear();
        self.pending_multibyte.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.active_line.is_empty()
    }

    /// Feeds incoming raw UART bytes, decoding with `encoding` while preserving
    /// split multi-byte UTF-8 / UTF-16 trailing fragments across OS read chunks.
    pub fn feed_bytes(&mut self, chunk: &[u8], encoding: CharEncoding) {
        if chunk.is_empty() {
            return;
        }

        self.pending_multibyte.extend_from_slice(chunk);
        let split_at = complete_encoding_prefix_len(&self.pending_multibyte, encoding);
        if split_at == 0 {
            if self.pending_multibyte.len() >= 8 {
                let raw = std::mem::take(&mut self.pending_multibyte);
                let text = decode_bytes_with_encoding(&raw, encoding);
                self.feed_str(&text);
            }
            return;
        }

        let complete: Vec<u8> = self.pending_multibyte.drain(..split_at).collect();
        let text = decode_bytes_with_encoding(&complete, encoding);
        self.feed_str(&text);
    }

    pub fn feed_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.process_char(ch);
        }
    }

    fn process_char(&mut self, ch: char) {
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
                        }
                    }
                }
                '\t' => {
                    let spaces = 4 - (self.cursor_col % 4);
                    for _ in 0..spaces {
                        self.put_printable(' ');
                    }
                }
                '\x07' | '\0' => {}
                c if c.is_control() => {}
                c => self.put_printable(c),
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

    fn put_printable(&mut self, ch: char) {
        if self.cursor_col >= MAX_LINE_CHARS {
            self.commit_active_line();
        }
        if self.cursor_col < self.active_line.len() {
            self.active_line[self.cursor_col] = ch;
        } else {
            while self.active_line.len() < self.cursor_col {
                self.active_line.push(' ');
            }
            self.active_line.push(ch);
        }
        self.cursor_col += 1;
    }

    fn commit_active_line(&mut self) {
        let line: String = self.active_line.iter().collect();
        self.lines.push_back(line);
        while self.lines.len() > self.max_lines {
            self.lines.pop_front();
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
                    self.cursor_col = 0;
                }
            }
            'K' => {
                // Erase in Line: ESC[K or ESC[0K erases from cursor to end of line
                if self.csi_params.is_empty() || self.csi_params == "0" {
                    self.active_line.truncate(self.cursor_col);
                } else if self.csi_params == "2" {
                    self.active_line.clear();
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
        if show_cursor_line || !self.active_line.is_empty() {
            self.lines.len() + 1
        } else {
            self.lines.len()
        }
    }

    /// Renders line `index`, optionally inserting a block cursor glyph on the active bottom line.
    pub fn line_at(&self, index: usize, show_cursor: bool) -> String {
        if index < self.lines.len() {
            return self.lines[index].clone();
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

    pub fn export_all_text(&self) -> String {
        let mut out = String::with_capacity(self.lines.len() * 40);
        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }
        if !self.active_line.is_empty() {
            let tail: String = self.active_line.iter().collect();
            out.push_str(&tail);
            out.push('\n');
        }
        out
    }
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
    }
}
