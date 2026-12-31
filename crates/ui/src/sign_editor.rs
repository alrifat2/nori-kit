use std::{io, sync::Arc};

use gpui::{
    ClickEvent, Context, CursorStyle, Div, Entity, EventEmitter, FillOptions, FillRule,
    FocusHandle, KeyDownEvent, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent,
    ObjectFit, PathBuilder, PathStyle, Pixels, Point, Render, RenderImage, Rgba, SharedString,
    Size, Stateful, StrokeOptions, Subscription, Window, canvas, div, img, point, prelude::*, px,
    rgba, svg,
};
use nori_core::{
    crop::{CropFrame, PixelSize},
    date::Date,
    signature::{Drawing, InkStroke, InkStyle, Signature, SignatureGrip, SignatureSpot},
    tool::{CancelToken, ToolError},
};
use nori_platform_macos::{
    date::today,
    handwriting::{handwritten, printed},
    pdf::PdfFile,
};
use nori_tools::pdf::{
    arrange::PagesSource,
    sign::{SignPdf, SignedPlace},
};

use crate::{
    calendar::{CALENDAR_HEIGHT, CALENDAR_WIDTH, Calendar, CalendarEvent},
    editor::{
        BUTTON_SIZE, EditorClosed, EditorLayout, PADDING, SAVED_TIME, Stage, area, button,
        faded_in, failure, follow_mouse, largest, pager, panel, picture, run_tool, toolbar,
    },
    text_field::{TextChanged, TextField},
};

const PAD_SHAPE: f32 = 2.4;
const PEN_SHARE: f32 = 1.0 / 180.0;
const LINE_HEIGHT: f32 = 0.74;
const GRIP_REACH: f32 = 14.0;
const KNOB_SIZE: f32 = 12.0;
const ENLARGED: f32 = 3.0;
const SMALLEST_ROOM: (f32, f32) = (660.0, 280.0);
const BADGE_SIZE: f32 = 16.0;
const OUTLINE_GAP: f32 = 4.0;
const FIELD_HEIGHT: f32 = 36.0;
const GAP: f32 = 12.0;
const STYLE_COLUMNS: usize = 2;
const STYLE_ROWS: usize = 2;
const EXAMPLE: &str = "Your Name";
const BLUE: u32 = 0x0a84ffff;

