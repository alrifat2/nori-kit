use gpui::{
    Context, CursorStyle, Div, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, SharedString, Window, div, prelude::*,
    px, rgba,
};
use nori_core::capture::{CaptureKind, CaptureTarget, Frame, ScreenWindow, window_at};
use nori_platform_macos::input::Screen;

use crate::editor::{area, follow_mouse};

const LABEL_HEIGHT: f32 = 22.0;
const LABEL_WIDTH: f32 = 110.0;
const HINT_TOP: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SelectorEvent {
    Picked(CaptureTarget),
    Cancelled,
}

pub struct Selector {
    screen: Screen,
    windows: Option<Vec<ScreenWindow>>,
    hint: SharedString,
    start: Option<(f64, f64)>,
    pointer: Option<(f64, f64)>,
    focus: FocusHandle,
}

impl EventEmitter<SelectorEvent> for Selector {}

impl Selector {
    pub fn new(
        screen: Screen,
        kind: CaptureKind,
        windows: Vec<ScreenWindow>,
        hint: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            screen,
            windows: (kind == CaptureKind::Window).then_some(windows),
            hint: hint.into(),
            start: None,
            pointer: None,
            focus,
        }
    }

    pub fn frame(&self) -> Option<Frame> {
        if let Some(windows) = &self.windows {
            return Some(window_at(windows, self.pointer?)?.frame);
        }
        Frame::between(self.start?, self.pointer?).inside(self.screen.width, self.screen.height)
    }

    fn pressed(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let position = place(event.position);
        self.pointer = Some(position);
        let Some(windows) = &self.windows else {
            self.start = Some(position);
            cx.notify();
            return;
        };
        if let Some(window) = window_at(windows, position) {
            cx.emit(SelectorEvent::Picked(CaptureTarget::Window {
                id: window.id,
            }));
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.pointer = Some(place(event.position));
        if self.start.is_some() || self.windows.is_some() {
            cx.notify();
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame();
        if self.start.take().is_none() {
            return;
        }
        cx.notify();
        if let Some(frame) = frame.filter(Frame::is_big_enough) {
            cx.emit(SelectorEvent::Picked(CaptureTarget::Area {
                display: self.screen.display_id,
                frame,
            }));
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(SelectorEvent::Cancelled);
        }
        cx.stop_propagation();
    }

    fn shades(&self, frame: Frame) -> [Div; 4] {
        let (width, height) = (self.screen.width as f32, self.screen.height as f32);
        let (x, y) = (frame.x as f32, frame.y as f32);
        let (right, bottom) = (x + frame.width as f32, y + frame.height as f32);
        [
            area(0.0, 0.0, width, y),
            area(0.0, bottom, width, height - bottom),
            area(0.0, y, x, bottom - y),
            area(right, y, width - right, bottom - y),
        ]
        .map(|shade| shade.bg(rgba(0x00000073)))
    }

    fn label(&self, frame: Frame) -> Div {
        let (right, bottom) = (
            (frame.x + frame.width) as f32,
            (frame.y + frame.height) as f32,
        );
        let below = bottom + 6.0;
        let top = if below + LABEL_HEIGHT > self.screen.height as f32 {
            bottom - LABEL_HEIGHT - 6.0
        } else {
            below
        };
        area(
            (right - LABEL_WIDTH).max(6.0),
            top,
            LABEL_WIDTH,
            LABEL_HEIGHT,
        )
        .flex()
        .justify_end()
        .child(
            pill()
                .h_full()
                .px(px(8.0))
                .text_size(px(11.0))
                .child(format!("{:.0} × {:.0}", frame.width, frame.height)),
        )
    }
}

fn place(position: Point<Pixels>) -> (f64, f64) {
    (position.x.as_f32().into(), position.y.as_f32().into())
}

fn pill() -> Div {
    div()
        .flex()
        .items_center()
        .rounded(px(11.0))
        .bg(rgba(0x1c1c1ef2))
        .border_1()
        .border_color(rgba(0xffffff33))
        .text_color(rgba(0xffffffe6))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
}

impl Render for Selector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picks_windows = self.windows.is_some();
        let screen = div()
            .id("selector")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, _, _, cx| cx.emit(SelectorEvent::Cancelled)),
            )
            .cursor(if picks_windows {
                CursorStyle::PointingHand
            } else {
                CursorStyle::Crosshair
            })
            .child(follow_mouse(Self::moved, Self::released, cx));
        let screen = match self.frame() {
            Some(frame) => screen
                .children(self.shades(frame))
                .child(
                    area(
                        frame.x as f32,
                        frame.y as f32,
                        frame.width as f32,
                        frame.height as f32,
                    )
                    .bg(if picks_windows {
                        rgba(0x0a84ff33)
                    } else {
                        rgba(0xffffff05)
                    })
                    .border_1()
                    .border_color(rgba(0xffffffe6)),
                )
                .child(self.label(frame)),
            None => screen.bg(rgba(0x00000040)),
        };
        screen.when(self.start.is_none(), |screen| {
            screen.child(
                div()
                    .absolute()
                    .top(px(HINT_TOP))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        pill()
                            .h(px(32.0))
                            .px(px(14.0))
                            .rounded(px(16.0))
                            .text_size(px(13.0))
                            .child(self.hint.clone()),
                    ),
            )
        })
    }
}

#[cfg(test)]
#[path = "selector_test.rs"]
mod tests;
