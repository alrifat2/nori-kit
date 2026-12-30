use std::{io, sync::Arc, time::Duration};

use gpui::{
    Context, CursorStyle, Div, EventEmitter, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, Render, RenderImage,
    SharedString, Stateful, Window, canvas, div, img, prelude::*, px, rgba, svg,
};
use nori_core::{
    crop::{CropFrame, PixelRect, PixelSize},
    privacy::PrivateArea,
    privacy_board::PrivacyBoard,
    tool::{CancelToken, Tool, ToolError},
};
use nori_tools::images::privacy::{PrivacySource, ProtectImage};

use crate::editor::{
    EditorClosed, EditorLayout, PADDING, SAVED_TIME, area, button, faded_in, panel, toolbar,
};

const SHORTEST_HIGHLIGHT: f32 = 4.0;
const MARK_REACH: f32 = 3.0;
const CHOICE_SIZE: f32 = 24.0;
const CHOICES_WIDTH: f32 = CHOICE_SIZE * 2.0;
const SAVED_NOTE_TIME: Duration = Duration::from_millis(300);
const HINT: &str = "Drag over anything to hide it";

#[derive(Clone)]
pub struct PrivacyRequest(pub PrivacySource);

#[derive(Clone, PartialEq)]
struct Drawn {
    areas: Vec<PrivateArea>,
    density: f32,
}

enum Stage {
    Editing,
    Saving(CancelToken),
    Closing,
}

pub struct PrivacyEditor {
    source: PrivacySource,
    layout: EditorLayout,
    board: PrivacyBoard,
    picture: Option<Arc<RenderImage>>,
    drawn: Option<Drawn>,
    drawing: bool,
    searching: bool,
    checking: Vec<PixelRect>,
    drag: Option<((f32, f32), (f32, f32))>,
    hovered: Option<usize>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for PrivacyEditor {}

impl PrivacyEditor {
    pub fn new(
        PrivacyRequest(source): PrivacyRequest,
        layout: EditorLayout,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.on_release(|editor, cx| {
            if let Some(picture) = editor.picture.take() {
                cx.drop_image(picture, None);
            }
        })
        .detach();
        let editor = Self {
            board: PrivacyBoard::new(source.image.size(), layout.room),
            source,
            layout,
            picture: None,
            drawn: None,
            drawing: false,
            searching: true,
            checking: Vec::new(),
            drag: None,
            hovered: None,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        };
        editor.search(cx);
        editor
    }

    pub fn areas(&self) -> Vec<PrivateArea> {
        self.board.areas()
    }

    pub fn is_ready(&self) -> bool {
        self.is_editing() && !self.searching && self.checking.is_empty()
    }

    pub fn is_drawn(&self) -> bool {
        let areas = self.drawn.as_ref().map(|drawn| &drawn.areas);
        !self.drawing && areas == Some(&self.board.areas())
    }

    pub fn image_position(&self, x: f32, y: f32) -> Point<Pixels> {
        let frame = self.board.image_frame();
        self.layout
            .position(frame.x + x * frame.width, frame.y + y * frame.height)
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = &self.message {
            return message.clone();
        }
        if self.searching {
            return "Looking for private details".into();
        }
        if !self.checking.is_empty() {
            return "Checking".into();
        }
        match self.board.areas().len() {
            0 => HINT.into(),
            hidden => format!("{hidden} hidden, drag to hide more").into(),
        }
    }

