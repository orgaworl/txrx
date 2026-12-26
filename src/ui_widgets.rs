//! Compact, flat monochrome UI primitives and uniform-height display row builders.

use crate::framing::{EntryKind, LogEntry};
use crate::protocol::{CharEncoding, DisplayMode};
use crate::theme::Palette;
use gpui::{
    Corner, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, anchored, deferred, div, point, px,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Secondary,
    Primary,
    Danger,
    Warning,
    ActiveToggle,
    Ghost,
}

/// Compact 1px-bordered flat control button (`22px` default height).
pub fn flat_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    disabled: bool,
    palette: Palette,
) -> Stateful<Div> {
    let (bg, hover_bg, border, fg) = match variant {
        ButtonVariant::Secondary => (
            palette.bg_surface,
            palette.bg_hover,
            palette.border,
            palette.text_primary,
        ),
        ButtonVariant::Primary => (
            palette.accent,
            palette.accent_hover,
            palette.accent,
            palette.accent_fg,
        ),
        ButtonVariant::Danger => (
            palette.danger,
            palette.danger_hover,
            palette.danger,
            gpui::white(),
        ),
        ButtonVariant::Warning => (
            palette.warning,
            palette.warning,
            palette.warning,
            gpui::white(),
        ),
        ButtonVariant::ActiveToggle => (
            palette.accent,
            palette.accent_hover,
            palette.accent,
            palette.accent_fg,
        ),
        ButtonVariant::Ghost => (
            gpui::transparent_black(),
            palette.bg_hover,
            gpui::transparent_black(),
            palette.text_secondary,
        ),
    };

    let mut el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(7.))
        .h(px(22.))
        .rounded(px(3.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(if disabled { palette.text_muted } else { fg })
        .text_size(px(11.5))
        .whitespace_nowrap();

    if disabled {
        el = el.opacity(0.45);
    } else {
        el = el
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(palette.bg_active));
    }

    el.child(label.into())
}

/// Recessed segmented control track wrapping 2+ joined options cleanly.
pub fn segmented_track(palette: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .p(px(1.5))
        .gap(px(1.))
        .h(px(24.))
        .rounded(px(4.))
        .bg(palette.bg_track)
        .border_1()
        .border_color(palette.border)
}

/// Single option pill inside a [`segmented_track`].
pub fn segmented_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    palette: Palette,
) -> Stateful<Div> {
    let mut item = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(7.))
        .h_full()
        .rounded(px(2.5))
        .text_size(px(11.))
        .whitespace_nowrap()
        .bg(if active {
            palette.seg_active_bg
        } else {
            gpui::transparent_black()
        })
        .text_color(if disabled {
            palette.text_muted
        } else if active {
            palette.seg_active_fg
        } else {
            palette.text_secondary
        });

    if disabled {
        item = item.opacity(0.45);
    } else {
        item = item.cursor_pointer().hover(move |s| {
            if active {
                s.bg(palette.seg_active_bg)
            } else {
                s.text_color(palette.text_primary)
            }
        });
    }

    item.child(label.into())
}

/// Ultra-compact micro signal indicator for the footer or serial popover.
pub fn signal_pill(
    id: impl Into<ElementId>,
    name: &'static str,
    active: bool,
    interactive: bool,
    palette: Palette,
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
        .px(px(4.))
        .h(px(16.))
        .rounded(px(2.))
        .text_size(px(10.5))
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

/// Wraps floating dropdown content in a high-priority deferred anchored overlay.
pub fn floating_menu(
    id: impl Into<ElementId>,
    width: f32,
    max_height: f32,
    open_upward: bool,
    palette: Palette,
    content: Div,
) -> impl IntoElement {
    let (corner, offset_y) = if open_upward {
        (Corner::BottomLeft, px(-3.))
    } else {
        (Corner::TopLeft, px(3.))
    };

    deferred(
        anchored()
            .anchor(corner)
            .offset(point(px(0.), offset_y))
            .snap_to_window_with_margin(px(6.))
            .child(
                div()
                    .id(id)
                    .debug_selector(|| "menu-overlay".to_string())
                    .occlude()
                    .w(px(width))
                    .max_h(px(max_height))
                    .overflow_y_scroll()
                    .bg(palette.bg_surface)
                    .border_1()
                    .border_color(palette.border_focus)
                    .rounded(px(4.))
                    .py_1()
                    .child(content),
            ),
    )
    .with_priority(50)
}

/// Pre-formatted uniform-height row in the virtualized terminal monitor list.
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
