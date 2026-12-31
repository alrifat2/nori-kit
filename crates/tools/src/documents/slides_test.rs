use std::fs;

use super::*;
use crate::test_folder::TestFolder;

#[test]
fn slides_go_in_a_new_folder() {
    let folder = TestFolder::with(&[("deck.pptx", "a.pptx"), ("report.docx", "b.docx")]);
    fs::create_dir(folder.path("a PNG Slides")).unwrap();
    let plan = SlidesToPngs.plan(&folder.paths(&["a.pptx"])).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].output, folder.path("a PNG Slides 2"));
    assert!(SlidesToPngs.plan(&folder.paths(&["b.docx"])).is_err());
    assert!(SlidesToPngs.plan(&[]).is_err());
}
