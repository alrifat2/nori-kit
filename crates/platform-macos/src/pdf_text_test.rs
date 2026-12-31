use std::path::Path;

use super::*;

fn fixture(name: &str) -> PdfFile {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    PdfFile::open(&folder.join(name)).unwrap()
}

fn text(line: &TextLine) -> String {
    line.words.iter().map(|word| word.text.as_str()).collect()
}

#[test]
fn lines_have_their_words_places_and_look() {
    let lines = fixture("agreement.pdf").lines(1).unwrap();
    let found: Vec<_> = lines.iter().map(text).collect();
    assert_eq!(found[0].trim(), "Contact details");
    assert_eq!(found[1].trim(), "Email: sam.sample@example.com");
    let title = &lines[0];
    assert_eq!(title.words[0].style.font, "Helvetica");
    assert!((title.words[0].style.size - 24.0).abs() < 0.1);
    assert!((title.frame.x - 90.0).abs() < 3.0 && title.frame.y < 100.0);
    for line in &lines {
        for pair in line.words.windows(2) {
            assert!(pair[0].left < pair[0].right && pair[0].right < pair[1].left);
            assert!(!pair[1].is_apart);
        }
    }
}

#[test]
fn text_on_a_turned_page_is_placed_as_it_is_seen() {
    let file = fixture("agreement.pdf");
    let (width, height) = file.page_points(2).unwrap();
    let lines = file.lines(2).unwrap();
    assert!(!lines.is_empty());
    for line in lines {
        assert!(line.frame.x >= 0.0 && line.frame.x + line.frame.width <= width as f32);
        assert!(line.frame.y >= 0.0 && line.frame.y + line.frame.height <= height as f32);
    }
}

#[test]
fn a_scan_has_no_text_until_it_is_read() {
    let file = fixture("scan.pdf");
    assert!(file.lines(0).unwrap().is_empty());
    let read = file.read_lines(0).unwrap();
    assert!(!read.is_empty());
    assert!(read[0].words[0].style.size >= 6.0);
}

#[test]
fn a_picture_is_cut_from_the_page() {
    let frame = CropFrame {
        x: 72.0,
        y: 72.0,
        width: 144.0,
        height: 72.0,
    };
    let file = fixture("agreement.pdf");
    let pictures = file.pictures(0, &[frame, frame]).unwrap();
    assert_eq!(pictures.len(), 2);
    assert_eq!(pictures[0][..2], [0xff, 0xd8]);
    assert!(file.pictures(0, &[]).unwrap().is_empty());
    let outside = CropFrame { x: 9000.0, ..frame };
    assert!(file.pictures(0, &[outside]).is_err());
}
