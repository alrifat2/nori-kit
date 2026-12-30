use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc};
use gpui::{
    Animation, AnimationExt, Context, CursorStyle, Div, EventEmitter, FocusHandle, FontWeight,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PinchEvent,
    Pixels, Point, Render, RenderImage, ScrollDelta, ScrollEvent, SharedString, Size, Stateful,
    Window, canvas, div, ease_in_out, img, point, prelude::*, px, rgba, size, svg,
};
use nori_core::{
    crop::{CropFrame, CropGrip, CropShape, PixelSize},
    crop_board::{CLOSEST, CropBoard, Placement, Pose, STEEPEST},
    job::{Job, JobEvent},
    tool::{Plan, Tool, ToolError},
};
use nori_platform_macos::image::Preview;
use nori_tools::images::crop::{CropImage, CropSource};

use crate::motion::{GLIDE_TIME, Glide};

const PADDING: f32 = 20.0;
const TOOLBAR: f32 = 48.0;
const CONTROLS: f32 = 52.0;
const SMALLEST_WIDTH: f32 = 540.0;
const SMALLEST_HEIGHT: f32 = 260.0;
const SCREEN_SHARE: f32 = 0.7;
const LONGEST_SMALL_IMAGE: f32 = 320.0;
const GRIP_REACH: f32 = 12.0;
const CORNER_LENGTH: f32 = 18.0;
const CORNER_WIDTH: f32 = 3.0;
const BUTTON_SIZE: f32 = 32.0;
const SHAPE_WIDTH: f32 = 44.0;
const SHAPE_HEIGHT: f32 = 26.0;
const DIAL_WIDTH: f32 = 200.0;
const DIAL_HEIGHT: f32 = 28.0;
const ANGLE_HEIGHT: f32 = 15.0;
const ANGLE_FADE: Duration = Duration::from_millis(140);
const UNDO_SIZE: f32 = 24.0;
const DEGREE_WIDTH: f32 = 8.0;
const LEVEL_REACH: f32 = 0.4;
const ZOOM_WIDTH: f32 = 96.0;
const KNOB_SIZE: f32 = 14.0;
const MOVING_PIXELS: f32 = 1_500_000.0;
const WHEEL_ZOOM: f32 = 0.08;
const FADE_TIME: Duration = Duration::from_millis(180);
const SAVED_TIME: Duration = Duration::from_millis(600);
const HINT: &str = "Drag to crop";

#[derive(Clone)]
pub struct CropRequest(pub CropSource);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorLayout {
    pub window: Size<Pixels>,
    room: (f32, f32),
}

impl EditorLayout {
    pub fn new(image: PixelSize, screen: Size<f32>) -> Self {
        let (width, height) = (image.width as f32, image.height as f32);
        let below = CONTROLS + TOOLBAR + PADDING / 2.0;
        let most = (
            screen.width * SCREEN_SHARE - PADDING * 2.0,
            screen.height * SCREEN_SHARE - PADDING - below,
        );
        let scale = (most.0 / width)
            .min(most.1 / height)
            .min((LONGEST_SMALL_IMAGE / width.max(height)).max(1.0));
        let room = (
            (width * scale).max(SMALLEST_WIDTH - PADDING * 2.0).round(),
            (height * scale).max(SMALLEST_HEIGHT.min(most.1)).round(),
        );
        Self {
            window: size(px(room.0 + PADDING * 2.0), px(room.1 + PADDING + below)),
            room,
        }
    }

    pub fn position(self, x: f32, y: f32) -> Point<Pixels> {
        point(px(PADDING + x), px(PADDING + y))
    }

    pub fn dial_center(self) -> Point<Pixels> {
        point(
            self.window.width / 2.0,
            self.window.height - px(TOOLBAR + CONTROLS / 2.0),
        )
    }

    fn dial_left(self) -> f32 {
        (self.window.width.as_f32() - DIAL_WIDTH) / 2.0
    }

    fn in_room(self, position: Point<Pixels>) -> (f32, f32) {
        (position.x.as_f32() - PADDING, position.y.as_f32() - PADDING)
    }

