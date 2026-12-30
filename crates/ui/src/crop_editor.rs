use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc};
use gpui::{
    Animation, AnimationExt, Context, CursorStyle, Div, EventEmitter, FocusHandle, FontWeight,
    Image, ImageFormat, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ObjectFit, Pixels, Point, Render, SharedString, Size, Stateful, Window, canvas, div,
    ease_in_out, img, point, prelude::*, px, rgba, size, svg,
};
use nori_core::{
    crop::{CropFrame, CropGrip, CropShape, PixelSize},
    job::{Job, JobEvent},
    tool::{Plan, Tool, ToolError},
};
use nori_tools::images::crop::{CropImage, CropSource};

use crate::motion::{GLIDE_TIME, Glide};

const PADDING: f32 = 20.0;
const TOOLBAR: f32 = 48.0;
const SMALLEST_WIDTH: f32 = 460.0;
const SCREEN_SHARE: f32 = 0.7;
const LONGEST_SMALL_IMAGE: f32 = 320.0;
const GRIP_REACH: f32 = 12.0;
const SMALLEST_CROP: f32 = 16.0;
const CORNER_LENGTH: f32 = 18.0;
const CORNER_WIDTH: f32 = 3.0;
const BUTTON_SIZE: f32 = 32.0;
const SHAPE_WIDTH: f32 = 44.0;
const SHAPE_HEIGHT: f32 = 26.0;
const FADE_TIME: Duration = Duration::from_millis(180);
const SAVED_TIME: Duration = Duration::from_millis(600);
const HINT: &str = "Drag to crop";

#[derive(Debug, Clone, PartialEq)]
pub struct CropRequest(pub CropSource);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorLayout {
    pub window: Size<Pixels>,
    scale: f32,
    left: f32,
}

impl EditorLayout {
    pub fn new(image: PixelSize, screen: Size<f32>) -> Self {
        let (width, height) = (image.width as f32, image.height as f32);
        let room_x = screen.width * SCREEN_SHARE - PADDING * 2.0;
        let room_y = screen.height * SCREEN_SHARE - PADDING - TOOLBAR;
        let scale = (room_x / width)
            .min(room_y / height)
            .min((LONGEST_SMALL_IMAGE / width.max(height)).max(1.0));
        let window_width = (width * scale + PADDING * 2.0).max(SMALLEST_WIDTH);
        Self {
            window: size(
                px(window_width),
                px(height * scale + PADDING + TOOLBAR + PADDING / 2.0),
            ),
            scale,
            left: (window_width - width * scale) / 2.0,
        }
    }

    pub fn position(self, x: f32, y: f32) -> Point<Pixels> {
        point(px(self.left + x * self.scale), px(PADDING + y * self.scale))
    }

    fn to_image(self, position: Point<Pixels>) -> (f32, f32) {
        (
            (position.x.as_f32() - self.left) / self.scale,
            (position.y.as_f32() - PADDING) / self.scale,
        )
    }
}

struct Drag {
    grip: CropGrip,
    start: (f32, f32),
    frame: CropFrame,
}

enum Stage {
    Editing,
    Planning,
    Saving(Job),
    Closing,
}

pub struct EditorClosed;

