use std::{
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::{
    Context, Entity, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, PlatformInput, Render, RenderImage, Size, Window, WindowHandle, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, size,
};
use nori_core::{
    capture::{CaptureKind, Frame, ScreenWindow},
    clipboard::{Clip, ClipHistory, ClipKind, Copied, PictureFormat, Source},
    color::Color,
    wifi::WifiSecurity,
};
use nori_platform_macos::{input::Screen, permission::Permission, wifi::WifiNetwork};
use nori_ui::{
    clean_keyboard::{CleanKeyboard, clean_keyboard_window},
    clean_screen::CleanScreen,
    clipboard_editor::{ClipboardEditor, clipboard_window},
    codes_editor::{CodesEditor, codes_window},
    items::utility_items,
    notice::{Notice, NoticeAction, NoticeView, notice_window},
    overlay::{CANVAS_RADIUS, INNER_RADIUS, OUTER_RADIUS},
    recorder::{Recorder, recorder_window},
    ring::RingView,
    selector::Selector,
    wifi_editor::{WifiEditor, wifi_window},
};

struct Backdrop<View>(Entity<View>);

impl<View: Render> Render for Backdrop<View> {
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

fn open<View: Render>(
    window_size: Size<Pixels>,
    build: impl FnOnce(&mut Window, &mut Context<View>) -> View + 'static,
    cx: &mut HeadlessAppContext,
) -> WindowHandle<Backdrop<View>> {
    let window = cx
        .open_window(window_size, |window, cx| {
            let view = cx.new(|cx| build(window, cx));
            cx.new(|_| Backdrop(view))
        })
        .unwrap();
    cx.run_until_parked();
    window
}

fn capture<View: Render>(
    window: WindowHandle<Backdrop<View>>,
    name: &str,
    cx: &mut HeadlessAppContext,
) -> image::RgbaImage {
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    image
        .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("utility-{name}.png")))
        .unwrap();
    image
}

fn send<View: Render>(
    window: WindowHandle<Backdrop<View>>,
    event: PlatformInput,
    cx: &mut HeadlessAppContext,
) {
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_event(event, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn hover(x: f32, y: f32, pressed_button: Option<MouseButton>) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(x), px(y)),
        pressed_button,
        modifiers: Modifiers::default(),
    })
}

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let cx = &mut cx;

    let side = px(CANVAS_RADIUS * 2.0);
    for (slice, name) in [
        "shot", "record", "clips", "color", "keys", "screen", "wifi", "scan",
    ]
    .into_iter()
    .enumerate()
    {
        let ring = |_: &mut Window, _: &mut Context<RingView>| {
            RingView::new(INNER_RADIUS, OUTER_RADIUS, utility_items())
        };
        let window = open(size(side, side), ring, cx);
        let angle = (slice as f32 + 0.5) * std::f32::consts::TAU / 8.0;
        let (x, y) = (
            CANVAS_RADIUS + 95.0 * angle.sin(),
            CANVAS_RADIUS - 95.0 * angle.cos(),
        );
        send(window, hover(x, y, None), cx);
        capture(window, &format!("ring-{name}"), cx);
    }

    let screen = Screen {
        display_id: 1,
        width: 900.0,
        height: 560.0,
    };
    let screen_size = size(px(900.0), px(560.0));
    let windows = vec![ScreenWindow {
        id: 1,
        frame: Frame {
            x: 140.0,
            y: 160.0,
            width: 420.0,
            height: 300.0,
        },
    }];
    let area = open(
        screen_size,
        move |window, cx| {
            Selector::new(
                screen,
                CaptureKind::Area,
                Vec::new(),
                "Drag over a QR code",
                window,
                cx,
            )
        },
        cx,
    );
    capture(area, "area-waiting", cx);
    send(
        area,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(200.0), px(150.0)),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    send(area, hover(640.0, 420.0, Some(MouseButton::Left)), cx);
    let image = capture(area, "area", cx);
    let scale = image.width() as f32 / 900.0;
    let brightness = |x: f32, y: f32| -> u32 {
        let pixel = image.get_pixel((x * scale) as u32, (y * scale) as u32);
        pixel.0[..3].iter().map(|&channel| u32::from(channel)).sum()
    };
    assert!(
        brightness(400.0, 410.0) > brightness(400.0, 450.0) + 40,
        "everything around the area should be dimmed"
    );

    let pick = open(
        screen_size,
        move |window, cx| {
            Selector::new(
                screen,
                CaptureKind::Window,
                windows,
                "Click a window",
                window,
                cx,
            )
        },
        cx,
    );
    send(pick, hover(300.0, 300.0, None), cx);
    capture(pick, "window", cx);

    let history = history();
    let clips = open(
        clipboard_window(),
        move |window, cx| ClipboardEditor::new(history, true, false, window, cx),
        cx,
    );
    std::thread::sleep(Duration::from_millis(200));
    capture(clips, "clipboard", cx);
    cx.update_window(clips.into(), |view, _, cx| {
        let clips = view.downcast::<Backdrop<ClipboardEditor>>().unwrap();
        let clips = clips.read(cx).0.clone();
        clips.update(cx, |clips, cx| clips.show(Some(ClipKind::Link), cx));
    })
    .unwrap();
    capture(clips, "clipboard-links", cx);
    for (name, can_read) in [("empty", true), ("refused", false)] {
        let clips = open(
            clipboard_window(),
            move |window, cx| {
                ClipboardEditor::new(ClipHistory::default(), can_read, false, window, cx)
            },
            cx,
        );
        capture(clips, &format!("clipboard-{name}"), cx);
    }

    for (name, network) in [
        ("wifi", Some((Some("Cafe Lisbon"), WifiSecurity::Open))),
        ("wifi-locked", Some((Some("Home"), WifiSecurity::Personal))),
        (
            "wifi-work",
            Some((Some("Office"), WifiSecurity::Enterprise)),
        ),
        (
            "wifi-long",
            Some((
                Some("aVeryLongValue-WithoutAnySpaces-0123456789-0123456789-abcdefghij"),
                WifiSecurity::Personal,
            )),
        ),
        ("wifi-hidden", Some((None, WifiSecurity::Personal))),
        ("wifi-off", None),
    ] {
        let network = network.map(|(name, security): (Option<&str>, _)| WifiNetwork {
            name: name.map(str::to_owned),
            security,
        });
        let wifi = open(
            wifi_window(),
            move |window, cx| WifiEditor::new(network, false, window, cx),
            cx,
        );
        std::thread::sleep(Duration::from_millis(200));
        capture(wifi, name, cx);
    }

    let codes = vec![
        "https://example.com/menu?table=4".to_owned(),
        "A longer note that was hidden inside the second code. ".repeat(5),
    ];
    let codes = open(
        codes_window(2),
        move |window, cx| CodesEditor::new(codes, false, window, cx),
        cx,
    );
    capture(codes, "codes", cx);

    let keyboard = open(
        clean_keyboard_window(),
        |window, cx| CleanKeyboard::new(None, false, window, cx),
        cx,
    );
    capture(keyboard, "keyboard", cx);
    let black = open(
        screen_size,
        |window, cx| CleanScreen::new(None, window, cx),
        cx,
    );
    let image = capture(black, "screen", cx);
    assert_eq!(image.get_pixel(3, 3).0[..3], [0, 0, 0]);

    let recorder = open(recorder_window(), |_, _| Recorder::default(), cx);
    cx.update_window(recorder.into(), |view, _, cx| {
        let recorder = view.downcast::<Backdrop<Recorder>>().unwrap();
        let recorder = recorder.read(cx).0.clone();
        recorder.update(cx, |recorder, cx| recorder.started(cx));
    })
    .unwrap();
    capture(recorder, "recorder", cx);

    let color = Color {
        red: 255,
        green: 128,
        blue: 0,
    };
    for (name, notice) in [
        (
            "color",
            Notice {
                color: Some(color),
                ..Notice::new("#FF8000 copied")
            },
        ),
        (
            "screenshot",
            Notice {
                picture: Some(screen_picture()),
                ..Notice::new("Screenshot copied")
                    .explained("Saved to Desktop")
                    .with(NoticeAction::ShowFile("/Desktop/Shot.png".into()))
            },
        ),
        (
            "recording",
            Notice::new("Recording saved")
                .explained("Saved to a folder with quite a long name")
                .with(NoticeAction::ShowFile("/Desktop/Clip.mp4".into())),
        ),
        (
            "permission",
            Notice::new("Allow Screen Recording")
                .explained("Then reopen Nori")
                .with(NoticeAction::OpenSettings(Permission::ScreenRecording)),
        ),
    ] {
        let notice = open(
            notice_window(),
            |_, cx| NoticeView::new(notice, false, cx),
            cx,
        );
        capture(notice, &format!("notice-{name}"), cx);
    }
}

