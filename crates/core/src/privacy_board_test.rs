use super::*;
use crate::privacy::Oval;

const SIZE: PixelSize = PixelSize {
    width: 1000,
    height: 500,
};

fn board() -> PrivacyBoard {
    PrivacyBoard::new(SIZE, (500.0, 450.0))
}

fn rect(x: u32, y: u32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

fn details(x: u32, y: u32, width: u32, height: u32) -> PrivateArea {
    PrivateArea::Details(rect(x, y, width, height))
}

#[test]
fn highlights_follow_the_drag_and_stay_on_the_image() {
    let board = board();
    assert_eq!(board.image_frame().y, 100.0);
    assert!(board.holds((10.0, 110.0)) && !board.holds((10.0, 90.0)));
    let highlight = board.highlight((150.0, 200.0), (50.0, 150.0));
    let pixels = board.pixels(highlight);
    assert_eq!(pixels, rect(100, 100, 200, 100));
    assert_eq!(board.shown(pixels), highlight);
    let outside = board.highlight((450.0, 300.0), (900.0, 900.0));
    assert_eq!(board.pixels(outside), rect(900, 400, 100, 100));
}

#[test]
fn overlapping_marks_of_one_kind_become_one() {
    let mut board = board();
    board.add([
        details(100, 100, 200, 40),
        details(105, 102, 180, 36),
        details(100, 300, 200, 40),
    ]);
    assert_eq!(board.areas().len(), 2);
    board.add([details(90, 90, 300, 300)]);
    assert_eq!(board.areas(), [details(90, 90, 300, 300)]);

    let face = PrivateArea::Face(Oval::inside(rect(100, 100, 100, 100)));
    let again = PrivateArea::Face(Oval::inside(rect(104, 100, 100, 100)));
    board.add([face, again]);
    assert_eq!(board.areas(), [details(90, 90, 300, 300), face]);
}

#[test]
fn the_smallest_mark_under_the_pointer_is_removed_or_switched() {
    let mut board = board();
    let face = PrivateArea::Face(Oval {
        tilt: 0.4,
        ..Oval::inside(rect(100, 100, 100, 140))
    });
    board.add([details(50, 50, 400, 400), face]);
    assert_eq!(board.mark_at((75.0, 180.0), 0.0), Some(1));
    assert_eq!(board.mark_at((200.0, 300.0), 0.0), Some(0));
    assert_eq!(board.mark_at((400.0, 300.0), 0.0), None);

    board.switch(1);
    assert!(matches!(board.areas()[1], PrivateArea::Details(_)));
    board.switch(1);
    assert_eq!(board.areas()[1], face);
    board.remove(0);
    assert_eq!(board.areas(), [face]);
    board.remove(7);
    board.switch(7);
    assert_eq!(board.areas(), [face]);
}
