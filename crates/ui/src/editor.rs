use std::{io, path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt, AnyElement, App, BoxShadow, ClickEvent, Context, CursorStyle, Div,
    FontWeight, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage,
    SharedString, Size, Stateful, Task, Window, canvas, div, ease_in_out, point, prelude::*, px,
    relative, rgba, size, svg,
};
use nori_core::{
    crop::PixelSize,
    tool::{CancelToken, Outcome, Tool, ToolError},
};

pub(crate) const PADDING: f32 = 20.0;
pub(crate) const TOOLBAR: f32 = 48.0;
pub(crate) const SMALLEST_WIDTH: f32 = 540.0;
const SMALLEST_HEIGHT: f32 = 260.0;
const SCREEN_SHARE: f32 = 0.7;
const LONGEST_SMALL_IMAGE: f32 = 320.0;
pub(crate) const BUTTON_SIZE: f32 = 32.0;
pub(crate) const SHADOW_ROOM: f32 = 24.0;
const FADE_TIME: Duration = Duration::from_millis(180);
pub(crate) const SAVED_TIME: Duration = Duration::from_millis(600);

#[derive(Clone)]
pub struct EditorClosed;

pub(crate) enum Stage {
    Editing,
    Saving(CancelToken),
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorLayout {
    pub window: Size<Pixels>,
    pub(crate) room: (f32, f32),
}

impl EditorLayout {
    pub fn new(image: PixelSize, screen: Size<f32>, controls: f32) -> Self {
        let (width, height) = (image.width as f32, image.height as f32);
        let below = controls + TOOLBAR + PADDING / 2.0;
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

    pub(crate) fn in_room(self, position: Point<Pixels>) -> (f32, f32) {
        (position.x.as_f32() - PADDING, position.y.as_f32() - PADDING)
    }

    pub(crate) fn holds(self, (x, y): (f32, f32)) -> bool {
        (0.0..=self.room.0).contains(&x) && (0.0..=self.room.1).contains(&y)
    }
}

pub(crate) fn panel(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .size_full()
        .rounded(px(16.0))
        .bg(rgba(0x1c1c1ef7))
        .border_1()
        .border_color(rgba(0xffffff33))
}

pub(crate) fn floating(id: &'static str, radius: f32) -> Stateful<Div> {
    let shadow = BoxShadow::new(px(0.0), px(6.0), rgba(0x00000066).into()).blur_radius(px(18.0));
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(radius))
        .bg(rgba(0x1c1c1ef7))
        .border_1()
        .border_color(rgba(0xffffff26))
        .shadow(vec![shadow])
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(0xffffffe6))
}

pub(crate) fn faded_in(panel: Stateful<Div>, animates: bool) -> AnyElement {
    if !animates {
        return panel.into_any_element();
    }
    panel
        .with_animation(
            "fade-in",
            Animation::new(FADE_TIME).with_easing(ease_in_out),
            |panel, shown| panel.opacity(shown),
        )
        .into_any_element()
}

pub(crate) fn toolbar(
    cancel: Stateful<Div>,
    status: SharedString,
    middle: Option<Div>,
    save: Stateful<Div>,
) -> Div {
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
                .min_w_0()
                .pr_2()
                .flex()
                .items_center()
                .gap_2()
                .child(cancel)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_height(relative(1.25))
                        .child(status),
                ),
        )
        .children(middle)
        .child(div().flex_1().flex().justify_end().child(save))
}

pub(crate) fn area(x: f32, y: f32, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .h(px(height))
}

pub(crate) fn button(id: &'static str, icon: &'static [u8], enabled: bool) -> Stateful<Div> {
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

pub(crate) fn text_button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(px(14.0))
        .bg(rgba(0xffffff1a))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(rgba(0xffffff40)))
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(0xffffffe6))
        .whitespace_nowrap()
        .child(label.into())
}

pub(crate) fn pager(
    page: usize,
    count: usize,
    previous: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    next: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            button(
                "previous-page",
                include_bytes!("../assets/lucide/chevron-left.svg"),
                page > 0,
            )
            .on_click(previous),
        )
        .child(format!("{} of {count}", page + 1))
        .child(
            button(
                "next-page",
                include_bytes!("../assets/lucide/chevron-right.svg"),
                page + 1 < count,
            )
            .on_click(next),
        )
}

pub(crate) fn follow_mouse<Editor: 'static>(
    moved: fn(&mut Editor, &MouseMoveEvent, &mut Context<Editor>),
    released: fn(&mut Editor, &mut Context<Editor>),
    cx: &mut Context<Editor>,
) -> impl IntoElement {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let moving = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() {
                    let _ = moving.update(cx, |editor, cx| moved(editor, event, cx));
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() && event.button == MouseButton::Left {
                    let _ = view.update(cx, released);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

pub(crate) fn picture(size: PixelSize, bytes: Vec<u8>) -> io::Result<Arc<RenderImage>> {
    let pixels = image::RgbaImage::from_raw(size.width, size.height, bytes)
        .ok_or(io::ErrorKind::InvalidData)?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

pub(crate) fn largest(pages: impl IntoIterator<Item = (f32, f32)>) -> PixelSize {
    let (width, height) = pages
        .into_iter()
        .fold((1.0, 1.0), |most: (f32, f32), page| {
            (most.0.max(page.0), most.1.max(page.1))
        });
    PixelSize {
        width: width.ceil() as u32,
        height: height.ceil() as u32,
    }
}

pub(crate) fn run_tool(
    tool: Arc<dyn Tool>,
    paths: Vec<PathBuf>,
    cancel: CancelToken,
    cx: &App,
) -> Task<Result<Outcome, ToolError>> {
    cx.background_executor().spawn(async move {
        let plan = tool.plan(&paths)?;
        tool.run(&plan, &|_| {}, &cancel)
    })
}

pub(crate) fn failure(error: &ToolError) -> SharedString {
    match error {
        ToolError::Failed(message) => message.clone().into(),
        _ => "Couldn't save".into(),
    }
}
