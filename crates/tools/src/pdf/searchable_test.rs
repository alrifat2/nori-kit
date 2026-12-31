use super::*;
use crate::{images::combine::CombineImages, test_folder::TestFolder};

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("scan.pdf", "a.pdf"),
        ("agreement.pdf", "b.pdf"),
        ("transparent.png", "c.png"),
    ])
}

#[test]
fn scans_gain_text_and_other_pdfs_are_skipped() {
    let folder = folder();
    let plan = MakeSearchable
        .plan(&folder.paths(&["b.pdf", "a.pdf"]))
        .unwrap();
    assert_eq!(plan.summary, "1 PDF");
    let outcome = MakeSearchable
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(outcome.outputs, [folder.path("a searchable.pdf")]);
    let saved = PdfFile::open(&outcome.outputs[0]).unwrap();
    assert!(saved.text(0).unwrap().contains("Scanned letter"));
    let again = MakeSearchable.plan(&outcome.outputs);
    assert_eq!(again.err().unwrap().to_string(), "Already searchable");
}

#[test]
fn nothing_is_saved_without_text_or_when_cancelled() {
    let folder = folder();
    let token = CancelToken::default();
    let combine = CombineImages.plan(&folder.paths(&["c.png"])).unwrap();
    let blank = CombineImages.run(&combine, &|_| {}, &token).unwrap();
    let plan = MakeSearchable.plan(&blank.outputs).unwrap();
    assert!(matches!(
        MakeSearchable.run(&plan, &|_| {}, &token),
        Err(ToolError::NoText)
    ));
    let plan = MakeSearchable.plan(&folder.paths(&["a.pdf"])).unwrap();
    let stop = |_: f32| token.cancel();
    assert!(matches!(
        MakeSearchable.run(&plan, &stop, &token),
        Err(ToolError::Cancelled)
    ));
    assert!(matches!(MakeSearchable.plan(&[]), Err(ToolError::NoInputs)));
    assert_eq!(folder.names().len(), 4);
}
