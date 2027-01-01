use std::{
    f32::consts::TAU,
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, EventEmitter, ExternalPaths, FileDropEvent,
    FontWeight, MouseMoveEvent, PathBuilder, Pixels, Point, Render, SharedString, Transformation,
    Window, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, relative, rgba,
    size, svg,
};
use nori_core::geometry::{Fan, Ring, offset_at};

use crate::{
    items::{RingAction, RingItem},
    motion::{self, CELEBRATION_TIME, Celebration, FAN_TIME, GLIDE_TIME, Glide},
};

pub const OPTIONS_MARGIN: f32 = 100.0;
const OPTION_RADIUS: f32 = 30.0;
const OPTION_DISTANCE: f32 = 26.0;
const OPTION_GAP: f32 = 8.0;
const OPTION_GROWTH: f32 = 0.12;
const ARC_STEPS: usize = 64;
const ICON_SIZE: f32 = 22.0;
const HUB_GAP: f32 = 4.0;
const GLYPH_WIDTH: f32 = 60.0;
const LONGEST_HUB_LINE: usize = 11;
const RIM_INSET: f32 = 3.0;
const SPINNER_LENGTH: f32 = 0.18;
const CHECK_SIZE: f32 = 26.0;
const CHECK_POINTS: [(f32, f32); 3] = [(-0.42, 0.02), (-0.12, 0.32), (0.44, -0.3)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Hub,
    Slice(usize),
    Option(usize),
    Outside,
}

struct OptionFan {
    slice: usize,
    fan: Fan,
    items: Vec<RingItem>,
    openness: Glide,
    highlight_angle: Glide,
    highlight: Glide,
}

impl OptionFan {
    fn is_open(&self) -> bool {
        self.openness.target() > 0.0
    }

    fn is_moving(&self, now: Instant) -> bool {
        [self.openness, self.highlight_angle, self.highlight]
            .iter()
            .any(|glide| glide.is_moving(now))
    }

    fn highlight(&mut self, option: Option<usize>, length: Duration, now: Instant) {
        if let Some(option) = option {
            let angle = self.fan.angle(option);
            if self.highlight.at(now) > 0.0 {
                self.highlight_angle.move_to(angle, length, now);
            } else {
                self.highlight_angle = Glide::resting(angle);
            }
        }
        let strength = if option.is_some() { 1.0 } else { 0.0 };
        self.highlight.move_to(strength, length, now);
    }

    fn render(&self, center: f32, rim: f32, scale: f32, now: Instant) -> Vec<AnyElement> {
        let openness = self.openness.at(now);
        if openness <= 0.0 {
            return Vec::new();
        }
        let strength = self.highlight.at(now);
        let highlight_angle = self.highlight_angle.at(now);
        let grown = 1.0 + OPTION_GROWTH * strength;
        let mut discs = Vec::new();
        let mut labels = Vec::new();
        for (option, item) in self.items.iter().enumerate() {
            let pop = motion::fan_scale(openness, option, self.items.len());
            let angle = self.fan.angle(option);
            let away = (angle - highlight_angle).abs() / self.fan.step();
            let glow = strength * (1.0 - away).max(0.0);
            let (dx, dy) = offset_at(angle, (rim + (self.fan.orbit - rim) * pop) * scale);
            let radius = self.fan.radius * pop * scale * (1.0 + OPTION_GROWTH * glow);
            let mut color = rgba(0xffffffff);
            color.a = 0.7 + 0.3 * glow;
            discs.push(
                circle(point(center + dx, center + dy), radius)
                    .bg(rgba(0x1c1c1ef2))
                    .border_1()
                    .border_color(rgba(0xffffff33))
                    .into_any_element(),
            );
            let label = match item.icon {
                Some(icon) => glyph(icon, pop * scale, color),
                None => div().child(item.label.clone()).into_any_element(),
            };
            labels.push(
                circle(point(center + dx, center + dy), radius)
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(pop.clamp(0.0, 1.0))
                    .text_color(color)
                    .text_size(px(12.0 * pop * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label)
                    .into_any_element(),
            );
        }
        if strength > 0.0 {
            let nearest = ((highlight_angle - self.fan.angle(0)) / self.fan.step()).round();
            let pop = motion::fan_scale(openness, nearest as usize, self.items.len());
            let distance = (rim + (self.fan.orbit - rim) * pop) * scale;
            let (dx, dy) = offset_at(highlight_angle, distance);
            let radius = self.fan.radius * pop * scale * grown;
            discs.push(
                circle(point(center + dx, center + dy), radius)
                    .opacity(strength)
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0xffffff66), 0.0),
                        linear_color_stop(rgba(0xffffff40), 1.0),
                    ))
                    .into_any_element(),
            );
        }
        discs.extend(labels);
        discs
    }
}