pub struct CropEditor {
    path: PathBuf,
    size: PixelSize,
    image: Arc<Image>,
    shape: CropShape,
    shape_highlight: Glide,
    layout: EditorLayout,
    frame: CropFrame,
    previous_frame: CropFrame,
    frame_change: Glide,
    drag: Option<Drag>,
    hovered: Option<CropGrip>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for CropEditor {}

impl CropEditor {
    pub fn new(
        request: CropRequest,
        layout: EditorLayout,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let CropRequest(source) = request;
        let image = Arc::new(Image::from_bytes(ImageFormat::Png, source.preview_png));
        cx.on_release(|editor, cx| editor.image.clone().remove_asset(cx))
            .detach();
        let frame = CropFrame::largest(source.size, None);
        Self {
            path: source.path,
            size: source.size,
            image,
            shape: CropShape::Free,
            shape_highlight: Glide::resting(0.0),
            layout,
            frame,
            previous_frame: frame,
            frame_change: Glide::resting(1.0),
            drag: None,
            hovered: None,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn frame(&self) -> CropFrame {
        self.frame
    }

    pub fn choose_shape(&mut self, shape: CropShape, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Editing) || shape == self.shape {
            return;
        }
        let now = Instant::now();
        let length = if self.animates {
            GLIDE_TIME
        } else {
            Duration::ZERO
        };
        self.shape = shape;
        self.message = None;
        self.drag = None;
        let position = CropShape::ALL
            .iter()
            .position(|candidate| *candidate == shape)
            .unwrap_or_default();
        self.shape_highlight.move_to(position as f32, length, now);
        if let Some(ratio) = shape.ratio(self.size) {
            self.previous_frame = self.shown_frame(now);
            self.frame = CropFrame::largest(self.size, Some(ratio));
            self.frame_change = Glide::resting(0.0);
            self.frame_change.move_to(1.0, length, now);
        }
        cx.notify();
    }

    fn shown_frame(&self, now: Instant) -> CropFrame {
        let done = self.frame_change.at(now);
        let between = |from: f32, to: f32| from + (to - from) * done;
        CropFrame {
            x: between(self.previous_frame.x, self.frame.x),
            y: between(self.previous_frame.y, self.frame.y),
            width: between(self.previous_frame.width, self.frame.width),
            height: between(self.previous_frame.height, self.frame.height),
        }
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = &self.message {
            return message.clone();
        }
        if !self.can_save() {
            return HINT.into();
        }
        let area = self.frame.to_pixels(self.size);
        format!("{} × {}", area.width, area.height).into()
    }

    pub fn is_saving(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Saving(_))
    }

    fn can_save(&self) -> bool {
        let area = self.frame.to_pixels(self.size);
        (area.width, area.height) != (self.size.width, self.size.height)
    }

    fn grip_at(&self, position: Point<Pixels>) -> Option<CropGrip> {
        let (x, y) = self.layout.to_image(position);
        self.frame.grip_at(x, y, GRIP_REACH / self.layout.scale)
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if !matches!(self.stage, Stage::Editing) {
            return;
        }
        if let Some(grip) = self.grip_at(event.position) {
            self.message = None;
            self.frame_change = Glide::resting(1.0);
            self.drag = Some(Drag {
                grip,
                start: self.layout.to_image(event.position),
                frame: self.frame,
            });
            cx.notify();
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        let Some(drag) = &self.drag else {
            let hovered = self.grip_at(event.position);
            if hovered != self.hovered {
                self.hovered = hovered;
                cx.notify();
            }
            return;
        };
        let (x, y) = self.layout.to_image(event.position);
        let smallest = SMALLEST_CROP
            .min(self.size.width as f32)
            .min(self.size.height as f32);
        self.frame = drag.frame.dragged(
            drag.grip,
            x - drag.start.0,
            y - drag.start.1,
            self.size,
            self.shape.ratio(self.size),
            smallest,
        );
        cx.notify();
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.save(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Saving(job) => job.cancel(),
            Stage::Closing => {}
            Stage::Editing | Stage::Planning => {
                self.stage = Stage::Closing;
                cx.emit(EditorClosed);
            }
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Editing) || !self.can_save() {
            return;
        }
        self.drag = None;
        self.stage = Stage::Planning;
        self.message = Some("Saving".into());
        cx.notify();
        let tool = Arc::new(CropImage {
            area: self.frame.to_pixels(self.size),
        });
        let path = self.path.clone();
        let planning = cx.background_executor().spawn({
            let tool = tool.clone();
            async move { tool.plan(&[path]) }
        });
        cx.spawn(async move |editor, cx| {
            let plan = planning.await;
            let _ = editor.update(cx, |editor, cx| {
                if matches!(editor.stage, Stage::Planning) {
                    match plan {
                        Ok(plan) => editor.run(tool, plan, cx),
                        Err(error) => editor.failed(&error, cx),
                    }
                }
            });
        })
        .detach();
    }

    fn run(&mut self, tool: Arc<dyn Tool>, plan: Plan, cx: &mut Context<Self>) {
        let (sender, mut events) = mpsc::unbounded();
        let job = Job::start(tool, plan, move |event| {
            let _ = sender.unbounded_send(event);
        });
        match job {
            Ok(job) => self.stage = Stage::Saving(job),
            Err(error) => {
                self.failed(&ToolError::Failed(error.to_string()), cx);
                return;
            }
        }
        cx.spawn(async move |editor, cx| {
            while let Some(event) = events.next().await {
                let _ = editor.update(cx, |editor, cx| match event {
                    JobEvent::Progress(_) => {}
                    JobEvent::Finished(Ok(_)) => editor.saved(cx),
                    JobEvent::Finished(Err(ToolError::Cancelled)) => {
                        editor.stage = Stage::Closing;
                        cx.emit(EditorClosed);
                    }
                    JobEvent::Finished(Err(error)) => editor.failed(&error, cx),
                });
            }
        })
        .detach();
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Closing;
        self.message = Some("Saved".into());
        cx.notify();
        cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(SAVED_TIME).await;
            let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
        })
        .detach();
    }

