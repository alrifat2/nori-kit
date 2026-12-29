use std::cell::{Cell, RefCell};

use super::*;
use crate::test_dir::TestDir;

#[derive(Default)]
struct FakeTrash {
    trashed: RefCell<Vec<PathBuf>>,
    fail_on: Cell<Option<&'static str>>,
}

impl Trash for FakeTrash {
    fn trash(&self, path: &Path) -> io::Result<()> {
        if self.fail_on.get().is_some_and(|name| path.ends_with(name)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::remove_file(path)?;
        self.trashed.borrow_mut().push(path.to_owned());
        Ok(())
    }
}

#[test]
fn undoes_the_latest_entry_first() {
    let dir = TestDir::new();
    let (a, b) = (dir.file("a", ""), dir.file("b", ""));
    let mut log = UndoLog::default();
    log.push("first", UndoToken::created(vec![a]));
    log.push("second", UndoToken::created(vec![b]));
    let trash = FakeTrash::default();

    assert_eq!(log.undo_last(&trash).unwrap().as_deref(), Some("second"));
    assert_eq!(dir.names(), ["a"]);
    assert_eq!(log.next_label(), Some("first"));
    assert_eq!(log.undo_last(&trash).unwrap().as_deref(), Some("first"));
    assert_eq!(log.undo_last(&trash).unwrap(), None);
}

#[test]
fn failed_undo_can_be_retried() {
    let dir = TestDir::new();
    let (a, b) = (dir.file("a", ""), dir.file("b", ""));
    let mut log = UndoLog::default();
    log.push("both", UndoToken::created(vec![a.clone(), b.clone()]));
    let trash = FakeTrash::default();
    trash.fail_on.set(Some("a"));

    assert!(log.undo_last(&trash).is_err());
    assert_eq!(log.next_label(), Some("both"));
    trash.fail_on.set(None);
    assert_eq!(log.undo_last(&trash).unwrap().as_deref(), Some("both"));
    assert_eq!(*trash.trashed.borrow(), [b, a]);
}

#[test]
fn files_the_user_already_removed_are_skipped() {
    let dir = TestDir::new();
    let mut log = UndoLog::default();
    log.push("gone", UndoToken::created(vec![dir.path().join("gone")]));
    let trash = FakeTrash::default();
    assert_eq!(log.undo_last(&trash).unwrap().as_deref(), Some("gone"));
    assert!(trash.trashed.borrow().is_empty());
}
