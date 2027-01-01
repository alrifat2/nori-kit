use gpui::{
    ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, FontWeight, KeyDownEvent,
    Pixels, Render, SharedString, Size, Window, div, prelude::*, px, rgba, size,
};
use nori_core::link::is_web_link;

use crate::editor::{
    BUTTON_SIZE, EditorClosed, PADDING, TOOLBAR, area, button, faded_in, panel, toolbar,
};

const WIDTH: f32 = 440.0;
const TITLE_HEIGHT: f32 = 18.0;
const LIST_TOP: f32 = PADDING + TITLE_HEIGHT + 10.0;
const ROW_HEIGHT: f32 = 76.0;
const MOST_ROWS: usize = 4;
const LINES: usize = 3;

pub fn codes_window(count: usize) -> Size<Pixels> {
    let rows = count.clamp(1, MOST_ROWS) as f32;
    size(px(WIDTH), px(LIST_TOP + ROW_HEIGHT * rows + TOOLBAR))
}

pub struct CodesEditor {
    codes: Vec<SharedString>,
    status: SharedString,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for CodesEditor {}

impl CodesEditor {
    pub fn new(
        codes: Vec<String>,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            codes: codes.into_iter().map(SharedString::from).collect(),
            status: SharedString::default(),
            focus,
            animates,
        }
    }

    pub fn status(&self) -> SharedString {
        self.status.clone()
    }

    fn copy(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(code) = self.codes.get(index) {
            cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
            self.status = "Copied".into();
            cx.notify();
        }
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(code) = self.codes.get(index).filter(|code| is_web_link(code)) {
            cx.open_url(code);
            cx.emit(EditorClosed);
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(EditorClosed),
            "c" if event.keystroke.modifiers.platform => self.copy(0, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let code = self.codes[index].clone();
        let can_open = is_web_link(&code);
        div()
            .id(index)
            .h(px(ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.0))
                    .text_color(rgba(0xffffffe6))
                    .line_clamp(LINES)
                    .text_ellipsis()
                    .child(code),
            )
            .child(
                button("copy", include_bytes!("../assets/lucide/copy.svg"), true)
                    .size(px(BUTTON_SIZE))
                    .flex_shrink_0()
                    .on_click(cx.listener(move |editor, _, _, cx| editor.copy(index, cx))),
            )
            .when(can_open, |row| {
                row.child(
                    button(
                        "open",
                        include_bytes!("../assets/lucide/external-link.svg"),
                        true,
                    )
                    .flex_shrink_0()
                    .on_click(cx.listener(move |editor, _, _, cx| editor.open(index, cx))),
                )
            })
    }
}

impl Render for CodesEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = WIDTH - PADDING * 2.0;
        let count = self.codes.len();
        let title = if count == 1 {
            "QR code".into()
        } else {
            format!("{count} QR codes")
        };
        let rows: Vec<_> = (0..count).map(|index| self.row(index, cx)).collect();
        let shown = count.clamp(1, MOST_ROWS) as f32;
        let panel = panel("codes-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(
                area(PADDING, PADDING, width, TITLE_HEIGHT)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffe6))
                    .child(title),
            )
            .child(
                area(PADDING, LIST_TOP, width, ROW_HEIGHT * shown)
                    .id("codes")
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorClosed))),
                self.status(),
                None,
                div().id("nothing"),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "codes_editor_test.rs"]
mod tests;
