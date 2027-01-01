use std::time::Duration;

use gpui::{
    Context, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Render, Task, Window, div,
    prelude::*, px, rgb, rgba,
};

use nori_platform_macos::backdrop::HiddenCursor;

use crate::editor::EditorClosed;

const HINT_TIME: Duration = Duration::from_secs(3);

pub struct CleanScreen {
    shows_hint: bool,
    _cursor: Option<HiddenCursor>,
    focus: FocusHandle,
    _hiding: Task<()>,
}

impl EventEmitter<EditorClosed> for CleanScreen {}

impl CleanScreen {
    pub fn new(cursor: Option<HiddenCursor>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let hiding = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(HINT_TIME).await;
            let _ = view.update(cx, |view, cx| {
                view.shows_hint = false;
                cx.notify();
            });
        });
        Self {
            shows_hint: true,
            _cursor: cursor,
            focus,
            _hiding: hiding,
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(EditorClosed);
        }
        cx.stop_propagation();
    }
}

impl Render for CleanScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("clean-screen")
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorClosed)))
            .bg(rgb(0x000000))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(15.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(0xffffff80))
            .when(self.shows_hint, |screen| {
                screen.child("Press Esc or click when you're done")
            })
    }
}

#[cfg(test)]
#[path = "clean_screen_test.rs"]
mod tests;