fn screen_picture() -> Arc<RenderImage> {
    let pixels = image::RgbaImage::from_fn(128, 88, |x, y| {
        let is_window = (20..100).contains(&x) && (16..70).contains(&y);
        image::Rgba(if is_window {
            [240, 240, 240, 255]
        } else {
            [200, 90 + y as u8, x as u8, 255]
        })
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

fn history() -> ClipHistory {
    let mut picture = Vec::new();
    image::RgbaImage::from_fn(120, 60, |x, y| {
        image::Rgba([x as u8 * 2, y as u8 * 4, 160, 255])
    })
    .write_to(
        &mut std::io::Cursor::new(&mut picture),
        image::ImageFormat::Png,
    )
    .unwrap();
    let mut history = ClipHistory::default();
    let from = |name: &str, app: &str| {
        Some(Source {
            name: name.into(),
            app: app.into(),
        })
    };
    let home = std::env::home_dir().unwrap();
    let day = 24 * 60;
    for (clip, name, source, minutes) in [
        (
            Clip::Text("A very long copy that has to be cut off somewhere near the edge".into()),
            None,
            None,
            day * 40,
        ),
        (
            Clip::Files(["/Photos/IMG_4021.zip".into(), "/Work/Invoice.pdf".into()].into()),
            None,
            None,
            day + 1,
        ),
        (
            Clip::Text("https://zlurp.app/buy".into()),
            None,
            from("Safari", "/Applications/Safari.app"),
            60,
        ),
        (
            Clip::Files([home.join("Documents/Taxes-2026.pdf")].into()),
            None,
            None,
            14,
        ),
        (
            Clip::Picture {
                format: PictureFormat::Png,
                bytes: picture.into(),
            },
            Some("Screenshot 9.41.png".into()),
            None,
            2,
        ),
        (
            Clip::Text("Invoice 42 for March, due Friday".into()),
            None,
            from("Notes", "/System/Applications/Notes.app"),
            0,
        ),
    ] {
        history.add(Copied {
            name,
            source,
            ..Copied::new(clip, SystemTime::now() - Duration::from_secs(minutes * 60))
        });
    }
    history
}
