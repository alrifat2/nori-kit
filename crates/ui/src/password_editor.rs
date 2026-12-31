use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    Bounds, Context, CursorStyle, Div, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, FontWeight, KeyDownEvent, MouseButton, Pixels, Point, Render, SharedString, Size,
    UTF16Selection, Window, canvas, div, prelude::*, px, rgba, size,
};
use nori_core::tool::{CancelToken, Tool, ToolError};
use nori_tools::{
    files::{unzip::UnzipFiles, zip::ZipFiles},
    pdf::password::{ChangePassword, PasswordSource, PasswordTask},
};

use crate::editor::{
    EditorClosed, PADDING, SAVED_TIME, Stage, TOOLBAR, area, button, faded_in, failure, panel,
    run_tool, toolbar,
};

const WIDTH: f32 = 380.0;
const TITLE_HEIGHT: f32 = 18.0;
const FIELD_TOP: f32 = PADDING + TITLE_HEIGHT + 10.0;
const FIELD_HEIGHT: f32 = 36.0;
const EYE_WIDTH: f32 = 36.0;
const LONGEST_FROM_LEFT: usize = 30;

pub fn password_window() -> Size<Pixels> {
    size(px(WIDTH), px(FIELD_TOP + FIELD_HEIGHT + 8.0 + TOOLBAR))
}

#[derive(Clone)]
pub enum PasswordRequest {
    Pdf(PasswordSource),
    Zip(Vec<PathBuf>),
    Unzip(Vec<PathBuf>),
}

impl From<PasswordSource> for PasswordRequest {
    fn from(source: PasswordSource) -> Self {
        Self::Pdf(source)
    }
}

impl PasswordRequest {
    pub fn paths(&self) -> &[PathBuf] {
        match self {
            Self::Pdf(source) => &source.paths,
            Self::Zip(paths) | Self::Unzip(paths) => paths,
        }
    }

    fn title(&self) -> String {
        let named = |noun: &str| match self.paths() {
            [path] => file_name(path),
            paths => format!("{} {noun}", paths.len()),
        };
        match self {
            Self::Pdf(source) if source.task == PasswordTask::Add => {
                format!("Add a password to {}", named("PDFs"))
            }
            Self::Pdf(_) => format!("Password for {}", named("PDFs")),
            Self::Zip(_) => format!("Zip {} with a password", named("items")),
            Self::Unzip(_) => format!("Password for {}", named("zips")),
        }
    }

    fn tool(&self, password: String) -> Arc<dyn Tool> {
        match self {
            Self::Pdf(source) => Arc::new(ChangePassword {
                task: source.task,
                password,
            }),
            Self::Zip(_) => Arc::new(ZipFiles {
                password: Some(password),
            }),
            Self::Unzip(_) => Arc::new(UnzipFiles {
                password: Some(password),
            }),
        }
    }

    fn done(&self) -> &'static str {
        match self {
            Self::Pdf(source) if source.task == PasswordTask::Add => "Saved a locked copy",
            Self::Pdf(_) => "Saved an unlocked copy",
            Self::Zip(_) => "Saved a locked zip",
            Self::Unzip(_) => "Unzipped",
        }
    }
}

pub struct PasswordEditor {
    request: PasswordRequest,
    password: String,
    composing: String,
    is_visible: bool,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for PasswordEditor {}

impl PasswordEditor {
    pub fn new(
        request: impl Into<PasswordRequest>,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            request: request.into(),
            password: String::new(),
            composing: String::new(),
            is_visible: false,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = &self.message {
            return message.clone();
        }
        self.request.title().into()
    }

    pub fn shown_password(&self) -> String {
        let typed = format!("{}{}", self.password, self.composing);
        if self.is_visible {
            typed
        } else {
            "•".repeat(typed.chars().count())
        }
    }

    pub fn show_password(&mut self, cx: &mut Context<Self>) {
        self.is_visible = !self.is_visible;
        cx.notify();
    }

