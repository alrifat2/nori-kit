use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::TestAppContext;
use nori_platform_macos::trash::trash_folder;
use nori_tools::files::duplicates::find_duplicates;

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("nori-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(&name);
        fs::create_dir(&folder).unwrap();
        for copy in ["first", "second"] {
            fs::write(folder.join(format!("{name}-{copy}.txt")), &name).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        Self(folder)
    }

    fn file(&self, copy: &str) -> PathBuf {
        let name = self.0.file_name().unwrap().to_str().unwrap();
        self.0.join(format!("{name}-{copy}.txt"))
    }

    fn found(&self) -> Duplicates {
        find_duplicates(std::slice::from_ref(&self.0), &CancelToken::default()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[gpui::test]
fn copies_are_listed_and_moved_only_when_asked(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = Folder::new("copies-moved");
    let found = folder.found();
    let (editor, cx) =
        cx.add_window_view(|window, cx| DuplicatesEditor::new(found, false, window, cx));
    cx.simulate_resize(duplicates_window(1));
    let (shown, status) = editor.read_with(cx, |editor, _| {
        (editor.pairs.to_vec(), editor.status().to_string())
    });
    assert_eq!(
        shown,
        [(
            name_in_folder(&folder.file("second")),
            name_in_folder(&folder.file("first"))
        )]
    );
    assert!(status.starts_with("1 extra copy"));
    cx.simulate_keystrokes("enter");
    assert!(folder.file("second").exists());
    let second = folder.file("second");
    let trashed = trash_folder(&second)
        .unwrap()
        .join(second.file_name().unwrap());
    editor.update(cx, |editor, cx| editor.move_to_trash(cx));
    let started = Instant::now();
    while editor.read_with(cx, |editor, _| matches!(editor.stage, Stage::Saving(_))) {
        assert!(started.elapsed() < Duration::from_secs(30), "still busy");
        std::thread::sleep(Duration::from_millis(2));
        cx.run_until_parked();
    }
    assert!(trashed.exists());
    fs::remove_file(trashed).unwrap();
    assert!(folder.file("first").exists() && !second.exists());
    let status = editor.read_with(cx, |editor, _| editor.status().to_string());
    assert_eq!(status, "1 file moved to Trash");
}

#[gpui::test]
fn escape_closes_and_keeps_every_file(cx: &mut TestAppContext) {
    let folder = Folder::new("copies-kept");
    let found = folder.found();
    let (editor, cx) =
        cx.add_window_view(|window, cx| DuplicatesEditor::new(found, false, window, cx));
    let closed = Rc::new(Cell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
            .detach();
    });
    cx.simulate_keystrokes("escape");
    assert!(closed.get());
    assert!(folder.file("first").exists() && folder.file("second").exists());
}
