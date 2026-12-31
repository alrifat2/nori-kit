use nori_platform_macos::pdf::PdfFile;

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[("agreement.pdf", "a.pdf"), ("locked.pdf", "b.pdf")])
}

fn tool(pages: &[(usize, u8)], pulls_out: bool) -> ArrangePages {
    ArrangePages {
        pages: pages
            .iter()
            .map(|(page, turns)| PlacedPage {
                page: *page,
                turns: *turns,
            })
            .collect(),
        pulls_out,
    }
}

#[test]
fn pages_are_saved_in_their_new_order() {
    let folder = folder();
    for (pulls_out, name) in [(false, "a edited.pdf"), (true, "a pages.pdf")] {
        let tool = tool(&[(3, 0), (0, 2)], pulls_out);
        let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
        assert_eq!(plan.summary, "2 pages");
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        assert_eq!(outcome.outputs, [folder.path(name)]);
        let saved = PdfFile::open(&outcome.outputs[0]).unwrap();
        assert_eq!(saved.page_count(), 2);
        assert!(saved.text(0).unwrap().starts_with("Last page"));
    }
    let original = PdfFile::open(&folder.path("a.pdf")).unwrap();
    assert_eq!(original.page_count(), 4);
}

#[test]
fn missing_pages_and_several_files_are_refused() {
    let folder = folder();
    let one = folder.paths(&["a.pdf"]);
    assert!(tool(&[], false).plan(&one).is_err());
    assert!(tool(&[(4, 0)], false).plan(&one).is_err());
    let two = folder.paths(&["a.pdf", "a.pdf"]);
    assert!(tool(&[(0, 0)], false).plan(&two).is_err());
    let cancel = CancelToken::default();
    cancel.cancel();
    let tool = tool(&[(0, 0)], false);
    let plan = tool.plan(&one).unwrap();
    assert!(tool.run(&plan, &|_| {}, &cancel).is_err());
    assert_eq!(folder.names().len(), 2);
}

#[test]
fn the_source_lists_every_page_size() {
    let folder = folder();
    let source = load_pages_source(&folder.paths(&["a.pdf"])).unwrap();
    let portrait = (612.0, 792.0);
    assert_eq!(source.pages, [portrait, portrait, (680.0, 400.0), portrait]);
    assert!(load_pages_source(&folder.paths(&["b.pdf"])).is_err());
}
