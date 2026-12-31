use super::*;
use crate::test_folder::TestFolder;

#[test]
fn images_have_one_page_and_pdfs_have_all_of_theirs() {
    let folder = TestFolder::with(&[("ball.png", "a.png"), ("agreement.pdf", "b.pdf")]);
    let image = load_privacy_source(&folder.paths(&["a.png"])).unwrap();
    assert_eq!(image.pages, [image.page(0).unwrap().size()]);
    assert_eq!(image.tool(vec![Vec::new()]).id(), "protect-image");

    let pdf = load_privacy_source(&folder.paths(&["b.pdf"])).unwrap();
    assert_eq!(pdf.pages.len(), 4);
    for page in 0..4 {
        assert_eq!(pdf.pages[page], pdf.page(page).unwrap().size());
    }
    assert!(pdf.page(4).is_err());
    assert_eq!(pdf.tool(vec![Vec::new(); 4]).id(), "protect-pdf");
}

#[test]
fn unusable_files_are_refused() {
    let folder = TestFolder::with(&[("locked.pdf", "a.pdf"), ("ball.png", "b.pdf")]);
    let refusal = |names: &[&str]| {
        let source = load_privacy_source(&folder.paths(names));
        source.err().unwrap().to_string()
    };
    assert_eq!(refusal(&["a.pdf"]), "Remove its password first");
    assert_eq!(refusal(&["b.pdf"]), "PDFs only");
    assert_eq!(refusal(&["a.pdf", "b.pdf"]), "One file only");
    assert_eq!(refusal(&[]), "no files to work on");
}
