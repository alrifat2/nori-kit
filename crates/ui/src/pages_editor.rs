use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    sync::Arc,
};

use gpui::{
    Context, CursorStyle, Div, EventEmitter, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, Point, Render, RenderImage, ScrollDelta,
    ScrollEvent, SharedString, Size, Stateful, Window, div, img, prelude::*, px, rgba, size,
};
use nori_core::{
    crop::PixelSize,
    pages::{PageBoard, PageGrid, PlacedPage},
    tool::{CancelToken, Outcome, Tool, ToolError},
};
use nori_platform_macos::pdf::PdfFile;
use nori_tools::pdf::{
    arrange::{ArrangePages, PagesSource},
    split::SplitPdfs,
};

use crate::editor::{
    EditorClosed, EditorLayout, PADDING, SAVED_TIME, Stage, TOOLBAR, area, button, faded_in,
    failure, follow_mouse, panel, picture, run_tool, toolbar,
};

const SMALLEST_CELL: (f32, f32) = (240.0, 316.0);
const MOST_SCALE: f32 = 2.0;
const AROUND_THUMB: (f32, f32) = (24.0, 38.0);
const HELD_SCALE: f32 = 0.5;
const THUMB_TOP: f32 = 8.0;
const SMALLEST_ROOM: f32 = 640.0;
const SCREEN_SHARE: f32 = 0.85;
const DRAG_START: f32 = 4.0;
const LINE_HEIGHT: f32 = 40.0;
const EDGE: f32 = 28.0;
const EDGE_STEP: f32 = 7.0;
const BATCH: usize = 6;
const MOST_THUMBS: usize = 48;
const HINT: &str = "Click to select, drag to move";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PagesLayout {
    pub editor: EditorLayout,
    grid: PageGrid,
}

pub fn pages_layout(count: usize, screen: Size<f32>) -> PagesLayout {
    let below = TOOLBAR + PADDING / 2.0;
    let most = (
        screen.width * SCREEN_SHARE - PADDING * 2.0,
        screen.height * SCREEN_SHARE - PADDING - below,
    );
    let fitted = PageGrid::fitted(count, SMALLEST_CELL, most, MOST_SCALE);
    let width = fitted.width.max(SMALLEST_ROOM);
    let grid = PageGrid { width, ..fitted };
    let room = (width, grid.height(count).min(most.1).round());
    let editor = EditorLayout {
        window: size(px(width + PADDING * 2.0), px(room.1 + PADDING + below)),
        room,
    };
    PagesLayout { editor, grid }
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Save,
    PullOut,
    Split,
}

struct Drag {
    place: Option<usize>,
    start: (f32, f32),
    now: (f32, f32),
    extends: bool,
    moves: bool,
}

pub struct PagesEditor {
    source: PagesSource,
    layout: EditorLayout,
    grid: PageGrid,
    board: PageBoard,
    thumbs: HashMap<PlacedPage, Arc<RenderImage>>,
    unreadable: HashSet<PlacedPage>,
    loading: bool,
    scroll: f32,
    drag: Option<Drag>,
    hint: Option<SharedString>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
}

impl EventEmitter<EditorClosed> for PagesEditor {}

impl PagesEditor {
    pub fn new(
        source: PagesSource,
        layout: PagesLayout,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.on_release(|editor, cx| {
            for (_, thumb) in editor.thumbs.drain() {
                cx.drop_image(thumb, None);
            }
        })
        .detach();
        Self {
            board: PageBoard::new(source.pages.len()),
            grid: layout.grid,
            source,
            layout: layout.editor,
            thumbs: HashMap::new(),
            unreadable: HashSet::new(),
            loading: false,
            scroll: 0.0,
            drag: None,
            hint: None,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
        }
    }

    pub fn board(&self) -> &PageBoard {
        &self.board
    }

    pub fn is_drawn(&self) -> bool {
        !self.loading && self.missing_thumbs().is_empty()
    }

    pub fn page_position(&self, place: usize) -> Point<Pixels> {
        let (x, y) = self.grid.position(place);
        self.layout.position(
            x + self.grid.cell.0 / 2.0,
            y + self.grid.cell.1 / 2.0 - self.scroll,
        )
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = self.message.as_ref().or(self.hint.as_ref()) {
            return message.clone();
        }
        match self.board.selected() {
            0 => HINT.into(),
            1 => "1 page selected".into(),
            selected => format!("{selected} pages selected").into(),
        }
    }

