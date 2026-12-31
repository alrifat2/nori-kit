use std::{path::Path, sync::Arc, time::Duration};

use gpui::{
    Context, Entity, HeadlessAppContext, Modifiers, MouseMoveEvent, PlatformInput, Render, Window,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size,
};
use nori_core::context::DropContext;
use nori_ui::{
    items::{RingAction, items_for, unlock_item},
    overlay::{CANVAS_RADIUS, INNER_RADIUS, OUTER_RADIUS},
    ring::RingView,
};

struct Backdrop(Entity<RingView>);

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(linear_gradient(
                160.0,
                linear_color_stop(rgb(0x2b2a26), 0.0),
                linear_color_stop(rgb(0x7d8a45), 1.0),
            ))
            .child(self.0.clone())
    }
}

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let side = px(CANVAS_RADIUS * 2.0);
    let window = cx
        .open_window(size(side, side), |_, cx| {
            let ring = cx
                .new(|_| RingView::new(INNER_RADIUS, OUTER_RADIUS, items_for(DropContext::Image)));
            cx.new(|_| Backdrop(ring))
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(CANVAS_RADIUS + 36.0), px(CANVAS_RADIUS + 88.0)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    image
        .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join("ring.png"))
        .unwrap();

    let scale = image.width() as f32 / (CANVAS_RADIUS * 2.0);
    let brightness = |dx: f32, dy: f32| -> u32 {
        let pixel = image.get_pixel(
            ((CANVAS_RADIUS + dx) * scale) as u32,
            ((CANVAS_RADIUS + dy) * scale) as u32,
        );
        pixel.0[..3].iter().map(|&channel| u32::from(channel)).sum()
    };
    assert!(
        brightness(20.0, 120.0) > brightness(-20.0, 120.0) + 60,
        "the hovered slice should be highlighted"
    );

    let mut hover = |name: &str, dx: f32, dy: f32, wait: u64| {
        cx.update_window(window.into(), |view, window, cx| {
            let ring = view.downcast::<Backdrop>().unwrap().read(cx).0.clone();
            if name == "options-opening" {
                ring.update(cx, |ring, cx| ring.pop_items(cx));
            }
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(CANVAS_RADIUS + dx), px(CANVAS_RADIUS + dy)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(wait));
        cx.update_window(window.into(), |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(window.into())
            .unwrap()
            .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ring-{name}.png")))
            .unwrap();
    };
    hover("more", -92.0, -38.0, 0);
    hover("more-share", -185.0, -77.0, 0);
    hover("hub", 0.0, 0.0, 0);
    hover("options-opening", 38.0, -92.0, 60);
    hover("options", 69.0, -166.0, 500);
    hover("options-gliding", 121.0, -133.0, 40);
    hover("options-moved", 121.0, -133.0, 400);
    hover("options-closing", 92.0, 38.0, 60);

    let mut capture = |name: &str, change: fn(&mut RingView, &mut Context<RingView>), wait: u64| {
        cx.update_window(window.into(), |view, _, cx| {
            let ring = view.downcast::<Backdrop>().unwrap().read(cx).0.clone();
            ring.update(cx, change);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(wait));
        cx.update_window(window.into(), |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(window.into())
            .unwrap()
            .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ring-{name}.png")))
            .unwrap();
    };
    capture(
        "opening",
        |ring, cx| {
            ring.set_scale(0.8, cx);
            ring.pop_items(cx);
        },
        110,
    );
    capture(
        "held",
        |ring, cx| {
            ring.set_scale(1.0, cx);
            ring.hold_options(RingAction::Convert, None, "12 images", cx);
        },
        600,
    );
    capture(
        "pdf-options",
        |ring, cx| {
            ring.show(items_for(DropContext::Pdf), "", cx);
            ring.hold_options(RingAction::Convert, None, "4 pages", cx);
        },
        600,
    );
    capture(
        "working",
        |ring, cx| {
            ring.show(Vec::new(), "Converting", cx);
            ring.start_working(cx);
        },
        100,
    );
    capture(
        "done",
        |ring, cx| ring.celebrate("12 images, 148.2 MB → 112.4 MB", cx),
        420,
    );

    for (name, context, (dx, dy)) in [
        ("images", DropContext::Images, (92.0, 38.0)),
        ("pdf", DropContext::Pdf, (-92.0, -38.0)),
        ("locked-pdf", DropContext::Pdf, (-38.0, 92.0)),
        ("pdfs", DropContext::Pdfs, (92.0, 38.0)),
        ("word", DropContext::Word, (60.0, -80.0)),
        ("tables", DropContext::Tables, (60.0, -80.0)),
        ("json", DropContext::Json, (100.0, 20.0)),
        ("zips", DropContext::Zips, (100.0, 10.0)),
        ("files", DropContext::Files, (86.0, -50.0)),
    ] {
        let window = cx
            .open_window(size(side, side), |_, cx| {
                let ring = cx.new(|cx| {
                    let mut ring = RingView::new(INNER_RADIUS, OUTER_RADIUS, items_for(context));
                    if name == "locked-pdf" {
                        ring.replace_item(unlock_item(), cx);
                    }
                    ring
                });
                cx.new(|_| Backdrop(ring))
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(CANVAS_RADIUS + dx), px(CANVAS_RADIUS + dy)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(window.into())
            .unwrap()
            .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ring-for-{name}.png")))
            .unwrap();
    }
}
