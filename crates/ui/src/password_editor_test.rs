use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};
use nori_platform_macos::pdf::PdfFile;
use nori_tools::pdf::password::load_password_source;

use super::*;

struct Harness {
    folder: PathBuf,
    editor: Entity<PasswordEditor>,
    closed: Rc<Cell<bool>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    fn open<'a>(fixture: &str, cx: &'a mut TestAppContext) -> (Self, &'a mut VisualTestContext) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        cx.executor().allow_parking();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("nori-password-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.pdf");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        fs::copy(fixtures.join(fixture), &path).unwrap();
        let source = load_password_source(&[path]).unwrap();
        let (editor, cx) =
            cx.add_window_view(|window, cx| PasswordEditor::new(source, false, window, cx));
        let closed = Rc::new(Cell::new(false));
        cx.update(|_, cx| {
            let closed = closed.clone();
            cx.subscribe(&editor, move |_, _: &EditorClosed, _| closed.set(true))
                .detach();
        });
        cx.simulate_resize(password_window());
        let harness = Self {
            folder,
            editor,
            closed,
        };
        (harness, cx)
    }

    fn status(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.status().to_string())
    }

    fn shown(&self, cx: &VisualTestContext) -> String {
        self.editor
            .read_with(cx, |editor, _| editor.shown_password())
    }

    fn save(&self, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("enter");
        let started = Instant::now();
        while self
            .editor
            .read_with(cx, |editor, _| matches!(editor.stage, Stage::Saving(_)))
        {
            assert!(started.elapsed() < Duration::from_secs(30), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn a_typed_password_locks_a_copy(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("agreement.pdf", cx);
    assert_eq!(harness.status(cx), "Add a password to a.pdf");
    harness.save(cx);
    assert_eq!(harness.status(cx), "Add a password to a.pdf");
    cx.simulate_input("words7");
    cx.simulate_keystrokes("backspace");
    assert_eq!(harness.shown(cx), "•••••");
    harness
        .editor
        .update(cx, |editor, cx| editor.show_password(cx));
    assert_eq!(harness.shown(cx), "words");
    harness.save(cx);
    assert_eq!(harness.status(cx), "Saved a locked copy");
    let locked = PdfFile::open(&harness.folder.join("a locked.pdf")).unwrap();
    assert!(locked.is_locked() && locked.accepts_password("words"));
    cx.executor().advance_clock(SAVED_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn a_wrong_password_can_be_replaced_by_pasting(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("locked.pdf", cx);
    assert_eq!(harness.status(cx), "Password for a.pdf");
    cx.simulate_input("guess");
    harness.save(cx);
    assert_eq!(harness.status(cx), "Wrong password");
    cx.simulate_keystrokes("cmd-backspace");
    assert_eq!(harness.shown(cx), "");
    cx.write_to_clipboard(ClipboardItem::new_string("open-word\n".into()));
    cx.simulate_keystrokes("cmd-v");
    harness.save(cx);
    assert_eq!(harness.status(cx), "Saved an unlocked copy");
    let unlocked = PdfFile::open(&harness.folder.join("a unlocked.pdf")).unwrap();
    assert!(!unlocked.has_password());
}

#[gpui::test]
fn accents_being_composed_are_kept_and_escape_closes(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("locked.pdf", cx);
    cx.update(|window, cx| {
        harness.editor.update(cx, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "¨", None, window, cx);
        })
    });
    assert_eq!(harness.shown(cx), "•");
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| {
        harness.editor.update(cx, |editor, cx| {
            editor.replace_text_in_range(None, "ï", window, cx);
            editor.show_password(cx);
        })
    });
    assert_eq!(harness.shown(cx), "ï");
    cx.simulate_keystrokes("escape");
    assert!(harness.closed.get());
    assert_eq!(fs::read_dir(&harness.folder).unwrap().count(), 1);
}

#[gpui::test]
fn a_zip_is_locked_and_opened_again(cx: &mut TestAppContext) {
    let (harness, cx) = Harness::open("agreement.pdf", cx);
    let folder = &harness.folder;
    for (request, title, done) in [
        (
            PasswordRequest::Zip(vec![folder.join("a.pdf")]),
            "Zip a.pdf with a password",
            "Saved a locked zip",
        ),
        (
            PasswordRequest::Unzip(vec![folder.join("a locked.zip")]),
            "Password for a locked.zip",
            "Unzipped",
        ),
    ] {
        harness.editor.update_in(cx, |editor, window, cx| {
            *editor = PasswordEditor::new(request, false, window, cx);
        });
        assert_eq!(harness.status(cx), title);
        cx.simulate_input("words");
        harness.save(cx);
        assert_eq!(harness.status(cx), done);
    }
    assert_eq!(
        fs::read(folder.join("a 2.pdf")).unwrap(),
        fs::read(folder.join("a.pdf")).unwrap()
    );
}
