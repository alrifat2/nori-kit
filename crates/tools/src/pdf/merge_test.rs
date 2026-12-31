use std::fs;

use nori_platform_macos::pdf::PdfFile;

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("agreement.pdf", "b.pdf"),
        ("scan.pdf", "a.pdf"),
        ("ball.png", "c.png"),
        ("locked.pdf", "d.pdf"),
    ])
}

#[test]
fn pdfs_are_joined_in_the_given_order() {
    let folder = folder();
    fs::write(folder.path("b merged.pdf"), "taken").unwrap();
    let plan = MergePdfs
        .plan(&folder.paths(&["b.pdf", "a.pdf", "b.pdf"]))
        .unwrap();
    assert_eq!(plan.summary, "9 pages merged");
    assert_eq!(folder.names().len(), 5);
    let outcome = MergePdfs
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(outcome.outputs, [folder.path("b merged 2.pdf")]);
    let merged = PdfFile::open(&outcome.outputs[0]).unwrap();
    assert_eq!(merged.page_count(), 9);
    assert!(merged.text(3).unwrap().contains("Last page"));
    assert!(!merged.has_text(4).unwrap());
    assert!(merged.text(5).unwrap().contains("Sample agreement"));
    assert_eq!(merged.links().unwrap(), [(0, 3), (5, 8)]);
    assert_eq!(merged.bookmarks().unwrap().len(), 8);
}

#[test]
fn one_file_and_unusable_files_are_refused() {
    let folder = folder();
    let refusal = |names: &[&str]| {
        let plan = MergePdfs.plan(&folder.paths(names));
        plan.err().unwrap().to_string()
    };
    assert_eq!(refusal(&["a.pdf"]), "Pick 2 or more");
    assert_eq!(refusal(&["a.pdf", "c.png"]), "PDFs only");
    assert_eq!(refusal(&["a.pdf", "d.pdf"]), "Remove its password first");
    assert!(matches!(MergePdfs.plan(&[]), Err(ToolError::NoInputs)));
}

#[test]
fn cancelling_leaves_nothing_behind() {
    let folder = folder();
    let plan = MergePdfs.plan(&folder.paths(&["a.pdf", "b.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        MergePdfs.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names().len(), 4);
}