enum Activity {
    Idle,
    Working { started: Instant, progress: f32 },
    Celebrating { started: Instant, progress: f32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RingEvent {
    Dropped {
        action: RingAction,
        paths: Vec<PathBuf>,
    },
    Picked(RingAction),
    HubClicked,
}

pub struct RingView {
    ring: Ring,
    center: f32,
    items: Vec<RingItem>,
    fan: Option<OptionFan>,
    closing_fans: Vec<OptionFan>,
    option: Option<usize>,
    holds_options: bool,
    status: Option<SharedString>,
    pointer: Option<Point<Pixels>>,
    selected: Option<usize>,
    scale: f32,
    items_shown: Option<Instant>,
    animates_items: bool,
    activity: Activity,
}

impl EventEmitter<RingEvent> for RingView {}

impl RingView {
    pub fn new(inner_radius: f32, outer_radius: f32, items: Vec<RingItem>) -> Self {
        Self {
            center: outer_radius + OPTIONS_MARGIN,
            fan: None,
            closing_fans: Vec::new(),
            option: None,
            holds_options: false,
            ring: Ring {
                inner_radius,
                outer_radius,
                slices: items.len(),
            },
            items,
            status: None,
            pointer: None,
            selected: None,
            scale: 1.0,
            items_shown: None,
            animates_items: false,
            activity: Activity::Idle,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn items(&self) -> &[RingItem] {
        &self.items
    }

    pub fn replace_item(&mut self, item: RingItem, cx: &mut Context<Self>) {
        let old = self.items.iter_mut().find(|old| old.action == item.action);
        if let Some(old) = old {
            *old = item;
            cx.notify();
        }
    }

    pub fn options(&self) -> &[RingItem] {
        self.open_fan().map_or(&[], |fan| &fan.items)
    }

    pub fn selected_option(&self) -> Option<usize> {
        self.option
    }

    pub fn covers(&self, dx: f32, dy: f32) -> bool {
        dx.hypot(dy) <= self.ring.outer_radius
            || self
                .open_fan()
                .is_some_and(|fan| fan.fan.option_at(dx, dy).is_some())
    }

    pub fn hold_options(
        &mut self,
        action: RingAction,
        options: Option<Vec<RingItem>>,
        status: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let slice = self.items.iter().position(|item| item.action == action);
        if let Some(slice) = slice {
            let options = options.unwrap_or_else(|| self.items[slice].options.clone());
            self.open_options(slice, options);
            self.activity = Activity::Idle;
            self.selected = Some(slice);
            self.holds_options = true;
        }
        self.point_at(self.pointer, cx);
        self.set_status(status, cx);
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        if scale != self.scale {
            self.scale = scale;
            cx.notify();
        }
    }

    pub fn pop_items(&mut self, cx: &mut Context<Self>) {
        self.animates_items = true;
        self.items_shown = Some(Instant::now());
        cx.notify();
    }

    pub fn start_working(&mut self, cx: &mut Context<Self>) {
        self.activity = Activity::Working {
            started: Instant::now(),
            progress: 0.0,
        };
        cx.notify();
    }

    pub fn set_progress(&mut self, fraction: f32, cx: &mut Context<Self>) {
        if let Activity::Working { progress, .. } = &mut self.activity {
            *progress = fraction;
            cx.notify();
        }
    }

    pub fn celebrate(&mut self, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        let progress = match self.activity {
            Activity::Working { progress, .. } => progress,
            _ => 0.0,
        };
        self.show(Vec::new(), status, cx);
        self.activity = Activity::Celebrating {
            started: Instant::now(),
            progress,
        };
    }

    pub fn set_status(&mut self, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status = Some(status.into());
        cx.notify();
    }

    pub fn show(
        &mut self,
        items: Vec<RingItem>,
        status: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.close_options();
        self.holds_options = false;
        self.ring.slices = items.len();
        self.items = items;
        self.activity = Activity::Idle;
        if self.animates_items {
            self.items_shown = Some(Instant::now());
        }
        self.point_at(self.pointer, cx);
        self.set_status(status, cx);
    }

    fn is_moving(&self) -> bool {
        let popping = self
            .items_shown
            .is_some_and(|shown| !motion::glyphs_settled(shown.elapsed(), self.items.len()));
        let active = match self.activity {
            Activity::Idle => false,
            Activity::Working { progress, .. } => progress == 0.0,
            Activity::Celebrating { started, .. } => started.elapsed() < CELEBRATION_TIME,
        };
        let fanning = self
            .closing_fans
            .iter()
            .chain(&self.fan)
            .any(|fan| fan.is_moving(Instant::now()));
        popping || active || fanning
    }

    fn effect(&self) -> Effect {
        match self.activity {
            Activity::Idle => Effect::None,
            Activity::Working {
                started,
                progress: 0.0,
            } => Effect::Arc {
                start: motion::spin(started.elapsed()),
                length: SPINNER_LENGTH,
            },
            Activity::Working { progress, .. } => Effect::Arc {
                start: 0.0,
                length: progress,
            },
            Activity::Celebrating { started, progress } => {
                let moment = motion::celebration(started.elapsed());
                Effect::Celebration {
                    arc: progress + (1.0 - progress) * moment.sweep,
                    moment,
                }
            }
        }
    }

    fn checkmark(&self, scale: f32) -> Option<impl IntoElement + use<>> {
        let Activity::Celebrating { started, .. } = self.activity else {
            return None;
        };
        let drawn = motion::celebration(started.elapsed()).check;
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let check = check_points(bounds.center(), CHECK_SIZE * scale, drawn);
                    if check.len() > 1 {
                        stroke(&check, 3.0 * scale, rgba(0xffffffff), window);
                    }
                },
            )
            .size(px(CHECK_SIZE * scale)),
        )
    }

    fn point_at(&mut self, pointer: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.pointer = pointer;
        let target = pointer.map(|pointer| self.target_at(pointer));
        let before = (self.selected, self.option);
        self.option = match target {
            Some(Target::Option(option)) => Some(option),
            _ => None,
        };
        if !self.holds_options {
            self.selected = match target {
                Some(Target::Slice(slice)) => Some(slice),
                Some(Target::Option(_)) => self.open_fan().map(|fan| fan.slice),
                _ => None,
            };
            match target {
                Some(Target::Slice(slice)) if !self.items[slice].options.is_empty() => {
                    self.open_options(slice, self.items[slice].options.clone());
                }
                Some(Target::Option(_) | Target::Outside) => {}
                _ => self.close_options(),
            }
        }
        let length = self.motion_time(GLIDE_TIME);
        let option = self.option;
        if let Some(fan) = &mut self.fan {
            fan.highlight(option, length, Instant::now());
        }
        if before != (self.selected, self.option) {
            cx.notify();
        }
    }

    fn open_fan(&self) -> Option<&OptionFan> {
        self.fan.as_ref().filter(|fan| fan.is_open())
    }

    fn open_options(&mut self, slice: usize, items: Vec<RingItem>) {
        self.switch_fan(slice);
        let same = self.fan.as_ref().is_some_and(|fan| {
            fan.slice == slice
                && fan
                    .items
                    .iter()
                    .map(|item| item.action)
                    .eq(items.iter().map(|item| item.action))
        });
        if let Some(fan) = self.fan.as_mut().filter(|_| same) {
            fan.items = items;
        } else {
            let (start, end) = self.ring.slice_angles(slice);
            self.fan = Some(OptionFan {
                slice,
                fan: Fan {
                    middle: (start + end) / 2.0,
                    orbit: self.ring.outer_radius + OPTION_DISTANCE + OPTION_RADIUS,
                    radius: OPTION_RADIUS,
                    gap: OPTION_GAP,
                    reach: OPTION_DISTANCE + OPTION_RADIUS,
                    count: items.len(),
                },
                items,
                openness: Glide::resting(0.0),
                highlight_angle: Glide::resting(0.0),
                highlight: Glide::resting(0.0),
            });
        }
        self.move_fan(1.0);
    }

    fn switch_fan(&mut self, slice: usize) {
        if self.fan.as_ref().is_some_and(|fan| fan.slice == slice) {
            return;
        }
        self.move_fan(0.0);
        let length = self.motion_time(GLIDE_TIME);
        let now = Instant::now();
        if let Some(mut fan) = self.fan.take() {
            fan.highlight(None, length, now);
            self.closing_fans.push(fan);
        }
        self.closing_fans.retain(|fan| fan.is_moving(now));
        let returning = self.closing_fans.iter().position(|fan| fan.slice == slice);
        self.fan = returning.map(|index| self.closing_fans.remove(index));
    }

    fn close_options(&mut self) {
        self.option = None;
        self.move_fan(0.0);
    }

    fn move_fan(&mut self, openness: f32) {
        let length = self.motion_time(FAN_TIME);
        if let Some(fan) = &mut self.fan {
            fan.openness.move_to(openness, length, Instant::now());
        }
    }

    fn motion_time(&self, length: Duration) -> Duration {
        if self.animates_items {
            length
        } else {
            Duration::ZERO
        }
    }

    fn target_at(&self, position: Point<Pixels>) -> Target {
        let dx = position.x.as_f32() - self.center;
        let dy = position.y.as_f32() - self.center;
        if dx.hypot(dy) < self.ring.inner_radius {
            return Target::Hub;
        }
        if let Some(slice) = self.ring.slice_at(dx, dy) {
            return Target::Slice(slice);
        }
        self.open_fan()
            .and_then(|fan| fan.fan.option_at(dx, dy))
            .map_or(Target::Outside, Target::Option)
    }

    fn action_at(&self, position: Point<Pixels>) -> Option<RingAction> {
        match self.target_at(position) {
            Target::Slice(slice) if !self.holds_options => Some(self.items[slice].action),
            Target::Option(option) => Some(self.options()[option].action),
            _ => None,
        }
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.point_at(Some(event.position), cx);
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let position = window.mouse_position();
        self.point_at(Some(position), cx);
        if let Some(action) = self.action_at(position) {
            cx.emit(RingEvent::Dropped {
                action,
                paths: paths.paths().to_vec(),
            });
        }
    }

    fn clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let position = window.mouse_position();
        self.point_at(Some(position), cx);
        if self.target_at(position) == Target::Hub {
            cx.emit(RingEvent::HubClicked);
        } else if let Some(action) = self.action_at(position) {
            cx.emit(RingEvent::Picked(action));
        }
    }
}

