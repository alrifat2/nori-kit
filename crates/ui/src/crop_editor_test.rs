use std::{
    cell::Cell,
    fs,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use nori_platform_macos::image::shown_size;
use nori_tools::images::crop::load_crop_source;

use super::*;

const SCREEN: Size<f32> = Size {
    width: 1440.0,
    height: 900.0,
};

struct Harness {
    folder: PathBuf,
    editor: Entity<CropEditor>,
    closed: Rc<Cell<bool>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    fn open(shape: CropShape, cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        cx.executor().allow_parking();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-editor-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.png");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/transparent.png");
        fs::copy(fixture, &path).unwrap();
        let source = load_crop_source(&[path]).unwrap();
        let layout = EditorLayout::new(source.size, SCREEN);
        let request = CropRequest(source);
        let (editor, cx) =
            cx.add_window_view(|window, cx| CropEditor::new(request, layout, false, window, cx));
        let closed = Rc::new(Cell::new(false));
        cx.update(|_, cx| {
            let closed = closed.clone();
            cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
                .detach();
        });
        editor.update(cx, |editor, cx| editor.choose_shape(shape, cx));
        let harness = Self {
            folder,
            editor,
            closed,
        };
        (harness, cx)
    }

    fn at(&self, x: f32, y: f32, cx: &VisualTestContext) -> Point<Pixels> {
        self.editor
            .read_with(cx, |editor, _| editor.layout.position(x, y))
    }

    fn drag(&self, from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        let (from, to) = (self.at(from.0, from.1, cx), self.at(to.0, to.1, cx));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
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
fn dragging_a_corner_then_return_saves_the_crop(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    assert_eq!(harness.status(cx), HINT);
    cx.simulate_keystrokes("enter");
    assert_eq!(harness.files(), 1);

    harness.drag((16.0, 8.0), (10.0, 5.0), cx);
    assert_eq!(harness.status(cx), "10 × 8");
    harness.editor.update(cx, |editor, _| {
        editor.frame = CropFrame {
            x: 2.0,
            y: 1.0,
            width: 10.0,
            height: 5.0,
        }
    });
    cx.simulate_keystrokes("enter");
    let started = Instant::now();
    while harness.editor.read_with(cx, |editor, _| editor.is_saving()) {
        assert!(started.elapsed() < Duration::from_secs(10), "still saving");
        std::thread::sleep(Duration::from_millis(2));
        cx.run_until_parked();
    }
    assert_eq!(harness.status(cx), "Saved");
    let saved = shown_size(&harness.folder.join("a cropped.png")).unwrap();
    assert_eq!((saved.width, saved.height), (10, 5));
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn shapes_hold_while_the_frame_moves(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Square, cx);
    assert_eq!(harness.status(cx), "8 × 8");
    harness.drag((8.0, 4.0), (40.0, 4.0), cx);
    let frame = harness.editor.read_with(cx, |editor, _| editor.frame());
    assert!((frame.x - 8.0).abs() < 0.01 && (frame.width - 8.0).abs() < 0.01);
}

#[gpui::test]
fn shape_buttons_reshape_the_frame_and_free_keeps_it(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    let window = harness
        .editor
        .read_with(cx, |editor, _| editor.layout.window);
    cx.simulate_resize(window);
    let press = |position: f32, cx: &mut VisualTestContext| {
        let x = window.width / 2.0 + px((position - 1.5) * SHAPE_WIDTH);
        let y = window.height - px(TOOLBAR / 2.0);
        cx.simulate_click(point(x, y), Modifiers::default());
    };
    press(1.0, cx);
    assert_eq!(harness.status(cx), "8 × 8");
    press(2.0, cx);
    assert_eq!(harness.status(cx), "10 × 8");
    press(0.0, cx);
    assert_eq!(harness.status(cx), "10 × 8");
    let shape = harness.editor.read_with(cx, |editor, _| editor.shape);
    assert_eq!(shape, CropShape::Free);
}

#[gpui::test]
fn escape_closes_without_saving(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Square, cx);
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
    assert_eq!(harness.files(), 1);
}

#[gpui::test]
fn buttons_save_and_cancel(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Square, cx);
    let window = harness
        .editor
        .read_with(cx, |editor, _| editor.layout.window);
    let button = PADDING - 6.0 + BUTTON_SIZE / 2.0;
    let y = window.height - px(TOOLBAR / 2.0);
    cx.simulate_resize(window);
    cx.simulate_click(point(window.width - px(button), y), Modifiers::default());
    assert_ne!(harness.status(cx), "8 × 8");
    let (other, cx) = Harness::open(CropShape::Square, cx);
    cx.simulate_resize(window);
    cx.simulate_click(point(px(button), y), Modifiers::default());
    assert!(other.closed.get());
}

#[test]
fn windows_fit_the_screen_and_small_images_are_enlarged() {
    for (width, height) in [(6000, 4000), (4000, 6000), (16, 8), (9000, 300)] {
        let layout = EditorLayout::new(PixelSize { width, height }, SCREEN);
        assert!(layout.window.width.as_f32() <= SCREEN.width * 0.75);
        assert!(layout.window.height.as_f32() <= SCREEN.height * 0.75);
        assert!(layout.window.width.as_f32() >= SMALLEST_WIDTH);
    }
    let small = PixelSize {
        width: 16,
        height: 8,
    };
    assert_eq!(EditorLayout::new(small, SCREEN).scale, 20.0);
}
