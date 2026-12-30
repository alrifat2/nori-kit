use std::{
    cell::Cell,
    fs,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use gpui::{Entity, Modifiers, Size, TestAppContext, VisualTestContext};
use nori_platform_macos::image::shown_size;
use nori_tools::images::crop::load_crop_source;

use super::*;
use crate::editor::{BUTTON_SIZE, SMALLEST_WIDTH};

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
        let layout = EditorLayout::new(source.size, SCREEN, CONTROLS);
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
        self.editor.read_with(cx, |editor, _| {
            let image = editor.board.pose().image;
            editor.layout.position(
                image.center.0 + (x - 8.0) * image.scale,
                image.center.1 + (y - 4.0) * image.scale,
            )
        })
    }

    fn board(&self, cx: &VisualTestContext) -> CropBoard {
        self.editor.read_with(cx, |editor, _| editor.board)
    }

    fn sized(&self, cx: &mut VisualTestContext) -> EditorLayout {
        let layout = self.editor.read_with(cx, |editor, _| editor.layout);
        cx.simulate_resize(layout.window);
        layout
    }

    fn save(&self, cx: &mut VisualTestContext) -> PixelSize {
        cx.simulate_keystrokes("enter");
        let started = Instant::now();
        while self.editor.read_with(cx, |editor, _| editor.is_saving()) {
            assert!(started.elapsed() < Duration::from_secs(10), "still saving");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
        assert_eq!(self.status(cx), "Saved");
        shown_size(&self.folder.join("a cropped.png")).unwrap()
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
    assert_eq!(harness.status(cx), "10 × 5");
    let saved = harness.save(cx);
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
    let area = harness.board(cx).edit().plain_area(PixelSize {
        width: 16,
        height: 8,
    });
    let area = area.unwrap();
    assert_eq!((area.x, area.width), (8, 8));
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
fn windows_fit_the_screen_and_leave_room_to_edit() {
    for (width, height) in [(6000, 4000), (4000, 6000), (16, 8), (9000, 300)] {
        let layout = EditorLayout::new(PixelSize { width, height }, SCREEN, CONTROLS);
        assert!(layout.window.width.as_f32() <= SCREEN.width * 0.75);
        assert!(layout.window.height.as_f32() <= SCREEN.height * 0.75);
        assert!(layout.window.width.as_f32() >= SMALLEST_WIDTH);
        assert!(layout.room.1 >= 250.0);
    }
}

#[gpui::test]
fn the_turn_button_saves_an_upright_copy(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    let layout = harness.sized(cx);
    let y = layout.window.height - px(TOOLBAR + CONTROLS / 2.0);
    let x = px(PADDING - 6.0 + BUTTON_SIZE / 2.0);
    cx.simulate_click(point(x, y), Modifiers::default());
    assert_eq!(harness.status(cx), "8 × 16");
    let saved = harness.save(cx);
    assert_eq!((saved.width, saved.height), (8, 16));
}

#[gpui::test]
fn the_dial_straightens_and_a_double_click_levels(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    let layout = harness.sized(cx);
    let middle = layout.dial_center();
    let drag = |distance: f32, cx: &mut VisualTestContext| {
        let end = middle + point(px(distance), px(0.0));
        cx.simulate_mouse_down(middle, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    };
    let start = harness.board(cx);
    drag(DEGREE_WIDTH * 10.0, cx);
    assert_eq!(harness.board(cx).degrees(), 10.0);
    assert!(harness.board(cx).zoom() > 1.0);
    drag(-DEGREE_WIDTH * 10.2, cx);
    assert_eq!(harness.board(cx), start);

    drag(DEGREE_WIDTH * 5.0, cx);
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: middle,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    assert_eq!(harness.board(cx), start);
}

#[gpui::test]
fn slider_wheel_and_pinch_zoom_and_dragging_outside_pans(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Square, cx);
    let layout = harness.sized(cx);
    let y = layout.window.height - px(TOOLBAR + CONTROLS / 2.0);
    let end = px(layout.zoom_left() + ZOOM_WIDTH - 1.0);
    cx.simulate_click(point(end, y), Modifiers::default());
    assert!((harness.board(cx).zoom() - CLOSEST).abs() < 0.001);
    let start = px(layout.zoom_left() + 1.0);
    cx.simulate_click(point(start, y), Modifiers::default());
    assert!((harness.board(cx).zoom() - 1.0).abs() < 0.001);

    let position = layout.position(layout.room.0 / 2.0, layout.room.1 / 2.0);
    cx.simulate_event(PinchEvent {
        position,
        delta: 1.0,
        ..Default::default()
    });
    assert!((harness.board(cx).zoom() - 2.0).abs() < 0.001);
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0.0, 3.0)),
        ..Default::default()
    });
    assert!(harness.board(cx).zoom() > 2.2);

    let before = harness.board(cx).pose();
    let outside = layout.position(10.0, 10.0);
    let moved = outside + point(px(30.0), px(0.0));
    cx.simulate_mouse_down(outside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::default());
    let after = harness.board(cx).pose();
    assert_eq!(after.frame, before.frame);
    assert!((after.image.center.0 - before.image.center.0 - 30.0).abs() < 0.01);

    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(-30.0), px(0.0))),
        ..Default::default()
    });
    let back = harness.board(cx).pose().image.center.0;
    assert!((back - before.image.center.0).abs() < 0.01);
}

#[gpui::test]
fn the_angle_shows_only_while_hovering_or_dragging_the_dial(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    let dial = harness.sized(cx).dial_center();
    let away = point(px(5.0), px(5.0));
    let shown = |cx: &mut VisualTestContext| {
        harness
            .editor
            .read_with(cx, |editor, _| editor.angle_shown.target() == 1.0)
    };
    assert!(!shown(cx));
    cx.simulate_mouse_move(dial, None, Modifiers::default());
    assert!(shown(cx));
    cx.simulate_mouse_down(dial, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(away, MouseButton::Left, Modifiers::default());
    assert!(shown(cx));
    cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(away, None, Modifiers::default());
    assert!(!shown(cx));
}

#[gpui::test]
fn the_undo_icon_returns_to_the_saved_angle(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open(CropShape::Free, cx);
    let layout = harness.sized(cx);
    let undo = point(
        px(layout.dial_left() - 8.0 - UNDO_SIZE / 2.0),
        layout.dial_center().y,
    );
    let start = harness.board(cx);
    harness.editor.update(cx, |editor, cx| {
        editor.turn(cx);
        editor.straighten(7.0, cx);
    });
    cx.run_until_parked();
    assert!(harness.board(cx).is_rotated());
    cx.simulate_click(undo, Modifiers::default());
    assert_eq!(harness.board(cx).edit(), start.edit());
    assert_eq!(harness.status(cx), HINT);
}
