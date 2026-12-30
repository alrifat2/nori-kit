use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, WindowHandle, prelude::*, size,
};
use nori_tools::images::privacy::load_privacy_source;
use nori_ui::{
    editor::EditorLayout,
    privacy_editor::{PrivacyEditor, PrivacyRequest},
};

fn main() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/private-details.png");
    let source = load_privacy_source(&[fixture]).unwrap();
    let layout = EditorLayout::new(source.image.size(), size(1100.0, 800.0), 0.0);
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let request = PrivacyRequest(source);
    let window = cx
        .open_window(layout.window, |window, cx| {
            cx.new(|cx| PrivacyEditor::new(request, layout, false, window, cx))
        })
        .unwrap();
    settle(window, &mut cx);
    capture(window, "privacy-found", folder, &mut cx);

    let (from, middle, to) = window
        .update(&mut cx, |editor, _, _| {
            (
                editor.image_position(0.02, 0.01),
                editor.image_position(0.2, 0.05),
                editor.image_position(0.6, 0.11),
            )
        })
        .unwrap();
    send(window, pressed(from), &mut cx);
    send(window, moved(to, true), &mut cx);
    capture(window, "privacy-dragging", folder, &mut cx);
    let release = MouseUpEvent {
        button: MouseButton::Left,
        position: to,
        modifiers: Modifiers::default(),
        click_count: 1,
    };
    send(window, PlatformInput::MouseUp(release), &mut cx);
    settle(window, &mut cx);
    send(window, moved(middle, false), &mut cx);
    let image = capture(window, "privacy-marked", folder, &mut cx);
    let scale = image.width() as f32 / layout.window.width.as_f32();
    let place = |length: gpui::Pixels| (length.as_f32() * scale) as u32;
    let covered = image.get_pixel(place(middle.x), place(middle.y));
    assert!(covered.0[..3].iter().all(|&channel| channel < 10));
}

fn settle(window: WindowHandle<PrivacyEditor>, cx: &mut HeadlessAppContext) {
    let started = Instant::now();
    loop {
        cx.update_window(window.into(), |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        let done = window
            .update(cx, |editor, _, _| editor.is_ready() && editor.is_drawn())
            .unwrap();
        if done {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "still busy");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn capture(
    window: WindowHandle<PrivacyEditor>,
    name: &str,
    folder: &Path,
    cx: &mut HeadlessAppContext,
) -> image::RgbaImage {
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    image.save(folder.join(format!("{name}.png"))).unwrap();
    image
}

fn send(window: WindowHandle<PrivacyEditor>, event: PlatformInput, cx: &mut HeadlessAppContext) {
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_event(event, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn pressed(position: gpui::Point<gpui::Pixels>) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

fn moved(position: gpui::Point<gpui::Pixels>, dragging: bool) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: dragging.then_some(MouseButton::Left),
        modifiers: Modifiers::default(),
    })
}
