//! Domain-specific UART micro-widgets and uniform-height display row builders.

use crate::framing::{EntryKind, LogEntry};
use crate::protocol::{CharEncoding, DisplayMode};
use crate::theme::SerialPalette;
use gpui_kit::{
    Div, ElementId, InteractiveElement, ParentElement, Stateful, Styled, div, px, rems,
    transparent_black,
};

/// Ultra-compact hardware modem line indicator (`DTR`, `RTS`, `CTS`, `DSR`).
pub fn signal_pill(
    id: impl Into<ElementId>,
    name: &'static str,
    active: bool,
    interactive: bool,
    palette: SerialPalette,
) -> Stateful<Div> {
    let dot_color = if active {
        palette.success
    } else {
        palette.text_muted.opacity(0.4)
    };

    let mut pill = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(3.))
        .px(px(5.))
        .h(rems(1.15))
        .rounded(px(5.))
        .border_1()
        .border_color(if active {
            palette.success.opacity(0.38)
        } else {
            palette.border.opacity(0.75)
        })
        .bg(if active {
            palette.success.opacity(0.11)
        } else {
            transparent_black()
        })
        .text_size(rems(0.64))
        .text_color(if active {
            palette.text_primary
        } else {
            palette.text_muted
        });

    if interactive {
        pill = pill.cursor_pointer().hover(move |s| s.bg(palette.bg_hover));
    }

    pill.child(div().size(px(5.)).rounded(px(2.5)).bg(dot_color))
        .child(name)
}

/// Pre-formatted uniform-height row in the virtualized framed serial monitor list.
#[derive(Debug, Clone)]
pub struct DisplayRow {
    pub entry_id: u64,
    pub is_continuation: bool,
    pub timestamp: String,
    pub kind: EntryKind,
    pub text: String,
    pub byte_len: usize,
}

/// Converts a [`LogEntry`] into one or more uniform-height [`DisplayRow`]s (UTF-8 convenience).
pub fn build_display_rows_for_entry(
    entry: &LogEntry,
    mode: DisplayMode,
    show_control_tokens: bool,
    word_wrap: bool,
    wrap_chars: usize,
) -> Vec<DisplayRow> {
    build_display_rows_encoded(
        entry,
        mode,
        CharEncoding::Utf8,
        show_control_tokens,
        word_wrap,
        wrap_chars,
    )
}

/// Converts a [`LogEntry`] into one or more uniform-height [`DisplayRow`]s decoded with `encoding`.
pub fn build_display_rows_encoded(
    entry: &LogEntry,
    mode: DisplayMode,
    encoding: CharEncoding,
    show_control_tokens: bool,
    word_wrap: bool,
    wrap_chars: usize,
) -> Vec<DisplayRow> {
    let body = entry.render_body_encoded(mode, encoding, show_control_tokens);
    let ts = entry.format_time();

    if !word_wrap || body.chars().count() <= wrap_chars.max(24) {
        return vec![DisplayRow {
            entry_id: entry.id,
            is_continuation: false,
            timestamp: ts,
            kind: entry.kind,
            text: body,
            byte_len: entry.bytes.len(),
        }];
    }

    let limit = wrap_chars.max(24);
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut count = 0usize;

    for ch in body.chars() {
        current.push(ch);
        count += 1;
        if count >= limit {
            rows.push(DisplayRow {
                entry_id: entry.id,
                is_continuation: !rows.is_empty(),
                timestamp: if rows.is_empty() {
                    ts.clone()
                } else {
                    String::new()
                },
                kind: entry.kind,
                text: std::mem::take(&mut current),
                byte_len: entry.bytes.len(),
            });
            count = 0;
        }
    }

    if !current.is_empty() || rows.is_empty() {
        rows.push(DisplayRow {
            entry_id: entry.id,
            is_continuation: !rows.is_empty(),
            timestamp: if rows.is_empty() { ts } else { String::new() },
            kind: entry.kind,
            text: current,
            byte_len: entry.bytes.len(),
        });
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    #[test]
    fn wraps_long_entries_into_uniform_continuation_rows() {
        let entry = LogEntry {
            id: 7,
            timestamp: Local::now(),
            kind: EntryKind::Rx,
            bytes: vec![b'A'; 95],
            note: None,
        };

        let unwrapped = build_display_rows_for_entry(&entry, DisplayMode::Ascii, false, false, 40);
        assert_eq!(unwrapped.len(), 1);
        assert!(!unwrapped[0].is_continuation);

        let wrapped = build_display_rows_for_entry(&entry, DisplayMode::Ascii, false, true, 40);
        assert_eq!(wrapped.len(), 3);
        assert!(!wrapped[0].is_continuation);
        assert!(!wrapped[0].timestamp.is_empty());
        assert!(wrapped[1].is_continuation);
        assert!(wrapped[1].timestamp.is_empty());
        assert_eq!(wrapped[0].text.len(), 40);
        assert_eq!(wrapped[1].text.len(), 40);
        assert_eq!(wrapped[2].text.len(), 15);
    }
}
