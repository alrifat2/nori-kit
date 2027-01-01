use std::{collections::HashMap, env, fs, io, path::PathBuf, sync::Arc};

use gpui::{
    Context, CursorStyle, Div, Entity, EventEmitter, FontWeight, KeyDownEvent, Pixels, Render,
    RenderImage, ScrollStrategy, SharedString, Size, Stateful, Subscription, Task,
    UniformListScrollHandle, Window, div, img, prelude::*, px, rgba, size, svg, uniform_list,
};
use nori_core::{
    clipboard::{Clip, ClipHistory, ClipKind, Copied, age_label},
    crop::PixelSize,
};
use nori_platform_macos::{
    date::{local_time, today},
    icon::file_icon,
    image::{data_tile, file_tile},
    permission::Permission,
};

use crate::{
    editor::{
        EditorClosed, PADDING, TOOLBAR, area, button, faded_in, panel, picture, text_button,
        toolbar,
    },
    text_field::{TextChanged, TextField},
};

const WIDTH: f32 = 420.0;
const SEARCH_TOP: f32 = 16.0;
const SEARCH_HEIGHT: f32 = 30.0;
const KINDS_TOP: f32 = SEARCH_TOP + SEARCH_HEIGHT + 10.0;
const KINDS_HEIGHT: f32 = 26.0;
const LIST_TOP: f32 = KINDS_TOP + KINDS_HEIGHT + 10.0;
const LIST_LEFT: f32 = 8.0;
const ROW_HEIGHT: f32 = 58.0;
const ROWS: f32 = 6.5;
const TILE: f32 = 36.0;
const LONGEST_SEARCH: usize = 80;
const KINDS: [(&str, Option<ClipKind>); 5] = [
    ("All", None),
    ("Images", Some(ClipKind::Image)),
    ("Notes", Some(ClipKind::Note)),
    ("Links", Some(ClipKind::Link)),
    ("Files", Some(ClipKind::File)),
];

