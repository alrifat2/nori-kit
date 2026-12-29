use super::*;

const RING: Ring = Ring {
    inner_radius: 40.0,
    outer_radius: 100.0,
    slices: 4,
};

#[test]
fn slices_run_clockwise_from_the_top() {
    assert_eq!(RING.slice_at(50.0, -50.0), Some(0));
    assert_eq!(RING.slice_at(50.0, 50.0), Some(1));
    assert_eq!(RING.slice_at(-50.0, 50.0), Some(2));
    assert_eq!(RING.slice_at(-50.0, -50.0), Some(3));
}

#[test]
fn first_and_last_slices_meet_at_the_top() {
    assert_eq!(RING.slice_at(1.0, -70.0), Some(0));
    assert_eq!(RING.slice_at(-1.0, -70.0), Some(3));
}

#[test]
fn hole_and_outside_select_nothing() {
    assert_eq!(RING.slice_at(0.0, 0.0), None);
    assert_eq!(RING.slice_at(0.0, -39.0), None);
    assert_eq!(RING.slice_at(0.0, -101.0), None);
}

#[test]
fn empty_ring_selects_nothing() {
    let ring = Ring { slices: 0, ..RING };
    assert_eq!(ring.slice_at(0.0, -70.0), None);
}

#[test]
fn every_slice_center_hits_its_own_slice() {
    for slices in 1..=12 {
        let ring = Ring { slices, ..RING };
        for slice in 0..slices {
            let (dx, dy) = ring.slice_center(slice);
            assert_eq!(ring.slice_at(dx, dy), Some(slice));
        }
    }
}

#[test]
fn every_fan_option_hits_itself_even_across_the_top() {
    for middle in [0.0, 0.4, 3.0, 6.2] {
        for count in 1..=4 {
            let fan = Fan {
                middle,
                orbit: 180.0,
                radius: 28.0,
                gap: 8.0,
                reach: 36.0,
                count,
            };
            for option in 0..count {
                let (dx, dy) = offset_at(fan.angle(option), fan.orbit);
                assert_eq!(fan.option_at(dx, dy), Some(option));
            }
            let beyond = fan.angle(count - 1) + fan.step();
            let (dx, dy) = offset_at(beyond, fan.orbit);
            assert_eq!(fan.option_at(dx, dy), None);
            assert_eq!(fan.option_at(0.0, -100.0), None);
        }
    }
}

#[test]
fn fan_options_do_not_overlap() {
    let fan = Fan {
        middle: 0.4,
        orbit: 180.0,
        radius: 28.0,
        gap: 8.0,
        reach: 36.0,
        count: 2,
    };
    let (first, second) = (
        offset_at(fan.angle(0), fan.orbit),
        offset_at(fan.angle(1), fan.orbit),
    );
    let distance = (first.0 - second.0).hypot(first.1 - second.1);
    assert!((distance - 64.0).abs() < 0.01);
}

#[test]
fn centers_move_only_as_far_as_needed_to_fit() {
    assert_eq!(keep_inside(500.0, 200.0, 1000.0), 500.0);
    assert_eq!(keep_inside(20.0, 200.0, 1000.0), 200.0);
    assert_eq!(keep_inside(990.0, 200.0, 1000.0), 800.0);
    assert_eq!(keep_inside(10.0, 200.0, 300.0), 150.0);
}
