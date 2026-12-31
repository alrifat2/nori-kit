use std::{path::Path, path::PathBuf, sync::Arc};

use gpui::{
    HeadlessAppContext, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    PlatformInput, Render, WindowHandle, point, prelude::*, px,
};
use nori_core::rename::NamedItem;
use nori_tools::files::{
    duplicates::{Copies, Duplicates},
    look_inside::{Inside, InsideItem, ZipInside},
};
use nori_ui::{
    duplicates_editor::{DuplicatesEditor, duplicates_window},
    inside_editor::{InsideEditor, inside_window},
    password_editor::{PasswordEditor, PasswordRequest, password_window},
    rename_editor::{RenameEditor, rename_window},
};

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let photo = |number| PathBuf::from(format!("/Photos/IMG_{number}.HEIC"));
    let items: Vec<_> = (4021..4033)
        .map(|number| NamedItem {
            path: photo(number),
            is_folder: false,
        })
        .collect();
    let window = cx
        .open_window(rename_window(items.len()), |window, cx| {
            cx.new(|cx| RenameEditor::new(items, false, window, cx))
        })
        .unwrap();
    capture(window, "rename-empty", &mut cx);
    for letter in ["L", "i", "s", "b", "o", "n"] {
        cx.update_window(window.into(), |_, window, cx| {
            let mut keystroke = Keystroke::parse("a").unwrap();
            keystroke.key_char = Some(letter.into());
            window.dispatch_keystroke(keystroke, cx);
        })
        .unwrap();
    }
    capture(window, "rename-typed", &mut cx);

    let found = Duplicates {
        sets: vec![
            Copies {
                kept: photo(4021),
                extras: vec![
                    PathBuf::from("/Photos/Old/IMG_4021 copy.HEIC"),
                    PathBuf::from("/Downloads/IMG_4021.HEIC"),
                ],
                bytes: 3_400_000,
            },
            Copies {
                kept: PathBuf::from("/Work/Invoice.pdf"),
                extras: vec![PathBuf::from(
                    "/Downloads/An invoice with a very long name that has to be cut (1).pdf",
                )],
                bytes: 120_000,
            },
        ],
    };
    let window = cx
        .open_window(duplicates_window(found.count()), |window, cx| {
            cx.new(|cx| DuplicatesEditor::new(found, false, window, cx))
        })
        .unwrap();
    capture(window, "duplicates", &mut cx);

    let item = |name: &str, depth, is_folder, kilobytes: u64| InsideItem {
        name: name.into(),
        depth,
        is_folder,
        bytes: kilobytes * 1000,
    };
    let zip = |name: &str, items| ZipInside {
        path: Path::new("/Downloads").join(name),
        items,
    };
    let trip = zip(
        "Lisbon.zip",
        vec![
            item("Photos", 0, true, 5_500),
            item("Day 1", 1, true, 3_400),
            item("IMG_4021.HEIC", 2, false, 3_400),
            item("Day 2", 1, true, 2_100),
            item(
                "A photo with a very long name that has to be cut somewhere.jpg",
                2,
                false,
                2_100,
            ),
            item("Tickets", 0, true, 120),
            item("Boarding pass.pdf", 1, false, 120),
            item("Budget.xlsx", 0, false, 25),
            item("Song.m4a", 0, false, 4_100),
        ],
    );
    let flat = zip(
        "Notes.zip",
        (1..20)
            .map(|number| item(&format!("Note {number}.txt"), 0, false, 1))
            .collect(),
    );
    for (name, zips) in [
        ("inside", vec![trip.clone()]),
        ("inside-flat", vec![flat.clone()]),
        ("inside-several", vec![trip, flat]),
    ] {
        let inside = Inside {
            files: 24,
            bytes: 9_764_000,
            is_locked: false,
            zips,
        };
        let window = cx
            .open_window(inside_window(&inside), |window, cx| {
                cx.new(|cx| InsideEditor::new(inside, false, window, cx))
            })
            .unwrap();
        capture(window, name, &mut cx);
        if name == "inside" {
            let day_1 = point(px(100.0), px(82.0));
            cx.update_window(window.into(), |_, window, cx| {
                for event in [
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: day_1,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: day_1,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                ] {
                    window.dispatch_event(event, cx);
                }
            })
            .unwrap();
            capture(window, "inside-folded", &mut cx);
        }
    }

    let request = PasswordRequest::Zip(vec![photo(1), photo(2)]);
    let window = cx
        .open_window(password_window(), |window, cx| {
            cx.new(|cx| PasswordEditor::new(request, false, window, cx))
        })
        .unwrap();
    capture(window, "zip-password", &mut cx);
}

fn capture<Editor: Render>(window: WindowHandle<Editor>, name: &str, cx: &mut HeadlessAppContext) {
    cx.run_until_parked();
    cx.capture_screenshot(window.into())
        .unwrap()
        .save(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("files-{name}.png")))
        .unwrap();
}