    fn is_editing(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn search(&self, cx: &mut Context<Self>) {
        let image = self.source.image.clone();
        let searching = cx
            .background_executor()
            .spawn(async move { image.private_areas() });
        cx.spawn(async move |editor, cx| {
            let found = searching.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.searching = false;
                match found {
                    Ok(areas) => editor.board.add(areas),
                    Err(error) => {
                        eprintln!("Looking for private details failed: {error}");
                        editor.message = Some("Couldn't look, mark it yourself".into());
                    }
                }
                editor.hovered = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn check(&mut self, marked: PixelRect, cx: &mut Context<Self>) {
        self.checking.push(marked);
        let image = self.source.image.clone();
        let checking = cx
            .background_executor()
            .spawn(async move { image.hide_marked(marked) });
        cx.spawn(async move |editor, cx| {
            let found = checking.await;
            let _ = editor.update(cx, |editor, cx| {
                if let Some(index) = editor.checking.iter().position(|rect| *rect == marked) {
                    editor.checking.remove(index);
                }
                editor.board.add(found.unwrap_or_else(|error| {
                    eprintln!("Checking the highlight failed: {error}");
                    vec![PrivateArea::Details(marked)]
                }));
                editor.hovered = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn choices_frame(&self, index: usize) -> Option<CropFrame> {
        let mark = self.board.shown_mark(index)?;
        let (width, height) = self.layout.room;
        let above = mark.y - CHOICE_SIZE;
        let below = mark.y + mark.height;
        let y = if above >= 0.0 {
            above
        } else if below + CHOICE_SIZE <= height {
            below
        } else {
            mark.y
        };
        let x = (mark.x + mark.width - CHOICES_WIDTH).clamp(0.0, width - CHOICES_WIDTH);
        Some(CropFrame {
            x,
            y,
            width: CHOICES_WIDTH,
            height: CHOICE_SIZE,
        })
    }

    fn mark_under(&self, position: (f32, f32)) -> Option<usize> {
        let on_choices = self.hovered.filter(|index| {
            self.choices_frame(*index).is_some_and(|frame| {
                (frame.x..=frame.x + frame.width).contains(&position.0)
                    && (frame.y..=frame.y + frame.height).contains(&position.1)
            })
        });
        on_choices.or_else(|| self.board.mark_at(position, MARK_REACH))
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let start = self.layout.in_room(event.position);
        if self.is_editing() && self.board.holds(start) {
            self.message = None;
            self.drag = Some((start, start));
            cx.notify();
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let position = self.layout.in_room(event.position);
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        if let Some((_, end)) = &mut self.drag {
            *end = position;
            self.hovered = None;
            cx.notify();
            return;
        }
        let hovered = self.is_editing().then(|| self.mark_under(position));
        if hovered.flatten() != self.hovered {
            self.hovered = hovered.flatten();
            cx.notify();
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        let Some((start, end)) = self.drag.take() else {
            return;
        };
        let highlight = self.board.highlight(start, end);
        if highlight.width.min(highlight.height) >= SHORTEST_HIGHLIGHT {
            self.check(self.board.pixels(highlight), cx);
        } else {
            self.hovered = self.mark_under(end);
        }
        cx.notify();
    }

    fn change(&mut self, change: impl FnOnce(&mut PrivacyBoard), cx: &mut Context<Self>) {
        if self.is_editing() {
            change(&mut self.board);
            self.message = None;
            cx.notify();
        }
    }

    fn draw_picture(&mut self, density: f32, cx: &mut Context<Self>) {
        let wanted = Drawn {
            areas: self.board.areas(),
            density,
        };
        if self.drawing || self.drawn.as_ref() == Some(&wanted) {
            return;
        }
        let frame = self.board.image_frame();
        let size = PixelSize {
            width: (frame.width * density).round().max(1.0) as u32,
            height: (frame.height * density).round().max(1.0) as u32,
        };
        let image = self.source.image.clone();
        let areas = wanted.areas.clone();
        self.drawing = true;
        self.drawn = Some(wanted);
        let drawing = cx.background_executor().spawn(async move {
            let bytes = image.preview(&areas, size)?;
            let pixels = image::RgbaImage::from_raw(size.width, size.height, bytes)
                .ok_or(io::ErrorKind::InvalidData)?;
            io::Result::Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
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
            Stage::Saving(cancel) => cancel.cancel(),
            Stage::Closing => {}
            Stage::Editing => self.close(cx),
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Closing;
        cx.emit(EditorClosed);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.drag = None;
        self.hovered = None;
        self.message = Some("Saving".into());
        cx.notify();
        let tool = ProtectImage {
            chosen: Some(self.board.areas()),
        };
        let path = self.source.path.clone();
        let saving = cx.background_executor().spawn(async move {
            let plan = tool.plan(&[path])?;
            tool.run(&plan, &|_| {}, &cancel)
        });
        cx.spawn(async move |editor, cx| {
            let result = saving.await;
            let saved = result.is_ok();
            let _ = editor.update(cx, |editor, cx| match result {
                Ok(_) => {
                    editor.stage = Stage::Closing;
                    editor.message = Some("Saved, metadata removed".into());
                    cx.notify();
                }
                Err(ToolError::Cancelled) => editor.close(cx),
                Err(error) => {
                    eprintln!("Privacy failed: {error}");
                    editor.stage = Stage::Editing;
                    editor.message = Some("Couldn't save".into());
                    cx.notify();
                }
            });
            if saved {
                let shown = SAVED_TIME + SAVED_NOTE_TIME;
                cx.background_executor().timer(shown).await;
                let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
            }
        })
        .detach();
    }

    fn render_choices(&self, index: usize, cx: &mut Context<Self>) -> Option<Div> {
        let frame = self.choices_frame(index)?;
        let choice = |id: &'static str, icon: &'static [u8]| -> Stateful<Div> {
            div()
                .id(id)
                .size(px(CHOICE_SIZE))
                .rounded(px(CHOICE_SIZE / 2.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(rgba(0xffffff40)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(svg().data(icon).size(px(14.0)).text_color(rgba(0xffffffff)))
        };
        Some(
            area(frame.x, frame.y, frame.width, frame.height)
                .flex()
                .rounded(px(CHOICE_SIZE / 2.0))
                .bg(rgba(0x3a3a3cff))
                .child(
                    choice(
                        "switch",
                        include_bytes!("../assets/lucide/arrow-left-right.svg"),
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.change(|board| board.switch(index), cx)
                    })),
                )
                .child(
                    choice("remove", include_bytes!("../assets/lucide/x.svg")).on_click(
                        cx.listener(move |editor, _, _, cx| {
                            editor.hovered = None;
                            editor.change(|board| board.remove(index), cx)
                        }),
                    ),
                ),
        )
    }

    fn render_image(&self, cx: &mut Context<Self>) -> Div {
        let (width, height) = self.layout.room;
        let image = self.board.image_frame();
        let outline = |frame: CropFrame| {
            area(frame.x, frame.y, frame.width, frame.height)
                .border_1()
                .border_color(rgba(0xffffffe6))
                .rounded(px(2.0))
        };
        let highlight = |frame| outline(frame).bg(rgba(0x0a84ff59));
        let dragged = self
            .drag
            .map(|(start, end)| highlight(self.board.highlight(start, end)));
        let checking = self
            .checking
            .iter()
            .map(|rect| highlight(self.board.shown(*rect)));
        let hovered = self.hovered.and_then(|index| self.board.shown_mark(index));
        area(PADDING, PADDING, width, height)
            .children(self.picture.clone().map(|picture| {
                area(image.x, image.y, image.width, image.height)
                    .child(img(picture).size_full().object_fit(ObjectFit::Fill))
            }))
            .children(checking)
            .children(hovered.map(outline))
            .children(dragged)
            .children(
                self.hovered
                    .and_then(|index| self.render_choices(index, cx)),
            )
    }
}

impl Render for PrivacyEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draw_picture(window.scale_factor(), cx);
        let view = cx.weak_entity();
        let cursor = if self.is_editing() {
            CursorStyle::Crosshair
        } else {
            CursorStyle::Arrow
        };
        let panel = panel("privacy-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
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
            .child(self.render_image(cx).cursor(cursor))
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                self.status(),
                None,
                button(
                    "save",
                    include_bytes!("../assets/lucide/check.svg"),
                    self.is_ready(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.save(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "privacy_editor_test.rs"]
mod tests;
