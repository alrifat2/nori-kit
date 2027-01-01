use super::*;

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn dragging_any_direction_gives_the_same_frame() {
    let expected = frame(10.0, 20.0, 30.0, 40.0);
    assert_eq!(Frame::between((10.0, 20.0), (40.0, 60.0)), expected);
    assert_eq!(Frame::between((40.0, 60.0), (10.0, 20.0)), expected);
    assert_eq!(Frame::between((40.0, 20.0), (10.0, 60.0)), expected);
}

#[test]
fn a_click_is_too_small_to_capture() {
    assert!(!Frame::between((5.0, 5.0), (5.0, 5.0)).is_big_enough());
    assert!(!frame(0.0, 0.0, 200.0, 2.0).is_big_enough());
    assert!(frame(0.0, 0.0, 4.0, 4.0).is_big_enough());
}

#[test]
fn frames_are_cut_to_the_screen() {
    let outside = frame(-10.0, 90.0, 50.0, 50.0);
    assert_eq!(
        outside.inside(100.0, 100.0),
        Some(frame(0.0, 90.0, 40.0, 10.0))
    );
    assert_eq!(frame(100.0, 0.0, 9.0, 9.0).inside(100.0, 100.0), None);
    assert_eq!(
        frame(1.0, 2.0, 3.0, 4.0).moved(-1.0, 8.0),
        frame(0.0, 10.0, 3.0, 4.0)
    );
}

#[test]
fn the_front_window_wins() {
    let window = |id, frame| ScreenWindow { id, frame };
    let windows = [
        window(1, frame(50.0, 50.0, 100.0, 100.0)),
        window(2, frame(0.0, 0.0, 200.0, 200.0)),
    ];
    let at = |x, y| window_at(&windows, (x, y)).map(|window| window.id);
    assert_eq!(at(60.0, 60.0), Some(1));
    assert_eq!(at(10.0, 10.0), Some(2));
    assert_eq!(at(150.0, 150.0), Some(2));
    assert_eq!(at(200.0, 10.0), None);
}

#[test]
fn pictures_keep_every_pixel() {
    let size = picture_size(100.5, 0.2, 2.0);
    assert_eq!((size.width, size.height), (201, 1));
}

#[test]
fn videos_have_even_sides_and_fit_the_encoder() {
    let sides = |width, height, scale| {
        let size = video_size(width, height, scale);
        (size.width, size.height)
    };
    assert_eq!(sides(101.0, 51.0, 1.0), (100, 50));
    assert_eq!(sides(1.0, 1.0, 1.0), (2, 2));
    assert_eq!(sides(1728.0, 1117.0, 2.0), (3456, 2234));
    let (width, height) = sides(3008.0, 1692.0, 2.0);
    assert_eq!((width, height), (4096, 2304));
    let (width, height) = sides(1440.0, 2560.0, 2.0);
    assert!(height <= 4096 && f64::from(width * height) <= MOST_VIDEO_PIXELS);
    assert!((f64::from(width) / f64::from(height) - 0.5625).abs() < 0.001);
}

#[test]
fn recording_time_reads_like_a_clock() {
    assert_eq!(clock(0), "0:00");
    assert_eq!(clock(65), "1:05");
    assert_eq!(clock(3_725), "1:02:05");
}
