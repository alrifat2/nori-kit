use std::path::Path;

use super::*;

fn open(name: &str) -> PdfFile {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    PdfFile::open(&fixtures.join(name)).unwrap()
}

#[test]
fn a_scan_gains_text_where_the_words_are() {
    let file = open("scan.pdf");
    assert!(!file.has_text(0).unwrap());
    let before = file.preview(0, file.page_pixels(0).unwrap()).unwrap();
    assert!(file.make_searchable(0).unwrap());
    let text = file.text(0).unwrap();
    assert!(text.contains("Scanned letter number seven"), "{text:?}");
    assert!(text.contains("Nothing here is real text"), "{text:?}");
    assert_eq!(file.page_count(), 1);
    assert_eq!(file.page_points(0).unwrap(), (612.0, 792.0));
    let after = file.preview(0, file.page_pixels(0).unwrap()).unwrap();
    let changed = before
        .iter()
        .zip(&after)
        .filter(|(a, b)| a.abs_diff(**b) > 40);
    assert!(changed.count() < before.len() / 1000);
}

#[test]
fn bookmarks_still_find_a_replaced_page() {
    let file = open("agreement.pdf");
    assert!(file.make_searchable(3).unwrap());
    assert_eq!(file.bookmarks().unwrap()[3], ("End".to_owned(), 3));
    assert_eq!(file.links().unwrap(), [(0, 3)]);
}
