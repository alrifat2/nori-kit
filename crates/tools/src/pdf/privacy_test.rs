use std::fs;

use nori_core::crop::PixelRect;

use super::*;
use crate::{images::combine::CombineImages, test_folder::TestFolder};

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("agreement.pdf", "a.pdf"),
        ("scan.pdf", "b.pdf"),
        ("geotagged.pdf", "c.pdf"),
    ])
}

fn run(tool: &ProtectPdf, inputs: &[PathBuf]) -> Outcome {
    let plan = tool.plan(inputs).unwrap();
    tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap()
}

fn holds(path: &Path, text: &str) -> bool {
    let mut document = lopdf::Document::load(path).unwrap();
    document.decompress();
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

#[test]
fn private_text_is_gone_and_other_pages_keep_theirs() {
    let folder = folder();
    let outcome = run(&ProtectPdf::default(), &folder.paths(&["a.pdf"]));
    assert_eq!(outcome.note.as_deref(), Some("Hidden, double-check it"));
    assert_eq!(outcome.outputs, [folder.path("a private.pdf")]);
    let saved = PdfFile::open(&outcome.outputs[0]).unwrap();
    assert_eq!(saved.page_count(), 4);
    assert!(!saved.has_text(1).unwrap());
    assert!(saved.text(0).unwrap().contains("nothing to hide"));
    assert!(holds(&folder.path("a.pdf"), "sam.sample@example.com"));
    for detail in ["sam.sample", "010-0199", "Sam Sample", "/Metadata"] {
        assert!(!holds(&outcome.outputs[0], detail), "{detail}");
    }
}

#[test]
fn chosen_areas_are_the_only_ones_hidden() {
    let folder = folder();
    let area = PrivateArea::Details(PixelRect {
        x: 200,
        y: 150,
        width: 800,
        height: 200,
    });
    let tool = ProtectPdf {
        chosen: Some(vec![vec![area], vec![], vec![], vec![]]),
    };
    let outcome = run(&tool, &folder.paths(&["a.pdf"]));
    let saved = PdfFile::open(&outcome.outputs[0]).unwrap();
    assert!(!saved.has_text(0).unwrap());
    assert!(saved.text(1).unwrap().contains("sam.sample"));
    let size = saved.page_pixels(0).unwrap();
    let pixels = saved.preview(0, size).unwrap();
    let middle = (250 * size.width as usize + 600) * 4;
    assert!(pixels[middle] < 10);
    assert!(tool.plan(&folder.paths(&["b.pdf"])).is_err());
    assert!(tool.plan(&folder.paths(&["a.pdf", "b.pdf"])).is_err());
}

#[test]
fn locations_inside_photos_are_removed() {
    let folder = folder();
    let original = fs::read(folder.path("c.pdf")).unwrap();
    assert!(original.windows(4).any(|part| part == b"Exif"));
    let outcome = run(&ProtectPdf::default(), &folder.paths(&["c.pdf", "b.pdf"]));
    assert_eq!(outcome.note.as_deref(), Some("Only metadata removed"));
    assert_eq!(outcome.outputs.len(), 2);
    let clean = fs::read(&outcome.outputs[0]).unwrap();
    assert!(!clean.windows(4).any(|part| part == b"Exif"));
}

#[test]
fn faces_and_scans_are_covered_too_and_cancelling_leaves_nothing() {
    let folder = TestFolder::with(&[("private-details.png", "a.png"), ("ball.png", "b.png")]);
    let token = CancelToken::default();
    let plan = CombineImages
        .plan(&folder.paths(&["b.png", "a.png"]))
        .unwrap();
    let scan = CombineImages.run(&plan, &|_| {}, &token).unwrap();
    let outcome = run(&ProtectPdf::default(), &scan.outputs);
    assert_eq!(outcome.note.as_deref(), Some("Hidden, double-check it"));
    let tool = ProtectPdf::default();
    let plan = tool.plan(&scan.outputs).unwrap();
    let stop = |_: f32| token.cancel();
    assert!(matches!(
        tool.run(&plan, &stop, &token),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names().len(), 4);
}

#[test]
fn text_outside_the_visible_part_of_a_page_is_removed() {
    for key in ["CropBox", "MediaBox"] {
        let folder = folder();
        let input = folder.path("a.pdf");
        let mut document = lopdf::Document::load(&input).unwrap();
        let page = document.page_iter().nth(1).unwrap();
        let visible = vec![0.into(), 0.into(), 612.into(), 300.into()];
        document
            .get_object_mut(page)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(key, visible);
        document.save(&input).unwrap();
        assert!(holds(&input, "sam.sample@example.com"));
        let tool = ProtectPdf {
            chosen: Some(vec![Vec::new(); 4]),
        };
        let outcome = run(&tool, &[input]);
        assert!(!holds(&outcome.outputs[0], "sam.sample"), "{key}");
        let saved = PdfFile::open(&outcome.outputs[0]).unwrap();
        assert_eq!(saved.page_points(1).unwrap(), (612.0, 300.0));
        assert!(saved.has_text(0).unwrap());
    }
}
