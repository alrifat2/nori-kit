use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Render, WindowHandle, point, prelude::*, px, size,
};
use nori_tools::{
    pdf::{arrange::load_pages_source, password::load_password_source},
    privacy::load_privacy_source,
};
use nori_ui::{
    editor::EditorLayout,
    pages_editor::{PagesEditor, pages_layout},
    password_editor::{PasswordEditor, password_window},
    privacy_editor::{PrivacyEditor, PrivacyRequest},
    sign_editor::{SignEditor, sign_layout},
};

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/agreement.pdf");
    pages(&fixture, &mut cx);
    sign(&fixture, &mut cx);
    password(&fixture, &mut cx);
    privacy(&fixture, &mut cx);
}

fn pages(fixture: &Path, cx: &mut HeadlessAppContext) {
    let source = load_pages_source(&[fixture.to_owned()]).unwrap();
    let layout = pages_layout(source.pages.len(), size(1440.0, 900.0));
    let window = cx
        .open_window(layout.editor.window, |window, cx| {
            cx.new(|cx| PagesEditor::new(source, layout, false, window, cx))
        })
        .unwrap();
    settle(window, PagesEditor::is_drawn, cx);
    let place = |place, cx: &mut HeadlessAppContext| {
        window
            .update(cx, |editor, _, _| editor.page_position(place))
            .unwrap()
    };
    let second = place(1, cx);
    click(window, second, cx);
    let turn = point(
        layout.editor.window.width / 2.0 - px(80.0),
        layout.editor.window.height - px(24.0),
    );
    click(window, turn, cx);
    settle(window, PagesEditor::is_drawn, cx);
    let image = capture(window, "pages-turned", cx);
    let scale = image.width() as f32 / layout.editor.window.width.as_f32();
    let pixel = |position: Point<Pixels>| {
        *image.get_pixel(
            (position.x.as_f32() * scale) as u32,
            (position.y.as_f32() * scale) as u32,
        )
    };
    let below = |position: Point<Pixels>| point(position.x + px(20.0), position.y + px(130.0));
    assert_eq!(pixel(below(place(0, cx))).0[..3], [255; 3]);
    assert_ne!(pixel(below(second)).0[..3], [255; 3]);

    let first = place(0, cx);
    send(window, pressed(second), cx);
    send(window, moved(point(first.x - px(30.0), first.y), true), cx);
    capture(window, "pages-dragging", cx);
}

