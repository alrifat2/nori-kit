use std::{path::Path, sync::Arc};

use gpui::{
    Context, Entity, HeadlessAppContext, Modifiers, MouseMoveEvent, PlatformInput, Render, Window,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size,
};
use nori_tools_images::convert::ImageFormat;
use nori_ui::{
    items::{default_items, finished_items, format_items},
    overlay::{INNER_RADIUS, OUTER_RADIUS},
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
    let side = px(OUTER_RADIUS * 2.0);
    let window = cx
        .open_window(size(side, side), |_, cx| {
            let ring = cx.new(|_| RingView::new(INNER_RADIUS, OUTER_RADIUS, default_items()));
            cx.new(|_| Backdrop(ring))
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(OUTER_RADIUS + 36.0), px(OUTER_RADIUS + 88.0)),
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

    let scale = image.width() as f32 / (OUTER_RADIUS * 2.0);
    let brightness = |dx: f32, dy: f32| -> u32 {
        let pixel = image.get_pixel(
            ((OUTER_RADIUS + dx) * scale) as u32,
            ((OUTER_RADIUS + dy) * scale) as u32,
        );
        pixel.0[..3].iter().map(|&channel| u32::from(channel)).sum()
    };
    assert!(
        brightness(20.0, 120.0) > brightness(-20.0, 120.0) + 60,
        "the hovered slice should be highlighted"
    );

    for (name, items, status) in [
        ("formats", format_items(ImageFormat::ALL), "3 images"),
        ("finished", finished_items(), "3 converted"),
    ] {
        cx.update_window(window.into(), |view, _, cx| {
            let backdrop = view.downcast::<Backdrop>().unwrap();
            let ring = backdrop.read(cx).0.clone();
            ring.update(cx, |ring, cx| ring.show(items, status, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.capture_screenshot(window.into())
            .unwrap()
            .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ring-{name}.png")))
            .unwrap();
    }
}
