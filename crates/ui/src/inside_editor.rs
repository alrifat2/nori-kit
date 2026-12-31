use std::{collections::HashSet, ops::Range, path::Path, sync::Arc};

use gpui::{
    ClickEvent, Context, CursorStyle, Div, EventEmitter, FocusHandle, FontWeight, KeyDownEvent,
    Pixels, Render, SharedString, Size, Stateful, Window, div, prelude::*, px, rgba, size, svg,
    uniform_list,
};
use nori_core::{
    context::FileKind,
    size::size_label,
    tool::{CancelToken, ToolError},
};
use nori_tools::files::{look_inside::Inside, unzip::UnzipFiles};

use crate::{
    editor::{
        EditorClosed, PADDING, SAVED_TIME, Stage, TOOLBAR, area, button, faded_in, failure, panel,
        run_tool, toolbar,
    },
    name_list::{ROW_HEIGHT, file_name},
    password_editor::PasswordRequest,
};

const WIDTH: f32 = 460.0;
const TITLE_HEIGHT: f32 = 18.0;
const LIST_TOP: f32 = PADDING + TITLE_HEIGHT + 8.0;
const MOST_ROWS: usize = 14;
const INDENT: f32 = 20.0;
const DEEPEST_INDENT: usize = 10;
const ARROW: f32 = 14.0;
const ICON: f32 = 15.0;
const ROW_INSET: f32 = 6.0;

pub struct PasswordNeeded(pub PasswordRequest);

#[derive(Debug, Clone, Copy, PartialEq)]
enum RowKind {
    Zip,
    Folder,
    File,
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    name: SharedString,
    bytes: u64,
    depth: usize,
    kind: RowKind,
}

fn rows(inside: &Inside) -> Vec<Row> {
    let has_titles = inside.zips.len() > 1;
    let mut rows = Vec::new();
    for zip in &inside.zips {
        if has_titles {
            let tops = zip.items.iter().filter(|item| item.depth == 0);
            rows.push(Row {
                name: file_name(&zip.path),
                bytes: tops.fold(0, |total, item| total.saturating_add(item.bytes)),
                depth: 0,
                kind: RowKind::Zip,
            });
        }
        rows.extend(zip.items.iter().map(|item| Row {
            name: item.name.clone().into(),
            bytes: item.bytes,
            depth: item.depth + usize::from(has_titles),
            kind: if item.is_folder {
                RowKind::Folder
            } else {
                RowKind::File
            },
        }));
    }
    rows
}

fn shown_rows(rows: &[Row], closed: &HashSet<usize>) -> Vec<usize> {
    let mut hidden_below = None;
    let shown = rows.iter().enumerate().filter(|(index, row)| {
        if hidden_below.is_some_and(|depth| row.depth > depth) {
            return false;
        }
        hidden_below = closed.contains(index).then_some(row.depth);
        true
    });
    shown.map(|(index, _)| index).collect()
}

fn file_icon(name: &str) -> &'static [u8] {
    let extension = Path::new(name).extension().unwrap_or_default();
    let extension = extension.to_string_lossy().to_ascii_lowercase();
    match (FileKind::of_extension(&extension), extension.as_str()) {
        (Some(FileKind::Zip), _) => include_bytes!("../assets/lucide/file-archive.svg"),
        (Some(_), _) | (_, "pdf" | "pages") => include_bytes!("../assets/lucide/file-text.svg"),
        (
            _,
            "jpg" | "jpeg" | "png" | "heic" | "heif" | "avif" | "gif" | "webp" | "tif" | "tiff"
            | "bmp" | "svg",
        ) => include_bytes!("../assets/lucide/image.svg"),
        _ => include_bytes!("../assets/lucide/file.svg"),
    }
}

fn list_height(count: usize) -> f32 {
    count.clamp(1, MOST_ROWS) as f32 * ROW_HEIGHT
}

pub fn inside_window(inside: &Inside) -> Size<Pixels> {
    let height = list_height(rows(inside).len());
    size(px(WIDTH), px(LIST_TOP + height + 8.0 + TOOLBAR))
}

