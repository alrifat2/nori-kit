use super::*;
use crate::test_folder::TestFolder;

fn pages(folder: &TestFolder, scratch: &Scratch, name: &str) -> Vec<PrintablePage> {
    printable_pages(&folder.path(name), scratch, &CancelToken::default()).unwrap()
}

fn content(page: &PrintablePage) -> String {
    fs::read_to_string(&page.path).unwrap()
}

#[test]
fn slides_are_printed_at_their_own_size() {
    let folder = TestFolder::with(&[("deck.pptx", "a.pptx")]);
    let scratch = Scratch::new().unwrap();
    let pages = pages(&folder, &scratch, "a.pptx");
    assert_eq!(pages.len(), 1);
    assert_eq!(
        (pages[0].paper.width, pages[0].paper.height),
        (720.0, 540.0)
    );
    assert_eq!(
        content(&pages[0]).matches(r#"<div class="slide""#).count(),
        5
    );
}

#[test]
fn each_filled_sheet_is_a_page_in_order() {
    let folder = TestFolder::with(&[("book.xlsx", "a.xlsx")]);
    let scratch = Scratch::new().unwrap();
    let pages = pages(&folder, &scratch, "a.xlsx");
    assert_eq!(pages.len(), 2);
    for shown in ["Region 0", "2026-01-02 14:30:00", ">TRUE<", ">FALSE<"] {
        assert!(content(&pages[0]).contains(shown), "{shown}");
    }
    assert!(content(&pages[1]).contains("a, b"));
}

#[test]
fn wide_tables_turn_the_paper_and_shrink_to_fit() {
    let (narrow, zoom) = fitting(100.0);
    assert!(narrow.width < narrow.height && zoom == TRUE_SIZE);
    let (wide, zoom) = fitting(2000.0);
    assert!(wide.width > wide.height);
    assert!((zoom / TRUE_SIZE * 2000.0 - wide.room()).abs() < 0.01);
}

#[test]
fn text_and_tables_cannot_add_their_own_markup() {
    let folder = TestFolder::with(&[]);
    let scratch = Scratch::new().unwrap();
    fs::write(folder.path("a.txt"), "<script>x</script>\n\ttabbed").unwrap();
    fs::write(folder.path("b.csv"), "<b>head,n\n<i>x,2\n").unwrap();
    let text = content(&pages(&folder, &scratch, "a.txt")[0]);
    assert!(text.contains("&lt;script&gt;x&lt;/script&gt;\n\ttabbed"));
    let table = content(&pages(&folder, &scratch, "b.csv")[0]);
    assert!(table.contains("<th>&lt;b&gt;head</th>"));
    assert!(table.contains(r#"<td>&lt;i&gt;x</td><td class="number">2</td>"#));
}

#[test]
fn unreadable_files_fail_and_cancelling_stops() {
    let folder = TestFolder::with(&[("deck.pptx", "a.pptx")]);
    fs::write(folder.path("b.doc"), "not a document").unwrap();
    let scratch = Scratch::new().unwrap();
    let go_on = CancelToken::default();
    assert!(printable_pages(&folder.path("b.doc"), &scratch, &go_on).is_err());
    go_on.cancel();
    assert!(matches!(
        printable_pages(&folder.path("a.pptx"), &scratch, &go_on),
        Err(ToolError::Cancelled)
    ));
}
