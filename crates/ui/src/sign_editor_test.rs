use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use nori_tools::pdf::arrange::load_pages_source;

use super::*;

struct Harness {
    folder: PathBuf,
    editor: Entity<SignEditor>,
    closed: Rc<Cell<bool>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    fn open(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        cx.executor().allow_parking();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-sign-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.pdf");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        fs::copy(fixtures.join("agreement.pdf"), &path).unwrap();
        let source = load_pages_source(&[path]).unwrap();
        let layout = sign_layout(&source, size(1440.0, 900.0));
        let (editor, cx) =
            cx.add_window_view(|window, cx| SignEditor::new(source, layout, false, window, cx));
        let closed = Rc::new(Cell::new(false));
        cx.update(|_, cx| {
            let closed = closed.clone();
            cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
                .detach();
        });
        cx.simulate_resize(layout.window);
        let harness = Self {
            folder,
            editor,
            closed,
        };
        (harness, cx)
    }

    fn drag(&self, from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    }

    fn draw(&self, from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        let (from, to) = self.editor.read_with(cx, |editor, _| {
            (
                editor.pad_position(from.0, from.1),
                editor.pad_position(to.0, to.1),
            )
        });
        self.drag(from, to, cx);
    }

    fn status(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.status().to_string())
    }

    fn share(&self, cx: &VisualTestContext) -> CropFrame {
        self.editor
            .read_with(cx, |editor, _| editor.spot().unwrap().share())
    }

    fn signed_pages(&self, cx: &VisualTestContext) -> Vec<usize> {
        self.editor.read_with(cx, |editor, _| {
            editor.marks.iter().map(|mark| mark.page).collect()
        })
    }

    fn sign(&self, cx: &mut VisualTestContext) {
        self.editor.update(cx, |editor, cx| editor.sign_page(cx));
        cx.run_until_parked();
    }

    fn add_date(&self, cx: &mut VisualTestContext) {
        self.editor.update(cx, |editor, cx| editor.add_date(cx));
        cx.run_until_parked();
    }

    fn at(&self, x: f32, y: f32, cx: &VisualTestContext) -> Point<Pixels> {
        self.editor
            .read_with(cx, |editor, _| editor.signature_position(x, y))
            .unwrap()
    }

    fn dates(&self, cx: &VisualTestContext) -> Vec<Date> {
        self.editor.read_with(cx, |editor, _| {
            editor.marks.iter().filter_map(|mark| mark.date).collect()
        })
    }

    fn click_day(&self, date: Date, cx: &mut VisualTestContext) {
        let day = self.editor.read_with(cx, |editor, cx| {
            let corner = editor.calendar_corner().unwrap();
            let (calendar, _) = editor.calendar.as_ref().unwrap();
            let (x, y) = calendar.read(cx).day_position(date).unwrap();
            editor.layout.position(corner.0 + x, corner.1 + y)
        });
        cx.simulate_click(day, Modifiers::default());
    }

    fn type_name(&self, cx: &mut VisualTestContext) {
        self.editor.update_in(cx, |editor, window, cx| {
            editor.write_name(window, cx);
        });
        cx.run_until_parked();
    }

    fn changed_pages(&self) -> Vec<usize> {
        let [signed, original] =
            ["a signed.pdf", "a.pdf"].map(|name| PdfFile::open(&self.folder.join(name)).unwrap());
        let small = PixelSize {
            width: 200,
            height: 200,
        };
        let differs = |page: &usize| {
            signed.preview(*page, small).unwrap() != original.preview(*page, small).unwrap()
        };
        (0..4).filter(differs).collect()
    }

    fn wait_until_saved(&self, cx: &mut VisualTestContext) {
        let started = Instant::now();
        while self
            .editor
            .read_with(cx, |editor, _| matches!(editor.stage, Stage::Saving(_)))
        {
            assert!(started.elapsed() < Duration::from_secs(30), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn a_drawn_signature_is_placed_moved_and_saved(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    assert_eq!(harness.status(cx), "Draw your signature");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.status(cx), "Draw your signature");
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.status(cx), "Drag it into place");
    assert_eq!(harness.editor.read_with(cx, |editor, _| editor.page()), 3);

    let before = harness.share(cx);
    let at = |x, y, cx: &VisualTestContext| {
        let place = harness
            .editor
            .read_with(cx, |editor, _| editor.signature_position(x, y));
        place.unwrap()
    };
    let middle = at(0.5, 0.5, cx);
    harness.drag(middle, point(middle.x - px(60.0), middle.y - px(90.0)), cx);
    let moved = harness.share(cx);
    assert!(moved.x < before.x && moved.y < before.y);
    let corner = at(1.0, 1.0, cx);
    harness.drag(corner, point(corner.x + px(40.0), corner.y + px(20.0)), cx);
    assert!(harness.share(cx).width > moved.width);

    cx.simulate_keystrokes("enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.status(cx), "Signed");
    assert_eq!(harness.changed_pages(), [3]);
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn strokes_can_be_undone_and_drawn_again(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((-0.1, 0.5), (0.5, 0.5), cx);
    assert!(
        harness
            .editor
            .read_with(cx, |editor, _| editor.drawing.is_empty())
    );
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("cmd-z enter");
    assert_eq!(harness.status(cx), "Draw your signature");
    harness.draw((0.2, 0.7), (1.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    harness
        .editor
        .update_in(cx, |editor, window, cx| editor.start_again(window, cx));
    assert_eq!(harness.status(cx), "Draw your signature");
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
    assert_eq!(fs::read_dir(&harness.folder).unwrap().count(), 1);
}

#[gpui::test]
fn a_failed_save_keeps_the_signature(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    fs::remove_file(harness.folder.join("a.pdf")).unwrap();
    cx.simulate_keystrokes("enter enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.status(cx), "Couldn't save");
    harness.share(cx);
}

#[gpui::test]
fn each_page_is_signed_with_a_click(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.signed_pages(cx), [3]);
    let middle = harness
        .editor
        .read_with(cx, |editor, _| editor.signature_position(0.5, 0.5).unwrap());
    harness.drag(middle, point(middle.x - px(80.0), middle.y - px(90.0)), cx);
    let last = harness.share(cx);

    cx.simulate_keystrokes("left left left");
    assert_eq!(harness.status(cx), "1 added");
    harness.sign(cx);
    assert_eq!(harness.signed_pages(cx), [3, 0]);
    let first = harness.share(cx);
    assert!((first.x - last.x).abs() < 0.01 && (first.y - last.y).abs() < 0.01);

    cx.simulate_keystrokes("right");
    harness.sign(cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.status(cx), "2 added");
    cx.simulate_keystrokes("right right");
    let click = |cx: &mut VisualTestContext| {
        cx.simulate_click(
            point(middle.x - px(80.0), middle.y - px(90.0)),
            Modifiers::default(),
        );
    };
    click(cx);
    assert_eq!(harness.share(cx), last);
    cx.simulate_keystrokes("enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.changed_pages(), [0, 3]);
}

#[gpui::test]
fn nothing_is_saved_without_a_signed_page(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter backspace");
    assert_eq!(harness.status(cx), "Nothing added yet");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.status(cx), "Nothing added yet");
    assert_eq!(fs::read_dir(&harness.folder).unwrap().count(), 1);
}

#[gpui::test]
fn a_typed_name_becomes_the_signature(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.type_name(cx);
    assert_eq!(harness.status(cx), "Type your name");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.status(cx), "Type your name");
    cx.simulate_input("Ada");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("Lovelace");
    assert_eq!(harness.status(cx), "Pick a style");
    let written = |cx: &VisualTestContext| {
        harness
            .editor
            .read_with(cx, |editor, _| editor.made().unwrap())
    };
    let styles = handwritten("Ada Lovelace");
    assert_eq!(written(cx), styles[0]);
    let third = harness
        .editor
        .read_with(cx, |editor, _| editor.style_position(2));
    cx.simulate_click(third, Modifiers::default());
    assert_eq!(written(cx), styles[2]);
    cx.simulate_keystrokes("left");
    assert_eq!(written(cx), styles[1]);
    cx.simulate_input("s");
    assert_eq!(written(cx), handwritten("Ada Lovelaces")[1]);

    cx.simulate_keystrokes("enter left enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.status(cx), "Signed");
    assert_eq!(harness.changed_pages(), [3]);
}

#[gpui::test]
fn changing_the_signature_keeps_the_signed_pages(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter left");
    harness.editor.update(cx, |editor, cx| editor.sign_page(cx));
    let drawn = harness.share(cx);
    let start_again = |cx: &mut VisualTestContext| {
        harness.editor.update_in(cx, |editor, window, cx| {
            editor.start_again(window, cx);
        });
        cx.run_until_parked();
    };
    start_again(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.share(cx), drawn);

    start_again(cx);
    harness.type_name(cx);
    cx.simulate_input("Ada");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.signed_pages(cx), [3, 2]);
    let typed = harness.editor.read_with(cx, |editor, _| {
        let frame = editor.spot().unwrap().frame();
        let signature = editor.signature.clone().unwrap();
        (frame.width / frame.height) / (signature.width / signature.height)
    });
    assert!((typed - 1.0).abs() < 0.01);
}

#[gpui::test]
fn one_page_holds_several_signatures(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    let first = (harness.share(cx), harness.at(0.5, 0.5, cx));
    harness.sign(cx);
    let second = (harness.share(cx), harness.at(0.5, 0.5, cx));
    harness.sign(cx);
    assert_eq!(harness.signed_pages(cx), [3, 3, 3]);
    assert_ne!(first.0, second.0);

    cx.simulate_click(first.1, Modifiers::default());
    assert_eq!(harness.share(cx), first.0);
    harness.drag(first.1, point(first.1.x - px(9.0), first.1.y), cx);
    assert!(harness.share(cx).x < first.0.x);
    cx.simulate_keystrokes("delete");
    assert_eq!(harness.status(cx), "2 added");
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.signed_pages(cx).len(), 2);
    cx.simulate_click(second.1, Modifiers::default());
    assert_eq!(harness.share(cx), second.0);

    let badge = harness.at(0.0, 0.0, cx) - point(px(8.0), px(8.0));
    cx.simulate_click(badge, Modifiers::default());
    assert_eq!(harness.status(cx), "1 added");
    cx.simulate_keystrokes("enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.changed_pages(), [3]);
}

#[gpui::test]
fn a_click_beside_the_marks_selects_nothing(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    let above = harness.at(0.5, -3.0, cx);
    cx.simulate_click(above, Modifiers::default());
    assert_eq!(harness.status(cx), "1 added");
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.signed_pages(cx), [3]);
}

#[gpui::test]
fn a_date_starts_as_today_and_can_be_picked(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    harness.add_date(cx);
    assert_eq!(harness.dates(cx), [today()]);
    assert_eq!(harness.status(cx), "Pick a date");

    let mid_month = Date { day: 15, ..today() };
    harness.click_day(mid_month, cx);
    assert_eq!(harness.dates(cx), [mid_month]);
    assert_eq!(harness.status(cx), "Double-click to change it");

    let place = harness.at(0.5, 0.5, cx);
    cx.simulate_event(MouseDownEvent {
        position: place,
        button: MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_mouse_up(place, MouseButton::Left, Modifiers::default());
    assert_eq!(harness.status(cx), "Pick a date");
    cx.simulate_keystrokes("down left");
    let chosen = mid_month.plus_days(6);
    assert_eq!(harness.dates(cx), [chosen]);
    cx.simulate_keystrokes("escape");
    assert!(!harness.closed.get());

    cx.simulate_keystrokes("left");
    harness.add_date(cx);
    assert_eq!(harness.dates(cx), [chosen, chosen]);
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.dates(cx), [chosen]);
    harness.add_date(cx);
    cx.simulate_keystrokes("enter enter");
    harness.wait_until_saved(cx);
    assert_eq!(harness.status(cx), "Signed");
    assert_eq!(harness.changed_pages(), [2, 3]);
}

#[gpui::test]
fn a_new_signature_leaves_the_dates_alone(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.draw((0.2, 0.7), (0.8, 0.3), cx);
    cx.simulate_keystrokes("enter");
    harness.add_date(cx);
    let date = harness.share(cx);
    harness
        .editor
        .update_in(cx, |editor, window, cx| editor.start_again(window, cx));
    harness.type_name(cx);
    cx.simulate_input("Ada");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.share(cx), date);
    harness.editor.read_with(cx, |editor, _| {
        assert_eq!(editor.marks[0].ink, handwritten("Ada")[0]);
        assert_eq!(
            Some(&editor.marks[1].ink),
            printed(&today().written()).as_ref()
        );
    });
}
