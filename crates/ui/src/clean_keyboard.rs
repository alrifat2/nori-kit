use gpui::{
    Context, CursorStyle, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Pixels, Render,
    Size, Window, div, prelude::*, px, rgba, size, svg,
};
use nori_platform_macos::keyboard::KeyboardLock;

use crate::editor::{EditorClosed, faded_in, panel, text_button};

pub fn clean_keyboard_window() -> Size<Pixels> {
    size(px(360.0), px(190.0))
}

pub struct CleanKeyboard {
    _lock: Option<KeyboardLock>,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for CleanKeyboard {}

impl CleanKeyboard {
    pub fn new(
        lock: Option<KeyboardLock>,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            _lock: lock,
            focus,
            animates,
        }
    }
}

impl Render for CleanKeyboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = panel("clean-keyboard")
            .track_focus(&self.focus)
            .on_key_down(|_: &KeyDownEvent, _, cx| cx.stop_propagation())
            .cursor(CursorStyle::Arrow)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(rgba(0xffffffe6))
            .child(
                svg()
                    .data(include_bytes!("../assets/lucide/keyboard.svg"))
                    .size(px(32.0))
                    .text_color(rgba(0xffffffff)),
            )
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Keyboard locked"),
            )
            .child(
                div()
                    .pb_2()
                    .text_size(px(12.0))
                    .text_color(rgba(0xffffffa6))
                    .child("Wipe away, then click Unlock."),
            )
            .child(
                text_button("unlock", "Unlock")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorClosed))),
            );
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "clean_keyboard_test.rs"]
mod tests;
