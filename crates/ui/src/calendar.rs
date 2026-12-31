use gpui::{
    Context, CursorStyle, Div, EventEmitter, MouseButton, Render, Stateful, Window, div,
    prelude::*, px, rgba, svg,
};
use nori_core::date::Date;
use nori_platform_macos::date::{first_weekday, today};

use crate::editor::area;

pub(crate) const CALENDAR_WIDTH: f32 = 248.0;
pub(crate) const CALENDAR_HEIGHT: f32 = 254.0;
const MARGIN: f32 = 12.0;
const HEADER: f32 = 32.0;
const WEEKDAYS: f32 = 22.0;
const CELL: (f32, f32) = (32.0, 29.0);
const DAY_SIZE: f32 = 27.0;
const WEEK: usize = 7;
const LETTERS: [&str; WEEK] = ["S", "M", "T", "W", "T", "F", "S"];
const BLUE: u32 = 0x0a84ffff;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CalendarEvent {
    Moved(Date),
    Picked(Date),
}

pub struct Calendar {
    picked: Date,
    shown: Date,
    today: Date,
    first_weekday: u8,
}

impl EventEmitter<CalendarEvent> for Calendar {}

impl Calendar {
    pub fn new(picked: Date) -> Self {
        Self {
            picked,
            shown: picked,
            today: today(),
            first_weekday: first_weekday(),
        }
    }

    pub fn step(&mut self, days: i64, cx: &mut Context<Self>) {
        self.picked = self.picked.plus_days(days);
        self.shown = self.picked;
        cx.emit(CalendarEvent::Moved(self.picked));
        cx.notify();
    }

    pub fn turn(&mut self, months: i32, cx: &mut Context<Self>) {
        self.shown = Date {
            day: 1,
            ..self.shown
        }
        .plus_months(months);
        cx.notify();
    }

    pub fn day_position(&self, date: Date) -> Option<(f32, f32)> {
        let sheet = self.shown.month_sheet(self.first_weekday);
        let index = sheet.iter().position(|day| *day == date)?;
        let (x, y) = day_corner(index);
        Some((x + DAY_SIZE / 2.0, y + DAY_SIZE / 2.0))
    }

    fn render_day(&self, index: usize, date: Date, cx: &mut Context<Self>) -> Stateful<Div> {
        let is_picked = date == self.picked;
        let color = if is_picked {
            0xffffffff
        } else if date == self.today {
            BLUE
        } else if date.month == self.shown.month {
            0xffffffe6
        } else {
            0xffffff4d
        };
        let (x, y) = day_corner(index);
        area(x, y, DAY_SIZE, DAY_SIZE)
            .id(("day", index))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(DAY_SIZE / 2.0))
            .cursor(CursorStyle::PointingHand)
            .text_color(rgba(color))
            .map(|day| {
                if is_picked {
                    day.bg(rgba(BLUE))
                } else {
                    day.hover(|style| style.bg(rgba(0xffffff26)))
                }
            })
            .child(date.day.to_string())
            .on_click(cx.listener(move |calendar, _, _, cx| {
                calendar.picked = date;
                calendar.shown = date;
                cx.emit(CalendarEvent::Picked(date));
                cx.notify();
            }))
    }

    fn render_turn(
        &self,
        id: &'static str,
        icon: &'static [u8],
        left: f32,
        months: i32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        area(left, MARGIN - 2.0, DAY_SIZE, DAY_SIZE)
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(DAY_SIZE / 2.0))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(rgba(0xffffff26)))
            .child(svg().data(icon).size(px(16.0)).text_color(rgba(0xffffffff)))
            .on_click(cx.listener(move |calendar, _, _, cx| calendar.turn(months, cx)))
    }
}

fn day_corner(index: usize) -> (f32, f32) {
    let inset = (CELL.0 - DAY_SIZE) / 2.0;
    (
        MARGIN + (index % WEEK) as f32 * CELL.0 + inset,
        MARGIN + HEADER + WEEKDAYS + (index / WEEK) as f32 * CELL.1,
    )
}

impl Render for Calendar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = self.shown.month_sheet(self.first_weekday);
        let days: Vec<_> = sheet
            .into_iter()
            .enumerate()
            .map(|(index, date)| self.render_day(index, date, cx))
            .collect();
        let weekdays = (0..WEEK).map(|column| {
            let letter = LETTERS[(column + usize::from(self.first_weekday)) % WEEK];
            let left = MARGIN + column as f32 * CELL.0;
            area(left, MARGIN + HEADER, CELL.0, WEEKDAYS)
                .text_center()
                .text_color(rgba(0xffffff80))
                .child(letter)
        });
        let previous = self.render_turn(
            "previous-month",
            include_bytes!("../assets/lucide/chevron-left.svg"),
            MARGIN,
            -1,
            cx,
        );
        let next = self.render_turn(
            "next-month",
            include_bytes!("../assets/lucide/chevron-right.svg"),
            CALENDAR_WIDTH - MARGIN - DAY_SIZE,
            1,
            cx,
        );
        div()
            .relative()
            .w(px(CALENDAR_WIDTH))
            .h(px(CALENDAR_HEIGHT))
            .rounded(px(12.0))
            .bg(rgba(0x2c2c2eff))
            .shadow_lg()
            .text_size(px(12.0))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                area(0.0, MARGIN - 2.0, CALENDAR_WIDTH, DAY_SIZE)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgba(0xffffffff))
                    .child(format!("{} {}", self.shown.month_name(), self.shown.year)),
            )
            .child(previous)
            .child(next)
            .children(weekdays)
            .children(days)
    }
}