pub fn sign_layout(source: &PagesSource, screen: Size<f32>) -> EditorLayout {
    let pages = source.pages.iter();
    let size =
        largest(pages.map(|(width, height)| (*width as f32 * ENLARGED, *height as f32 * ENLARGED)));
    let layout = EditorLayout::new(size, screen, 0.0);
    let room = (
        layout.room.0.max(SMALLEST_ROOM.0),
        layout.room.1.max(SMALLEST_ROOM.1),
    );
    let height = layout.window.height + px(room.1 - layout.room.1);
    EditorLayout {
        window: gpui::size(px(room.0 + PADDING * 2.0), height),
        room,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Draw,
    Type,
}

struct Mark {
    page: usize,
    spot: SignatureSpot,
    ink: Signature,
    date: Option<Date>,
}

struct Shown {
    page: usize,
    picture: Arc<RenderImage>,
}

#[derive(Clone, Copy)]
enum Hold {
    Pen,
    Signature(SignatureGrip, (f32, f32), SignatureSpot),
}

pub struct SignEditor {
    source: PagesSource,
    layout: EditorLayout,
    way: Way,
    drawing: Drawing,
    names: [Entity<TextField>; 2],
    written: Vec<Signature>,
    example: Vec<Signature>,
    style: usize,
    signature: Option<Signature>,
    marks: Vec<Mark>,
    selected: Option<usize>,
    latest: Option<SignatureSpot>,
    latest_date: Option<(SignatureSpot, Date)>,
    calendar: Option<(Entity<Calendar>, Subscription)>,
    is_placing: bool,
    page: usize,
    shown: Option<Shown>,
    wanted: Option<(usize, f32)>,
    loading: bool,
    hold: Option<Hold>,
    hovered: Option<SignatureGrip>,
    hint: Option<SharedString>,
    message: Option<SharedString>,
    stage: Stage,
    focus: FocusHandle,
    animates: bool,
    _typing: [Subscription; 2],
}

impl EventEmitter<EditorClosed> for SignEditor {}

impl SignEditor {
    pub fn new(
        source: PagesSource,
        layout: EditorLayout,
        animates: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.on_release(|editor, cx| {
            if let Some(shown) = editor.shown.take() {
                cx.drop_image(shown.picture, None);
            }
        })
        .detach();
        let names = ["First name", "Last name"].map(|label| cx.new(|cx| TextField::new(label, cx)));
        let typing = names
            .each_ref()
            .map(|name| cx.subscribe(name, |editor, _, _: &TextChanged, cx| editor.write(cx)));
        Self {
            page: source.pages.len() - 1,
            source,
            layout,
            way: Way::Draw,
            drawing: Drawing::default(),
            names,
            written: Vec::new(),
            example: handwritten(EXAMPLE),
            style: 0,
            signature: None,
            marks: Vec::new(),
            selected: None,
            latest: None,
            latest_date: None,
            calendar: None,
            is_placing: false,
            shown: None,
            wanted: None,
            loading: false,
            hold: None,
            hovered: None,
            hint: None,
            message: None,
            stage: Stage::Editing,
            focus,
            animates,
            _typing: typing,
        }
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn is_drawn(&self) -> bool {
        !self.loading
            && self
                .shown
                .as_ref()
                .is_some_and(|shown| shown.page == self.page)
    }

    pub fn pad_position(&self, x: f32, y: f32) -> Point<Pixels> {
        let pad = self.pad();
        self.layout
            .position(pad.x + x * pad.width, pad.y + y * pad.height)
    }

    pub fn signature_position(&self, x: f32, y: f32) -> Option<Point<Pixels>> {
        let frame = self.spot()?.frame();
        Some(
            self.layout
                .position(frame.x + x * frame.width, frame.y + y * frame.height),
        )
    }

    pub fn status(&self) -> SharedString {
        if let Some(message) = self.message.as_ref().or(self.hint.as_ref()) {
            return message.clone();
        }
        match (self.is_placing, self.way) {
            (false, Way::Draw) => "Draw your signature".into(),
            (false, Way::Type) if self.written.is_empty() => "Type your name".into(),
            (false, Way::Type) => "Pick a style".into(),
            (true, _) if self.calendar.is_some() => "Pick a date".into(),
            (true, _) => match (self.selected_mark(), self.marks.len()) {
                (Some(Mark { date: Some(_), .. }), _) => "Double-click to change it".into(),
                (Some(_), _) => "Drag it into place".into(),
                (None, 0) => "Nothing added yet".into(),
                (None, count) => format!("{count} added").into(),
            },
        }
    }

    pub fn style_position(&self, style: usize) -> Point<Pixels> {
        let card = self.card(style);
        self.layout
            .position(card.x + card.width / 2.0, card.y + card.height / 2.0)
    }

    fn selected_mark(&self) -> Option<&Mark> {
        let mark = self.marks.get(self.selected?);
        mark.filter(|mark| self.is_placing && mark.page == self.page)
    }

    fn spot(&self) -> Option<SignatureSpot> {
        self.selected_mark().map(|mark| mark.spot)
    }

    fn page_marks(&self) -> impl DoubleEndedIterator<Item = (usize, &Mark)> {
        let marks = self.marks.iter().enumerate();
        marks.filter(|(_, mark)| mark.page == self.page)
    }

    fn mark_at(&self, at: (f32, f32)) -> Option<(usize, SignatureGrip)> {
        if let Some((selected, spot)) = self.selected.zip(self.spot())
            && let Some(grip) = spot.grip_at(at, GRIP_REACH)
        {
            return Some((selected, grip));
        }
        self.page_marks().rev().find_map(|(index, mark)| {
            mark.spot.grip_at(at, 0.0)?;
            Some((index, SignatureGrip::Inside))
        })
    }

    fn card(&self, style: usize) -> CropFrame {
        let top = FIELD_HEIGHT + GAP;
        let (columns, rows) = (STYLE_COLUMNS as f32, STYLE_ROWS as f32);
        let width = (self.layout.room.0 - GAP * (columns - 1.0)) / columns;
        let height = (self.layout.room.1 - top - GAP * (rows - 1.0)) / rows;
        CropFrame {
            x: (style % STYLE_COLUMNS) as f32 * (width + GAP),
            y: top + (style / STYLE_COLUMNS) as f32 * (height + GAP),
            width,
            height,
        }
    }

    fn is_editing(&self) -> bool {
        matches!(self.stage, Stage::Editing)
    }

    fn can_continue(&self) -> bool {
        self.is_editing()
            && if self.is_placing {
                !self.marks.is_empty()
            } else {
                self.signature.is_some() || self.made().is_some()
            }
    }

    fn made(&self) -> Option<Signature> {
        match self.way {
            Way::Draw => self.drawing.signature(self.pen()),
            Way::Type => self.written.get(self.style).cloned(),
        }
    }

    fn write(&mut self, cx: &mut Context<Self>) {
        let [first, last] = self.names.each_ref().map(|name| name.read(cx).text());
        self.written = handwritten(&format!("{} {}", first.trim(), last.trim()));
        self.message = None;
        cx.notify();
    }

    pub fn write_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make(Way::Type, window, cx);
    }

    fn make(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_editing() && !self.is_placing {
            self.way = way;
            self.hold = None;
            self.message = None;
            let focus = match way {
                Way::Draw => self.focus.clone(),
                Way::Type => self.names[0].read(cx).focus_handle().clone(),
            };
            focus.focus(window, cx);
            cx.notify();
        }
    }

    fn next_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [first, last] = self
            .names
            .each_ref()
            .map(|name| name.read(cx).focus_handle().clone());
        let next = if first.is_focused(window) {
            last
        } else {
            first
        };
        next.focus(window, cx);
    }

    fn pick_style(&mut self, style: usize, cx: &mut Context<Self>) {
        if style < self.example.len() {
            self.style = style;
            cx.notify();
        }
    }

    fn pad(&self) -> CropFrame {
        CropFrame::largest(self.layout.room, Some(PAD_SHAPE))
    }

    fn pen(&self) -> f32 {
        self.pad().width * PEN_SHARE
    }

    fn page_frame(&self) -> CropFrame {
        let (width, height) = self.source.pages[self.page];
        CropFrame::largest(self.layout.room, Some((width / height) as f32))
    }

    pub fn turn_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if !self.is_editing() || page >= self.source.pages.len() || page == self.page {
            return;
        }
        self.page = page;
        self.selected = None;
        self.calendar = None;
        self.hold = None;
        self.hovered = None;
        self.message = None;
        cx.notify();
    }

    pub fn sign_page(&mut self, cx: &mut Context<Self>) {
        let Some(signature) = self.signature.clone() else {
            return;
        };
        let frame = self.page_frame();
        let spot = match self.latest {
            Some(latest) => latest.on_page(frame),
            None => SignatureSpot::new(frame, &signature),
        };
        self.add(spot, signature, None, cx);
    }

    pub fn add_date(&mut self, cx: &mut Context<Self>) {
        let date = self.latest_date.map_or_else(today, |(_, date)| date);
        let Some(ink) = printed(&date.written()) else {
            return;
        };
        let frame = self.page_frame();
        let spot = match self.latest_date {
            Some((latest, _)) => latest.on_page(frame),
            None => SignatureSpot::for_date(frame, &ink),
        };
        self.add(spot, ink, Some(date), cx);
        self.change_date(cx);
    }

    fn add(
        &mut self,
        spot: SignatureSpot,
        ink: Signature,
        date: Option<Date>,
        cx: &mut Context<Self>,
    ) {
        if !self.is_editing() || !self.is_placing {
            return;
        }
        let others: Vec<_> = self.page_marks().map(|(_, mark)| mark.spot).collect();
        let spot = spot.clear_of(&others);
        self.selected = Some(self.marks.len());
        self.marks.push(Mark {
            page: self.page,
            spot,
            ink,
            date,
        });
        self.put_selected(spot);
        self.calendar = None;
        self.message = None;
        cx.notify();
    }

    fn put_selected(&mut self, spot: SignatureSpot) {
        let selected = self.selected.and_then(|index| self.marks.get_mut(index));
        if let Some(mark) = selected {
            mark.spot = spot;
            match mark.date {
                Some(date) => self.latest_date = Some((spot, date)),
                None => self.latest = Some(spot),
            }
        }
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if self.is_editing() && self.selected_mark().is_some() {
            if let Some(selected) = self.selected.take() {
                self.marks.remove(selected);
            }
            self.calendar = None;
            self.hold = None;
            self.hovered = None;
            self.message = None;
            cx.notify();
        }
    }

    fn change_date(&mut self, cx: &mut Context<Self>) {
        let Some(date) = self.selected_mark().and_then(|mark| mark.date) else {
            return;
        };
        let calendar = cx.new(|_| Calendar::new(date));
        let changes = cx.subscribe(&calendar, |editor, _, event, cx| match *event {
            CalendarEvent::Moved(date) => editor.set_date(date, cx),
            CalendarEvent::Picked(date) => {
                editor.set_date(date, cx);
                editor.calendar = None;
            }
        });
        self.calendar = Some((calendar, changes));
        cx.notify();
    }

    fn set_date(&mut self, date: Date, cx: &mut Context<Self>) {
        let selected = self.selected.and_then(|index| self.marks.get_mut(index));
        if let Some(mark) = selected
            && let Some(ink) = printed(&date.written())
        {
            let spot = mark.spot.rewritten(&mark.ink, &ink);
            mark.ink = ink;
            mark.date = Some(date);
            self.put_selected(spot);
            cx.notify();
        }
    }

    fn start_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_editing() {
            self.is_placing = false;
            self.calendar = None;
            self.drawing = Drawing::default();
            self.hovered = None;
            self.hint = None;
            self.make(self.way, window, cx);
        }
    }

    fn undo_stroke(&mut self, cx: &mut Context<Self>) {
        if self.is_editing() && !self.is_placing && self.way == Way::Draw {
            self.drawing.undo();
            self.hold = None;
            cx.notify();
        }
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let spot = self.layout.in_room(event.position);
        let on = |frame: CropFrame| {
            (frame.x..=frame.x + frame.width).contains(&spot.0)
                && (frame.y..=frame.y + frame.height).contains(&spot.1)
        };
        if !self.is_placing && self.way == Way::Type {
            window.prevent_default();
            let picked = (0..self.example.len()).find(|style| on(self.card(*style)));
            if let Some(style) = picked {
                self.pick_style(style, cx);
            }
            return;
        }
        self.focus.focus(window, cx);
        if !self.is_editing() {
            return;
        }
        self.calendar = None;
        self.hold = if self.is_placing {
            let found = self.mark_at(spot);
            self.selected = found.map(|(index, _)| index);
            if event.click_count == 2 && found.is_some() {
                self.change_date(cx);
            }
            found.map(|(index, grip)| Hold::Signature(grip, spot, self.marks[index].spot))
        } else {
            on(self.pad()).then_some(Hold::Pen)
        };
        if matches!(self.hold, Some(Hold::Pen)) {
            self.drawing.start(spot);
        }
        self.message = None;
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (x, y) = self.layout.in_room(event.position);
        if event.pressed_button != Some(MouseButton::Left) {
            self.hold = None;
        }
        let pad = self.pad();
        let pen = self.pen();
        match self.hold {
            Some(Hold::Pen) => self.drawing.extend((
                x.clamp(pad.x + pen, pad.x + pad.width - pen),
                y.clamp(pad.y + pen, pad.y + pad.height - pen),
            )),
            Some(Hold::Signature(grip, start, spot)) => {
                let (dx, dy) = (x - start.0, y - start.1);
                let spot = match grip {
                    SignatureGrip::Inside => spot.moved(dx, dy),
                    SignatureGrip::Corner => spot.resized(dx, dy),
                };
                self.put_selected(spot);
            }
            None => {
                let hovered = self
                    .mark_at((x, y))
                    .filter(|_| self.is_placing && self.calendar.is_none())
                    .map(|(_, grip)| grip);
                if hovered == self.hovered {
                    return;
                }
                self.hovered = hovered;
            }
        }
        cx.notify();
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if self.hold.take().is_some() {
            cx.notify();
        }
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let command = event.keystroke.modifiers.platform;
        let is_typing = !self.is_placing && self.way == Way::Type;
        if self.calendar.is_some() {
            self.key_pressed_in_calendar(&event.keystroke.key, cx);
            cx.stop_propagation();
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(cx),
            "enter" => self.go_on(window, cx),
            "tab" if is_typing => self.next_name(window, cx),
            "left" if is_typing => self.pick_style(self.style.wrapping_sub(1), cx),
            "right" if is_typing => self.pick_style(self.style + 1, cx),
            "backspace" | "delete" if self.is_placing => self.remove_selected(cx),
            "backspace" => self.undo_stroke(cx),
            "z" if command => self.undo_stroke(cx),
            "left" if self.is_placing && self.page > 0 => self.turn_page(self.page - 1, cx),
            "right" if self.is_placing => self.turn_page(self.page + 1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn key_pressed_in_calendar(&mut self, key: &str, cx: &mut Context<Self>) {
        let days = match key {
            "left" => -1,
            "right" => 1,
            "up" => -7,
            "down" => 7,
            "backspace" | "delete" => return self.remove_selected(cx),
            "escape" | "enter" => {
                self.calendar = None;
                cx.notify();
                return;
            }
            _ => return,
        };
        if let Some((calendar, _)) = &self.calendar {
            calendar.update(cx, |calendar, cx| calendar.step(days, cx));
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

    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_continue() {
            return;
        }
        if self.is_placing {
            self.save(cx);
            return;
        }
        if let Some(signature) = self.made() {
            for mark in self.marks.iter_mut().filter(|mark| mark.date.is_none()) {
                mark.spot = mark.spot.reshaped(&signature);
                mark.ink = signature.clone();
            }
            self.latest = self.latest.map(|spot| spot.reshaped(&signature));
            self.signature = Some(signature);
        }
        self.is_placing = true;
        self.hold = None;
        self.message = None;
        self.focus.focus(window, cx);
        if self.marks.is_empty() {
            self.sign_page(cx);
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let places = self.marks.iter().map(|mark| SignedPlace {
            page: mark.page,
            share: mark.spot.share(),
            ink: mark.ink.clone(),
        });
        let tool = Arc::new(SignPdf {
            places: places.collect(),
        });
        let cancel = CancelToken::default();
        self.stage = Stage::Saving(cancel.clone());
        self.calendar = None;
        self.hold = None;
        self.hovered = None;
        self.message = Some("Saving".into());
        cx.notify();
        let saving = run_tool(tool, vec![self.source.path.clone()], cancel, cx);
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
                    Ok(_) => Some("Signed".into()),
                    Err(ToolError::Cancelled) => None,
                    Err(error) => {
                        eprintln!("Signing failed: {error}");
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

    fn draw_page(&mut self, density: f32, cx: &mut Context<Self>) {
        let wanted = (self.page, density);
        if self.loading || self.wanted == Some(wanted) {
            return;
        }
        self.loading = true;
        self.wanted = Some(wanted);
        let frame = self.page_frame();
        let size = PixelSize {
            width: (frame.width * density).round().max(1.0) as u32,
            height: (frame.height * density).round().max(1.0) as u32,
        };
        let (path, page) = (self.source.path.clone(), self.page);
        let drawing = cx.background_executor().spawn(async move {
            let bytes = PdfFile::open(&path)?.preview(page, size)?;
            io::Result::Ok(Shown {
                page,
                picture: picture(size, bytes)?,
            })
        });
        cx.spawn(async move |editor, cx| {
            let result = drawing.await;
            let _ = editor.update(cx, |editor, cx| {
                editor.loading = false;
                match result {
                    Ok(shown) => {
                        if let Some(old) = editor.shown.replace(shown) {
                            cx.drop_image(old.picture, None);
                        }
                    }
                    Err(error) => {
                        eprintln!("Preview failed: {error}");
                        editor.message = Some("Couldn't show this page".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_pad(&self) -> Div {
        let pad = self.pad();
        let inset = pad.width * 0.08;
        area(pad.x, pad.y, pad.width, pad.height)
            .rounded(px(10.0))
            .bg(rgba(0xffffffff))
            .cursor(CursorStyle::Crosshair)
            .child(
                area(
                    inset,
                    pad.height * LINE_HEIGHT,
                    pad.width - inset * 2.0,
                    1.0,
                )
                .bg(rgba(0x00000033)),
            )
    }

    fn render_page(&self) -> Div {
        let frame = self.page_frame();
        let shown = self.shown.as_ref().filter(|shown| shown.page == self.page);
        area(frame.x, frame.y, frame.width, frame.height)
            .bg(rgba(0xffffffff))
            .children(shown.map(|shown| {
                img(shown.picture.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
    }

    fn render_spot(&self, spot: SignatureSpot) -> [Div; 2] {
        let inner = spot.frame();
        let frame = CropFrame {
            x: inner.x - OUTLINE_GAP,
            y: inner.y - OUTLINE_GAP,
            width: inner.width + OUTLINE_GAP * 2.0,
            height: inner.height + OUTLINE_GAP * 2.0,
        };
        [
            area(frame.x, frame.y, frame.width, frame.height)
                .border_1()
                .border_color(rgba(0x0a84ffff)),
            area(
                frame.x + frame.width - KNOB_SIZE / 2.0,
                frame.y + frame.height - KNOB_SIZE / 2.0,
                KNOB_SIZE,
                KNOB_SIZE,
            )
            .rounded(px(KNOB_SIZE / 2.0))
            .bg(rgba(0x0a84ffff))
            .border_2()
            .border_color(rgba(0xffffffff)),
        ]
    }

    fn render_card(&self, style: usize) -> Option<Div> {
        let card = self.card(style);
        let (signature, color) = match self.written.get(style) {
            Some(written) => (written, rgba(0x000000ff)),
            None => (self.example.get(style)?, rgba(0x00000033)),
        };
        let scale = (card.width * 0.8 / signature.width).min(card.height * 0.5 / signature.height);
        let left = (card.width - signature.width * scale) / 2.0;
        let top = (card.height - signature.height * scale) / 2.0;
        let is_picked = style == self.style;
        Some(
            area(card.x, card.y, card.width, card.height)
                .rounded(px(10.0))
                .bg(rgba(0xffffffff))
                .border_3()
                .border_color(rgba(if is_picked { BLUE } else { 0xffffffff }))
                .cursor(CursorStyle::PointingHand)
                .child(ink(signature, scale, (left - 3.0, top - 3.0), color)),
        )
    }

    fn render_names(&self) -> [Div; 2] {
        let width = (self.layout.room.0 - GAP) / 2.0;
        [0, 1].map(|index| {
            let left = index as f32 * (width + GAP);
            area(left, 0.0, width, FIELD_HEIGHT).child(self.names[index].clone())
        })
    }

    fn render_ways(&self, cx: &mut Context<Self>) -> Div {
        let way = |id: &'static str, label: &'static str, way: Way, cx: &mut Context<Self>| {
            div()
                .id(id)
                .h_full()
                .px(px(16.0))
                .flex()
                .items_center()
                .rounded(px(BUTTON_SIZE / 2.0))
                .cursor(CursorStyle::PointingHand)
                .when(self.way == way, |tab| tab.bg(rgba(0xffffff33)))
                .child(label)
                .on_click(cx.listener(move |editor, _, window, cx| editor.make(way, window, cx)))
        };
        div()
            .h(px(BUTTON_SIZE))
            .flex()
            .rounded(px(BUTTON_SIZE / 2.0))
            .bg(rgba(0xffffff1a))
            .child(way("draw", "Draw", Way::Draw, cx))
            .child(way("type", "Type", Way::Type, cx))
    }

    fn render_badge(&self, spot: SignatureSpot, cx: &mut Context<Self>) -> Stateful<Div> {
        let frame = spot.frame();
        let (left, top) = (frame.x - BADGE_SIZE, frame.y - BADGE_SIZE);
        area(left, top, BADGE_SIZE, BADGE_SIZE)
            .id("remove")
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BADGE_SIZE / 2.0))
            .bg(rgba(0x3a3a3cff))
            .border_1()
            .border_color(rgba(0xffffffff))
            .cursor(CursorStyle::PointingHand)
            .child(
                svg()
                    .data(include_bytes!("../assets/lucide/x.svg"))
                    .size(px(10.0))
                    .text_color(rgba(0xffffffff)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, _, cx| editor.remove_selected(cx)))
    }

    fn calendar_corner(&self) -> Option<(f32, f32)> {
        let frame = self.spot()?.frame();
        let right = frame.x + frame.width + GAP;
        let left = frame.x - GAP - CALENDAR_WIDTH;
        let (width, height) = self.layout.room;
        let x = if right + CALENDAR_WIDTH <= width {
            right
        } else {
            left.max(0.0)
        };
        let y = frame.y + (frame.height - CALENDAR_HEIGHT) / 2.0;
        Some((x, y.clamp(0.0, (height - CALENDAR_HEIGHT).max(0.0))))
    }

    fn render_calendar(&self) -> Option<Div> {
        let (calendar, _) = self.calendar.as_ref()?;
        let (x, y) = self.calendar_corner()?;
        Some(area(x, y, CALENDAR_WIDTH, CALENDAR_HEIGHT).child(calendar.clone()))
    }

    fn render_tools(&self, cx: &mut Context<Self>) -> Div {
        let tools = div().flex().items_center().gap_4();
        if !self.is_placing {
            let undo = (self.way == Way::Draw).then(|| {
                button(
                    "undo",
                    include_bytes!("../assets/lucide/undo-2.svg"),
                    self.is_editing() && !self.drawing.is_empty(),
                )
                .on_click(cx.listener(|editor, _, _, cx| editor.undo_stroke(cx)))
            });
            return tools.child(self.render_ways(cx)).children(undo);
        }
        let pages = self.source.pages.len();
        let pager = (pages > 1).then(|| {
            pager(
                self.page,
                pages,
                cx.listener(|editor, _, _, cx| {
                    editor.turn_page(editor.page.saturating_sub(1), cx);
                }),
                cx.listener(|editor, _, _, cx| editor.turn_page(editor.page + 1, cx)),
            )
        });
        let sign = labelled(
            "sign-page",
            include_bytes!("../assets/lucide/signature.svg"),
            "Sign",
            BLUE,
        )
        .on_click(cx.listener(|editor, _, _, cx| editor.sign_page(cx)));
        let date = labelled(
            "add-date",
            include_bytes!("../assets/lucide/calendar.svg"),
            "Date",
            0xffffff1a,
        )
        .on_click(cx.listener(|editor, event: &ClickEvent, _, cx| {
            if event.click_count() < 2 {
                editor.add_date(cx);
            }
        }));
        tools
            .children(pager)
            .child(div().flex().gap_2().child(sign).child(date))
            .child(
                button(
                    "start-again",
                    include_bytes!("../assets/lucide/pen-line.svg"),
                    self.is_editing(),
                )
                .on_hover(cx.listener(|editor, hovered: &bool, _, cx| {
                    editor.hint = hovered.then(|| "Change signature".into());
                    cx.notify();
                }))
                .on_click(cx.listener(|editor, _, window, cx| editor.start_again(window, cx))),
            )
    }
}

fn labelled(
    id: &'static str,
    icon: &'static [u8],
    label: &'static str,
    color: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(BUTTON_SIZE))
        .px(px(14.0))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(BUTTON_SIZE / 2.0))
        .cursor(CursorStyle::PointingHand)
        .bg(rgba(color))
        .hover(|style| style.opacity(0.85))
        .child(svg().data(icon).size(px(16.0)).text_color(rgba(0xffffffff)))
        .child(label)
}

fn ink(
    signature: &Signature,
    scale: f32,
    (left, top): (f32, f32),
    color: Rgba,
) -> impl IntoElement + use<> {
    let Signature { strokes, style, .. } = signature.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |(x, y): (f32, f32)| {
                bounds.origin + point(px(left + x * scale), px(top + y * scale))
            };
            let paths = match style {
                InkStyle::Pen(pen) => strokes
                    .iter()
                    .map(|stroke| {
                        let mut path = PathBuilder::default().with_style(pen_style(pen * scale));
                        trace(&mut path, stroke, at);
                        path
                    })
                    .collect(),
                InkStyle::Filled => {
                    let fill = PathStyle::Fill(FillOptions {
                        fill_rule: FillRule::NonZero,
                    });
                    let mut path = PathBuilder::default().with_style(fill);
                    for stroke in &strokes {
                        trace(&mut path, stroke, at);
                        path.close();
                    }
                    vec![path]
                }
            };
            for path in paths {
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn pen_style(width: f32) -> PathStyle {
    PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    })
}

fn trace(path: &mut PathBuilder, stroke: &InkStroke, at: impl Fn((f32, f32)) -> Point<Pixels>) {
    path.move_to(at(stroke.start));
    for curve in &stroke.curves {
        path.cubic_bezier_to(at(curve.end), at(curve.first), at(curve.second));
    }
}

impl Render for SignEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draw_page(window.scale_factor(), cx);
        let (width, height) = self.layout.room;
        let grip = match self.hold {
            Some(Hold::Signature(grip, ..)) => Some(grip),
            _ => self.hovered,
        };
        let cursor = match grip {
            Some(SignatureGrip::Inside) if self.hold.is_some() => CursorStyle::ClosedHand,
            Some(SignatureGrip::Inside) => CursorStyle::OpenHand,
            Some(SignatureGrip::Corner) => CursorStyle::ResizeUpLeftDownRight,
            None => CursorStyle::Arrow,
        };
        let room = area(PADDING, PADDING, width, height).cursor(cursor);
        let black = rgba(0x000000ff);
        let room = if self.is_placing {
            let marks = self.page_marks().map(|(_, mark)| {
                let frame = mark.spot.frame();
                let scale = frame.width / mark.ink.width;
                ink(&mark.ink, scale, (frame.x, frame.y), black)
            });
            let spot = self.spot();
            room.child(self.render_page())
                .children(marks)
                .children(spot.into_iter().flat_map(|spot| self.render_spot(spot)))
                .children(spot.map(|spot| self.render_badge(spot, cx)))
                .children(self.render_calendar())
        } else if self.way == Way::Type {
            room.children(self.render_names())
                .children((0..self.example.len()).filter_map(|style| self.render_card(style)))
        } else {
            let drawing = Signature {
                strokes: self.drawing.ink(),
                style: InkStyle::Pen(self.pen()),
                width,
                height,
            };
            room.child(self.render_pad())
                .child(ink(&drawing, 1.0, (0.0, 0.0), black))
        };
        let panel = panel("sign-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_pressed))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .child(follow_mouse(Self::moved, Self::released, cx))
            .child(room)
            .child(toolbar(
                button("cancel", include_bytes!("../assets/lucide/x.svg"), true)
                    .on_click(cx.listener(|editor, _, _, cx| editor.cancel(cx))),
                self.status(),
                Some(self.render_tools(cx)),
                button(
                    "save",
                    include_bytes!("../assets/lucide/check.svg"),
                    self.can_continue(),
                )
                .on_click(cx.listener(|editor, _, window, cx| editor.go_on(window, cx))),
            ));
        faded_in(panel, self.animates)
    }
}

#[cfg(test)]
#[path = "sign_editor_test.rs"]
mod tests;
