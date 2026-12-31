use super::*;
use crate::test_folder::TestFolder;

const NOTES: &str =
    "---\ntitle: Hidden\n---\n# Title\n\n- [x] done\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

#[test]
fn markdown_becomes_a_complete_page() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a & b.md"), NOTES).unwrap();
    let plan = MarkdownToHtml.plan(&folder.paths(&["a & b.md"])).unwrap();
    MarkdownToHtml
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    let page = fs::read_to_string(folder.path("a & b.html")).unwrap();
    for part in [
        "<title>a &amp; b</title>",
        "<h1>Title</h1>",
        "<td>2</td>",
        "checked",
    ] {
        assert!(page.contains(part), "{part}");
    }
    assert!(!page.contains("Hidden") && !page.contains("<base"));
}

#[test]
fn printed_pages_find_pictures_beside_the_file() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.md"), NOTES).unwrap();
    let page = page_from_markdown(NOTES, &folder.path("a.md"));
    assert!(page.contains("<base href=\"file:///") && page.contains("nori-tools-"));
}

#[test]
fn only_markdown_is_accepted() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.txt"), NOTES).unwrap();
    assert!(MarkdownToHtml.plan(&folder.paths(&["a.txt"])).is_err());
    assert!(MarkdownToHtml.plan(&[]).is_err());
}
