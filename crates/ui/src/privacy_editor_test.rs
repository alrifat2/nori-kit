use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, size};
use nori_platform_macos::{pdf::PdfFile, privacy::CleanImage};
use nori_tools::privacy::load_privacy_source;

use super::*;
use crate::editor::{BUTTON_SIZE, TOOLBAR};

struct Harness {
    folder: PathBuf,
    editor: Entity<PrivacyEditor>,
    closed: Rc<Cell<bool>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    fn open<'a>(fixture: &str, cx: &'a mut TestAppContext) -> (Self, &'a mut VisualTestContext) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        cx.executor().allow_parking();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-marks-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let extension = fixture.rsplit('.').next().unwrap();
        let path = folder.join(format!("a.{extension}"));
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        fs::copy(fixtures.join(fixture), &path).unwrap();
        let source = load_privacy_source(&[path]).unwrap();
        let request = PrivacyRequest(source);
        let layout = EditorLayout::new(request.size(), size(1440.0, 900.0), 0.0);
        let (editor, cx) =
            cx.add_window_view(|window, cx| PrivacyEditor::new(request, layout, false, window, cx));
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

    fn wait(&self, done: impl Fn(&PrivacyEditor) -> bool, cx: &mut VisualTestContext) {
        let started = Instant::now();
        while !self.editor.read_with(cx, |editor, _| done(editor)) {
            assert!(started.elapsed() < Duration::from_secs(60), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }

    fn at(&self, x: f32, y: f32, cx: &VisualTestContext) -> Point<Pixels> {
        self.editor
            .read_with(cx, |editor, _| editor.image_position(x, y))
    }

    fn drag(&self, from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        let (from, to) = (self.at(from.0, from.1, cx), self.at(to.0, to.1, cx));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    }

    fn choose(&self, choice: f32, cx: &mut VisualTestContext) {
        let place = self.editor.read_with(cx, |editor, _| {
            let frame = editor.choices_frame(editor.hovered.unwrap()).unwrap();
            let x = frame.x + CHOICE_SIZE * (choice + 0.5);
            editor.layout.position(x, frame.y + CHOICE_SIZE / 2.0)
        });
        cx.simulate_mouse_move(place, None, Modifiers::default());
        cx.simulate_click(place, Modifiers::default());
    }

    fn areas(&self, cx: &VisualTestContext) -> Vec<PrivateArea> {
        self.editor.read_with(cx, |editor, _| editor.areas())
    }

    fn status(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.status().to_string())
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.folder).unwrap().count()
    }
}

