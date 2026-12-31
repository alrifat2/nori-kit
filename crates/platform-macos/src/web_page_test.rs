use super::*;

#[test]
fn turned_paper_swaps_its_sides_and_keeps_its_margins() {
    let paper = Paper {
        width: 600.0,
        height: 800.0,
        margins: Margins {
            left: 10.0,
            ..Margins::all(50.0)
        },
    };
    assert_eq!(paper.room(), 540.0);
    let turned = paper.turned();
    assert_eq!((turned.width, turned.height), (800.0, 600.0));
    assert_eq!(turned.margins, paper.margins);
    let usual = Paper::usual(36.0);
    assert!([LETTER, A4].contains(&(usual.width, usual.height)));
}
