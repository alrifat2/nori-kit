use super::*;

#[test]
fn a_name_is_written_once_in_every_style() {
    let styles = handwritten("  Ada Lovelace ");
    assert_eq!(styles.len(), FONTS.len());
    for style in &styles {
        assert_eq!(style.style, InkStyle::Filled);
        assert!(style.width > style.height && style.height > 20.0);
        assert!(style.strokes.len() >= 11);
        for curve in style.strokes.iter().flat_map(|stroke| &stroke.curves) {
            assert!((-0.1..=style.width + 0.1).contains(&curve.end.0));
            assert!((-0.1..=style.height + 0.1).contains(&curve.end.1));
        }
    }
    assert!(styles[0].width > handwritten("Ada")[0].width);
}

#[test]
fn letters_the_fonts_lack_are_still_written() {
    assert_eq!(handwritten("山田 太郎").len(), FONTS.len());
    assert_eq!(handwritten("Zoë Ångström").len(), FONTS.len());
}

#[test]
fn nothing_to_write_gives_no_signature() {
    assert!(handwritten("").is_empty());
    assert!(handwritten("   ").is_empty());
    assert!(!installed("NoSuchFontAnywhere").is_some());
}

#[test]
fn printed_text_is_plain_letters() {
    let date = printed("12/31/2026").unwrap();
    assert_eq!(date.style, InkStyle::Filled);
    assert!(date.width > date.height * 4.0);
    assert!(printed(" ").is_none());
}