    fn is_editing(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn count(&self) -> usize {
        self.board.pages().len()
    }

    fn change(&mut self, change: impl FnOnce(&mut PageBoard), cx: &mut Context<Self>) {
        if self.is_editing() {
            change(&mut self.board);
            self.drag = None;
            self.message = None;
            self.scroll_by(0.0);
            cx.notify();
        }
    }

    fn scroll_by(&mut self, distance: f32) -> bool {
        let before = self.scroll;
        let most = (self.grid.height(self.count()) - self.layout.room.1).max(0.0);
        self.scroll = (self.scroll + distance).clamp(0.0, most);
        self.scroll != before
    }

    fn scroll_at_edge(&mut self) -> bool {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.moves) else {
            return false;
        };
        if drag.now.1 < EDGE {
            self.scroll_by(-EDGE_STEP)
        } else if drag.now.1 > self.layout.room.1 - EDGE {
            self.scroll_by(EDGE_STEP)
        } else {
            false
        }
    }

    fn on_grid(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x, y + self.scroll)
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let start = self.layout.in_room(event.position);
        if self.is_editing() && self.layout.holds(start) {
            self.message = None;
            self.drag = Some(Drag {
                place: self.grid.place_at(self.on_grid(start), self.count()),
                start,
                now: start,
                extends: event.modifiers.shift,
                moves: false,
            });
            cx.notify();
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            if self.drag.take().is_some() {
                cx.notify();
            }
            return;
        }
        let now = self.layout.in_room(event.position);
        if let Some(drag) = &mut self.drag {
            drag.now = now;
            let distance = (now.0 - drag.start.0).hypot(now.1 - drag.start.1);
            drag.moves |= drag.place.is_some() && distance >= DRAG_START;
            cx.notify();
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let gap = self.grid.gap_at(self.on_grid(drag.now), self.count());
        self.change(
            |board| match drag.place {
                Some(place) if drag.moves => board.move_to(place, gap),
                Some(place) if drag.extends => board.select_through(place),
                Some(place) => board.toggle(place),
                None => board.select_none(),
            },
            cx,
        );
    }

