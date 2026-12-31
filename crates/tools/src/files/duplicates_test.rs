use std::os::unix::fs::symlink;

use super::*;
use crate::test_folder::TestFolder;

fn found(folder: &TestFolder, names: &[&str]) -> Result<Duplicates, ToolError> {
    find_duplicates(&folder.paths(names), &CancelToken::default())
}

#[test]
fn copies_are_found_anywhere_and_the_first_one_is_kept() {
    let folder = TestFolder::with(&[]);
    fs::create_dir_all(folder.path("x/y")).unwrap();
    let long = "a".repeat(COMPARED);
    let different_end = format!("{long}b");
    fs::write(folder.path("x/first.txt"), format!("{long}a")).unwrap();
    fs::write(folder.path("x/other.txt"), different_end).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    fs::write(folder.path("x/y/copy.txt"), format!("{long}a")).unwrap();
    let found = found(&folder, &["x"]).unwrap();
    assert_eq!(
        found.sets,
        [Copies {
            kept: folder.path("x/first.txt"),
            extras: vec![folder.path("x/y/copy.txt")],
            bytes: COMPARED as u64 + 1,
        }]
    );
    assert!(found.summary().starts_with("1 extra copy, "));
}

#[test]
fn links_packages_hidden_and_empty_files_are_left_alone() {
    let folder = TestFolder::with(&[]);
    fs::create_dir_all(folder.path("x/Tool.app")).unwrap();
    for name in ["x/a", "x/.hidden", "x/Tool.app/a"] {
        fs::write(folder.path(name), "same").unwrap();
    }
    fs::write(folder.path("x/empty"), "").unwrap();
    fs::write(folder.path("x/empty 2"), "").unwrap();
    symlink("a", folder.path("x/link")).unwrap();
    fs::hard_link(folder.path("x/a"), folder.path("x/hard")).unwrap();
    assert_eq!(
        found(&folder, &["x"]).unwrap_err().to_string(),
        "No duplicates"
    );
}

#[test]
fn only_files_that_are_still_copies_go_to_the_trash() {
    let folder = TestFolder::with(&[]);
    let words = format!("nori duplicate test {}", std::process::id());
    for name in ["nori-a.txt", "nori-b.txt", "nori-c.txt"] {
        fs::write(folder.path(name), &words).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let names = ["nori-a.txt", "nori-b.txt", "nori-c.txt"];
    let found = found(&folder, &names).unwrap();
    assert_eq!(found.count(), 2);
    let tool = TrashDuplicates { found };
    let plan = tool.plan(&[]).unwrap();
    assert_eq!(folder.names(), names);
    fs::write(folder.path("nori-c.txt"), "changed since").unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    for trashed in &outcome.outputs {
        fs::remove_file(trashed).unwrap();
    }
    assert_eq!(outcome.note.as_deref(), Some("1 file moved to Trash"));
    assert_eq!(folder.names(), ["nori-a.txt", "nori-c.txt"]);
}

#[test]
fn one_file_and_cancelled_searches_are_refused() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a"), "a").unwrap();
    assert!(found(&folder, &["a"]).is_err());
    assert!(found(&folder, &[]).is_err());
    let cancel = CancelToken::default();
    cancel.cancel();
    assert!(matches!(
        find_duplicates(&folder.paths(&["a", "missing"]), &cancel),
        Err(ToolError::Cancelled)
    ));
}
