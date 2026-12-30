use super::*;

const WIDE: PixelSize = PixelSize {
    width: 400,
    height: 200,
};
const ROOM: Pair = (800.0, 500.0);

fn board() -> CropBoard {
    CropBoard::new(WIDE, ROOM)
}

fn close(a: Pair, b: Pair) -> bool {
    (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05
}

fn check(board: &CropBoard, story: &str) {
    let Pose { image, frame } = board.pose();
    let (width, height) = board.sides();
    for corner in corners(&frame) {
        let (x, y) = rotated(minus(corner, image.center), -board.degrees);
        assert!(
            x.abs() <= width * image.scale / 2.0 + 0.1,
            "{story}: {board:?}"
        );
        assert!(
            y.abs() <= height * image.scale / 2.0 + 0.1,
            "{story}: {board:?}"
        );
        assert!(
            (-0.1..=ROOM.0 + 0.1).contains(&corner.0),
            "{story}: {board:?}"
        );
        assert!(
            (-0.1..=ROOM.1 + 0.1).contains(&corner.1),
            "{story}: {board:?}"
        );
    }
    if let Some(ratio) = board.ratio {
        assert!(
            (frame.width / frame.height / ratio - 1.0).abs() < 0.01,
            "{story}"
        );
    }
    let edit = board.edit();
    let turned = PixelSize { ..board.image };
    assert!(edit.fits(turned), "{story}: {edit:?} {board:?}");
}

#[test]
fn nothing_is_changed_at_first() {
    let board = board();
    assert!(!board.is_changed());
    assert_eq!(board.zoom(), 1.0);
    assert_eq!(board.edit().size, WIDE);
    assert_eq!(
        board.edit().plain_area(WIDE),
        Some(PixelRect {
            x: 0,
            y: 0,
            width: 400,
            height: 200
        })
    );
}

#[test]
fn small_images_are_enlarged_only_so_far() {
    let icon = PixelSize {
        width: 16,
        height: 8,
    };
    assert_eq!(CropBoard::new(icon, ROOM).pose().image.scale, 20.0);
}

#[test]
fn straightening_zooms_just_enough_and_comes_back() {
    let start = board().dragged(CropGrip::Edges { x: 1, y: 1 }, -200.0, -30.0);
    let tilted = start.straightened(10.0);
    assert!(tilted.zoom() > 1.0 && tilted.zoom() < 1.6);
    check(&tilted, "tilted");
    assert_eq!(tilted.straightened(-20.0).straightened(0.0), start);
    assert_eq!(start.straightened(90.0).degrees(), STEEPEST);
}

#[test]
fn four_turns_come_back_to_the_start() {
    let start = board().dragged(CropGrip::Edges { x: -1, y: 0 }, 300.0, 0.0);
    let once = start.turned();
    assert_eq!(once.shown_size().width, 200);
    assert_eq!(once.edit().degrees, -90.0);
    assert_eq!(once.edit().size.width, start.edit().size.height);
    check(&once, "once");
    let full = once.turned().turned().turned();
    assert!(close(
        middle(&full.pose().frame),
        middle(&start.pose().frame)
    ));
    assert_eq!(full.edit(), start.edit());
}

#[test]
fn turning_turns_the_shape_too() {
    let turned = board().with_ratio(Some(4.0 / 3.0)).turned();
    assert_eq!(turned.ratio, Some(0.75));
    check(&turned, "shape");
}

#[test]
fn zooming_holds_the_point_under_the_cursor() {
    let anchor = (450.0, 260.0);
    let point = |board: &CropBoard| {
        let image = board.pose().image;
        let away = minus(anchor, image.center);
        (away.0 / image.scale, away.1 / image.scale)
    };
    let before = board();
    let after = before.zoomed(3.0, Some(anchor));
    assert!((after.zoom() - 3.0).abs() < 0.001);
    assert!(close(point(&before), point(&after)));
    assert!(after.edit().size.width < before.edit().size.width / 2);
    assert_eq!(after.zoomed(99.0, None).zoom(), CLOSEST);
}

#[test]
fn zooming_out_centers_the_image_again() {
    let board = board()
        .zoomed(4.0, None)
        .panned(900.0, -900.0)
        .zoomed(0.2, None);
    assert!(close(board.pose().image.center, (400.0, 250.0)));
    assert!((board.zoom() - 1.0).abs() < 0.001);
}

#[test]
fn panning_moves_the_image_and_not_the_frame() {
    let start = board().zoomed(3.0, None);
    let panned = start.panned(50.0, 20.0);
    assert_eq!(panned.pose().frame, start.pose().frame);
    assert!(close(
        minus(panned.pose().image.center, start.pose().image.center),
        (50.0, 20.0)
    ));
    assert_eq!(board().panned(50.0, 0.0).pose(), board().pose());
}

#[test]
fn frames_slide_along_the_edges_of_the_image() {
    let start = board().dragged(CropGrip::Edges { x: 1, y: 1 }, -200.0, -100.0);
    let moved = start.dragged(CropGrip::Inside, 100.0, -900.0);
    let (before, after) = (start.pose().frame, moved.pose().frame);
    assert!((after.x - before.x - 100.0).abs() < 0.05);
    assert!((after.y - 150.0).abs() < 0.05);
}

#[test]
fn any_mix_of_edits_keeps_the_frame_on_the_image() {
    let mut seed = 7u32;
    let mut next = |count: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 12) % count
    };
    for (width, height) in [(400, 200), (3000, 4000), (16, 8), (9000, 300), (500, 500)] {
        let mut board = CropBoard::new(PixelSize { width, height }, ROOM);
        for step in 0..4000 {
            let (dx, dy) = (next(600) as f32 - 300.0, next(600) as f32 - 300.0);
            let (name, edited) = match next(7) {
                0 => ("turn", board.turned()),
                1 => ("straighten", board.straightened(dx / 6.0)),
                2 => ("level", board.straightened(0.0)),
                3 => (
                    "zoom",
                    board.zoomed(next(90) as f32 / 10.0, Some((dx + 400.0, dy + 250.0))),
                ),
                4 => ("pan", board.panned(dx, dy)),
                5 => {
                    let ratios = [None, Some(1.0), Some(4.0 / 3.0), Some(16.0 / 9.0)];
                    ("shape", board.with_ratio(ratios[next(4) as usize]))
                }
                _ => {
                    let grip = match (next(3) as i8 - 1, next(3) as i8 - 1) {
                        (0, 0) => CropGrip::Inside,
                        (x, y) => CropGrip::Edges { x, y },
                    };
                    ("drag", board.dragged(grip, dx, dy))
                }
            };
            check(
                &edited,
                &format!("{width}x{height} step {step} {name} from {board:?}"),
            );
            board = edited;
        }
    }
}

#[test]
fn going_back_to_the_saved_angle_takes_the_short_way_and_keeps_the_crop() {
    let start = board().dragged(CropGrip::Edges { x: 1, y: 1 }, -200.0, -30.0);
    assert!(!start.is_rotated());
    let mut turned = start;
    for turns in 1..=5 {
        turned = turned.turned();
        let tilted = turned.straightened(8.0);
        assert!(tilted.is_rotated());
        let back = tilted.as_saved();
        assert!(!back.is_rotated());
        assert_eq!(back.edit(), start.edit(), "{turns}");
        let spin = back.pose().image.degrees - turned.pose().image.degrees;
        assert!(spin.abs() <= 180.0, "{turns}: {spin}");
    }
    assert_eq!(start.straightened(-12.0).as_saved(), start);
}
