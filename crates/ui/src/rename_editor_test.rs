use std::{
    cell::Cell,
    fs,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{TestAppContext, VisualTestContext};
use nori_tools::files::rename::load_rename_source;

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("nori-{name}-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        for name in ["b.txt", "a.PNG", "taken.txt"] {
            fs::write(folder.join(name), name).unwrap();
        }
        Self(folder)
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open<'a>(
    folder: &Folder,
    names: &[&str],
    cx: &'a mut TestAppContext,
) -> (
    Entity<RenameEditor>,
    Rc<Cell<bool>>,
    &'a mut VisualTestContext,
) {
    cx.executor().allow_parking();
    let paths: Vec<_> = names.iter().map(|name| folder.0.join(name)).collect();
    let items = load_rename_source(&paths).unwrap();
    let size = rename_window(items.len());
    let (editor, cx) = cx.add_window_view(|window, cx| RenameEditor::new(items, false, window, cx));
    cx.simulate_resize(size);
    let closed = Rc::new(Cell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
            .detach();
    });
    (editor, closed, cx)
}

fn status(editor: &Entity<RenameEditor>, cx: &VisualTestContext) -> String {
    editor.read_with(cx, |editor, _| editor.status().to_string())
}

fn save(editor: &Entity<RenameEditor>, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    let started = Instant::now();
    while editor.read_with(cx, |editor, _| matches!(editor.stage, Stage::Saving(_))) {
        assert!(started.elapsed() < Duration::from_secs(30), "still busy");
        std::thread::sleep(Duration::from_millis(2));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn names_are_shown_while_typing_and_change_only_on_enter(cx: &mut TestAppContext) {
    let folder = Folder::new("rename-typing");
    let (editor, closed, cx) = open(&folder, &["b.txt", "a.PNG"], cx);
    assert_eq!(status(&editor, cx), "Rename 2 items");
    save(&editor, cx);
    cx.simulate_input("Trip");
    let names = editor.read_with(cx, |editor, _| editor.new_names());
    assert_eq!(names, ["Trip 1.txt", "Trip 2.PNG"]);
    assert_eq!(folder.names(), ["a.PNG", "b.txt", "taken.txt"]);
    save(&editor, cx);
    assert_eq!(status(&editor, cx), "Renamed");
    assert_eq!(folder.names(), ["Trip 1.txt", "Trip 2.PNG", "taken.txt"]);
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(closed.get());
}

#[gpui::test]
fn problems_are_explained_and_escape_changes_nothing(cx: &mut TestAppContext) {
    let folder = Folder::new("rename-problems");
    let (editor, closed, cx) = open(&folder, &["b.txt"], cx);
    assert_eq!(status(&editor, cx), "Rename b.txt");
    cx.simulate_input("a/b");
    assert_eq!(status(&editor, cx), "Leave out / and :");
    cx.simulate_keystrokes("cmd-backspace");
    assert_eq!(status(&editor, cx), "Rename b.txt");
    cx.simulate_input("taken");
    save(&editor, cx);
    assert_eq!(status(&editor, cx), "taken.txt already exists");
    cx.simulate_keystrokes("escape");
    assert!(closed.get());
    assert_eq!(folder.names(), ["a.PNG", "b.txt", "taken.txt"]);
}
