use std::sync::Arc;

use gpui::{
    Context, CursorStyle, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Pixels, Render,
    SharedString, Size, Window, div, prelude::*, px, rgba, size,
};
use nori_core::tool::{CancelToken, ToolError};
use nori_tools::files::duplicates::{Duplicates, TrashDuplicates};

use crate::{
    editor::{
        EditorClosed, PADDING, SAVED_TIME, Stage, TOOLBAR, area, button, faded_in, failure, panel,
        run_tool, toolbar,
    },
    name_list::{NamePair, ROW_HEIGHT, list_height, name_in_folder, name_list, row},
};

const WIDTH: f32 = 560.0;
const TITLE_HEIGHT: f32 = 18.0;
const HEADER_TOP: f32 = PADDING + TITLE_HEIGHT + 6.0;
const LIST_TOP: f32 = HEADER_TOP + ROW_HEIGHT;

pub fn duplicates_window(count: usize) -> Size<Pixels> {
    size(px(WIDTH), px(LIST_TOP + list_height(count) + 8.0 + TOOLBAR))
}

pub struct DuplicatesEditor {
    found: Duplicates,
    pairs: Arc<[NamePair]>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for DuplicatesEditor {}

impl DuplicatesEditor {
    pub fn new(
        found: Duplicates,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let pairs = found.sets.iter().flat_map(|set| {
            let kept = name_in_folder(&set.kept);
            let extras = set.extras.iter();
            extras.map(move |extra| (name_in_folder(extra), kept.clone()))
        });
        Self {
            pairs: pairs.collect(),
            found,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn status(&self) -> SharedString {
        let summary = || self.found.summary().into();
        self.message.clone().unwrap_or_else(summary)
    }

    fn can_save(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.cancel(cx);
            cx.stop_propagation();
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Saving(cancel) => cancel.cancel(),
            Stage::Closing => {}
            Stage::Editing => {
                self.stage = Stage::Closing;
                cx.emit(EditorClosed);
            }
        }
    }

    pub fn move_to_trash(&mut self, cx: &mut Context<Self>) {
        if !self.can_save() {
            return;
        }
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.message = Some("Moving to Trash".into());
        cx.notify();
        let tool = Arc::new(TrashDuplicates {
            found: self.found.clone(),
        });
        let trashing = run_tool(tool, Vec::new(), cancel, cx);
        cx.spawn(async move |editor, cx| {
            let message = match trashing.await {
                Ok(outcome) => outcome.note.unwrap_or_default().into(),
                Err(ToolError::Cancelled) => "Stopped".into(),
                Err(error) => {
                    eprintln!("Moving duplicates failed: {error}");
                    failure(&error)
                }
            };
            let _ = editor.update(cx, |editor, cx| {
                editor.stage = Stage::Closing;
                editor.message = Some(message);
                cx.notify();
            });
            cx.background_executor().timer(SAVED_TIME * 2).await;
            let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
        })
        .detach();
    }
}

impl Render for DuplicatesEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = WIDTH - PADDING * 2.0;
        let panel = panel("duplicates-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(
                area(PADDING, PADDING, width, TITLE_HEIGHT)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffe6))
                    .child(div().truncate().child(self.status())),
            )
            .child(
                area(PADDING, HEADER_TOP, width, ROW_HEIGHT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row(&("Goes to Trash".into(), "Stays".into()))),
            )
            .child(
                area(PADDING, LIST_TOP, width, list_height(self.pairs.len()))
                    .child(name_list("copies", self.pairs.clone())),
            )
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                SharedString::default(),
                None,
                button(
                    "trash",
                    include_bytes!("../assets/lucide/trash-2.svg"),
                    self.can_save(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.move_to_trash(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "duplicates_editor_test.rs"]
mod tests;