fn paint_slices(ring: Ring, selected: Option<usize>, bounds: Bounds<Pixels>, window: &mut Window) {
    let center = bounds.center();
    let at = |angle, radius| {
        let (dx, dy) = offset_at(angle, radius);
        center + point(px(dx), px(dy))
    };

    if let Some(slice) = selected {
        let (start, end) = ring.slice_angles(slice);
        let angle = |step: usize| start + (end - start) * step as f32 / ARC_STEPS as f32;
        let mut outline: Vec<_> = (0..=ARC_STEPS)
            .map(|step| at(angle(step), ring.outer_radius - 1.0))
            .collect();
        outline.extend(
            (0..=ARC_STEPS)
                .rev()
                .map(|step| at(angle(step), ring.inner_radius)),
        );
        let mut fill = PathBuilder::fill();
        fill.add_polygon(&outline, true);
        if let Ok(path) = fill.build() {
            let highlight = linear_gradient(
                180.0,
                linear_color_stop(rgba(0xffffff4d), 0.0),
                linear_color_stop(rgba(0xffffff33), 1.0),
            );
            window.paint_path(path, highlight);
        }
    }

    for slice in 0..ring.slices {
        let (start, _) = ring.slice_angles(slice);
        let mut divider = PathBuilder::stroke(px(1.0));
        divider.move_to(at(start, ring.inner_radius + HUB_GAP));
        divider.line_to(at(start, ring.outer_radius - 1.0));
        if let Ok(path) = divider.build() {
            window.paint_path(path, rgba(0x00000080));
        }
    }
}

