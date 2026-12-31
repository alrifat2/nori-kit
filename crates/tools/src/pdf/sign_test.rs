use nori_core::{crop::PixelSize, signature::Drawing};
use nori_platform_macos::handwriting::{handwritten, printed};

use super::*;
use crate::test_folder::TestFolder;

fn signature() -> Signature {
    let mut drawing = Drawing::default();
    drawing.start((0.0, 0.0));
    drawing.extend((100.0, 100.0));
    drawing.signature(4.0).unwrap()
}

fn darkest(file: &PdfFile, page: usize, x: f32, y: f32) -> u8 {
    let size = PixelSize {
        width: 400,
        height: 400,
    };
    let pixels = file.preview(page, size).unwrap();
    let side = |share: f32| (share * 400.0) as usize;
    let rows = side(y)..side(y) + 12;
    rows.flat_map(|row| (side(x)..side(x) + 12).map(move |column| (row * 400 + column) * 4))
        .map(|index| pixels[index])
        .min()
        .unwrap()
}

#[test]
fn the_signature_lands_where_it_was_placed_even_on_turned_pages() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let input = folder.paths(&["a.pdf"]);
    for page in [0, 2] {
        let original = PdfFile::open(&input[0]).unwrap();
        let (width, height) = original.page_points(page).unwrap();
        let share = CropFrame {
            x: 0.5,
            y: 0.5,
            width: 0.2,
            height: (0.2 * width / height) as f32,
        };
        let tool = SignPdf {
            places: vec![SignedPlace {
                page,
                share,
                ink: signature(),
            }],
        };
        let plan = tool.plan(&input).unwrap();
        assert_eq!(plan.summary, format!("Page {}", page + 1));
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        let signed = PdfFile::open(&outcome.outputs[0]).unwrap();
        let at = |file: &PdfFile, x: f32, y: f32| {
            let (x, y) = (share.x + share.width * x, share.y + share.height * y);
            darkest(file, page, x, y)
        };
        assert_eq!(at(&original, 0.1, 0.1), 255);
        for along in [0.1, 0.8] {
            assert!(at(&signed, along, along) < 100, "page {page} at {along}");
        }
        assert_eq!(at(&signed, 0.75, 0.1), 255);
        assert_eq!(at(&signed, 0.1, 0.75), 255);
        assert_eq!(signed.text(page).unwrap(), original.text(page).unwrap());
        assert_eq!(signed.links().unwrap(), original.links().unwrap());
        assert_eq!(signed.bookmarks().unwrap().len(), 4);
    }
    assert_eq!(folder.names(), ["a signed 2.pdf", "a signed.pdf", "a.pdf"]);
}

#[test]
fn missing_pages_locked_files_and_cancelled_runs_save_nothing() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf"), ("locked.pdf", "b.pdf")]);
    let tool = |page| SignPdf {
        places: vec![SignedPlace {
            page,
            ink: signature(),
            share: CropFrame {
                x: 0.1,
                y: 0.1,
                width: 0.2,
                height: 0.2,
            },
        }],
    };
    let unsigned = SignPdf { places: Vec::new() };
    assert!(unsigned.plan(&folder.paths(&["a.pdf"])).is_err());
    assert!(tool(4).plan(&folder.paths(&["a.pdf"])).is_err());
    assert!(tool(0).plan(&folder.paths(&["b.pdf"])).is_err());
    assert!(tool(0).plan(&folder.paths(&["a.pdf", "a.pdf"])).is_err());
    let plan = tool(0).plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(tool(0).run(&plan, &stop, &cancel).is_err());
    assert_eq!(folder.names().len(), 2);
}

#[test]
fn a_written_name_signs_every_chosen_page() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let written = handwritten("Ada Lovelace");
    let signature = written[0].clone();
    let shape = signature.width / signature.height;
    let original = PdfFile::open(&folder.path("a.pdf")).unwrap();
    let place = |page| {
        let (width, height) = original.page_points(page).unwrap();
        let share = CropFrame {
            x: 0.3,
            y: 0.6,
            width: 0.4,
            height: 0.4 * (width / height) as f32 / shape,
        };
        SignedPlace {
            page,
            share,
            ink: signature.clone(),
        }
    };
    let tool = SignPdf {
        places: vec![place(0), place(2), place(3)],
    };
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    assert_eq!(plan.summary, "3 places");
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let signed = PdfFile::open(&outcome.outputs[0]).unwrap();
    let ink = |page: usize| {
        let size = PixelSize {
            width: 400,
            height: 400,
        };
        let [before, after] = [&original, &signed].map(|file| file.preview(page, size).unwrap());
        let share = place(page).share;
        let within = |start: f32, length: f32, at: usize| {
            (start * 400.0 - 2.0..=(start + length) * 400.0 + 2.0).contains(&(at as f32))
        };
        let changed = (0..400 * 400).filter(|at| before[at * 4] != after[at * 4]);
        let places: Vec<_> = changed.map(|at| (at % 400, at / 400)).collect();
        let is_inside = places
            .iter()
            .all(|(x, y)| within(share.x, share.width, *x) && within(share.y, share.height, *y));
        assert!(is_inside, "page {page}");
        places.len()
    };
    assert_eq!(ink(1), 0);
    for page in [0, 2, 3] {
        assert!(ink(page) > 300, "page {page}");
        assert_eq!(signed.text(page).unwrap(), original.text(page).unwrap());
    }
}

#[test]
fn one_page_takes_several_signatures_and_a_date() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let original = PdfFile::open(&folder.path("a.pdf")).unwrap();
    let place = |x: f32, y: f32, ink: Signature| SignedPlace {
        page: 0,
        share: CropFrame {
            x,
            y,
            width: 0.2,
            height: 0.1,
        },
        ink,
    };
    let tool = SignPdf {
        places: vec![
            place(0.1, 0.5, signature()),
            place(0.6, 0.5, signature()),
            place(0.1, 0.8, printed("12/31/2026").unwrap()),
        ],
    };
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let signed = PdfFile::open(&outcome.outputs[0]).unwrap();
    for (x, y) in [(0.12, 0.51), (0.62, 0.51), (0.11, 0.8)] {
        assert_eq!(darkest(&original, 0, x, y), 255);
        assert!(darkest(&signed, 0, x, y) < 100, "nothing at {x}, {y}");
    }
    assert_eq!(darkest(&signed, 0, 0.4, 0.51), 255);
}