#[gpui::test]
fn a_highlight_can_be_switched_saved_and_leaves_the_original(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("ball.png", cx);
    let original = fs::read(harness.folder.join("a.png")).unwrap();
    harness.wait(PrivacyEditor::is_ready, cx);
    assert_eq!(harness.status(cx), HINT);

    harness.drag((0.3, 0.3), (0.7, 0.7), cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    assert_eq!(harness.status(cx), "1 hidden, drag to hide more");
    assert!(matches!(harness.areas(cx)[..], [PrivateArea::Face(_)]));

    let middle = harness.at(0.5, 0.5, cx);
    cx.simulate_mouse_move(middle, None, Modifiers::default());
    harness.choose(0.0, cx);
    assert!(matches!(harness.areas(cx)[..], [PrivateArea::Details(_)]));

    let expected = harness.editor.read_with(cx, |editor, _| {
        let image = editor.source.page(0).unwrap();
        image.preview(&editor.areas(), image.size()).unwrap()
    });
    cx.simulate_keystrokes("enter");
    harness.wait(|editor| !matches!(editor.stage, Stage::Saving(_)), cx);
    assert_eq!(harness.status(cx), "Saved, metadata removed");
    let saved = CleanImage::open(&harness.folder.join("a private.png")).unwrap();
    let shown = saved.preview(&[], saved.size()).unwrap();
    assert!(expected.iter().zip(&shown).all(|(a, b)| a.abs_diff(*b) < 3));
    assert_eq!(fs::read(harness.folder.join("a.png")).unwrap(), original);
    assert!(!harness.closed.get());
    cx.executor().advance_clock(SAVED_TIME + SAVED_NOTE_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn found_details_start_hidden_and_can_be_removed(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("private-details.png", cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    let found = harness.areas(cx);
    assert!(found.len() >= 7, "{found:?}");
    for left in (0..found.len()).rev() {
        let place = harness.editor.read_with(cx, |editor, _| {
            let mark = editor.board().shown_mark(0).unwrap();
            let middle = (mark.x + mark.width / 2.0, mark.y + mark.height / 2.0);
            editor.layout.position(middle.0, middle.1)
        });
        cx.simulate_mouse_move(place, None, Modifiers::default());
        harness.choose(1.0, cx);
        assert_eq!(harness.areas(cx).len(), left);
    }
    assert_eq!(harness.status(cx), HINT);
}

#[gpui::test]
fn clicks_and_drags_outside_the_image_hide_nothing(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("ball.png", cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    harness.drag((0.5, 0.5), (0.5, 0.5), cx);
    harness.drag((-0.02, 0.5), (0.5, 0.9), cx);
    assert!(harness.areas(cx).is_empty());
    assert_eq!(harness.status(cx), HINT);
}

#[gpui::test]
fn escape_and_the_cancel_button_close_without_saving(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("ball.png", cx);
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
    assert_eq!(harness.files(), 1);

    let (harness, cx) = Harness::open("ball.png", cx);
    let window = harness
        .editor
        .read_with(cx, |editor, _| editor.layout.window);
    let button = point(
        px(PADDING - 6.0 + BUTTON_SIZE / 2.0),
        window.height - px(TOOLBAR / 2.0),
    );
    cx.simulate_click(button, Modifiers::default());
    assert!(harness.closed.get());
}

#[gpui::test]
fn a_failed_save_keeps_the_marks(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("ball.png", cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    harness.drag((0.3, 0.3), (0.7, 0.7), cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    fs::remove_file(harness.folder.join("a.png")).unwrap();
    cx.simulate_keystrokes("enter");
    harness.wait(PrivacyEditor::is_ready, cx);
    assert_eq!(harness.status(cx), "Couldn't save");
    assert_eq!(harness.areas(cx).len(), 1);
}

#[gpui::test]
fn nothing_is_saved_until_every_check_is_done(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("ball.png", cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    let marked = PixelRect {
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    };
    for (searching, checking, status) in [
        (true, vec![], "Looking for private details"),
        (false, vec![(0, marked)], "Checking"),
    ] {
        harness.editor.update(cx, |editor, _| {
            editor.searched = usize::from(!searching);
            editor.checking = checking;
        });
        assert_eq!(harness.status(cx), status);
        cx.simulate_keystrokes("enter");
        assert_eq!(harness.files(), 1);
        assert_eq!(harness.status(cx), status);
    }
}

#[gpui::test]
fn every_page_of_a_pdf_is_searched_and_can_be_marked(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("agreement.pdf", cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    harness.editor.update(cx, |editor, _| editor.searched = 2);
    assert_eq!(harness.status(cx), "Looking at page 3 of 4");
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.files(), 1);
    harness.editor.update(cx, |editor, _| editor.searched = 4);
    assert!(harness.areas(cx).is_empty());
    let found = harness.status(cx);
    assert!(found.ends_with(" hidden in this PDF"), "{found}");

    cx.simulate_keystrokes("left right right left");
    harness.wait(PrivacyEditor::is_drawn, cx);
    assert_eq!(harness.editor.read_with(cx, |editor, _| editor.page()), 1);
    let on_second = harness.areas(cx).len();
    assert!(found.starts_with(&on_second.to_string()));

    cx.simulate_keystrokes("right right right");
    harness.wait(|editor| editor.image().is_some(), cx);
    harness.drag((0.1, 0.05), (0.5, 0.15), cx);
    harness.wait(PrivacyEditor::is_ready, cx);
    assert_eq!(harness.areas(cx).len(), 1);
    cx.simulate_keystrokes("enter");
    harness.wait(|editor| !matches!(editor.stage, Stage::Saving(_)), cx);
    assert_eq!(harness.status(cx), "Saved, metadata removed");
    let saved = PdfFile::open(&harness.folder.join("a private.pdf")).unwrap();
    let kept: Vec<_> = (0..4).map(|page| saved.has_text(page).unwrap()).collect();
    assert_eq!(kept, [true, false, false, false]);
}
