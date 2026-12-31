use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_core::crop::CropFrame;

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn agreement() -> PdfFile {
    PdfFile::open(&fixture("agreement.pdf")).unwrap()
}

fn saved(file: &PdfFile) -> PdfFile {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("nori-pdf-{}-{id}.pdf", std::process::id()));
    file.save(&path).unwrap();
    let reopened = PdfFile::from_data(&fs::read(&path).unwrap()).unwrap();
    fs::remove_file(path).unwrap();
    reopened
}

fn headings(file: &PdfFile) -> Vec<String> {
    (0..file.page_count())
        .map(|index| file.text(index).unwrap().lines().next().unwrap().to_owned())
        .collect()
}

fn placed(page: usize, turns: u8) -> PlacedPage {
    PlacedPage { page, turns }
}

const HEADINGS: [&str; 4] = [
    "Sample agreement",
    "Contact details",
    "Turned and trimmed page",
    "Last page",
];

#[test]
fn only_pdfs_open_and_pages_know_their_shown_size() {
    assert!(PdfFile::open(&fixture("ball.png")).is_err());
    assert!(PdfFile::open(&fixture("missing.pdf")).is_err());
    let file = agreement();
    assert!(!file.has_password());
    assert_eq!(headings(&file), HEADINGS);
    assert_eq!(file.page_points(0).unwrap(), (612.0, 792.0));
    assert_eq!(file.page_points(2).unwrap(), (680.0, 400.0));
    let pixels = file.page_pixels(0).unwrap();
    assert_eq!((pixels.width, pixels.height), (1700, 2200));
    assert!(file.page_points(4).is_err());
}

#[test]
fn arranging_keeps_bookmarks_and_links_to_the_pages_that_stay() {
    let file = agreement();
    file.arrange(&[placed(3, 1), placed(0, 0), placed(2, 1)])
        .unwrap();
    let file = saved(&file);
    assert_eq!(
        headings(&file),
        ["Last page", "Sample agreement", HEADINGS[2]]
    );
    assert_eq!(file.page_points(0).unwrap(), (792.0, 612.0));
    assert_eq!(file.page_points(2).unwrap(), (400.0, 680.0));
    let bookmarks = file.bookmarks().unwrap();
    let expected = [("Start", 1), ("Turned", 2), ("End", 0)];
    assert_eq!(
        bookmarks,
        expected.map(|(label, page)| (label.to_owned(), page))
    );
    assert_eq!(file.links().unwrap(), [(1, 0)]);
}

#[test]
fn links_to_deleted_pages_are_removed() {
    let file = agreement();
    file.arrange(&[placed(0, 0), placed(1, 0)]).unwrap();
    let file = saved(&file);
    assert_eq!(file.links().unwrap(), []);
    assert_eq!(file.bookmarks().unwrap().len(), 2);
}

#[test]
fn impossible_arrangements_are_refused() {
    for wanted in [vec![], vec![placed(4, 0)], vec![placed(1, 0), placed(1, 0)]] {
        assert!(agreement().arrange(&wanted).is_err(), "{wanted:?}");
    }
}

#[test]
fn appending_moves_bookmarks_and_links_along() {
    let file = agreement();
    file.append(&PdfFile::open(&fixture("scan.pdf")).unwrap())
        .unwrap();
    file.append(&agreement()).unwrap();
    let file = saved(&file);
    assert_eq!(file.page_count(), 9);
    assert_eq!(file.links().unwrap(), [(0, 3), (5, 8)]);
    let pages: Vec<_> = file
        .bookmarks()
        .unwrap()
        .into_iter()
        .map(|(_, page)| page)
        .collect();
    assert_eq!(pages, [0, 1, 2, 3, 5, 6, 7, 8]);
}

#[test]
fn a_single_page_stands_alone() {
    let file = saved(&agreement().single_page(placed(0, 1)).unwrap());
    assert_eq!(headings(&file), ["Sample agreement"]);
    assert_eq!(file.page_points(0).unwrap(), (792.0, 612.0));
    assert_eq!(file.links().unwrap(), []);
}

fn darkest(file: &PdfFile, index: usize, area: CropFrame) -> u8 {
    let size = PixelSize {
        width: 400,
        height: 400,
    };
    let pixels = file.preview(index, size).unwrap();
    let side = |share: f32| (share * 400.0) as usize;
    let rows = side(area.y)..side(area.y + area.height);
    rows.flat_map(|y| (side(area.x)..side(area.x + area.width)).map(move |x| (x, y)))
        .map(|(x, y)| pixels[(y * 400 + x) * 4])
        .min()
        .unwrap()
}

#[test]
fn turned_and_trimmed_pages_are_drawn_whole() {
    let file = agreement();
    let everything = |x: f32, y: f32, width: f32, height: f32| CropFrame {
        x,
        y,
        width,
        height,
    };
    assert!(darkest(&file, 2, everything(0.86, 0.05, 0.06, 0.5)) < 100);
    assert_eq!(darkest(&file, 2, everything(0.0, 0.0, 0.8, 1.0)), 255);
}

#[test]
fn only_the_trimmed_page_is_reported_as_trimmed() {
    let file = agreement();
    let trimmed: Vec<_> = (0..4).map(|page| file.is_trimmed(page).unwrap()).collect();
    assert_eq!(trimmed, [false, false, true, false]);
}
