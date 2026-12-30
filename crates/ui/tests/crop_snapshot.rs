use std::{path::Path, sync::Arc, time::Duration};

use gpui::{
    HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, PlatformInput,
    point, prelude::*, px, size,
};
use nori_core::crop::CropShape;
use nori_tools::images::crop::load_crop_source;
use nori_ui::{
    crop_editor::{CONTROLS, CropEditor, CropRequest},
    editor::EditorLayout,
};

fn main() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = folder.join("crop-sample.bmp");
    let png = folder.join("crop-sample.png");
    std::fs::write(&path, landscape(900, 600)).unwrap();
    nori_platform_macos::image::convert_image(&path, &png, "public.png").unwrap();
    let source = load_crop_source(&[png]).unwrap();
    let layout = EditorLayout::new(source.size, size(1100.0, 800.0), CONTROLS);
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let request = CropRequest(source);
    let window = cx
        .open_window(layout.window, |window, cx| {
            cx.new(|cx| CropEditor::new(request, layout, true, window, cx))
        })
        .unwrap();
    for name in [
        "crop",
        "crop-reshaping",
        "crop-dragging",
        "crop-straightened",
        "crop-turned",
    ] {
        if name == "crop-dragging" {
            let frame = window
                .update(&mut cx, |editor, _, _| editor.frame())
                .unwrap();
            let corner = layout.position(frame.x + frame.width, frame.y + frame.height);
            let events = [
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: corner,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: corner - point(px(180.0), px(120.0)),
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }),
            ];
            for event in events {
                cx.update_window(window.into(), |_, window, cx| {
                    window.dispatch_event(event, cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
        }
        if name == "crop-reshaping" {
            window
                .update(&mut cx, |editor, _, cx| {
                    editor.choose_shape(CropShape::Square, cx)
                })
                .unwrap();
        }
        if name == "crop-straightened" {
            let hover = PlatformInput::MouseMove(MouseMoveEvent {
                position: layout.dial_center(),
                pressed_button: None,
                modifiers: Modifiers::default(),
            });
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(hover, cx);
            })
            .unwrap();
        }
        window
            .update(&mut cx, |editor, _, cx| match name {
                "crop-straightened" => {
                    editor.straighten(12.0, cx);
                    editor.zoom(1.8, None, cx);
                }
                "crop-turned" => editor.turn(cx),
                _ => {}
            })
            .unwrap();
        let frames = if name == "crop-reshaping" { 2 } else { 16 };
        for _ in 0..frames {
            std::thread::sleep(Duration::from_millis(20));
            cx.advance_clock(Duration::from_millis(20));
            cx.update_window(window.into(), |_, window, _| window.refresh())
                .unwrap();
            cx.run_until_parked();
        }
        let image = cx.capture_screenshot(window.into()).unwrap();
        image.save(folder.join(format!("{name}.png"))).unwrap();
        let center = image.get_pixel(image.width() / 3, image.height() / 3);
        assert!(center.0[..3].iter().any(|&channel| channel > 60));
    }
}

fn landscape(width: u32, height: u32) -> Vec<u8> {
    let stride = (width * 3).next_multiple_of(4);
    let mut bytes = b"BM".to_vec();
    for value in [54 + stride * height, 0, 54, 40, width, height] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    bytes.extend([0; 24]);
    for row in 0..height {
        for column in 0..width {
            let hill = height as f32 * (0.4 + 0.12 * (column as f32 / 90.0).sin());
            let shade = (row * 120 / height) as u8;
            let color = if (row as f32) < hill {
                [60, 90 + shade / 2, 40 + shade / 3]
            } else {
                [230, 200 - shade / 2, 140 - shade / 3]
            };
            bytes.extend(color);
        }
        bytes.extend(std::iter::repeat_n(0, (stride - width * 3) as usize));
    }
    bytes
}