    fn failed(&mut self, error: &ToolError, cx: &mut Context<Self>) {
        eprintln!("Crop failed: {error}");
        self.stage = Stage::Editing;
        self.message = Some("Couldn't save".into());
        cx.notify();
    }

    fn render_frame(&self, frame: CropFrame) -> Div {
        let scale = self.layout.scale;
        let full_width = self.size.width as f32 * scale;
        let full_height = self.size.height as f32 * scale;
        let (left, top) = (frame.x * scale, frame.y * scale);
        let (width, height) = (frame.width * scale, frame.height * scale);
        let shade = |x: f32, y: f32, width: f32, height: f32| {
            area(x, y, width.max(0.0), height.max(0.0)).bg(rgba(0x000000a6))
        };
        let line = |x: f32, y: f32, width: f32, height: f32| {
            area(x, y, width, height).bg(rgba(0xffffff66))
        };
        let grip = |x: f32, y: f32, width: f32, height: f32| {
            area(x, y, width, height)
                .bg(rgba(0xffffffff))
                .rounded(px(CORNER_WIDTH / 2.0))
        };
        let (right, bottom) = (left + width, top + height);
        let long = CORNER_LENGTH.min(width / 3.0).min(height / 3.0);
        let (outside, inside) = (CORNER_WIDTH, long - CORNER_WIDTH);
        let thirds = self.drag.is_some().then(|| {
            [
                line(left + width / 3.0, top, 1.0, height),
                line(left + width * 2.0 / 3.0, top, 1.0, height),
                line(left, top + height / 3.0, width, 1.0),
                line(left, top + height * 2.0 / 3.0, width, 1.0),
            ]
        });
        area(self.layout.left, PADDING, full_width, full_height)
            .child(
                img(self.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(shade(0.0, 0.0, full_width, top))
            .child(shade(0.0, bottom, full_width, full_height - bottom))
            .child(shade(0.0, top, left, height))
            .child(shade(right, top, full_width - right, height))
            .child(
                area(left, top, width, height)
                    .border_1()
                    .border_color(rgba(0xffffffcc)),
            )
            .children(thirds.into_iter().flatten())
            .children([
                grip(left - outside, top - outside, long, outside),
                grip(left - outside, top - outside, outside, long),
                grip(right - inside, top - outside, long, outside),
                grip(right, top - outside, outside, long),
                grip(left - outside, bottom, long, outside),
                grip(left - outside, bottom - inside, outside, long),
                grip(right - inside, bottom, long, outside),
                grip(right, bottom - inside, outside, long),
            ])
    }

    fn render_shapes(&self, now: Instant, cx: &mut Context<Self>) -> Div {
        let highlight = self.shape_highlight.at(now);
        let shapes = CropShape::ALL.into_iter().map(|shape| {
            div()
                .id(shape.name())
                .w(px(SHAPE_WIDTH))
                .h(px(SHAPE_HEIGHT))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .text_color(if shape == self.shape {
                    rgba(0xffffffff)
                } else {
                    rgba(0xffffffa6)
                })
                .hover(|style| style.text_color(rgba(0xffffffff)))
                .on_click(cx.listener(move |editor, _, _, cx| editor.choose_shape(shape, cx)))
                .child(shape.name())
        });
        div()
            .relative()
            .flex()
            .rounded(px(SHAPE_HEIGHT / 2.0))
            .bg(rgba(0xffffff1a))
            .child(
                area(highlight * SHAPE_WIDTH, 0.0, SHAPE_WIDTH, SHAPE_HEIGHT)
                    .rounded(px(SHAPE_HEIGHT / 2.0))
                    .bg(rgba(0xffffff40)),
            )
            .children(shapes)
    }

    fn render_toolbar(&self, now: Instant, cx: &mut Context<Self>) -> Div {
        let can_save = matches!(self.stage, Stage::Editing) && self.can_save();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(TOOLBAR))
            .px(px(PADDING - 6.0))
            .flex()
            .items_center()
            .text_color(rgba(0xffffffe6))
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                            .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                    )
                    .child(self.status()),
            )
            .child(self.render_shapes(now, cx))
            .child(
                div().flex_1().flex().justify_end().child(
                    button(
                        "save",
                        include_bytes!("../assets/lucide/check.svg"),
                        can_save,
                    )
                    .on_click(cx.listener(|editor, _, _, cx| editor.save(cx))),
                ),
            )
    }
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .h(px(height))
}

