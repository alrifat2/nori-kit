use std::{path::PathBuf, sync::Arc};

use gpui::{
    Context, CursorStyle, Entity, EventEmitter, FontWeight, KeyDownEvent, Pixels, Render,
    SharedString, Size, Subscription, Window, div, prelude::*, px, rgba, size,
};
use nori_core::{
    rename::{NamedItem, renamed},
    tool::{CancelToken, ToolError},
};
use nori_tools::files::rename::RenameFiles;

use crate::{
    editor::{
        EditorClosed, PADDING, SAVED_TIME, Stage, TOOLBAR, area, button, faded_in, failure, panel,
        run_tool, toolbar,
    },
    name_list::{NamePair, file_name, list_height, name_list},
    text_field::{TextChanged, TextField},
};

const WIDTH: f32 = 460.0;
const TITLE_HEIGHT: f32 = 18.0;
const FIELD_TOP: f32 = PADDING + TITLE_HEIGHT + 10.0;
const FIELD_HEIGHT: f32 = 36.0;
const LIST_TOP: f32 = FIELD_TOP + FIELD_HEIGHT + 12.0;

pub fn rename_window(count: usize) -> Size<Pixels> {
    size(px(WIDTH), px(LIST_TOP + list_height(count) + 8.0 + TOOLBAR))
}

pub struct RenameEditor {
    items: Vec<NamedItem>,
    field: Entity<TextField>,
    outputs: Result<Vec<PathBuf>, &'static str>,
    pairs: Arc<[NamePair]>,
    message: Option<SharedString>,
    stage: Stage,
    animates: bool,
    _typing: Subscription,
}

impl EventEmitter<EditorClosed> for RenameEditor {}

impl RenameEditor {
    pub fn new(
        items: Vec<NamedItem>,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| TextField::new("New name", cx));
        field.read(cx).focus_handle().clone().focus(window, cx);
        let typing = cx.subscribe(&field, |editor, _, _: &TextChanged, cx| {
            editor.message = None;
            editor.preview(cx);
        });
        let mut editor = Self {
            items,
            field,
            outputs: Err(""),
            pairs: Arc::new([]),
            message: None,
            stage: Stage::Editing,
            animates,
            _typing: typing,
        };
        editor.preview(cx);
        editor
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = &self.message {
            return message.clone();
        }
        match &self.items[..] {
            [item] => format!("Rename {}", file_name(&item.path)).into(),
            items => format!("Rename {} items", items.len()).into(),
        }
    }

    pub fn new_names(&self) -> Vec<String> {
        self.pairs.iter().map(|(_, to)| to.to_string()).collect()
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        let name = self.field.read(cx).text();
        self.outputs = renamed(&self.items, &name);
        let outputs = self.outputs.as_ref().ok();
        self.pairs = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let output = outputs.map(|outputs| file_name(&outputs[index]));
                (file_name(&item.path), output.unwrap_or_default())
            })
            .collect();
        if let Err(problem) = self.outputs
            && !name.trim().is_empty()
        {
            self.message = Some(problem.into());
        }
        cx.notify();
    }

    fn can_save(&self) -> bool {
        matches!(self.stage, Stage::Editing) && self.outputs.is_ok()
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
            Stage::Editing => {
                self.stage = Stage::Closing;
                cx.emit(EditorClosed);
            }
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save() {
            return;
        }
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.message = Some("Renaming".into());
        cx.notify();
        let tool = Arc::new(RenameFiles {
            name: self.field.read(cx).text(),
        });
        let paths = self.items.iter().map(|item| item.path.clone()).collect();
        let saving = run_tool(tool, paths, cancel, cx);
        cx.spawn(async move |editor, cx| {
            let result = saving.await;
            let saved = result.is_ok();
            let _ = editor.update(cx, |editor, cx| {
                editor.stage = if saved {
                    Stage::Closing
                } else {
                    Stage::Editing
                };
                editor.message = match result {
                    Ok(_) => Some("Renamed".into()),
                    Err(ToolError::Cancelled) => None,
                    Err(error) => {
                        eprintln!("Renaming failed: {error}");
                        Some(failure(&error))
                    }
                };
                cx.notify();
            });
            if saved {
                cx.background_executor().timer(SAVED_TIME).await;
                let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
            }
        })
        .detach();
    }
}

impl Render for RenameEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = WIDTH - PADDING * 2.0;
        let panel = panel("rename-editor")
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(
                area(PADDING, PADDING, width, TITLE_HEIGHT)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffe6))
                    .child(div().truncate().child(self.status())),
            )
            .child(area(PADDING, FIELD_TOP, width, FIELD_HEIGHT).child(self.field.clone()))
            .child(
                area(PADDING, LIST_TOP, width, list_height(self.items.len()))
                    .child(name_list("new-names", self.pairs.clone())),
            )
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                SharedString::default(),
                None,
                button(
                    "save",
                    include_bytes!("../assets/lucide/check.svg"),
                    self.can_save(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.save(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "rename_editor_test.rs"]
mod tests;
