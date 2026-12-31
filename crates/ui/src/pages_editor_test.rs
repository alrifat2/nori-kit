use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use gpui::{Entity, Modifiers, TestAppContext, TouchPhase, VisualTestContext, point};
use nori_tools::pdf::arrange::load_pages_source;

use super::*;

struct Harness {
    folder: PathBuf,
    editor: Entity<PagesEditor>,
    closed: Rc<Cell<bool>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    fn open(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        Self::open_on(size(1440.0, 900.0), cx)
    }

    fn open_on(screen: Size<f32>, cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        cx.executor().allow_parking();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-pages-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.pdf");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        fs::copy(fixtures.join("agreement.pdf"), &path).unwrap();
        let source = load_pages_source(&[path]).unwrap();
        let layout = pages_layout(source.pages.len(), screen);
        let (editor, cx) =
            cx.add_window_view(|window, cx| PagesEditor::new(source, layout, false, window, cx));
        let closed = Rc::new(Cell::new(false));
        cx.update(|_, cx| {
            let closed = closed.clone();
            cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
                .detach();
        });
        cx.simulate_resize(layout.editor.window);
        let harness = Self {
            folder,
            editor,
            closed,
        };
        (harness, cx)
    }

    fn wait(&self, done: impl Fn(&PagesEditor) -> bool, cx: &mut VisualTestContext) {
        let started = Instant::now();
        while !self.editor.read_with(cx, |editor, _| done(editor)) {
            assert!(started.elapsed() < Duration::from_secs(30), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }

    fn at(&self, place: usize, cx: &VisualTestContext) -> Point<Pixels> {
        self.editor
            .read_with(cx, |editor, _| editor.page_position(place))
    }

    fn click(&self, place: usize, modifiers: Modifiers, cx: &mut VisualTestContext) {
        cx.simulate_click(self.at(place, cx), modifiers);
    }

    fn pages(&self, cx: &VisualTestContext) -> Vec<(usize, u8)> {
        self.editor.read_with(cx, |editor, _| {
            let pages = editor.board().pages().iter();
            pages.map(|placed| (placed.page, placed.turns)).collect()
        })
    }

    fn status(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.status().to_string())
    }

    fn apply(&self, change: Change, cx: &mut VisualTestContext) {
        self.editor
            .update(cx, |editor, cx| editor.apply(change, cx));
        self.wait(|editor| !matches!(editor.stage, Stage::Saving(_)), cx);
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.folder).unwrap().count()
    }
}

#[gpui::test]
fn pages_are_dragged_turned_deleted_and_saved(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.wait(PagesEditor::is_drawn, cx);
    assert_eq!(harness.status(cx), HINT);
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.files(), 1);

    let (from, onto) = (harness.at(3, cx), harness.at(0, cx));
    let left = point(onto.x - px(40.0), onto.y);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(left, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(left, MouseButton::Left, Modifiers::default());
    assert_eq!(harness.pages(cx), [(3, 0), (0, 0), (1, 0), (2, 0)]);

    harness.click(1, Modifiers::default(), cx);
    assert_eq!(harness.status(cx), "1 page selected");
    harness
        .editor
        .update(cx, |editor, cx| editor.change(PageBoard::turn, cx));
    harness.click(1, Modifiers::default(), cx);
    harness.click(3, Modifiers::default(), cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.pages(cx), [(3, 0), (0, 1), (1, 0)]);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(harness.pages(cx).len(), 4);
    cx.simulate_keystrokes("backspace enter");
    harness.wait(|editor| !matches!(editor.stage, Stage::Saving(_)), cx);
    assert_eq!(harness.status(cx), "Saved");
    let saved = PdfFile::open(&harness.folder.join("a edited.pdf")).unwrap();
    assert_eq!(saved.page_count(), 3);
    assert_eq!(saved.page_points(1).unwrap(), (792.0, 612.0));
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn selected_pages_are_pulled_out_and_the_editor_stays(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.apply(Change::PullOut, cx);
    assert_eq!(harness.files(), 1);
    harness.click(1, Modifiers::default(), cx);
    harness.click(3, Modifiers::shift(), cx);
    assert_eq!(harness.status(cx), "3 pages selected");
    harness.apply(Change::PullOut, cx);
    assert_eq!(harness.status(cx), "Saved as a new PDF");
    let saved = PdfFile::open(&harness.folder.join("a pages.pdf")).unwrap();
    assert_eq!(saved.page_count(), 3);
    harness.apply(Change::Split, cx);
    assert_eq!(harness.status(cx), "Saved 4 PDFs");
    assert_eq!(harness.files(), 3);
    let split = harness.folder.join("a Split Pages");
    assert_eq!(fs::read_dir(split).unwrap().count(), 4);
    cx.simulate_keystrokes("cmd-a backspace");
    assert_eq!(harness.pages(cx).len(), 4);
    assert!(!harness.closed.get());
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
}

#[gpui::test]
fn small_screens_scroll_to_later_pages(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open_on(size(400.0, 420.0), cx);
    let (room, cell) = harness
        .editor
        .read_with(cx, |editor, _| (editor.layout.room, editor.grid.cell));
    assert!(cell.1 <= room.1 && room.1 < cell.1 * 2.0);
    let before = harness.at(0, cx);
    let scroll = |lines: f32| ScrollEvent {
        position: before,
        delta: ScrollDelta::Lines(point(0.0, lines)),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    };
    cx.simulate_event(scroll(-2.0));
    let tall = harness
        .editor
        .read_with(cx, |editor, _| editor.grid.height(4) > room.1);
    assert_eq!(harness.at(0, cx).y < before.y, tall);
    cx.simulate_event(scroll(50.0));
    assert_eq!(harness.at(0, cx), before);
}

#[gpui::test]
fn a_missing_file_is_reported_and_keeps_the_changes(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(cx);
    harness.wait(PagesEditor::is_drawn, cx);
    fs::remove_file(harness.folder.join("a.pdf")).unwrap();
    harness
        .editor
        .update(cx, |editor, cx| editor.change(PageBoard::turn, cx));
    harness.apply(Change::Save, cx);
    assert_eq!(harness.status(cx), "Couldn't save");
    assert_eq!(harness.pages(cx)[0], (0, 1));
    harness.wait(PagesEditor::is_drawn, cx);
}

#[test]
fn pages_are_large_and_the_window_stays_on_the_screen() {
    for screen in [
        size(1280.0, 800.0),
        size(1440.0, 900.0),
        size(2560.0, 1440.0),
    ] {
        for count in [1, 2, 4, 9, 200] {
            let layout = pages_layout(count, screen);
            let window = layout.editor.window;
            assert!(window.width.as_f32() <= screen.width * SCREEN_SHARE + 1.0);
            assert!(window.height.as_f32() <= screen.height * SCREEN_SHARE + 1.0);
            assert!(layout.grid.cell.0 >= SMALLEST_CELL.0);
            assert!(layout.grid.cell.1 >= SMALLEST_CELL.1);
        }
    }
}