fn button(id: &'static str, icon: &'static [u8], enabled: bool) -> Stateful<Div> {
    let color = if enabled {
        rgba(0xffffffff)
    } else {
        rgba(0xffffff4d)
    };
    div()
        .id(id)
        .size(px(BUTTON_SIZE))
        .rounded(px(BUTTON_SIZE / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0xffffff1a))
        .when(enabled, |button| {
            button
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(rgba(0xffffff40)))
        })
        .child(svg().data(icon).size(px(18.0)).text_color(color))
}

fn cursor_for(grip: Option<CropGrip>, dragging: bool) -> CursorStyle {
    match grip {
        None => CursorStyle::Arrow,
        Some(CropGrip::Inside) if dragging => CursorStyle::ClosedHand,
        Some(CropGrip::Inside) => CursorStyle::OpenHand,
        Some(CropGrip::Edges { y: 0, .. }) => CursorStyle::ResizeLeftRight,
        Some(CropGrip::Edges { x: 0, .. }) => CursorStyle::ResizeUpDown,
        Some(CropGrip::Edges { x, y }) if x == y => CursorStyle::ResizeUpLeftDownRight,
        Some(CropGrip::Edges { .. }) => CursorStyle::ResizeUpRightDownLeft,
    }
}

impl Render for CropEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let grip = self.drag.as_ref().map(|drag| drag.grip).or(self.hovered);
        let view = cx.weak_entity();
        let now = Instant::now();
        if self.frame_change.is_moving(now) || self.shape_highlight.is_moving(now) {
            window.request_animation_frame();
        }
        let panel = div()
            .id("crop-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .cursor(cursor_for(grip, self.drag.is_some()))
            .relative()
            .size_full()
            .rounded(px(16.0))
            .bg(rgba(0x1c1c1ef7))
            .border_1()
            .border_color(rgba(0xffffff33))
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moving = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase.bubble() {
                                let _ = moving.update(cx, |editor, cx| editor.moved(event, cx));
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase.bubble() && event.button == MouseButton::Left {
                                let _ = view.update(cx, |editor, cx| editor.released(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.render_frame(self.shown_frame(now)))
            .child(self.render_toolbar(now, cx));
        if self.animates {
            panel
                .with_animation(
                    "fade-in",
                    Animation::new(FADE_TIME).with_easing(ease_in_out),
                    |panel, shown| panel.opacity(shown),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        }
    }
}

#[cfg(test)]
#[path = "crop_editor_test.rs"]
mod tests;
