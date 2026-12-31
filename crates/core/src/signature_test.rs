use super::*;

const PAGE: CropFrame = CropFrame {
    x: 10.0,
    y: 20.0,
    width: 400.0,
    height: 600.0,
};

fn drawing() -> Drawing {
    let mut drawing = Drawing::default();
    drawing.start((50.0, 40.0));
    for spot in [(50.5, 40.5), (90.0, 80.0), (150.0, 60.0)] {
        drawing.extend(spot);
    }
    drawing
}

fn spot() -> SignatureSpot {
    SignatureSpot::new(PAGE, &drawing().signature(2.0).unwrap())
}

#[test]
fn strokes_are_smoothed_and_tiny_steps_are_dropped() {
    let ink = drawing().ink();
    assert_eq!(ink.len(), 1);
    assert_eq!(ink[0].start, (50.0, 40.0));
    let expected = [
        InkCurve::bend((50.0, 40.0), (90.0, 80.0), (120.0, 70.0)),
        InkCurve::bend((120.0, 70.0), (150.0, 60.0), (150.0, 60.0)),
    ];
    assert_eq!(ink[0].curves, expected);
}

#[test]
fn a_signature_is_trimmed_to_its_ink() {
    let signature = drawing().signature(2.0).unwrap();
    assert_eq!((signature.width, signature.height), (104.0, 44.0));
    assert_eq!(signature.strokes[0].start, (2.0, 2.0));
    assert_eq!(signature.strokes[0].curves[1].end, (102.0, 22.0));
}

#[test]
fn a_bend_leaves_and_arrives_toward_its_control() {
    let bend = InkCurve::bend((0.0, 0.0), (30.0, 60.0), (90.0, 0.0));
    assert_eq!((bend.first, bend.second), ((20.0, 40.0), (50.0, 40.0)));
    let line = InkCurve::line((1.0, 2.0), (3.0, 4.0));
    assert_eq!((line.first, line.second), ((1.0, 2.0), (3.0, 4.0)));
}

#[test]
fn a_new_signature_takes_over_the_same_place() {
    let wide = |width, height| Signature {
        strokes: Vec::new(),
        style: InkStyle::Filled,
        width,
        height,
    };
    let middle = |frame: CropFrame| (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
    let before = spot().moved(-100.0, -200.0);
    let after = before.reshaped(&wide(300.0, 50.0)).frame();
    assert!((after.width / after.height - 6.0).abs() < 0.01);
    assert!((after.width - before.frame().width).abs() < 0.01);
    assert!((middle(after).1 - middle(before.frame()).1).abs() < 0.01);
    let tall = spot().reshaped(&wide(10.0, 300.0)).frame();
    assert!(tall.height <= PAGE.height + 0.01 && tall.y >= PAGE.y - 0.01);
}

#[test]
fn a_dot_is_drawn_and_undo_leaves_nothing() {
    let mut drawing = Drawing::default();
    assert!(drawing.signature(2.0).is_none());
    drawing.extend((1.0, 1.0));
    assert!(drawing.is_empty());
    drawing.start((5.0, 5.0));
    let dot = drawing.signature(2.0).unwrap();
    assert_eq!((dot.width, dot.height), (4.0, 4.0));
    assert_eq!(dot.strokes[0].curves.len(), 1);
    drawing.undo();
    assert!(drawing.is_empty());
}

#[test]
fn it_starts_at_the_lower_right_and_never_leaves_the_page() {
    let start = spot().frame();
    assert!((start.width - 120.0).abs() < 0.01);
    assert!((start.x + start.width - 378.0).abs() < 0.01);
    let corner = spot().moved(900.0, 900.0).frame();
    assert!((corner.x + corner.width - 410.0).abs() < 0.01);
    assert!((corner.y + corner.height - 620.0).abs() < 0.01);
    let origin = spot().moved(-900.0, -900.0).frame();
    assert_eq!((origin.x, origin.y), (10.0, 20.0));
}

#[test]
fn resizing_keeps_the_shape_and_stays_inside() {
    let ratio = |frame: CropFrame| frame.width / frame.height;
    let home = spot().moved(-900.0, -900.0);
    for (dx, dy) in [(40.0, 10.0), (-900.0, -900.0), (5000.0, 5000.0)] {
        let frame = home.resized(dx, dy).frame();
        assert!((ratio(frame) - ratio(home.frame())).abs() < 0.01);
        assert!(frame.width >= SMALLEST && frame.width <= PAGE.width);
        assert!(frame.y + frame.height <= PAGE.y + PAGE.height + 0.01);
    }
}

#[test]
fn grips_are_the_corner_then_the_inside() {
    let frame = spot().frame();
    let corner = (frame.x + frame.width, frame.y + frame.height);
    let grip = |x: f32, y: f32| spot().grip_at((x, y), 8.0);
    assert_eq!(grip(corner.0 + 4.0, corner.1), Some(SignatureGrip::Corner));
    assert_eq!(
        grip(frame.x + 1.0, frame.y + 1.0),
        Some(SignatureGrip::Inside)
    );
    assert_eq!(grip(frame.x - 5.0, frame.y), None);
}

#[test]
fn another_page_keeps_the_same_place_and_shape() {
    let wide = CropFrame {
        x: 0.0,
        y: 0.0,
        width: 600.0,
        height: 300.0,
    };
    let moved = spot().on_page(wide);
    let frame = moved.frame();
    assert!((frame.width - 180.0).abs() < 0.01);
    assert!(frame.x >= 0.0 && frame.x + frame.width <= 600.01);
    assert!(frame.y >= 0.0 && frame.y + frame.height <= 300.01);
    let share = moved.share();
    assert!((share.width - 0.3).abs() < 0.001);
}

#[test]
fn more_marks_on_a_page_find_a_free_place() {
    let mut placed: Vec<SignatureSpot> = Vec::new();
    for _ in 0..6 {
        let next = spot().clear_of(&placed);
        assert!(!placed.iter().any(|other| next.touches(other)));
        let frame = next.frame();
        assert!(frame.x >= PAGE.x && frame.y >= PAGE.y);
        assert!(frame.x + frame.width <= PAGE.x + PAGE.width + 0.01);
        assert!(frame.y + frame.height <= PAGE.y + PAGE.height + 0.01);
        placed.push(next);
    }
    assert_eq!(placed[0], spot());
    let full = spot().moved(-900.0, -900.0).resized(5000.0, 5000.0);
    assert_ne!(full.resized(-20.0, -20.0).clear_of(&[full]), spot());
}

#[test]
fn a_rewritten_date_keeps_its_letter_size() {
    let date = |width| Signature {
        strokes: Vec::new(),
        style: InkStyle::Filled,
        width,
        height: 20.0,
    };
    let (long, short) = (date(120.0), date(90.0));
    let before = SignatureSpot::for_date(PAGE, &long);
    let after = before.rewritten(&long, &short);
    assert_eq!(after.frame().x, before.frame().x);
    assert!((after.frame().height - before.frame().height).abs() < 0.01);
    assert!((after.frame().width - before.frame().width * 0.75).abs() < 0.01);
}