    fn scrolled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let distance = match event.delta {
            ScrollDelta::Pixels(delta) => delta.y.as_f32(),
            ScrollDelta::Lines(lines) => lines.y * LINE_HEIGHT,
        };
        if self.scroll_by(-distance) {
            cx.notify();
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let command = event.keystroke.modifiers.platform;
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.apply(Change::Save, cx),
            "backspace" | "delete" => self.change(PageBoard::delete, cx),
            "a" if command => self.change(PageBoard::select_all, cx),
            "z" if command => self.change(PageBoard::undo, cx),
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

    fn allows(&self, change: Change) -> bool {
        self.is_editing()
            && match change {
                Change::Save => self.board.is_changed(),
                Change::PullOut => self.board.selected() > 0,
                Change::Split => self.count() > 1,
            }
    }

    fn apply(&mut self, change: Change, cx: &mut Context<Self>) {
        if !self.allows(change) {
            return;
        }
        let tool: Arc<dyn Tool> = match change {
            Change::Save => Arc::new(ArrangePages {
                pages: self.board.pages().to_vec(),
                pulls_out: false,
            }),
            Change::PullOut => Arc::new(ArrangePages {
                pages: self.board.selected_pages(),
                pulls_out: true,
            }),
            Change::Split => Arc::new(SplitPdfs {
                chosen: Some(self.board.pages().to_vec()),
            }),
        };
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.drag = None;
        self.message = Some("Saving".into());
        cx.notify();
        let saving = run_tool(tool, vec![self.source.path.clone()], cancel, cx);
        cx.spawn(async move |editor, cx| {
            let result = saving.await;
            let closes = editor.update(cx, |editor, cx| editor.applied(change, result, cx));
            if closes.unwrap_or(false) {
                cx.background_executor().timer(SAVED_TIME).await;
                let _ = editor.update(cx, |_, cx| cx.emit(EditorClosed));
            }
        })
        .detach();
    }

    fn applied(
        &mut self,
        change: Change,
        result: Result<Outcome, ToolError>,
        cx: &mut Context<Self>,
    ) -> bool {
        let saved = result.is_ok() && change == Change::Save;
        self.stage = if saved {
            Stage::Closing
        } else {
            Stage::Editing
        };
        self.message = Some(match result {
            Ok(_) if change == Change::PullOut => "Saved as a new PDF".into(),
            Ok(outcome) if change == Change::Split => {
                format!("Saved {} PDFs", outcome.outputs.len()).into()
            }
            Ok(_) => "Saved".into(),
            Err(ToolError::Cancelled) => "Stopped".into(),
            Err(error) => {
                eprintln!("Edit failed: {error}");
                failure(&error)
            }
        });
        cx.notify();
        saved
    }

    fn visible(&self) -> Vec<PlacedPage> {
        let shown = self
            .grid
            .shown(self.scroll, self.layout.room.1, self.count());
        self.board.pages()[shown].to_vec()
    }

    fn missing_thumbs(&self) -> Vec<PlacedPage> {
        let known =
            |page: &PlacedPage| self.thumbs.contains_key(page) || self.unreadable.contains(page);
        let visible = self.visible().into_iter();
        visible.filter(|page| !known(page)).take(BATCH).collect()
    }

    fn thumb_room(&self) -> (f32, f32) {
        let (width, height) = self.grid.cell;
        (width - AROUND_THUMB.0, height - AROUND_THUMB.1)
    }

    fn thumb_size(&self, placed: PlacedPage) -> (f32, f32) {
        let (width, height) = self.source.pages[placed.page];
        let (width, height) = if placed.turns % 2 == 0 {
            (width as f32, height as f32)
        } else {
            (height as f32, width as f32)
        };
        let room = self.thumb_room();
        let scale = (room.0 / width).min(room.1 / height);
        (width * scale, height * scale)
    }

    fn draw_thumbs(&mut self, density: f32, cx: &mut Context<Self>) {
        let missing = self.missing_thumbs();
        if self.loading || missing.is_empty() {
            return;
        }
        self.loading = true;
        let wanted: Vec<_> = missing
            .into_iter()
            .map(|placed| (placed, self.thumb_size(placed)))
            .collect();
        let path = self.source.path.clone();
        let drawing = cx
            .background_executor()
            .spawn(async move { draw_pages(&path, wanted, density) });
        cx.spawn(async move |editor, cx| {
            let drawn = drawing.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.loading = false;
                for (placed, thumb) in drawn {
                    match thumb {
                        Ok(thumb) => {
                            editor.thumbs.insert(placed, thumb);
                        }
                        Err(error) => {
                            eprintln!("Preview failed: {error}");
                            editor.unreadable.insert(placed);
                        }
                    }
                }
                editor.forget_thumbs(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn forget_thumbs(&mut self, cx: &mut Context<Self>) {
        if self.thumbs.len() <= MOST_THUMBS {
            return;
        }
        let visible: HashSet<_> = self.visible().into_iter().collect();
        self.thumbs.retain(|placed, thumb| {
            let keeps = visible.contains(placed);
            if !keeps {
                cx.drop_image(thumb.clone(), None);
            }
            keeps
        });
    }

    fn render_thumb(&self, placed: PlacedPage, x: f32, y: f32, scale: f32) -> Div {
        let (width, height) = self.thumb_size(placed);
        let (width, height) = (width * scale, height * scale);
        area(x - width / 2.0, y - height / 2.0, width, height)
            .bg(rgba(0xffffffff))
            .children(
                self.thumbs
                    .get(&placed)
                    .map(|thumb| img(thumb.clone()).size_full().object_fit(ObjectFit::Fill)),
            )
    }

    fn render_page(&self, place: usize, placed: PlacedPage) -> Div {
        let (x, y) = self.grid.position(place);
        let cell = self.grid.cell;
        let thumb_height = self.thumb_room().1;
        let selected = self.board.is_selected(place);
        let moves = self.drag.as_ref().filter(|drag| drag.moves);
        let is_moving = moves.is_some_and(|drag| {
            drag.place == Some(place)
                || selected && drag.place.is_some_and(|held| self.board.is_selected(held))
        });
        area(x, y - self.scroll, cell.0, cell.1)
            .when(is_moving, |page| page.opacity(0.35))
            .child(
                area(4.0, 0.0, cell.0 - 8.0, cell.1 - 4.0)
                    .rounded(px(10.0))
                    .when(selected, |frame| {
                        frame
                            .bg(rgba(0x0a84ff4d))
                            .border_2()
                            .border_color(rgba(0x0a84ffff))
                    }),
            )
            .child(self.render_thumb(placed, cell.0 / 2.0, THUMB_TOP + thumb_height / 2.0, 1.0))
            .child(
                area(0.0, THUMB_TOP + thumb_height + 4.0, cell.0, 16.0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(rgba(0xffffffb3))
                    .child(format!("{}", placed.page + 1)),
            )
    }

    fn render_drop(&self) -> Vec<Div> {
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.moves) else {
            return Vec::new();
        };
        let place = drag.place.unwrap_or_default();
        let (_, y) = self.on_grid(drag.now);
        let gap = self.grid.gap_at(self.on_grid(drag.now), self.count());
        let columns = self.grid.columns();
        let row = (y / self.grid.cell.1).max(0.0) as usize;
        let (left, top) = if gap > 0 && (gap == (row + 1) * columns || gap == self.count()) {
            let (left, top) = self.grid.position(gap - 1);
            (left + self.grid.cell.0, top)
        } else {
            self.grid.position(gap)
        };
        let line = area(
            left - 1.5,
            top - self.scroll + 4.0,
            3.0,
            self.grid.cell.1 - 12.0,
        )
        .rounded(px(1.5))
        .bg(rgba(0x0a84ffff));
        let held = self
            .render_thumb(
                self.board.pages()[place],
                drag.now.0,
                drag.now.1,
                HELD_SCALE,
            )
            .border_2()
            .border_color(rgba(0x0a84ffff))
            .opacity(0.9);
        vec![line, held]
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> Div {
        let editing = self.is_editing();
        let selected = self.board.selected();
        let everything = if selected == 0 { "Turn all" } else { "Turn" };
        let action = |id, icon, enabled, hint: &'static str, cx: &mut Context<Self>| {
            button(id, icon, enabled).on_hover(cx.listener(move |editor, hovered: &bool, _, cx| {
                editor.hint = hovered.then(|| hint.into());
                cx.notify();
            }))
        };
        div()
            .flex()
            .gap_2()
            .child(
                action(
                    "turn",
                    include_bytes!("../assets/lucide/rotate-cw-square.svg"),
                    editing,
                    everything,
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.change(PageBoard::turn, cx))),
            )
            .child(
                action(
                    "delete",
                    include_bytes!("../assets/lucide/trash-2.svg"),
                    editing && self.board.can_delete(),
                    "Delete selected pages",
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.change(PageBoard::delete, cx))),
            )
            .child(
                action(
                    "pull-out",
                    include_bytes!("../assets/lucide/file-output.svg"),
                    self.allows(Change::PullOut),
                    "Save selected as a new PDF",
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.apply(Change::PullOut, cx))),
            )
            .child(
                action(
                    "split",
                    include_bytes!("../assets/lucide/scissors.svg"),
                    self.allows(Change::Split),
                    "Save every page on its own",
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.apply(Change::Split, cx))),
            )
            .child(
                action(
                    "undo",
                    include_bytes!("../assets/lucide/undo-2.svg"),
                    editing && self.board.can_undo(),
                    "Undo",
                    cx,
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.change(PageBoard::undo, cx))),
            )
    }

