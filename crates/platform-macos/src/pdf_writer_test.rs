use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn written(write: impl FnOnce(&PdfWriter)) -> (PdfFile, Vec<u8>) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("nori-writer-{}-{id}.pdf", std::process::id()));
    let writer = PdfWriter::create(&path).unwrap();
    write(&writer);
    writer.finish();
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    (PdfFile::from_data(&bytes).unwrap(), bytes)
}

#[test]
fn photos_become_pages_of_their_own_shape() {
    let (file, _) = written(|writer| {
        for name in ["ball.png", "ball-turned.jpg", "transparent.png"] {
            writer.photo(&fixture(name)).unwrap();
        }
    });
    assert_eq!(file.page_count(), 3);
    for (index, name) in ["ball.png", "ball-turned.jpg"].iter().enumerate() {
        let shown = crate::image::shown_size(&fixture(name)).unwrap();
        let (width, height) = file.page_points(index).unwrap();
        assert!((width.max(height) - LONGEST_PHOTO_PAGE).abs() < 0.1);
        let ratio = f64::from(shown.width) / f64::from(shown.height);
        assert!((width / height - ratio).abs() < 0.01, "{name}");
    }
}

#[test]
fn redrawn_pages_keep_their_text_but_not_the_document_details() {
    let source = PdfFile::open(&fixture("agreement.pdf")).unwrap();
    let (file, bytes) = written(|writer| {
        for index in 0..source.page_count() {
            writer.page(&source, index).unwrap();
        }
    });
    for index in 0..4 {
        assert_eq!(file.text(index).unwrap(), source.text(index).unwrap());
        assert_eq!(
            file.page_points(index).unwrap(),
            source.page_points(index).unwrap()
        );
    }
    assert!(file.bookmarks().unwrap().is_empty());
    let holds = |text: &str| {
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    };
    assert!(!holds("Sam Sample") && !holds("/Title") && !holds("/Author"));
}

#[test]
fn covered_pages_hold_no_text() {
    let source = PdfFile::open(&fixture("agreement.pdf")).unwrap();
    let image = CleanImage::page(&source, 1).unwrap();
    let areas = image.private_areas().unwrap();
    assert!(areas.len() >= 2, "{areas:?}");
    let points = source.page_points(1).unwrap();
    let (file, _) = written(|writer| writer.covered_page(&image, &areas, points).unwrap());
    assert_eq!(file.page_points(0).unwrap(), points);
    assert!(!file.has_text(0).unwrap());
    file.make_searchable(0).unwrap();
    let text = file.text(0).unwrap();
    assert!(text.contains("This line stays readable"), "{text:?}");
    for hidden in ["sam.sample", "010-0199"] {
        assert!(!text.contains(hidden), "{text:?}");
    }
}
