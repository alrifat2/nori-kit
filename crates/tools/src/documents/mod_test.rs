use std::fs;

use super::*;
use crate::test_folder::TestFolder;

#[test]
fn locked_damaged_and_unsupported_files_say_what_is_wrong() {
    let folder = TestFolder::with(&[("report.docx", "a.docx"), ("ball.png", "e.png")]);
    fs::write(folder.path("b.docx"), LOCKED_OFFICE).unwrap();
    fs::write(folder.path("c.docx"), "no").unwrap();
    fs::write(folder.path("d.doc"), LOCKED_OFFICE).unwrap();
    let check = |name: &str| {
        let result = check_readable(&folder.path(name), FileKind::becomes_pdf);
        result.map_err(|error| error.to_string())
    };
    assert_eq!(check("a.docx"), Ok(()));
    assert_eq!(check("b.docx"), Err("Remove its password first".into()));
    assert_eq!(check("c.docx"), Err("The file is damaged".into()));
    assert_eq!(check("d.doc"), Ok(()));
    assert!(check("e.png").unwrap_err().starts_with("unsupported"));
    assert!(check("missing.docx").is_err());
}