pub fn clipboard_window() -> Size<Pixels> {
    size(px(WIDTH), px(LIST_TOP + ROW_HEIGHT * ROWS + TOOLBAR))
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardEvent {
    Chosen(Clip),
    Cleared,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Art {
    Icon(PathBuf),
    File(PathBuf),
    Picture(usize),
}

impl Art {
    fn of(copied: &Copied) -> Option<Self> {
        match &copied.clip {
            Clip::Text(_) => copied
                .source
                .as_ref()
                .map(|source| Self::Icon(source.app.clone())),
            Clip::Picture { bytes, .. } => Some(Self::Picture(bytes.as_ptr().addr())),
            Clip::Files(paths) => paths.first().cloned().map(match copied.clip.kind() {
                ClipKind::Image => Self::File,
                _ => Self::Icon,
            }),
        }
    }

    fn load(&self, clip: &Clip) -> Loaded {
        let side = (TILE * 2.0) as u32;
        let size = PixelSize {
            width: side,
            height: side,
        };
        let pixels = match (self, clip) {
            (Self::Icon(path), _) => file_icon(path, size),
            (Self::File(path), _) => file_tile(path, size).or_else(|_| file_icon(path, size)),
            (Self::Picture(_), Clip::Picture { bytes, .. }) => data_tile(bytes, size),
            (Self::Picture(_), _) => Err(io::ErrorKind::InvalidData.into()),
        };
        let bytes = match self {
            Self::File(path) => fs::metadata(path).ok().map(|file| file.len()),
            _ => None,
        };
        Loaded {
            picture: pixels.and_then(|pixels| picture(size, pixels)).ok(),
            bytes,
        }
    }
}

struct Loaded {
    picture: Option<Arc<RenderImage>>,
    bytes: Option<u64>,
}

struct Row {
    copied: Copied,
    title: SharedString,
    age: String,
    art: Option<Art>,
}

impl Row {
    fn new(copied: Copied) -> Self {
        let elapsed = copied.time.elapsed().unwrap_or_default();
        Self {
            title: copied.title().into(),
            age: age_label(elapsed, local_time(copied.time).date, today()),
            art: Art::of(&copied),
            copied,
        }
    }
}

pub struct ClipboardEditor {
    history: ClipHistory,
    rows: Vec<Row>,
    loaded: HashMap<Art, Loaded>,
    home: PathBuf,
    kind: Option<ClipKind>,
    selected: usize,
    search: Entity<TextField>,
    can_read: bool,
    scroll: UniformListScrollHandle,
    animates: bool,
    _searching: Subscription,
    _loading: Task<()>,
}

impl EventEmitter<EditorClosed> for ClipboardEditor {}
impl EventEmitter<ClipboardEvent> for ClipboardEditor {}

impl ClipboardEditor {
    pub fn new(
        history: ClipHistory,
        can_read: bool,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextField::new("Search", cx).holding(LONGEST_SEARCH).small());
        let focus = search.read(cx).focus_handle().clone();
        focus.focus(window, cx);
        let searching = cx.subscribe(&search, |editor, _, _: &TextChanged, cx| editor.look(cx));
        let loading = load_art(&history, cx);
        let mut editor = Self {
            history,
            rows: Vec::new(),
            loaded: HashMap::new(),
            home: env::home_dir().unwrap_or_default(),
            kind: None,
            selected: 0,
            search,
            can_read,
            scroll: UniformListScrollHandle::new(),
            animates,
            _searching: searching,
            _loading: loading,
        };
        editor.look(cx);
        editor
    }

    pub fn titles(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.title.to_string()).collect()
    }

    pub fn details(&self) -> Vec<String> {
        self.rows.iter().map(|row| self.details_of(row)).collect()
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn show(&mut self, kind: Option<ClipKind>, cx: &mut Context<Self>) {
        self.kind = kind;
        self.look(cx);
    }

    fn details_of(&self, row: &Row) -> String {
        let loaded = row.art.as_ref().and_then(|art| self.loaded.get(art));
        let bytes = loaded.and_then(|loaded| loaded.bytes);
        row.copied.details(bytes, &self.home, &row.age)
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let found = self.history.search(&self.search.read(cx).text(), self.kind);
        self.rows = found.into_iter().map(Row::new).collect();
        self.select(0, cx);
    }

    fn select(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = row.min(self.rows.len().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(row) {
            cx.emit(ClipboardEvent::Chosen(row.copied.clip.clone()));
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        cx.emit(ClipboardEvent::Cleared);
        self.look(cx);
    }

    fn show_next_kind(&mut self, goes_back: bool, cx: &mut Context<Self>) {
        let shown = KINDS.iter().position(|(_, kind)| *kind == self.kind);
        let step = if goes_back { KINDS.len() - 1 } else { 1 };
        let (_, kind) = KINDS[(shown.unwrap_or(0) + step) % KINDS.len()];
        self.show(kind, cx);
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(EditorClosed),
            "enter" => self.choose(self.selected, cx),
            "up" => self.select(self.selected.saturating_sub(1), cx),
            "down" => self.select(self.selected + 1, cx),
            "tab" => self.show_next_kind(event.keystroke.modifiers.shift, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn empty_message(&self, cx: &Context<Self>) -> &'static str {
        if !self.search.read(cx).text().is_empty() {
            return "No matches";
        }
        if !self.can_read {
            return "Set Paste from Other Apps to Allow for Nori";
        }
        match self.kind {
            None => "Things you copy while Nori is open appear here",
            Some(ClipKind::Image) => "No images copied yet",
            Some(ClipKind::Note) => "No notes copied yet",
            Some(ClipKind::Link) => "No links copied yet",
            Some(ClipKind::File) => "No files copied yet",
        }
    }

    fn kind_buttons(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let buttons = KINDS.map(|(label, kind)| {
            let is_shown = self.kind == kind;
            div()
                .id(label)
                .h_full()
                .px(px(12.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .rounded(px(KINDS_HEIGHT / 2.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .map(|button| {
                    if is_shown {
                        button.bg(rgba(0xffffffe6)).text_color(rgba(0x1c1c1eff))
                    } else {
                        button
                            .bg(rgba(0xffffff14))
                            .text_color(rgba(0xffffffb3))
                            .hover(|style| style.bg(rgba(0xffffff29)))
                    }
                })
                .child(label)
                .on_click(cx.listener(move |editor, _, _, cx| editor.show(kind, cx)))
        });
        area(0.0, KINDS_TOP, WIDTH, KINDS_HEIGHT)
            .id("kinds")
            .px(px(PADDING))
            .flex()
            .gap(px(6.0))
            .overflow_x_scroll()
            .children(buttons)
    }

    fn row_view(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let row = &self.rows[index];
        let is_selected = index == self.selected;
        div()
            .id(index)
            .h(px(ROW_HEIGHT))
            .w_full()
            .px(px(PADDING - LIST_LEFT))
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(10.0))
            .cursor(CursorStyle::PointingHand)
            .when(is_selected, |row| row.bg(rgba(0xffffff1f)))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(rgba(0xffffff0f)))
            })
            .child(self.tile(row))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffffffeb))
                            .child(row.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgba(0xffffff80))
                            .child(self.details_of(row)),
                    ),
            )
            .on_click(cx.listener(move |editor, _, _, cx| editor.choose(index, cx)))
    }

    fn tile(&self, row: &Row) -> Div {
        let tile = div().size(px(TILE)).flex_shrink_0();
        let loaded = row.art.as_ref().and_then(|art| self.loaded.get(art));
        if let Some(picture) = loaded.and_then(|loaded| loaded.picture.clone()) {
            let is_photo = row.copied.clip.kind() == ClipKind::Image;
            return tile.child(
                img(picture)
                    .size_full()
                    .when(is_photo, |picture| picture.rounded(px(8.0))),
            );
        }
        let icon: &'static [u8] = match row.copied.clip.kind() {
            ClipKind::Image => include_bytes!("../assets/lucide/image.svg"),
            ClipKind::Note => include_bytes!("../assets/lucide/file-text.svg"),
            ClipKind::Link => include_bytes!("../assets/lucide/external-link.svg"),
            ClipKind::File => include_bytes!("../assets/lucide/file.svg"),
        };
        tile.flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(rgba(0xffffff14))
            .child(svg().data(icon).size(px(18.0)).text_color(rgba(0xffffffb3)))
    }
}

