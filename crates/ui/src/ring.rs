use std::path::PathBuf;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, EventEmitter, ExternalPaths, FileDropEvent,
    FontWeight, MouseMoveEvent, PathBuilder, Pixels, Point, Render, SharedString, Window, canvas,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgba, svg,
};
use nori_core::geometry::{Ring, offset_at};

use crate::items::{RingAction, RingItem};

const ARC_STEPS: usize = 64;
const ICON_SIZE: f32 = 22.0;
const HUB_GAP: f32 = 4.0;
const GLYPH_WIDTH: f32 = 60.0;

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
    items: Vec<RingItem>,
    status: Option<SharedString>,
    pointer: Option<Point<Pixels>>,
    selected: Option<usize>,
}

impl EventEmitter<RingEvent> for RingView {}

impl RingView {
    pub fn new(inner_radius: f32, outer_radius: f32, items: Vec<RingItem>) -> Self {
        Self {
            ring: Ring {
                inner_radius,
                outer_radius,
                slices: items.len(),
            },
            items,
            status: None,
            pointer: None,
            selected: None,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn items(&self) -> &[RingItem] {
        &self.items
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn is_hovered(&self) -> bool {
        self.pointer.is_some()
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
        self.ring.slices = items.len();
        self.items = items;
        self.selected = self.pointer.and_then(|pointer| self.slice_at(pointer));
        self.set_status(status, cx);
    }

    fn point_at(&mut self, pointer: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.pointer = pointer;
        self.select(pointer.and_then(|pointer| self.slice_at(pointer)), cx);
    }

    fn select(&mut self, slice: Option<usize>, cx: &mut Context<Self>) {
        if slice != self.selected {
            self.selected = slice;
            cx.notify();
        }
    }

    fn slice_at(&self, position: Point<Pixels>) -> Option<usize> {
        let radius = self.ring.outer_radius;
        self.ring
            .slice_at(position.x.as_f32() - radius, position.y.as_f32() - radius)
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.point_at(Some(event.position), cx);
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.point_at(Some(window.mouse_position()), cx);
        if let Some(slice) = self.selected {
            cx.emit(RingEvent::Dropped {
                action: self.items[slice].action,
                paths: paths.paths().to_vec(),
            });
        }
    }

    fn clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let position = window.mouse_position();
        self.point_at(Some(position), cx);
        let radius = self.ring.outer_radius;
        let distance = (position.x.as_f32() - radius).hypot(position.y.as_f32() - radius);
        if let Some(slice) = self.selected {
            cx.emit(RingEvent::Picked(self.items[slice].action));
        } else if distance < self.ring.inner_radius {
            cx.emit(RingEvent::HubClicked);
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

fn circle(center: f32, radius: f32) -> gpui::Div {
    div()
        .absolute()
        .left(px(center - radius))
        .top(px(center - radius))
        .size(px(radius * 2.0))
        .rounded(px(radius))
}

impl Render for RingView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = self.ring;
        let selected = self.selected;
        let radius = ring.outer_radius;
        let view = cx.weak_entity();

        let icons = self.items.iter().enumerate().map(|(slice, item)| {
            let (dx, dy) = ring.slice_center(slice);
            let color = if selected == Some(slice) {
                rgba(0xffffffff)
            } else {
                rgba(0xffffffb3)
            };
            let glyph: AnyElement = match item.icon {
                Some(icon) => svg()
                    .data(icon)
                    .size(px(ICON_SIZE))
                    .text_color(color)
                    .into_any_element(),
                None => div()
                    .text_color(color)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.label.clone())
                    .into_any_element(),
            };
            div()
                .absolute()
                .left(px(radius + dx - GLYPH_WIDTH / 2.0))
                .top(px(radius + dy - ICON_SIZE / 2.0))
                .w(px(GLYPH_WIDTH))
                .h(px(ICON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph)
        });
        let hub = circle(radius, ring.inner_radius)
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
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .children(selected.map(|slice| self.items[slice].label.clone()))
            .children(self.status.clone().map(|status| {
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0xffffffa6))
                    .child(status)
            }));

        div()
            .id("ring")
            .relative()
            .size(px(radius * 2.0))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if !hovered {
                    view.point_at(None, cx);
                }
            }))
            .on_drop(cx.listener(Self::dropped))
            .on_click(cx.listener(Self::clicked))
            .child(circle(radius, radius).bg(rgba(0x1c1c1e99)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        paint_slices(ring, selected, bounds, window);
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
                circle(radius, radius)
                    .border_1()
                    .border_color(rgba(0x00000080)),
            )
            .child(
                circle(radius, radius - 1.0)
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
