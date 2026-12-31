use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use gpui::{AppContext, TestAppContext};

use nori_platform_macos::{image::convert_image, sharing::can_airdrop, trash::trash_folder};

use nori_tools::images::convert::ImageFormat;

use super::*;
use crate::items::default_items;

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
        let session = cx.new(|cx| Session::new(ring.clone(), cx));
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

    fn options(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.ring.read_with(cx, |ring, _| {
            ring.options()
                .iter()
                .map(|item| item.label.to_string())
                .collect()
        })
    }

    fn wait_while_busy(&self, cx: &mut TestAppContext) {
        let started = Instant::now();
        while self.session.read_with(cx, |session, _| session.is_busy()) {
            assert!(started.elapsed() < Duration::from_secs(60), "still busy");
            std::thread::sleep(Duration::from_millis(2));
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn picking_a_format_converts_celebrates_and_closes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Convert, folder.0.join("a.png"), cx);
    assert_eq!(harness.options(cx), ["HEIC", "JPEG", "AVIF"]);
    assert_eq!(harness.labels(cx).len(), 8);
    assert_eq!(harness.status(cx), "1 image");

    harness.send(
        RingEvent::Picked(RingAction::ConvertTo(ImageFormat::Jpeg)),
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 converted");
    assert!(folder.0.join("a.jpg").exists());

    assert!(folder.0.join("a.png").exists());
    assert!(harness.labels(cx).is_empty());
    assert!(!harness.closed.get());

    cx.executor().advance_clock(CELEBRATION_TIME);
    cx.run_until_parked();
    assert!(harness.closed.get());
}

#[gpui::test]
fn other_files_and_tools_show_a_message_then_close(cx: &mut TestAppContext) {
    let folder = Folder::new();
    for (action, message) in [
        (RingAction::Convert, "Images only"),
        (RingAction::Compress, "Images only"),
        (RingAction::Background, "Images only"),
        (RingAction::Privacy, "Images only"),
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

#[gpui::test]
fn dropping_on_compress_finishes_with_both_sizes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let bitmap = folder.0.join("photo.bmp");
    fs::write(&bitmap, textured_bitmap()).unwrap();
    let photo = folder.0.join("photo.jpg");
    convert_image(&bitmap, &photo, "public.jpeg").unwrap();
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Compress, photo.clone(), cx);
    harness.wait_while_busy(cx);
    let status = harness.status(cx);
    assert!(status.starts_with("1 image, ") && status.contains(" → "));
    let compressed = folder.0.join("photo compressed.jpg");
    assert!(fs::metadata(compressed).unwrap().len() < fs::metadata(photo).unwrap().len());
}

#[gpui::test]
fn tiny_images_are_reported_as_already_small(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Compress, folder.0.join("a.png"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Already small");
}

fn textured_bitmap() -> Vec<u8> {
    let side = 128u32;
    let mut bytes = b"BM".to_vec();
    for value in [54 + side * side * 3, 0, 54, 40, side, side] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    bytes.extend([0; 24]);
    bytes.extend((0..side * side * 3).map(|index| (index.wrapping_mul(2_654_435_761) >> 25) as u8));
    bytes
}

#[gpui::test]
fn dropping_on_a_format_converts_without_another_step(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    harness.drop_on(
        RingAction::ConvertTo(ImageFormat::Jpeg),
        folder.0.join("a.png"),
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 converted");
    assert!(folder.0.join("a.jpg").exists());

    let harness = Harness::new(cx);
    harness.drop_on(
        RingAction::ConvertTo(ImageFormat::Png),
        folder.0.join("a.png"),
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Already PNG");
}

#[gpui::test]
fn dropping_on_crop_asks_for_the_editor_and_closes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let _requests = cx.update(|cx| {
        let requests = requests.clone();
        cx.subscribe(&harness.session, move |_, request: &CropRequest, _| {
            requests.borrow_mut().push(request.0.path.clone())
        })
    });
    harness.drop_on(RingAction::Crop, folder.0.join("a.png"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(*requests.borrow(), [folder.0.join("a.png")]);
    assert!(harness.closed.get());

    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Crop, folder.0.join("notes.txt"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Images only");
}

#[gpui::test]
fn dropping_on_airdrop_asks_for_its_window_and_closes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.0.join("notes.txt");
    let harness = Harness::new(cx);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let _requests = cx.update(|cx| {
        let requests = requests.clone();
        cx.subscribe(&harness.session, move |_, request: &SharingRequest, _| {
            requests
                .borrow_mut()
                .push(request.plan.files[0].input.clone())
        })
    });
    harness.drop_on(RingAction::AirDrop, folder.0.join("missing.txt"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Failed");
    assert!(requests.borrow().is_empty());

    let harness = Harness::new(cx);
    let _requests = cx.update(|cx| {
        let requests = requests.clone();
        cx.subscribe(&harness.session, move |_, request: &SharingRequest, _| {
            requests
                .borrow_mut()
                .push(request.plan.files[0].input.clone())
        })
    });
    harness.drop_on(RingAction::AirDrop, file.clone(), cx);
    harness.wait_while_busy(cx);
    if can_airdrop(std::slice::from_ref(&file)) {
        assert_eq!(*requests.borrow(), [file]);
        assert!(harness.closed.get());
    } else {
        assert_eq!(harness.status(cx), "AirDrop is off");
        assert!(requests.borrow().is_empty());
    }
}

#[gpui::test]
fn sharing_opens_from_the_option_or_from_more(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.0.join("notes.txt");
    for start in [RingAction::Share, RingAction::More] {
        let harness = Harness::new(cx);
        let requests = Rc::new(RefCell::new(Vec::new()));
        let _requests = cx.update(|cx| {
            let requests = requests.clone();
            cx.subscribe(&harness.session, move |_, request: &SharingRequest, _| {
                let input = request.plan.files[0].input.clone();
                requests
                    .borrow_mut()
                    .push((request.tool.id().to_owned(), input))
            })
        });
        harness.drop_on(start, file.clone(), cx);
        harness.wait_while_busy(cx);
        if start == RingAction::More {
            assert_eq!(harness.options(cx), ["Share"]);
            assert_eq!(harness.status(cx), "1 item");
            assert!(requests.borrow().is_empty());
            harness.send(RingEvent::Picked(RingAction::Share), cx);
        }
        assert_eq!(
            *requests.borrow(),
            [("share-files".to_owned(), file.clone())]
        );
        assert!(harness.closed.get());
    }
}

#[gpui::test]
fn dropping_on_trash_moves_the_file_there(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let name = format!("{}.txt", folder.0.file_name().unwrap().to_str().unwrap());
    let file = folder.0.join(&name);
    fs::write(&file, "text").unwrap();
    let trashed = trash_folder(&file).unwrap().join(name);
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Trash, file.clone(), cx);
    harness.wait_while_busy(cx);
    let contents = fs::read_to_string(&trashed);
    let _ = fs::remove_file(trashed);
    assert_eq!(contents.unwrap(), "text");
    assert!(!file.exists());
    assert_eq!(harness.status(cx), "1 item trashed");
}

#[gpui::test]
fn dropping_on_background_saves_a_cutout_or_says_why_not(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ball.png");
    fs::copy(fixture, folder.0.join("ball.png")).unwrap();
    for (name, message, saves) in [
        ("ball.png", "Background removed", true),
        ("a.png", "No subject found", false),
    ] {
        let harness = Harness::new(cx);
        harness.drop_on(RingAction::Background, folder.0.join(name), cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.status(cx), message);
        let output = folder.0.join(name.replace(".png", " no background.png"));
        assert_eq!(output.exists(), saves);
    }
}

#[gpui::test]
fn one_image_on_privacy_asks_for_the_editor_and_closes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let harness = Harness::new(cx);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let _requests = cx.update(|cx| {
        let requests = requests.clone();
        cx.subscribe(&harness.session, move |_, request: &PrivacyRequest, _| {
            requests.borrow_mut().push(request.0.path.clone())
        })
    });
    harness.drop_on(RingAction::Privacy, folder.0.join("a.png"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(*requests.borrow(), [folder.0.join("a.png")]);
    assert!(harness.closed.get());
    assert!(!folder.0.join("a private.png").exists());
}

#[gpui::test]
fn several_images_on_privacy_are_hidden_without_another_step(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/private-details.png");
    fs::copy(fixture, folder.0.join("b.png")).unwrap();
    let harness = Harness::new(cx);
    let paths = vec![folder.0.join("a.png"), folder.0.join("b.png")];
    harness.send(
        RingEvent::Dropped {
            action: RingAction::Privacy,
            paths,
        },
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Hidden in 1 of 2, double-check");
    for name in ["a", "b"] {
        assert!(folder.0.join(format!("{name} private.png")).exists());
    }
}