fn load_art(history: &ClipHistory, cx: &mut Context<ClipboardEditor>) -> Task<()> {
    let copies = history.search("", None);
    cx.spawn(async move |view, cx| {
        for copied in copies {
            let Some(art) = Art::of(&copied) else {
                continue;
            };
            let Ok(is_loaded) = view.read_with(cx, |editor, _| editor.loaded.contains_key(&art))
            else {
                return;
            };
            if is_loaded {
                continue;
            }
            let wanted = art.clone();
            let loading = cx
                .background_executor()
                .spawn(async move { wanted.load(&copied.clip) });
            let loaded = loading.await;
            let shown = view.update(cx, |editor, cx| {
                editor.loaded.insert(art, loaded);
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
        }
    })
}

impl Render for ClipboardEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = uniform_list(
            "clips",
            self.rows.len(),
            cx.processor(|editor, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| editor.row_view(index, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let width = WIDTH - PADDING * 2.0;
        let list_area = || {
            area(
                LIST_LEFT,
                LIST_TOP,
                WIDTH - LIST_LEFT * 2.0,
                ROW_HEIGHT * ROWS,
            )
        };
        let panel = panel("clipboard-editor")
            .on_key_down(cx.listener(Self::key_pressed))
            .cursor(CursorStyle::Arrow)
            .child(area(PADDING, SEARCH_TOP, width, SEARCH_HEIGHT).child(self.search.clone()))
            .child(self.kind_buttons(cx))
            .child(list_area().child(list))
            .when(self.rows.is_empty(), |panel| {
                panel.child(
                    list_area()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xffffff80))
                        .child(self.empty_message(cx))
                        .when(!self.can_read, |message| {
                            message.child(text_button("settings", "Open Settings").on_click(
                                |_, _, _| {
                                    Permission::Pasteboard.ask();
                                    Permission::Pasteboard.open_settings();
                                },
                            ))
                        }),
                )
            })
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(EditorClosed))),
                "Forgotten on quit".into(),
                None,
                button(
                    "clear",
                    include_bytes!("../assets/lucide/trash-2.svg"),
                    !self.rows.is_empty(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.clear(cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "clipboard_editor_test.rs"]
mod tests;
