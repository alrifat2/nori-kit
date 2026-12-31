use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
use nori_core::tool::Tool;
use nori_tools::files::{look_inside::look_inside, zip::ZipFiles};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("nori-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("trip")).unwrap();
        fs::write(folder.join("trip/a.txt"), "words").unwrap();
        Self(folder)
    }

    fn zip(&self, password: Option<&str>) -> PathBuf {
        let tool = ZipFiles {
            password: password.map(Into::into),
        };
        let plan = tool.plan(&[self.0.join("trip")]).unwrap();
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        outcome.outputs[0].clone()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Harness {
    editor: Entity<InsideEditor>,
    closed: Rc<Cell<bool>>,
    asked: Rc<RefCell<Vec<PathBuf>>>,
}

fn open<'a>(paths: &[PathBuf], cx: &'a mut TestAppContext) -> (Harness, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let inside = look_inside(paths).unwrap();
    let size = inside_window(&inside);
    let (editor, cx) =
        cx.add_window_view(|window, cx| InsideEditor::new(inside, false, window, cx));
    cx.simulate_resize(size);
    let closed = Rc::new(Cell::new(false));
    let asked = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
            .detach();
        let asked = asked.clone();
        cx.subscribe(&editor, move |_, needed: &PasswordNeeded, _| {
            asked.borrow_mut().extend_from_slice(needed.0.paths());
        })
        .detach();
    });
    let harness = Harness {
        editor,
        closed,
        asked,
    };
    (harness, cx)
}

impl Harness {
    fn status(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.status().to_string())
    }

    fn rows(&self, cx: &VisualTestContext) -> Vec<(String, usize)> {
        self.editor.read_with(cx, |editor, _| {
            let rows = editor.shown.iter().map(|index| &editor.rows[*index]);
            rows.map(|row| (row.name.to_string(), row.depth)).collect()
        })
    }
}

#[gpui::test]
fn looking_changes_nothing_until_unzip_is_asked_for(cx: &mut TestAppContext) {
    let folder = Folder::new("inside-open");
    let zip = folder.zip(None);
    let (harness, cx) = open(&[zip], cx);
    assert_eq!(harness.rows(cx), [("trip".into(), 0), ("a.txt".into(), 1)]);
    assert_eq!(harness.status(cx), "1 file, 1 KB");
    assert!(!folder.0.join("trip 2").exists());
    cx.simulate_keystrokes("enter");
    let started = Instant::now();
    while harness
        .editor
        .read_with(cx, |editor, _| matches!(editor.stage, Stage::Saving(_)))
    {
        assert!(started.elapsed() < Duration::from_secs(30), "still busy");
        std::thread::sleep(Duration::from_millis(2));
        cx.run_until_parked();
    }
    assert_eq!(harness.status(cx), "Unzipped");
    assert_eq!(fs::read(folder.0.join("trip 2/a.txt")).unwrap(), b"words");
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn a_locked_zip_is_shown_and_asks_for_its_password_to_unzip(cx: &mut TestAppContext) {
    let folder = Folder::new("inside-locked");
    let zip = folder.zip(Some("pass"));
    let (harness, cx) = open(std::slice::from_ref(&zip), cx);
    assert_eq!(harness.status(cx), "1 file, 1 KB, locked");
    assert_eq!(harness.rows(cx).len(), 2);
    cx.simulate_keystrokes("enter");
    assert_eq!(*harness.asked.borrow(), [zip]);
    assert!(!harness.closed.get());
    assert!(!folder.0.join("trip 2").exists());
}

#[gpui::test]
fn several_zips_get_titles_and_escape_closes(cx: &mut TestAppContext) {
    let folder = Folder::new("inside-several");
    let (first, second) = (folder.zip(None), folder.zip(None));
    let (harness, cx) = open(&[first, second], cx);
    let title = harness
        .editor
        .read_with(cx, |editor, _| editor.title().to_string());
    assert_eq!(title, "2 zips");
    assert_eq!(
        harness.rows(cx)[..3],
        [
            ("trip.zip".into(), 0),
            ("trip".into(), 1),
            ("a.txt".into(), 2)
        ]
    );
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
    assert!(!folder.0.join("trip 2").exists());
}

#[gpui::test]
fn a_click_closes_a_folder_and_another_opens_it(cx: &mut TestAppContext) {
    let folder = Folder::new("inside-folding");
    fs::create_dir(folder.0.join("trip/day 1")).unwrap();
    fs::write(folder.0.join("trip/day 1/b.txt"), "b").unwrap();
    let zip = folder.zip(None);
    let (harness, cx) = open(&[zip], cx);
    let row = |index: usize| {
        let y = LIST_TOP + (index as f32 + 0.5) * ROW_HEIGHT;
        point(px(PADDING + 60.0), px(y))
    };
    let all = harness.rows(cx);
    let names: Vec<_> = all.iter().map(|(name, _)| &name[..]).collect();
    assert_eq!(names, ["trip", "day 1", "b.txt", "a.txt"]);
    cx.simulate_click(row(1), Modifiers::default());
    let closed = [("trip".into(), 0), ("day 1".into(), 1), ("a.txt".into(), 1)];
    assert_eq!(harness.rows(cx), closed);
    cx.simulate_click(row(2), Modifiers::default());
    assert_eq!(harness.rows(cx), closed);
    cx.simulate_click(row(0), Modifiers::default());
    assert_eq!(harness.rows(cx), [("trip".into(), 0)]);
    cx.simulate_click(row(0), Modifiers::default());
    assert_eq!(harness.rows(cx), closed);
    cx.simulate_click(row(1), Modifiers::default());
    assert_eq!(harness.rows(cx), all);
}