pub struct InsideEditor {
    inside: Inside,
    rows: Vec<Row>,
    closed: HashSet<usize>,
    shown: Vec<usize>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for InsideEditor {}
impl EventEmitter<PasswordNeeded> for InsideEditor {}

impl InsideEditor {
    pub fn new(
        inside: Inside,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let rows = rows(&inside);
        let closed = HashSet::new();
        Self {
            shown: shown_rows(&rows, &closed),
            rows,
            closed,
            inside,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn title(&self) -> SharedString {
        match &self.inside.zips[..] {
            [zip] => file_name(&zip.path),
            zips => format!("{} zips", zips.len()).into(),
        }
    }

    pub fn status(&self) -> SharedString {
        let summary = || self.inside.summary().into();
        self.message.clone().unwrap_or_else(summary)
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.closed.remove(&index) {
            self.closed.insert(index);
        }
        self.shown = shown_rows(&self.rows, &self.closed);
        cx.notify();
    }

    fn can_unzip(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.unzip(cx),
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

    fn unzip(&mut self, cx: &mut Context<Self>) {
        if !self.can_unzip() {
            return;
        }
        let paths = self.inside.paths();
        if self.inside.is_locked {
            self.stage = Stage::Closing;
            cx.emit(PasswordNeeded(PasswordRequest::Unzip(paths)));
            return;
        }
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.message = Some("Unzipping".into());
        cx.notify();
        let unzipping = run_tool(Arc::new(UnzipFiles::default()), paths, cancel, cx);
        cx.spawn(async move |editor, cx| {
            let result = unzipping.await;
            let is_done = result.is_ok();
            let _ = editor.update(cx, |editor, cx| {
                editor.stage = if is_done {
                    Stage::Closing
                } else {
                    Stage::Editing
                };
                editor.message = match result {
                    Ok(_) => Some("Unzipped".into()),
                    Err(ToolError::Cancelled) => None,
                    Err(error) => {
                        eprintln!("Unzipping failed: {error}");
                        Some(failure(&error))
                    }
                };
                cx.notify();
            });
            if is_done {
                cx.background_executor().timer(SAVED_TIME).await;
                let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
            }
        })
        .detach();
    }
}

fn row(index: usize, row: &Row, is_open: bool, has_folders: bool) -> Stateful<Div> {
    let steps = row.depth.min(DEEPEST_INDENT);
    let has_arrow = row.kind != RowKind::File;
    let arrow: &'static [u8] = if is_open {
        include_bytes!("../assets/lucide/chevron-down.svg")
    } else {
        include_bytes!("../assets/lucide/chevron-right.svg")
    };
    let (icon, icon_color) = match row.kind {
        RowKind::Zip => (
            &include_bytes!("../assets/lucide/file-archive.svg")[..],
            0xffffffe6,
        ),
        RowKind::Folder => (
            &include_bytes!("../assets/lucide/folder.svg")[..],
            0x6cb6ffff,
        ),
        RowKind::File => (file_icon(&row.name), 0xffffff80),
    };
    let lines = (0..steps).map(|step| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(ROW_INSET + step as f32 * INDENT + ARROW / 2.0))
            .w(px(1.0))
            .bg(rgba(0xffffff24))
    });
    div()
        .id(index)
        .relative()
        .h(px(ROW_HEIGHT))
        .w_full()
        .pl(px(ROW_INSET + steps as f32 * INDENT))
        .pr(px(ROW_INSET))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .text_size(px(12.0))
        .hover(|style| style.bg(rgba(0xffffff14)))
        .when(has_arrow, |line| {
            line.cursor(CursorStyle::PointingHand)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .children(lines)
        .when(has_folders, |line| {
            line.child(
                div()
                    .flex_none()
                    .w(px(ARROW + 4.0))
                    .when(has_arrow, |slot| {
                        slot.child(
                            svg()
                                .data(arrow)
                                .size(px(ARROW))
                                .text_color(rgba(0xffffff80)),
                        )
                    }),
            )
        })
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(ICON))
                .text_color(rgba(icon_color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(7.0))
                .pr_3()
                .truncate()
                .text_color(rgba(0xffffffe6))
                .child(row.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::NORMAL)
                .text_color(rgba(0xffffff80))
                .child(size_label(row.bytes)),
        )
}

impl Render for InsideEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = WIDTH - PADDING * 2.0;
        let has_folders = self.rows.iter().any(|row| row.kind != RowKind::File);
        let list = uniform_list(
            "inside",
            self.shown.len(),
            cx.processor(move |editor, range: Range<usize>, _, cx| {
                let shown = editor.shown[range].iter().map(|&index| {
                    let item = &editor.rows[index];
                    let is_open = !editor.closed.contains(&index);
                    let line = row(index, item, is_open, has_folders);
                    if item.kind == RowKind::File {
                        return line;
                    }
                    line.on_click(cx.listener(move |editor, _: &ClickEvent, _, cx| {
                        editor.toggle(index, cx);
                    }))
                });
                shown.collect::<Vec<_>>()
            }),
        );
        let panel = panel("inside-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(
                area(PADDING, PADDING, width, TITLE_HEIGHT)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffe6))
                    .child(div().truncate().child(self.title())),
            )
            .child(
                area(
                    PADDING - ROW_INSET,
                    LIST_TOP,
                    width + ROW_INSET * 2.0,
                    list_height(self.rows.len()),
                )
                .child(list.size_full()),
            )
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                self.status(),
                None,
                button(
                    "unzip",
                    include_bytes!("../assets/lucide/package-open.svg"),
                    self.can_unzip(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.unzip(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "inside_editor_test.rs"]
mod tests;
