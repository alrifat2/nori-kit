use super::*;

const LATER: Duration = Duration::from_secs(5);

fn close_to(value: f32, expected: f32) -> bool {
    (value - expected).abs() < 0.001
}

#[test]
fn opening_ends_full_size_and_never_exceeds_the_window() {
    for step in 0..=60 {
        let pose = opening(OPENING_TIME * step / 60);
        assert!(pose.scale <= 1.0 && pose.opacity > 0.0);
    }
    assert_eq!(
        opening(LATER),
        Pose {
            scale: 1.0,
            opacity: 1.0
        }
    );
}

#[test]
fn closing_starts_where_opening_ends_and_fades_out() {
    assert_eq!(closing(Duration::ZERO), opening(LATER));
    assert_eq!(closing(LATER).opacity, 0.0);
}

#[test]
fn glyphs_pop_in_order_and_settle() {
    let early = Duration::from_millis(60);
    assert!(glyph_scale(early, 0) > glyph_scale(early, 1));
    assert!(close_to(glyph_scale(Duration::ZERO, 0), 0.0));
    let settled = GLYPH_TIME + GLYPH_DELAY * 8;
    assert!(glyphs_settled(settled, 8));
    assert!(close_to(glyph_scale(settled, 7), 1.0));
}

#[test]
fn celebration_completes_before_the_ring_closes() {
    let end = celebration(CELEBRATION_TIME);
    assert_eq!((end.sweep, end.check, end.ripple), (1.0, 1.0, 1.0));
    let start = celebration(Duration::ZERO);
    assert_eq!((start.sweep, start.check, start.ripple), (0.0, 0.0, 0.0));
}

#[test]
fn glides_arrive_and_change_course_without_jumping() {
    let start = Instant::now();
    let mut glide = Glide::resting(0.0);
    glide.move_to(1.0, GLIDE_TIME, start);
    let halfway = start + GLIDE_TIME / 2;
    let before = glide.at(halfway);
    assert!(before > 0.0 && before < 1.0);
    glide.move_to(0.0, GLIDE_TIME, halfway);
    assert!(close_to(glide.at(halfway), before));
    assert!(glide.is_moving(halfway));
    assert_eq!(glide.at(halfway + GLIDE_TIME), 0.0);
    assert!(!glide.is_moving(halfway + GLIDE_TIME));
}

#[test]
fn fan_options_appear_in_order_and_settle() {
    assert!(fan_scale(0.3, 0, 3) > fan_scale(0.3, 1, 3));
    for option in 0..3 {
        assert!(close_to(fan_scale(0.0, option, 3), 0.0));
        assert!(close_to(fan_scale(1.0, option, 3), 1.0));
    }
}