    fn render_room(&self) -> Stateful<Div> {
        let (width, height) = self.layout.room;
        let shown = self.grid.shown(self.scroll, height, self.count());
        let is_moving = self.drag.as_ref().is_some_and(|drag| drag.moves);
        area(PADDING, PADDING, width, height)
            .id("pages")
            .overflow_hidden()
            .cursor(if is_moving {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::PointingHand
            })
            .children(shown.map(|place| self.render_page(place, self.board.pages()[place])))
            .children(self.render_drop())
    }
}

fn draw_pages(
    path: &Path,
    pages: Vec<(PlacedPage, (f32, f32))>,
    density: f32,
) -> Vec<(PlacedPage, io::Result<Arc<RenderImage>>)> {
    let file = PdfFile::open(path);
    let draw = |placed: PlacedPage, (width, height): (f32, f32)| {
        let file = file
            .as_ref()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let pixels = |length: f32| (length * density).round().max(1.0) as u32;
        let shown = PixelSize {
            width: pixels(width),
            height: pixels(height),
        };
        let upright = if placed.turns % 2 == 0 {
            shown
        } else {
            PixelSize {
                width: shown.height,
                height: shown.width,
            }
        };
        let bytes = file.preview(placed.page, upright)?;
        let page = image::RgbaImage::from_raw(upright.width, upright.height, bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        let turned = match placed.turns % 4 {
            1 => image::imageops::rotate90(&page),
            2 => image::imageops::rotate180(&page),
            3 => image::imageops::rotate270(&page),
            _ => page,
        };
        picture(shown, turned.into_raw())
    };
    pages
        .into_iter()
        .map(|(placed, size)| (placed, draw(placed, size)))
        .collect()
}

impl Render for PagesEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.scroll_at_edge() {
            window.request_animation_frame();
        }
        self.draw_thumbs(window.scale_factor(), cx);
        let panel = panel("pages-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_scroll(cx.listener(Self::scrolled))
            .child(follow_mouse(Self::moved, Self::released, cx))
            .child(self.render_room())
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                self.status(),
                Some(self.render_actions(cx)),
                button(
                    "save",
                    include_bytes!("../assets/lucide/check.svg"),
                    self.allows(Change::Save),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.apply(Change::Save, cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "pages_editor_test.rs"]
mod tests;
