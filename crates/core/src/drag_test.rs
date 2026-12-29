use super::*;

fn sample(button_down: bool, option_down: bool, count: isize) -> DragSample {
    DragSample {
        button_down,
        option_down,
        pasteboard_change_count: count,
    }
}

#[test]
fn option_file_drag_opens_once_then_releases() {
    let mut tracker = DragTracker::default();
    assert_eq!(tracker.update(sample(false, false, 1), || true), None);
    assert_eq!(tracker.update(sample(true, false, 1), || true), None);
    assert_eq!(tracker.update(sample(true, false, 2), || true), None);
    assert_eq!(
        tracker.update(sample(true, true, 2), || true),
        Some(DragAction::Open)
    );
    assert_eq!(tracker.update(sample(true, true, 2), || true), None);
    assert_eq!(
        tracker.update(sample(false, true, 2), || true),
        Some(DragAction::Release)
    );
    assert_eq!(tracker.update(sample(false, true, 2), || true), None);
}

#[test]
fn stale_pasteboard_files_do_not_open() {
    let mut tracker = DragTracker::default();
    tracker.update(sample(false, false, 5), || true);
    assert_eq!(tracker.update(sample(true, true, 5), || true), None);
}

#[test]
fn drag_without_files_does_not_open() {
    let mut tracker = DragTracker::default();
    tracker.update(sample(false, false, 1), || false);
    assert_eq!(tracker.update(sample(true, true, 2), || false), None);
}

#[test]
fn starting_mid_drag_waits_for_the_next_one() {
    let mut tracker = DragTracker::default();
    assert_eq!(tracker.update(sample(true, true, 7), || true), None);
    tracker.update(sample(false, true, 7), || true);
    assert_eq!(
        tracker.update(sample(true, true, 8), || true),
        Some(DragAction::Open)
    );
}
