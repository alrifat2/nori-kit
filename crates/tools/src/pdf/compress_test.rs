use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("scan.pdf", "a.pdf"),
        ("agreement.pdf", "b.pdf"),
        ("ball.png", "c.png"),
        ("locked.pdf", "d.pdf"),
    ])
}

#[test]
fn scans_shrink_to_the_planned_size_and_look_the_same() {
    let folder = folder();
    let original = fs::read(folder.path("a.pdf")).unwrap();
    let plan = CompressPdf.plan(&folder.paths(&["a.pdf"])).unwrap();
    assert!(
        plan.summary.starts_with("1 PDF, 83 KB → "),
        "{}",
        plan.summary
    );
    let outcome = CompressPdf
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(outcome.outputs, [folder.path("a compressed.pdf")]);
    let bytes = fs::read(&outcome.outputs[0]).unwrap();
    assert_eq!(Some(bytes.len() as u64), plan.files[0].estimated_bytes);
    assert!(bytes.len() < original.len() * 3 / 4);
    assert_eq!(fs::read(folder.path("a.pdf")).unwrap(), original);

    let size = PixelSize {
        width: 306,
        height: 396,
    };
    let look = |name: &str| {
        let file = PdfFile::open(&folder.path(name)).unwrap();
        file.preview(0, size).unwrap()
    };
    let (before, after) = (look("a.pdf"), look("a compressed.pdf"));
    let difference: u64 = before
        .iter()
        .zip(&after)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    assert!(difference / (before.len() as u64) < 3);
}

#[test]
fn small_files_are_skipped_or_reported() {
    let folder = folder();
    let shrunk = CompressPdf.plan(&folder.paths(&["a.pdf"])).unwrap();
    CompressPdf
        .run(&shrunk, &|_| {}, &CancelToken::default())
        .unwrap();
    let again = CompressPdf.plan(&folder.paths(&["a compressed.pdf"]));
    assert_eq!(again.err().unwrap().to_string(), "Already small");
    let both = CompressPdf
        .plan(&folder.paths(&["a compressed.pdf", "a.pdf"]))
        .unwrap();
    assert_eq!(both.files.len(), 1);
    assert_eq!(both.files[0].output, folder.path("a compressed 2.pdf"));
}

#[test]
fn packing_keeps_text_bookmarks_and_links() {
    let folder = folder();
    let bytes = compressed(&folder.path("b.pdf"), &CancelToken::default()).unwrap();
    let packed = PdfFile::from_data(&bytes).unwrap();
    let original = PdfFile::open(&folder.path("b.pdf")).unwrap();
    assert_eq!(packed.bookmarks().unwrap(), original.bookmarks().unwrap());
    assert_eq!(packed.links().unwrap(), original.links().unwrap());
    for page in 0..4 {
        assert_eq!(packed.text(page).unwrap(), original.text(page).unwrap());
    }
}

#[test]
fn unusable_files_are_refused_and_cancelling_leaves_nothing() {
    let folder = folder();
    assert!(matches!(CompressPdf.plan(&[]), Err(ToolError::NoInputs)));
    for name in ["c.png", "d.pdf", "missing.pdf"] {
        assert!(CompressPdf.plan(&folder.paths(&[name])).is_err(), "{name}");
    }
    let plan = CompressPdf.plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        CompressPdf.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names().len(), 4);
}
