use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    Animation, AnimationExt, Context, Div, EventEmitter, FontWeight, ObjectFit, Pixels, Render,
    RenderImage, SharedString, Size, Stateful, Task, Window, div, ease_out_quint, img, prelude::*,
    px, rgb, rgba, size, svg,
};
use nori_core::color::Color;
use nori_platform_macos::permission::Permission;

use crate::editor::{SHADOW_ROOM, button, floating, text_button};

const WIDTH: f32 = 400.0;
const CARD_HEIGHT: f32 = 64.0;
const PILL_HEIGHT: f32 = 40.0;
pub(crate) const PICTURE_WIDTH: f32 = 64.0;
pub(crate) const PICTURE_HEIGHT: f32 = 44.0;
const RISE: f32 = 12.0;
const RISE_TIME: Duration = Duration::from_millis(260);
const SHORT_TIME: Duration = Duration::from_millis(2_000);
const LONG_TIME: Duration = Duration::from_millis(8_000);

pub fn notice_window() -> Size<Pixels> {
    size(
        px(WIDTH + SHADOW_ROOM * 2.0),
        px(CARD_HEIGHT + SHADOW_ROOM * 2.0),
    )
}

#[derive(Debug, Clone, PartialEq)]
pub enum NoticeAction {
    OpenSettings(Permission),
    ShowFile(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct Notice {
    pub message: SharedString,
    pub detail: Option<SharedString>,
    pub picture: Option<Arc<RenderImage>>,
    pub color: Option<Color>,
    pub action: Option<NoticeAction>,
}

impl Notice {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn explained(self, detail: impl Into<SharedString>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..self
        }
    }

    pub fn with(self, action: NoticeAction) -> Self {
        Self {
            action: Some(action),
            ..self
        }
    }
}

pub struct NoticeClosed;

pub struct NoticeView {
    notice: Notice,
    animates: bool,
    _closing: Task<()>,
}

impl EventEmitter<NoticeClosed> for NoticeView {}

impl NoticeView {
    pub fn new(notice: Notice, animates: bool, cx: &mut Context<Self>) -> Self {
        let length = if notice.action.is_some() {
            LONG_TIME
        } else {
            SHORT_TIME
        };
        let closing = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(length).await;
            let _ = view.update(cx, |_, cx| cx.emit(NoticeClosed));
        });
        Self {
            notice,
            animates,
            _closing: closing,
        }
    }

    fn act(&mut self, cx: &mut Context<Self>) {
        match &self.notice.action {
            Some(NoticeAction::OpenSettings(permission)) => permission.open_settings(),
            Some(NoticeAction::ShowFile(path)) => cx.reveal_path(path),
            None => {}
        }
        cx.emit(NoticeClosed);
    }
}

impl NoticeView {
    fn pill(&self) -> Stateful<Div> {
        let swatch = self.notice.color.map(|color| {
            let code = u32::from_be_bytes([0, color.red, color.green, color.blue]);
            div()
                .size(px(20.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(rgba(0xffffff80))
                .bg(rgb(code))
        });
        floating("notice", PILL_HEIGHT / 2.0)
            .h(px(PILL_HEIGHT))
            .px(px(18.0))
            .children(swatch)
            .child(self.notice.message.clone())
    }

    fn card(&self, action: &NoticeAction, cx: &mut Context<Self>) -> Stateful<Div> {
        let (label, icon): (_, &'static [u8]) = match action {
            NoticeAction::OpenSettings(_) => {
                ("Open Settings", include_bytes!("../assets/lucide/lock.svg"))
            }
            NoticeAction::ShowFile(_) => (
                "Show in Finder",
                include_bytes!("../assets/lucide/video.svg"),
            ),
        };
        let tile = div()
            .h(px(PICTURE_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(rgba(0xffffff14));
        let tile = match &self.notice.picture {
            Some(picture) => tile
                .w(px(PICTURE_WIDTH))
                .border_1()
                .border_color(rgba(0xffffff33))
                .child(
                    img(picture.clone())
                        .size_full()
                        .rounded(px(7.0))
                        .object_fit(ObjectFit::Cover),
                ),
            None => tile
                .w(px(PICTURE_HEIGHT))
                .child(svg().data(icon).size(px(20.0)).text_color(rgba(0xffffffcc))),
        };
        let detail = self.notice.detail.clone().map(|detail| {
            div()
                .truncate()
                .text_size(px(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(rgba(0xffffff99))
                .child(detail)
        });
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().truncate().child(self.notice.message.clone()))
            .children(detail);
        floating("notice", 18.0)
            .w_full()
            .h(px(CARD_HEIGHT))
            .px(px((CARD_HEIGHT - PICTURE_HEIGHT) / 2.0))
            .child(tile)
            .child(words)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .child(
                        text_button("act", label)
                            .on_click(cx.listener(|view, _, _, cx| view.act(cx))),
                    )
                    .child(
                        button("close", include_bytes!("../assets/lucide/x.svg"), true)
                            .size(px(28.0))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(NoticeClosed))),
                    ),
            )
    }
}

impl Render for NoticeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = match &self.notice.action {
            Some(action) => self.card(action, cx),
            None => self.pill(),
        };
        let notice = if self.animates {
            notice
                .with_animation(
                    "rise",
                    Animation::new(RISE_TIME).with_easing(ease_out_quint()),
                    |notice, shown| {
                        notice
                            .relative()
                            .top(px(RISE * (1.0 - shown)))
                            .opacity(shown)
                    },
                )
                .into_any_element()
        } else {
            notice.into_any_element()
        };
        div()
            .size_full()
            .p(px(SHADOW_ROOM))
            .flex()
            .items_end()
            .justify_center()
            .child(notice)
    }
}

#[cfg(test)]
#[path = "notice_test.rs"]
mod tests;
