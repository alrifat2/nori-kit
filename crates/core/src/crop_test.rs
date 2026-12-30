use super::*;

const WIDE: PixelSize = PixelSize {
    width: 400,
    height: 200,
};
const ROOM: (f32, f32) = (400.0, 200.0);
const FRAME: CropFrame = CropFrame {
    x: 100.0,
    y: 50.0,
    width: 160.0,
    height: 90.0,
};

fn grips() -> impl Iterator<Item = CropGrip> {
    let edges = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y)));
    edges.map(|edge| match edge {
        (0, 0) => CropGrip::Inside,
        (x, y) => CropGrip::Edges { x, y },
    })
}

#[test]
fn frames_start_as_large_as_the_shape_allows() {
    assert_eq!(
        CropFrame::largest(ROOM, None).to_pixels(WIDE),
        PixelRect {
            x: 0,
            y: 0,
            width: 400,
            height: 200
        }
    );
    assert_eq!(
        CropFrame::largest(ROOM, Some(1.0)).to_pixels(WIDE),
        PixelRect {
            x: 100,
            y: 0,
            width: 200,
            height: 200
        }
    );
}

#[test]
fn shapes_turn_upright_for_portrait_images() {
    let tall = PixelSize {
        width: 200,
        height: 400,
    };
    assert_eq!(CropShape::FourThree.ratio(WIDE), Some(4.0 / 3.0));
    assert_eq!(CropShape::FourThree.ratio(tall), Some(0.75));
    assert_eq!(CropShape::Free.ratio(tall), None);
}

#[test]
fn grips_are_found_on_corners_edges_and_inside() {
    let grip = |x, y| FRAME.grip_at(x, y, 10.0);
    assert_eq!(grip(98.0, 52.0), Some(CropGrip::Edges { x: -1, y: -1 }));
    assert_eq!(grip(265.0, 90.0), Some(CropGrip::Edges { x: 1, y: 0 }));
    assert_eq!(grip(180.0, 142.0), Some(CropGrip::Edges { x: 0, y: 1 }));
    assert_eq!(grip(180.0, 90.0), Some(CropGrip::Inside));
    assert_eq!(grip(80.0, 90.0), None);
}

#[test]
fn tiny_frames_can_still_be_moved() {
    let tiny = CropFrame {
        width: 12.0,
        height: 12.0,
        ..FRAME
    };
    assert_eq!(tiny.grip_at(106.0, 56.0, 10.0), Some(CropGrip::Inside));
}

#[test]
fn dragging_a_corner_keeps_the_opposite_corner() {
    let grip = CropGrip::Edges { x: -1, y: -1 };
    let frame = FRAME.dragged(grip, 20.0, 10.0, ROOM, None, 16.0);
    assert_eq!((frame.x, frame.y), (120.0, 60.0));
    assert_eq!((frame.width, frame.height), (140.0, 80.0));
}

#[test]
fn every_drag_stays_inside_and_keeps_its_shape() {
    for ratio in [None, Some(1.0), Some(16.0 / 9.0)] {
        let start = CropFrame::largest(ROOM, ratio).dragged(
            CropGrip::Edges { x: 1, y: 1 },
            -90.0,
            -90.0,
            ROOM,
            ratio,
            16.0,
        );
        for grip in grips() {
            for dx in [-900.0, -30.0, 0.0, 30.0, 900.0] {
                for dy in [-900.0, -30.0, 0.0, 30.0, 900.0] {
                    let frame = start.dragged(grip, dx, dy, ROOM, ratio, 16.0);
                    assert!(frame.to_pixels(WIDE).fits(WIDE));
                    assert!(frame.x >= -0.01 && frame.x + frame.width <= 400.01);
                    assert!(frame.y >= -0.01 && frame.y + frame.height <= 200.01);
                    assert!(frame.width >= 15.99 && frame.height >= 15.99);
                    if let Some(ratio) = ratio {
                        assert!((frame.width / frame.height - ratio).abs() < 0.01);
                    }
                }
            }
        }
    }
}

#[test]
fn rectangles_outside_the_image_do_not_fit() {
    let rect = PixelRect {
        x: 390,
        y: 0,
        width: 10,
        height: 200,
    };
    assert!(rect.fits(WIDE));
    assert!(!PixelRect { x: 391, ..rect }.fits(WIDE));
    assert!(!PixelRect { width: 0, ..rect }.fits(WIDE));
    assert!(
        !PixelRect {
            x: u32::MAX,
            ..rect
        }
        .fits(WIDE)
    );
}
