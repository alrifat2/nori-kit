use std::fs;

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("agreement.pdf", "a.pdf"),
        ("scan.pdf", "b.pdf"),
        ("locked.pdf", "c.pdf"),
        ("restricted.pdf", "d.pdf"),
    ])
}

fn tool(task: PasswordTask, password: &str) -> ChangePassword {
    ChangePassword {
        task,
        password: password.into(),
    }
}

fn run(tool: &ChangePassword, inputs: &[PathBuf]) -> Vec<PathBuf> {
    let plan = tool.plan(inputs).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    outcome.outputs
}

#[test]
fn the_task_depends_on_the_files() {
    let folder = folder();
    let task = |names: &[&str]| password_task(&folder.paths(names));
    assert_eq!(task(&["a.pdf", "b.pdf"]).unwrap(), PasswordTask::Add);
    assert_eq!(task(&["c.pdf", "d.pdf"]).unwrap(), PasswordTask::Remove);
    assert!(task(&["a.pdf", "c.pdf"]).is_err());
    assert!(matches!(task(&[]), Err(ToolError::NoInputs)));
}

#[test]
fn a_password_locks_with_strong_encryption_and_unlocks_again() {
    let folder = folder();
    let word = "correct horse 7!";
    let locked = run(
        &tool(PasswordTask::Add, word),
        &folder.paths(&["a.pdf", "b.pdf"]),
    );
    assert_eq!(locked, folder.paths(&["a locked.pdf", "b locked.pdf"]));
    let bytes = fs::read(&locked[0]).unwrap();
    let holds = |text: &str| {
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    };
    assert!(holds("AESV3") && !holds("Sam Sample") && !holds("sam.sample"));
    assert!(!open(&locked[0]).unwrap().accepts_password("correct horse"));

    let unlocked = run(&tool(PasswordTask::Remove, word), &locked);
    let file = open(&unlocked[0]).unwrap();
    let original = open(&folder.path("a.pdf")).unwrap();
    assert!(!file.has_password());
    assert_eq!(file.text(1).unwrap(), original.text(1).unwrap());
    assert_eq!(file.bookmarks().unwrap(), original.bookmarks().unwrap());
    assert_eq!(file.links().unwrap(), original.links().unwrap());
}

#[test]
fn removing_needs_the_right_password() {
    let folder = folder();
    let refusal = |name: &str, password: &str| {
        let plan = tool(PasswordTask::Remove, password).plan(&folder.paths(&[name]));
        plan.err().unwrap().to_string()
    };
    assert_eq!(refusal("c.pdf", "guess"), "Wrong password");
    assert_eq!(refusal("d.pdf", "guess"), "Wrong password");
    assert_eq!(refusal("c.pdf", ""), "Type a password");
    for (name, password) in [
        ("c.pdf", "open-word"),
        ("c.pdf", "owner-word"),
        ("d.pdf", "owner-word"),
    ] {
        let unlocked = run(
            &tool(PasswordTask::Remove, password),
            &folder.paths(&[name]),
        );
        assert!(!open(&unlocked[0]).unwrap().has_password(), "{name}");
    }
}

#[test]
fn passwords_preview_cannot_open_are_refused_for_locking_only() {
    let folder = folder();
    let plan = tool(PasswordTask::Add, "naïve").plan(&folder.paths(&["a.pdf"]));
    assert_eq!(
        plan.err().unwrap().to_string(),
        "Use plain A–Z, 0–9 or symbols"
    );
    let accented = TestFolder::with(&[("locked-accent.pdf", "e.pdf")]);
    let unlocked = run(
        &tool(PasswordTask::Remove, "naïve"),
        &accented.paths(&["e.pdf"]),
    );
    assert!(!open(&unlocked[0]).unwrap().has_password());
}

#[test]
fn cancelling_leaves_nothing_behind() {
    let folder = folder();
    let tool = tool(PasswordTask::Add, "word");
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(tool.run(&plan, &stop, &cancel).is_err());
    assert_eq!(folder.names().len(), 4);
}
