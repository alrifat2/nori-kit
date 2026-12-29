use std::{
    cell::Cell,
    fs, io,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use gpui::{AppContext, TestAppContext};

use super::*;
use crate::items::default_items;

struct DeletingTrash;

impl Trash for DeletingTrash {
    fn trash(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-session-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/transparent.png");
        fs::copy(fixture, folder.join("a.png")).unwrap();
        fs::write(folder.join("notes.txt"), "text").unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Harness {
    session: Entity<Session>,
    ring: Entity<RingView>,
    closed: Rc<Cell<bool>>,
    _closed_events: Subscription,
}

impl Harness {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let ring = cx.new(|_| RingView::new(45.0, 144.0, default_items()));
        let session = cx.new(|cx| {
            Session::new(
                ring.clone(),
                SharedUndoLog::default(),
                Arc::new(DeletingTrash),
                cx,
            )
        });
        let closed = Rc::new(Cell::new(false));
        let closed_events = cx.update(|cx| {
            let closed = closed.clone();
            cx.subscribe(&session, move |_, _: &SessionClosed, _| closed.set(true))
        });
        Self {
            session,
            ring,
            closed,
            _closed_events: closed_events,
        }
    }

    fn send(&self, event: RingEvent, cx: &mut TestAppContext) {
        self.ring.update(cx, |_, cx| cx.emit(event));
        cx.run_until_parked();
    }

    fn drop_on(&self, action: RingAction, path: PathBuf, cx: &mut TestAppContext) {
        self.send(
            RingEvent::Dropped {
                action,
                paths: vec![path],
            },
            cx,
        );
    }

    fn status(&self, cx: &mut TestAppContext) -> String {
        self.ring
            .read_with(cx, |ring, _| ring.status().unwrap_or_default().to_owned())
    }

    fn labels(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.ring.read_with(cx, |ring, _| {
            ring.items()
                .iter()
                .map(|item| item.label.to_string())
                .collect()
        })
    }

    fn wait_while_busy(&self, cx: &mut TestAppContext) {
        let started = Instant::now();
        while self.session.read_with(cx, |session, _| session.is_busy()) {
            assert!(started.elapsed() < Duration::from_secs(10), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn converts_and_undoes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Convert, folder.0.join("a.png"), cx);
    assert_eq!(harness.labels(cx), ["HEIC", "JPEG"]);
    assert_eq!(harness.status(cx), "1 image");

    harness.send(
        RingEvent::Picked(RingAction::ConvertTo(ImageFormat::Jpeg)),
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 converted");
    assert!(folder.0.join("a.jpg").exists());

    harness.send(RingEvent::Picked(RingAction::Undo), cx);
    assert_eq!(harness.status(cx), "Undone");
    assert!(!folder.0.join("a.jpg").exists());
    assert!(folder.0.join("a.png").exists());

    cx.executor().advance_clock(MESSAGE_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn other_files_and_tools_show_a_message_then_close(cx: &mut TestAppContext) {
    let folder = Folder::new();
    for (action, message) in [
        (RingAction::Convert, "Images only"),
        (RingAction::ComingSoon, "Coming soon"),
    ] {
        let harness = Harness::new(cx);
        harness.drop_on(action, folder.0.join("notes.txt"), cx);
        assert_eq!(harness.status(cx), message);
        assert!(!harness.closed.get());
        cx.executor().advance_clock(MESSAGE_TIME);
        cx.run_until_parked();
        assert!(harness.closed.get());
    }
}

#[gpui::test]
fn hub_closes_without_converting(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Convert, folder.0.join("a.png"), cx);
    harness.send(RingEvent::HubClicked, cx);
    assert!(harness.closed.get());
    assert!(!folder.0.join("a.heic").exists());
}
