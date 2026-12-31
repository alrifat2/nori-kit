use std::fs;

use super::*;
use crate::test_folder::TestFolder;

#[test]
fn every_document_gets_a_pdf_beside_it() {
    let folder = TestFolder::with(&[
        ("report.docx", "a.docx"),
        ("deck.pptx", "b.pptx"),
        ("book.xlsx", "c.xlsx"),
    ]);
    fs::write(folder.path("a.md"), "# Hi").unwrap();
    fs::write(folder.path("c.pdf"), "taken").unwrap();
    let inputs = folder.paths(&["a.docx", "b.pptx", "c.xlsx", "a.md", "a.docx"]);
    let plan = ConvertToPdf.plan(&inputs).unwrap();
    assert_eq!(plan.summary, "4 files");
    let outputs: Vec<_> = plan.files.into_iter().map(|file| file.output).collect();
    assert_eq!(
        outputs,
        folder.paths(&["a.pdf", "b.pdf", "c 2.pdf", "a 2.pdf"])
    );
    assert_eq!(folder.names().len(), 5);
}

#[test]
fn pictures_and_pdfs_are_refused() {
    let folder = TestFolder::with(&[("ball.png", "a.png"), ("scan.pdf", "b.pdf")]);
    for name in ["a.png", "b.pdf"] {
        assert!(ConvertToPdf.plan(&folder.paths(&[name])).is_err());
    }
    assert!(matches!(ConvertToPdf.plan(&[]), Err(ToolError::NoInputs)));
}