#[derive(Clone, Copy)]
enum Effect {
    None,
    Arc { start: f32, length: f32 },
    Celebration { arc: f32, moment: Celebration },
}

fn stroke(points: &[Point<Pixels>], width: f32, color: gpui::Rgba, window: &mut Window) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let mut line = PathBuilder::stroke(px(width));
    line.move_to(*first);
    for &next in rest {
        line.line_to(next);
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, color);
    }
}

fn arc_points(center: Point<Pixels>, radius: f32, start: f32, length: f32) -> Vec<Point<Pixels>> {
    let steps = ((length * 128.0).ceil() as usize).max(2);
    (0..=steps)
        .map(|step| {
            let (dx, dy) = offset_at((start + length * step as f32 / steps as f32) * TAU, radius);
            center + point(px(dx), px(dy))
        })
        .collect()
}

fn check_points(center: Point<Pixels>, size: f32, drawn: f32) -> Vec<Point<Pixels>> {
    let [first, corner, last] = CHECK_POINTS;
    let short = (corner.0 - first.0).hypot(corner.1 - first.1);
    let long = (last.0 - corner.0).hypot(last.1 - corner.1);
    let mut left = drawn * (short + long);
    let mut points = vec![first];
    for (from, to, length) in [(first, corner, short), (corner, last, long)] {
        if left <= 0.0 {
            break;
        }
        let part = (left / length).min(1.0);
        points.push((
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        ));
        left -= length;
    }
    points
        .into_iter()
        .map(|(x, y)| center + point(px(x * size), px(y * size)))
        .collect()
}

