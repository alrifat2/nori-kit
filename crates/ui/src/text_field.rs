use std::ops::Range;

use gpui::{
    Bounds, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Render, SharedString, UTF16Selection,
    Window, canvas, div, prelude::*, px, rgba,
};

const LONGEST: usize = 40;
const LONGEST_FROM_LEFT: usize = 22;

pub struct TextChanged;

pub struct TextField {
    label: SharedString,
    text: String,
    composing: String,
    longest: usize,
    is_small: bool,
    focus: FocusHandle,
}

impl EventEmitter<TextChanged> for TextField {}

impl TextField {
    pub fn new(label: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            label: label.into(),
            text: String::new(),
            composing: String::new(),
            longest: LONGEST,
            is_small: false,
            focus: cx.focus_handle(),
        }
    }

    pub fn holding(mut self, longest: usize) -> Self {
        self.longest = longest;
        self
    }

    pub fn small(mut self) -> Self {
        self.is_small = true;
        self
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn text(&self) -> String {
        format!("{}{}", self.text, self.composing)
    }

    fn change(&mut self, change: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        change(self);
        cx.emit(TextChanged);
        cx.notify();
    }

    fn add(&mut self, text: &str, cx: &mut Context<Self>) {
        self.change(
            |field| {
                field.composing.clear();
                let room = field.longest.saturating_sub(field.text.chars().count());
                let typed = text.chars().filter(|letter| !letter.is_control());
                field.text.extend(typed.take(room));
            },
            cx,
        );
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            cx.stop_propagation();
            return;
        }
        let command = event.keystroke.modifiers.platform;
        match event.keystroke.key.as_str() {
            "backspace" if command => self.change(|field| field.text.clear(), cx),
            "backspace" => self.change(
                |field| {
                    field.text.pop();
                },
                cx,
            ),
            "v" if command => {
                let copied = cx.read_from_clipboard().and_then(|item| item.text());
                self.add(&copied.unwrap_or_default(), cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let typed = self.text().encode_utf16().count();
        Some(UTF16Selection {
            range: typed..typed,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let start = self.text.encode_utf16().count();
        let length = self.composing.encode_utf16().count();
        (length > 0).then(|| start..start + length)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let composed = std::mem::take(&mut self.composing);
        self.add(&composed, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(|field| field.composing = text.to_owned(), cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let focus = self.focus.clone();
        let is_focused = focus.is_focused(window);
        let text = self.text();
        let is_empty = text.is_empty();
        let is_long = text.chars().count() > LONGEST_FROM_LEFT;
        let caret = div()
            .flex_shrink_0()
            .w(px(1.5))
            .h(px(if self.is_small { 15.0 } else { 18.0 }))
            .when(is_focused, |caret| caret.bg(rgba(0x0a84ffff)));
        let border = if is_focused {
            rgba(0x0a84ffcc)
        } else {
            rgba(0xffffff26)
        };
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|field, _, window, cx| {
                    field.focus.focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .cursor(CursorStyle::IBeam)
            .px(px(if self.is_small { 10.0 } else { 12.0 }))
            .overflow_hidden()
            .flex()
            .items_center()
            .when(is_long, |field| field.justify_end())
            .rounded(px(9.0))
            .bg(rgba(0xffffff1a))
            .border_1()
            .border_color(border)
            .text_size(px(if self.is_small { 13.0 } else { 15.0 }))
            .text_color(rgba(0xffffffff))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let handler = ElementInputHandler::new(bounds, view);
                        window.handle_input(&focus, handler, cx);
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(!is_empty, |field| {
                field.child(div().flex_shrink_0().whitespace_nowrap().child(text))
            })
            .child(caret)
            .when(is_empty, |field| {
                let label = div().text_color(rgba(0xffffff66));
                field.child(label.child(self.label.clone()))
            })
    }
}

#[cfg(test)]
#[path = "text_field_test.rs"]
mod tests;