fn sign(fixture: &Path, cx: &mut HeadlessAppContext) {
    let source = load_pages_source(&[fixture.to_owned()]).unwrap();
    let layout = sign_layout(&source, size(1100.0, 800.0));
    let window = cx
        .open_window(layout.window, |window, cx| {
            cx.new(|cx| SignEditor::new(source, layout, false, window, cx))
        })
        .unwrap();
    settle(window, SignEditor::is_drawn, cx);
    let pad = |x, y, cx: &mut HeadlessAppContext| {
        window
            .update(cx, |editor, _, _| editor.pad_position(x, y))
            .unwrap()
    };
    let wave = |step: i32| {
        let along = step as f32 / 60.0;
        (0.2 + along * 0.6, 0.5 + (along * 24.0).sin() * 0.2)
    };
    let start = pad(wave(0).0, wave(0).1, cx);
    send(window, pressed(start), cx);
    for step in 1..=60 {
        let next = pad(wave(step).0, wave(step).1, cx);
        send(window, moved(next, true), cx);
    }
    let end = pad(wave(60).0, wave(60).1, cx);
    send(window, released(end), cx);
    capture(window, "sign-drawing", cx);
    let done = point(
        layout.window.width - px(30.0),
        layout.window.height - px(24.0),
    );
    click(window, done, cx);
    capture(window, "sign-placing", cx);
    let placed = window
        .update(cx, |editor, _, _| editor.signature_position(0.5, 0.5))
        .unwrap();
    assert!(placed.is_some());

    window
        .update(cx, |editor, _, cx| editor.turn_page(0, cx))
        .unwrap();
    settle(window, SignEditor::is_drawn, cx);
    capture(window, "sign-unsigned-page", cx);

    let again = point(
        layout.window.width / 2.0 + px(158.0),
        layout.window.height - px(24.0),
    );
    click(window, again, cx);
    window
        .update(cx, |editor, window, cx| editor.write_name(window, cx))
        .unwrap();
    capture(window, "sign-typing-empty", cx);
    for key in ["A", "d", "a", "tab", "L", "o", "v", "e", "l", "a", "c", "e"] {
        let mut keystroke = Keystroke::parse(key).unwrap();
        keystroke.key_char = (key.len() == 1).then(|| key.to_owned());
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    capture(window, "sign-typing", cx);
    click(window, done, cx);
    window
        .update(cx, |editor, _, cx| editor.sign_page(cx))
        .unwrap();
    capture(window, "sign-typed", cx);
    window
        .update(cx, |editor, _, cx| {
            editor.sign_page(cx);
            editor.add_date(cx);
        })
        .unwrap();
    capture(window, "sign-date", cx);
}

fn password(fixture: &Path, cx: &mut HeadlessAppContext) {
    let paths: Vec<PathBuf> = vec![fixture.to_owned()];
    let source = load_password_source(&paths).unwrap();
    let window = cx
        .open_window(password_window(), |window, cx| {
            cx.new(|cx| PasswordEditor::new(source, false, window, cx))
        })
        .unwrap();
    capture(window, "password-empty", cx);
    window
        .update(cx, |editor, window, cx| {
            use gpui::EntityInputHandler;
            editor.replace_text_in_range(None, "correct horse", window, cx);
        })
        .unwrap();
    capture(window, "password-typed", cx);
    window
        .update(cx, |editor, _, cx| editor.show_password(cx))
        .unwrap();
    capture(window, "password-shown", cx);
}

fn privacy(fixture: &Path, cx: &mut HeadlessAppContext) {
    let request = PrivacyRequest(load_privacy_source(&[fixture.to_owned()]).unwrap());
    let layout = EditorLayout::new(request.size(), size(1100.0, 800.0), 0.0);
    let window = cx
        .open_window(layout.window, |window, cx| {
            cx.new(|cx| PrivacyEditor::new(request, layout, false, window, cx))
        })
        .unwrap();
    settle(window, PrivacyEditor::is_ready, cx);
    window
        .update(cx, |editor, _, cx| editor.turn_page(1, cx))
        .unwrap();
    settle(window, PrivacyEditor::is_drawn, cx);
    capture(window, "privacy-pdf", cx);
}

fn settle<View: Render>(
    window: WindowHandle<View>,
    done: fn(&View) -> bool,
    cx: &mut HeadlessAppContext,
) {
    let started = Instant::now();
    loop {
        cx.update_window(window.into(), |_, window, _| window.refresh())
            .unwrap();
        cx.run_until_parked();
        if window.update(cx, |view, _, _| done(view)).unwrap() {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "still busy");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn capture<View: Render>(
    window: WindowHandle<View>,
    name: &str,
    cx: &mut HeadlessAppContext,
) -> image::RgbaImage {
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    image.save(folder.join(format!("{name}.png"))).unwrap();
    image
}

fn send<View: Render>(
    window: WindowHandle<View>,
    event: PlatformInput,
    cx: &mut HeadlessAppContext,
) {
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_event(event, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn click<View: Render>(
    window: WindowHandle<View>,
    position: Point<Pixels>,
    cx: &mut HeadlessAppContext,
) {
    send(window, moved(position, false), cx);
    send(window, pressed(position), cx);
    send(window, released(position), cx);
}

fn pressed(position: Point<Pixels>) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

fn released(position: Point<Pixels>) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
    })
}

fn moved(position: Point<Pixels>, dragging: bool) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: dragging.then_some(MouseButton::Left),
        modifiers: Modifiers::default(),
    })
}
