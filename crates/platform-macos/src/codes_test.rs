use super::*;
use crate::image::gray_image;

const MODULE: usize = 6;
const MARGIN: usize = 4;

fn drawn(codes: &[QrCode]) -> objc2_core_foundation::CFRetained<CGImage> {
    let widest = codes.iter().map(|code| code.side).max().unwrap_or(40);
    let cell = (widest + MARGIN * 2) * MODULE;
    let width = cell * codes.len().max(1);
    let mut shades = vec![255; width * cell];
    for (index, code) in codes.iter().enumerate() {
        for (place, _) in code.dark.iter().enumerate().filter(|(_, dark)| **dark) {
            let left = index * cell + (place % code.side + MARGIN) * MODULE;
            let top = (place / code.side + MARGIN) * MODULE;
            for row in top..top + MODULE {
                shades[row * width + left..][..MODULE].fill(0);
            }
        }
    }
    gray_image(&mut shades, width, cell).unwrap()
}

#[test]
fn made_codes_read_back_as_the_same_text() {
    for text in [
        "WIFI:T:WPA;S:Café \\; Bar;P:sunny day;;",
        "https://example.com/a?b=c",
    ] {
        let code = QrCode::new(text).unwrap();
        assert_eq!(code.dark.len(), code.side * code.side);
        assert_eq!(codes_in(&drawn(&[code])).unwrap(), [text]);
    }
}

#[test]
fn several_codes_are_all_read_and_none_is_fine() {
    let codes = ["first", "second"].map(|text| QrCode::new(text).unwrap());
    let mut found = codes_in(&drawn(&codes)).unwrap();
    found.sort();
    assert_eq!(found, ["first", "second"]);
    assert!(codes_in(&drawn(&[])).unwrap().is_empty());
}

#[test]
fn text_that_is_too_long_makes_no_code() {
    assert_eq!(QrCode::new(&"a".repeat(5_000)), None);
}
