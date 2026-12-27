//! Hidden IME/keyboard capture entity powering live keystroke transmission in Terminal Mode.

use super::{
    TermBackspace, TermCopyAll, TermCtrlC, TermCtrlD, TermCtrlZ, TermDown, TermEnter, TermLeft,
    TermPaste, TermRight, TermTab, TermUp,
};
use gpui::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, ParentElement, Pixels, Point, Render, Style, Styled, Subscription,
    UTF16Selection, Window, div, px, size,
};
use std::ops::Range;

/// Hidden IME/keyboard capture entity powering real-time keystroke transmission in Terminal Mode.
#[derive(Debug, Clone)]
pub enum TerminalInputEvent {
    SendText(String),
    SendRaw(&'static [u8]),
    SendEnter,
    CopyTranscript,
}

pub struct TerminalInputCapture {
    focus_handle: FocusHandle,
    marked_text: String,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TerminalInputEvent> for TerminalInputCapture {}

impl Focusable for TerminalInputCapture {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalInputCapture {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        // Critical: notify on focus/blur so GPUI repaints TerminalInputHook and registers
        // `window.handle_input(&focus_handle, ...)` with macOS/Linux/Windows text input immediately.
        let _subscriptions = vec![
            cx.on_focus(&focus_handle, window, |_, _, cx| cx.notify()),
            cx.on_blur(&focus_handle, window, |_, _, cx| cx.notify()),
        ];
        Self {
            focus_handle,
            marked_text: String::new(),
            _subscriptions,
        }
    }
}

impl EntityInputHandler for TerminalInputCapture {
    fn text_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let len = self.marked_text.encode_utf16().count();
        actual_range.replace(0..len);
        Some(self.marked_text.clone())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self.marked_text.encode_utf16().count();
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if self.marked_text.is_empty() {
            None
        } else {
            Some(0..self.marked_text.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_text.clear();
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text.clear();
        if !new_text.is_empty() {
            cx.emit(TerminalInputEvent::SendText(new_text.to_string()));
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = new_text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, size(px(2.), px(16.))))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}

struct TerminalInputHook {
    capture: Entity<TerminalInputCapture>,
}

impl IntoElement for TerminalInputHook {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TerminalInputHook {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(1.).into();
        style.size.height = px(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.capture.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.capture.clone()),
            cx,
        );
    }
}

impl Render for TerminalInputCapture {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("TerminalCapture")
            .track_focus(&self.focus_handle)
            .size(px(1.))
            .on_action(cx.listener(|_, _: &TermEnter, _, cx| {
                cx.emit(TerminalInputEvent::SendEnter);
            }))
            .on_action(cx.listener(|_, _: &TermBackspace, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x08]));
            }))
            .on_action(cx.listener(|_, _: &TermTab, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\t"));
            }))
            .on_action(cx.listener(|_, _: &TermUp, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[A"));
            }))
            .on_action(cx.listener(|_, _: &TermDown, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[B"));
            }))
            .on_action(cx.listener(|_, _: &TermLeft, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[D"));
            }))
            .on_action(cx.listener(|_, _: &TermRight, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(b"\x1b[C"));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlC, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x03]));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlD, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x04]));
            }))
            .on_action(cx.listener(|_, _: &TermCtrlZ, _, cx| {
                cx.emit(TerminalInputEvent::SendRaw(&[0x1a]));
            }))
            .on_action(cx.listener(|_, _: &TermPaste, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text())
                    && !text.is_empty()
                {
                    cx.emit(TerminalInputEvent::SendText(text));
                }
            }))
            .on_action(cx.listener(|_, _: &TermCopyAll, _, cx| {
                cx.emit(TerminalInputEvent::CopyTranscript);
            }))
            .child(TerminalInputHook {
                capture: cx.entity(),
            })
    }
}