    fn holds(self, (x, y): (f32, f32)) -> bool {
        (0.0..=self.room.0).contains(&x) && (0.0..=self.room.1).contains(&y)
    }

    fn zoom_left(self) -> f32 {
        PADDING + self.room.0 - ZOOM_WIDTH
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Frame(CropGrip),
    Photo,
    Dial,
    Zoom,
}

struct Drag {
    hold: Hold,
    start: (f32, f32),
    board: CropBoard,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    image: Placement,
    density: f32,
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
    preview: Arc<Preview>,
    picture: Option<Arc<RenderImage>>,
    drawn: Option<Drawn>,
    drawing: bool,
    shape: CropShape,
    shape_highlight: Glide,
    layout: EditorLayout,
    board: CropBoard,
    previous_pose: Pose,
    pose_change: Glide,
    drag: Option<Drag>,
    hovered: Option<CropGrip>,
    dial_hovered: bool,
    angle_shown: Glide,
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
        cx.on_release(|editor, cx| {
            if let Some(picture) = editor.picture.take() {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        let board = CropBoard::new(source.size, layout.room);
        Self {
            path: source.path,
            preview: source.preview,
            picture: None,
            drawn: None,
            drawing: false,
            shape: CropShape::Free,
            shape_highlight: Glide::resting(0.0),
            layout,
            board,
            previous_pose: board.pose(),
            pose_change: Glide::resting(1.0),
            drag: None,
            hovered: None,
            dial_hovered: false,
            angle_shown: Glide::resting(0.0),
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn frame(&self) -> CropFrame {
        self.board.pose().frame
    }

    pub fn choose_shape(&mut self, shape: CropShape, cx: &mut Context<Self>) {
        if !self.is_editing() || shape == self.shape {
            return;
        }
        self.shape = shape;
        let position = CropShape::ALL
            .iter()
            .position(|candidate| *candidate == shape)
            .unwrap_or_default();
        self.shape_highlight
            .move_to(position as f32, self.glide_time(), Instant::now());
        let ratio = shape.ratio(self.board.shown_size());
        self.glide_to(self.board.with_ratio(ratio), cx);
    }

    pub fn turn(&mut self, cx: &mut Context<Self>) {
        if self.is_editing() {
            self.glide_to(self.board.turned(), cx);
        }
    }

    pub fn undo_rotation(&mut self, cx: &mut Context<Self>) {
        if self.is_editing() {
            self.glide_to(self.board.as_saved(), cx);
        }
    }

    pub fn straighten(&mut self, degrees: f32, cx: &mut Context<Self>) {
        if self.is_editing() {
            self.jump_to(self.board.straightened(degrees), cx);
        }
    }

    pub fn zoom(&mut self, zoom: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        if self.is_editing() {
            self.jump_to(self.board.zoomed(zoom, anchor), cx);
        }
    }

    fn is_editing(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn glide_time(&self) -> Duration {
        if self.animates {
            GLIDE_TIME
        } else {
            Duration::ZERO
        }
    }

    fn glide_to(&mut self, board: CropBoard, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.previous_pose = self.shown_pose(now);
        self.pose_change = Glide::resting(0.0);
        self.pose_change.move_to(1.0, self.glide_time(), now);
        self.board = board;
        self.message = None;
        self.drag = None;
        cx.notify();
    }

    fn jump_to(&mut self, board: CropBoard, cx: &mut Context<Self>) {
        self.pose_change = Glide::resting(1.0);
        self.board = board;
        self.message = None;
        cx.notify();
    }

    fn shown_pose(&self, now: Instant) -> Pose {
        self.previous_pose
            .toward(&self.board.pose(), self.pose_change.at(now))
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = &self.message {
            return message.clone();
        }
        if !self.board.is_changed() {
            return HINT.into();
        }
        let size = self.board.edit().size;
        format!("{} × {}", size.width, size.height).into()
    }

    pub fn is_saving(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Saving(_))
    }

    fn grip_at(&self, position: Point<Pixels>) -> Option<CropGrip> {
        let (x, y) = self.layout.in_room(position);
        self.board.grip_at(x, y, GRIP_REACH)
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let hold = match self.grip_at(event.position) {
            Some(grip) => Hold::Frame(grip),
            None if self.layout.holds(self.layout.in_room(event.position)) => Hold::Photo,
            None => return,
        };
        self.start_drag(hold, event.position, cx);
    }

    fn start_drag(&mut self, hold: Hold, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.is_editing() {
            return;
        }
        self.message = None;
        self.pose_change = Glide::resting(1.0);
        self.drag = Some(Drag {
            hold,
            start: self.layout.in_room(position),
            board: self.board,
        });
        cx.notify();
    }

    fn dial_pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.is_editing() {
            return;
        }
        if event.click_count == 2 {
            self.glide_to(self.board.straightened(0.0), cx);
        } else {
            self.start_drag(Hold::Dial, event.position, cx);
        }
    }

    fn dial_hover_changed(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.dial_hovered = hovered;
        cx.notify();
    }

    fn shows_angle(&self) -> bool {
        let dragging = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.hold == Hold::Dial);
        dragging || self.dial_hovered
    }

    fn zoom_pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.is_editing() {
            return;
        }
        if event.click_count == 2 {
            self.glide_to(self.board.zoomed(1.0, None), cx);
        } else {
            self.start_drag(Hold::Zoom, event.position, cx);
            self.zoom(self.zoom_under(event.position), None, cx);
        }
    }

    fn zoom_under(&self, position: Point<Pixels>) -> f32 {
        let along = position.x.as_f32() - self.layout.zoom_left() - KNOB_SIZE / 2.0;
        CLOSEST.powf((along / (ZOOM_WIDTH - KNOB_SIZE)).clamp(0.0, 1.0))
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
        let (x, y) = self.layout.in_room(event.position);
        let (dx, dy) = (x - drag.start.0, y - drag.start.1);
        let board = match drag.hold {
            Hold::Frame(grip) => drag.board.dragged(grip, dx, dy),
            Hold::Photo => drag.board.panned(dx, dy),
            Hold::Dial => {
                let degrees = drag.board.degrees() + dx / DEGREE_WIDTH;
                let level = degrees.abs() < LEVEL_REACH;
                let degrees = (degrees * 10.0).round() / 10.0;
                drag.board.straightened(if level { 0.0 } else { degrees })
            }
            Hold::Zoom => drag.board.zoomed(self.zoom_under(event.position), None),
        };
        self.jump_to(board, cx);
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn pinched(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.layout.in_room(event.position);
        if self.drag.is_none() && self.layout.holds(anchor) {
            self.zoom(self.board.zoom() * (1.0 + event.delta), Some(anchor), cx);
        }
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let anchor = self.layout.in_room(event.position);
        if !self.is_editing() || self.drag.is_some() || !self.layout.holds(anchor) {
            return;
        }
        match event.delta {
            ScrollDelta::Pixels(delta) => {
                let board = self.board.panned(delta.x.as_f32(), delta.y.as_f32());
                self.jump_to(board, cx);
            }
            ScrollDelta::Lines(lines) => {
                let zoom = self.board.zoom() * (lines.y * WHEEL_ZOOM).exp();
                self.zoom(zoom, Some(anchor), cx);
            }
        }
    }

    fn draw_picture(&mut self, pose: Pose, window: &Window, cx: &mut Context<Self>) {
        let sharpest = window.scale_factor();
        let (width, height) = self.layout.room;
        let is_moving = self.drawn.is_none_or(|drawn| drawn.image != pose.image);
        let density = if is_moving {
            sharpest.min((MOVING_PIXELS / (width * height)).sqrt())
        } else {
            sharpest
        };
        let wanted = Drawn {
            image: pose.image,
            density,
        };
        if self.drawing || self.drawn == Some(wanted) {
            return;
        }
        self.drawing = true;
        self.drawn = Some(wanted);
        let size = PixelSize {
            width: (width * density).round() as u32,
            height: (height * density).round() as u32,
        };
        let placement = Placement {
            scale: pose.image.scale * density,
            center: (pose.image.center.0 * density, pose.image.center.1 * density),
            ..pose.image
        };
        let preview = self.preview.clone();
        let drawing = cx.background_executor().spawn(async move {
            let bytes = preview.draw(placement, size)?;
            let pixels = image::RgbaImage::from_raw(size.width, size.height, bytes)
                .ok_or(std::io::ErrorKind::InvalidData)?;
            std::io::Result::Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
        });
        cx.spawn(async move |editor, cx| {
            let result = drawing.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.drawing = false;
                match result {
                    Ok(picture) => {
                        if let Some(old) = editor.picture.replace(picture) {
                            cx.drop_image(old, None);
                        }
                    }
                    Err(error) => eprintln!("Preview failed: {error}"),
                }
                cx.notify();
            });
        })
        .detach();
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
        if !self.is_editing() || !self.board.is_changed() {
            return;
        }
        self.drag = None;
        self.stage = Stage::Planning;
        self.message = Some("Saving".into());
        cx.notify();
        let tool = Arc::new(CropImage {
            edit: self.board.edit(),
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
        let (full_width, full_height) = self.layout.room;
        let (left, top) = (frame.x, frame.y);
        let (width, height) = (frame.width, frame.height);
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
        let shows_thirds = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.hold != Hold::Zoom);
        let thirds = shows_thirds.then(|| {
            [
                line(left + width / 3.0, top, 1.0, height),
                line(left + width * 2.0 / 3.0, top, 1.0, height),
                line(left, top + height / 3.0, width, 1.0),
                line(left, top + height * 2.0 / 3.0, width, 1.0),
            ]
        });
        area(PADDING, PADDING, full_width, full_height)
            .children(
                self.picture
                    .clone()
                    .map(|picture| img(picture).size_full().object_fit(ObjectFit::Fill)),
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

    fn render_dial(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let degrees = self.board.degrees();
        let half = DIAL_WIDTH / 2.0;
        let steepest = STEEPEST as i32;
        let ticks = (-steepest..=steepest).filter_map(|mark| {
            let away = (degrees - mark as f32) * DEGREE_WIDTH;
            let fade = 1.0 - (away / half).powi(2);
            let height = if mark % 5 == 0 { 12.0 } else { 7.0 };
            let strength = if mark == 0 { 1.0 } else { 0.55 };
            (away.abs() < half).then(|| {
                area(half + away - 0.5, (DIAL_HEIGHT - height) / 2.0, 1.0, height)
                    .bg(rgba(0xffffffff))
                    .opacity(fade * strength)
            })
        });
        area(
            self.layout.dial_left(),
            (CONTROLS - DIAL_HEIGHT) / 2.0,
            DIAL_WIDTH,
            DIAL_HEIGHT,
        )
        .id("straighten")
        .cursor(CursorStyle::ResizeLeftRight)
        .on_hover(
            cx.listener(|editor, hovered: &bool, _, cx| editor.dial_hover_changed(*hovered, cx)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event, _, cx| editor.dial_pressed(event, cx)),
        )
        .children(ticks)
        .child(
            area(half - 1.0, 3.0, 2.0, DIAL_HEIGHT - 6.0)
                .rounded(px(1.0))
                .bg(rgba(0xffcc00ff)),
        )
    }

    fn render_zoom(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let travel = ZOOM_WIDTH - KNOB_SIZE;
        let along = self.board.zoom().log(CLOSEST).clamp(0.0, 1.0) * travel;
        let track = |width: f32| {
            area(KNOB_SIZE / 2.0, DIAL_HEIGHT / 2.0 - 1.5, width, 3.0).rounded(px(1.5))
        };
        area(
            self.layout.zoom_left(),
            (CONTROLS - DIAL_HEIGHT) / 2.0,
            ZOOM_WIDTH,
            DIAL_HEIGHT,
        )
        .id("zoom")
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event, _, cx| editor.zoom_pressed(event, cx)),
        )
        .child(track(travel).bg(rgba(0xffffff33)))
        .child(track(along).bg(rgba(0xffffffb3)))
        .child(
            area(along, (DIAL_HEIGHT - KNOB_SIZE) / 2.0, KNOB_SIZE, KNOB_SIZE)
                .rounded(px(KNOB_SIZE / 2.0))
                .bg(rgba(0xffffffff)),
        )
    }

    fn render_undo(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        area(
            self.layout.dial_left() - UNDO_SIZE - 8.0,
            (CONTROLS - UNDO_SIZE) / 2.0,
            UNDO_SIZE,
            UNDO_SIZE,
        )
        .id("undo-rotation")
        .rounded(px(UNDO_SIZE / 2.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(rgba(0xffffff26)))
        .on_click(cx.listener(|editor, _, _, cx| editor.undo_rotation(cx)))
        .child(
            svg()
                .data(include_bytes!("../assets/lucide/undo-2.svg"))
                .size(px(15.0))
                .text_color(rgba(0xffffffd9)),
        )
    }

    fn render_controls(&self, now: Instant, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(TOOLBAR))
            .h(px(CONTROLS))
            .text_color(rgba(0xffffffe6))
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .absolute()
                    .left(px(PADDING - 6.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        button(
                            "turn",
                            include_bytes!("../assets/lucide/rotate-ccw-square.svg"),
                            self.is_editing(),
                        )
                        .on_click(cx.listener(|editor, _, _, cx| editor.turn(cx))),
                    ),
            )
            .children(self.board.is_rotated().then(|| self.render_undo(cx)))
            .child(self.render_dial(cx))
            .child(
                area(self.layout.dial_left(), 0.0, DIAL_WIDTH, ANGLE_HEIGHT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .opacity(self.angle_shown.at(now))
                    .child(degrees_label(self.board.degrees())),
            )
            .child(
                area(
                    self.layout.zoom_left() - 22.0,
                    (CONTROLS - 16.0) / 2.0,
                    16.0,
                    16.0,
                )
                .child(
                    svg()
                        .data(include_bytes!("../assets/lucide/zoom-in.svg"))
                        .size(px(16.0))
                        .text_color(rgba(0xffffffa6)),
                ),
            )
            .child(self.render_zoom(cx))
    }

    fn render_toolbar(&self, now: Instant, cx: &mut Context<Self>) -> Div {
        let can_save = self.is_editing() && self.board.is_changed();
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

fn degrees_label(degrees: f32) -> String {
    if degrees == 0.0 {
        "0°".into()
    } else {
        format!("{degrees:.1}°").replace('-', "−")
    }
}

fn cursor_for(hold: Option<Hold>, dragging: bool) -> CursorStyle {
    let grip = match hold {
        Some(Hold::Frame(grip)) => Some(grip),
        Some(Hold::Photo) => return CursorStyle::ClosedHand,
        Some(Hold::Dial) => return CursorStyle::ResizeLeftRight,
        Some(Hold::Zoom) => return CursorStyle::PointingHand,
        None => None,
    };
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
        let hold = self
            .drag
            .as_ref()
            .map(|drag| drag.hold)
            .or(self.hovered.map(Hold::Frame));
        let view = cx.weak_entity();
        let now = Instant::now();
        let angle_fade = if self.animates {
            ANGLE_FADE
        } else {
            Duration::ZERO
        };
        let angle_shown = if self.shows_angle() { 1.0 } else { 0.0 };
        self.angle_shown.move_to(angle_shown, angle_fade, now);
        if [&self.pose_change, &self.shape_highlight, &self.angle_shown]
            .into_iter()
            .any(|glide| glide.is_moving(now))
        {
            window.request_animation_frame();
        }
        let pose = self.shown_pose(now);
        self.draw_picture(pose, window, cx);
        let panel = div()
            .id("crop-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_pinch(cx.listener(Self::pinched))
            .on_scroll(cx.listener(Self::scrolled))
            .cursor(cursor_for(hold, self.drag.is_some()))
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
            .child(self.render_frame(pose.frame))
            .child(self.render_controls(now, cx))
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