fn paint_effect(ring: Ring, effect: Effect, bounds: Bounds<Pixels>, window: &mut Window) {
    let center = bounds.center();
    let rim = ring.outer_radius - RIM_INSET;
    match effect {
        Effect::None => {}
        Effect::Arc { start, length } => {
            let arc = arc_points(center, rim, start, length);
            stroke(&arc, 2.5, rgba(0xffffffd9), window);
        }
        Effect::Celebration { arc, moment } => {
            let arc = arc_points(center, rim, 0.0, arc);
            stroke(&arc, 2.5, rgba(0xffffffd9), window);
            if moment.ripple > 0.0 && moment.ripple < 1.0 {
                let radius = ring.inner_radius + (rim - ring.inner_radius) * moment.ripple;
                let mut color = rgba(0xffffffff);
                color.a = 0.6 * (1.0 - moment.ripple);
                stroke(&arc_points(center, radius, 0.0, 1.0), 2.0, color, window);
            }
        }
    }
}

fn glyph(icon: &'static [u8], scale: f32, color: gpui::Rgba) -> AnyElement {
    svg()
        .data(icon)
        .size(px(ICON_SIZE))
        .with_transformation(Transformation::scale(size(scale, scale)))
        .text_color(color)
        .into_any_element()
}

fn circle(center: Point<f32>, radius: f32) -> gpui::Div {
    div()
        .absolute()
        .left(px(center.x - radius))
        .top(px(center.y - radius))
        .size(px(radius * 2.0))
        .rounded(px(radius))
}

