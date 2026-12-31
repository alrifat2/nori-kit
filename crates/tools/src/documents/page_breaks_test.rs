use super::*;
use crate::test_folder::TestFolder;

const MARK: char = '\u{e5c0}';

#[test]
fn every_kind_of_page_break_is_marked_where_the_new_page_starts() {
    let run = format!("<w:r><w:t>{MARK}</w:t></w:r>");
    let section = |kind: &str| format!(r#"<w:sectPr><w:type w:val="{kind}"/></w:sectPr>"#);
    let paragraph = |settings: &str, text: &str| {
        format!("<w:p><w:pPr>{settings}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    };
    let typed = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let before = "<w:pageBreakBefore/>";
    let document = [
        typed.to_owned(),
        paragraph(before, "a"),
        paragraph(r#"<w:pageBreakBefore w:val="0"/>"#, "b"),
        paragraph(&section("nextPage"), "c"),
        paragraph(&section("continuous"), "d"),
        section("nextPage"),
    ]
    .concat();
    let marked = with_marks(&document, MARK);
    assert_eq!(marked.matches(MARK).count(), 3);
    assert!(marked.starts_with(&format!("<w:p><w:r><w:t>{MARK}</w:t></w:r></w:p>")));
    assert!(marked.contains(&format!("{before}</w:pPr>{run}<w:r><w:t>a")));
    assert!(marked.contains("<w:r><w:t>c</w:t></w:r></w:p>"));
    assert!(marked.contains(&format!("<w:r><w:t>d</w:t></w:r>{run}</w:p>")));
    let plain = marked.replace(&run, "");
    assert_eq!(plain.matches("<w:p>").count(), 5);
}

#[test]
fn a_marked_copy_knows_its_paper_and_leaves_the_original() {
    let folder = TestFolder::with(&[("report.docx", "a.docx")]);
    let before = std::fs::read(folder.path("a.docx")).unwrap();
    let copy = copy_with_marks(&folder.path("a.docx"), &folder.path("b.docx")).unwrap();
    let paper = copy.paper.unwrap();
    assert_eq!((paper.width, paper.height), (595.3, 841.9));
    assert_eq!((paper.margins.left, paper.margins.top), (50.0, 72.0));
    assert_eq!(std::fs::read(folder.path("a.docx")).unwrap(), before);
    assert!(copy_with_marks(&folder.path("missing.docx"), &folder.path("c.docx")).is_err());
}

#[test]
fn marks_become_breaks_in_the_page() {
    let page = format!("a{MARK}b&#58816;c");
    assert_eq!(marks_to_breaks(&page, MARK), format!("a{BREAK}b{BREAK}c"));
}
