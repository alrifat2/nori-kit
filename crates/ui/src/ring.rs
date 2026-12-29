use std::path::PathBuf;

use gpui::{
    Bounds, Context, EventEmitter, ExternalPaths, FileDropEvent, FontWeight, MouseMoveEvent,
    PathBuilder, Pixels, Point, Render, SharedString, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgba, svg,
};
use nori_core::geometry::{Ring, offset_at};

const ARC_STEPS: usize = 32;
const ICON_SIZE: f32 = 22.0;
const HUB_GAP: f32 = 4.0;

#[derive(Debug, Clone)]
pub struct RingItem {
    pub label: SharedString,
    pub icon: &'static [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingDrop {
    pub label: Option<SharedString>,
    pub paths: Vec<PathBuf>,
}

pub struct RingView {
    ring: Ring,
    items: Vec<RingItem>,
    selected: Option<usize>,
}

impl EventEmitter<RingDrop> for RingView {}

impl RingView {
    pub fn new(inner_radius: f32, outer_radius: f32, items: Vec<RingItem>) -> Self {
        Self {
            ring: Ring {
                inner_radius,
                outer_radius,
                slices: items.len(),
            },
            items,
            selected: None,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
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
        self.select(self.slice_at(event.position), cx);
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.select(self.slice_at(window.mouse_position()), cx);
        cx.emit(RingDrop {
            label: self.selected.map(|slice| self.items[slice].label.clone()),
            paths: paths.paths().to_vec(),
        });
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
            svg()
                .data(item.icon)
                .absolute()
                .left(px(radius + dx - ICON_SIZE / 2.0))
                .top(px(radius + dy - ICON_SIZE / 2.0))
                .size(px(ICON_SIZE))
                .text_color(color)
        });
        let hub = circle(radius, ring.inner_radius)
            .flex()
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
            .children(selected.map(|slice| self.items[slice].label.clone()));

        div()
            .id("ring")
            .relative()
            .size(px(radius * 2.0))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if !hovered {
                    view.select(None, cx);
                }
            }))
            .on_drop(cx.listener(Self::dropped))
            .child(circle(radius, radius).bg(rgba(0x1c1c1e99)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        paint_slices(ring, selected, bounds, window);
                        window.on_mouse_event(move |event: &FileDropEvent, phase, _, cx| {
                            if phase.bubble() && matches!(event, FileDropEvent::Exited) {
                                let _ = view.update(cx, |view, cx| view.select(None, cx));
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