impl Render for RingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = self.scale;
        let center = self.center;
        let middle = point(center, center);
        let ring = Ring {
            inner_radius: self.ring.inner_radius * scale,
            outer_radius: self.ring.outer_radius * scale,
            slices: self.ring.slices,
        };
        let radius = ring.outer_radius;
        let selected = self.selected;
        let view = cx.weak_entity();
        let since_shown = self.items_shown.map(|shown| shown.elapsed());
        let effect = self.effect();
        if self.is_moving() {
            window.request_animation_frame();
        }

        let options = self
            .closing_fans
            .iter()
            .chain(&self.fan)
            .flat_map(|fan| fan.render(center, self.ring.outer_radius, scale, Instant::now()))
            .collect::<Vec<_>>();
        let hub_label = match self.option {
            Some(option) => self.options().get(option),
            None => selected.map(|slice| &self.items[slice]),
        }
        .map(|item| item.label.clone());
        let icons = self.items.iter().enumerate().map(|(slice, item)| {
            let (dx, dy) = ring.slice_center(slice);
            let color = if selected == Some(slice) {
                rgba(0xffffffff)
            } else if self.holds_options {
                rgba(0xffffff4d)
            } else {
                rgba(0xffffffb3)
            };
            let pop = since_shown.map_or(1.0, |elapsed| motion::glyph_scale(elapsed, slice));
            let glyph: AnyElement = match item.icon {
                Some(icon) => glyph(icon, pop * scale, color),
                None => div()
                    .text_color(color)
                    .opacity(pop.clamp(0.0, 1.0))
                    .text_size(px(13.0 * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.label.clone())
                    .into_any_element(),
            };
            div()
                .absolute()
                .left(px(center + dx - GLYPH_WIDTH / 2.0))
                .top(px(center + dy - ICON_SIZE / 2.0))
                .w(px(GLYPH_WIDTH))
                .h(px(ICON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph)
        });
        let hub = circle(middle, ring.inner_radius)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .px_2()
            .bg(rgba(0x121214f2))
            .border_1()
            .border_color(rgba(0xffffff26))
            .text_color(rgba(0xffffffe6))
            .text_size(px(13.0 * scale))
            .line_height(relative(1.25))
            .font_weight(FontWeight::SEMIBOLD)
            .children(self.checkmark(scale))
            .children(hub_label.map(|label| {
                let fits = label.chars().count() <= LONGEST_HUB_LINE;
                div()
                    .when(fits, |line| line.whitespace_nowrap())
                    .child(label)
            }))
            .children(self.status.clone().map(|status| {
                div()
                    .text_size(px(11.0 * scale))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xffffffa6))
                    .child(status)
            }));

        div()
            .id("ring")
            .relative()
            .size(px(center * 2.0))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if !hovered {
                    view.point_at(None, cx);
                }
            }))
            .on_drop(cx.listener(Self::dropped))
            .on_click(cx.listener(Self::clicked))
            .children(options)
            .child(circle(middle, radius).bg(rgba(0x1c1c1e99)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        paint_slices(ring, selected, bounds, window);
                        paint_effect(ring, effect, bounds, window);
                        window.on_mouse_event(move |event: &FileDropEvent, phase, _, cx| {
                            if phase.bubble() && matches!(event, FileDropEvent::Exited) {
                                let _ = view.update(cx, |view, cx| view.point_at(None, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                circle(middle, radius)
                    .border_1()
                    .border_color(rgba(0x00000080)),
            )
            .child(
                circle(middle, radius - 1.0)
                    .border_1()
                    .border_color(rgba(0xffffff33)),
            )
            .children(icons)
            .child(hub)
    }
}

#[cfg(test)]
#[path = "ring_test.rs"]
mod tests;