    fn is_editing(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn can_save(&self) -> bool {
        self.is_editing() && self.composing.is_empty() && !self.password.is_empty()
    }

    fn change(&mut self, change: impl FnOnce(&mut String), cx: &mut Context<Self>) {
        if self.is_editing() {
            change(&mut self.password);
            self.message = None;
            cx.notify();
        }
    }

    fn add(&mut self, text: &str, cx: &mut Context<Self>) {
        let typed: String = text.chars().filter(|letter| !letter.is_control()).collect();
        self.composing.clear();
        self.change(|password| password.push_str(&typed), cx);
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let command = event.keystroke.modifiers.platform;
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.save(cx),
            "backspace" if command => self.change(String::clear, cx),
            "backspace" => self.change(
                |password| {
                    password.pop();
                },
                cx,
            ),
            "v" if command => {
                let copied = cx.read_from_clipboard().and_then(|item| item.text());
                self.add(&copied.unwrap_or_default(), cx);
            }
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
        self.message = Some("Saving".into());
        cx.notify();
        let tool = self.request.tool(self.password.clone());
        let saving = run_tool(tool, self.request.paths().to_vec(), cancel, cx);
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
                    Ok(_) => Some(editor.request.done().into()),
                    Err(ToolError::Cancelled) => None,
                    Err(error) => {
                        eprintln!("The password was not used: {error}");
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

    fn render_field(&self, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let focus = self.focus.clone();
        let shown = self.shown_password();
        let is_long = shown.chars().count() > LONGEST_FROM_LEFT;
        let (id, icon): (_, &'static [u8]) = if self.is_visible {
            ("hide", include_bytes!("../assets/lucide/eye-off.svg"))
        } else {
            ("show", include_bytes!("../assets/lucide/eye.svg"))
        };
        let width = WIDTH - PADDING * 2.0;
        area(PADDING, FIELD_TOP, width, FIELD_HEIGHT)
            .rounded(px(9.0))
            .bg(rgba(0xffffff1a))
            .border_1()
            .border_color(rgba(0x0a84ffcc))
            .text_size(px(15.0))
            .text_color(rgba(0xffffffff))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let handler = ElementInputHandler::new(bounds, view);
                        window.handle_input(&focus, handler, cx);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                area(12.0, 0.0, width - 12.0 - EYE_WIDTH, FIELD_HEIGHT - 2.0)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .when(is_long, |text| text.justify_end())
                    .child(div().flex_shrink_0().whitespace_nowrap().child(shown))
                    .child(
                        div()
                            .flex_shrink_0()
                            .ml(px(1.0))
                            .w(px(1.5))
                            .h(px(18.0))
                            .bg(rgba(0x0a84ffff)),
                    ),
            )
            .child(
                area(
                    width - EYE_WIDTH,
                    1.0,
                    FIELD_HEIGHT - 4.0,
                    FIELD_HEIGHT - 4.0,
                )
                .child(
                    button(id, icon, true)
                        .bg(rgba(0x00000000))
                        .on_click(cx.listener(|editor, _, _, cx| editor.show_password(cx))),
                ),
            )
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl EntityInputHandler for PasswordEditor {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let typed = self.password.encode_utf16().count() + self.composing.encode_utf16().count();
        Some(UTF16Selection {
            range: typed..typed,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let start = self.password.encode_utf16().count();
        let length = self.composing.encode_utf16().count();
        (length > 0).then(|| start..start + length)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let composed = std::mem::take(&mut self.composing);
        self.add(&composed, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_editing() {
            self.composing = text.to_owned();
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for PasswordEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = panel("password-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, _, window, cx| editor.focus.focus(window, cx)),
            )
            .cursor(CursorStyle::Arrow)
            .child(
                area(PADDING, PADDING, WIDTH - PADDING * 2.0, TITLE_HEIGHT)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffe6))
                    .child(div().truncate().child(self.status())),
            )
            .child(self.render_field(cx))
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
#[path = "password_editor_test.rs"]
mod tests;
