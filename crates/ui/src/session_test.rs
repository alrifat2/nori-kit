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

use nori_core::{
    capture::CaptureKind, context::DropContext, join::JoinDirection, json_text::JsonStyle,
};
use nori_tools::{
    data::convert::TableFormat, images::convert::ImageFormat, pdf::password::PasswordTask,
};

use super::*;
use crate::items::{items_for, unlock_item, utility_items};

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

    fn add(&self, fixture: &str, name: &str) -> PathBuf {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        let path = self.0.join(name);
        fs::copy(fixtures.join(fixture), &path).unwrap();
        path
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
    requests: Rc<RefCell<Vec<WindowRequest>>>,
    _events: [Subscription; 2],
}

impl Harness {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(DropContext::Image, cx)
    }

    fn with(context: DropContext, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let ring = cx.new(|_| RingView::new(45.0, 144.0, items_for(context)));
        let session = cx.new(|cx| Session::new(ring.clone(), cx));
        let closed = Rc::new(Cell::new(false));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let events = cx.update(|cx| {
            let (closed, requests) = (closed.clone(), requests.clone());
            [
                cx.subscribe(&session, move |_, _: &SessionClosed, _| closed.set(true)),
                cx.subscribe(&session, move |_, request: &WindowRequest, _| {
                    requests.borrow_mut().push(request.clone())
                }),
            ]
        });
        Self {
            session,
            ring,
            closed,
            requests,
            _events: events,
        }
    }

    fn send(&self, event: RingEvent, cx: &mut TestAppContext) {
        self.ring.update(cx, |_, cx| cx.emit(event));
        cx.run_until_parked();
    }

    fn drop_on(&self, action: RingAction, path: PathBuf, cx: &mut TestAppContext) {
        self.drop_all(action, vec![path], cx);
    }

    fn drop_all(&self, action: RingAction, paths: Vec<PathBuf>, cx: &mut TestAppContext) {
        self.send(RingEvent::Dropped { action, paths }, cx);
    }

    fn requested(&self) -> Vec<(&'static str, PathBuf)> {
        let requests = self.requests.borrow();
        let request = requests.iter().map(|request| match request {
            WindowRequest::Crop(request) => ("crop", request.0.path.clone()),
            WindowRequest::Privacy(request) => ("privacy", request.0.path.clone()),
            WindowRequest::Pages(source) => ("pages", source.path.clone()),
            WindowRequest::Sign(source) => ("sign", source.path.clone()),
            WindowRequest::Password(request) => ("password", request.paths()[0].clone()),
            WindowRequest::Rename(items) => ("rename", items[0].path.clone()),
            WindowRequest::Duplicates(found) => ("duplicates", found.sets[0].kept.clone()),
            WindowRequest::Inside(inside) => ("inside", inside.zips[0].path.clone()),
            WindowRequest::Sharing { plan, .. } => ("sharing", plan.files[0].input.clone()),
            WindowRequest::Utility(_) => ("utility", PathBuf::new()),
        });
        request.collect()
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
        (RingAction::Convert, "Can't use this file"),
        (RingAction::Compress, "Can't use this file"),
        (RingAction::Background, "Can't use this file"),
        (RingAction::Privacy, "Can't use this file"),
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
    harness.drop_on(RingAction::Crop, folder.0.join("a.png"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("crop", folder.0.join("a.png"))]);
    assert!(harness.closed.get());

    let harness = Harness::new(cx);
    harness.drop_on(RingAction::Crop, folder.0.join("notes.txt"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Can't use this file");
}

#[gpui::test]
fn dropping_on_airdrop_asks_for_its_window_and_closes(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.0.join("notes.txt");
    let harness = Harness::new(cx);
    harness.drop_on(RingAction::AirDrop, folder.0.join("missing.txt"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "Failed");
    assert!(harness.requested().is_empty());

    let harness = Harness::new(cx);
    harness.drop_on(RingAction::AirDrop, file.clone(), cx);
    harness.wait_while_busy(cx);
    if can_airdrop(std::slice::from_ref(&file)) {
        assert_eq!(harness.requested(), [("sharing", file)]);
        assert!(harness.closed.get());
    } else {
        assert_eq!(harness.status(cx), "AirDrop is off");
        assert!(harness.requested().is_empty());
    }
}

#[gpui::test]
fn sharing_opens_from_the_option_or_from_more(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.0.join("notes.txt");
    for start in [RingAction::Share, RingAction::More] {
        let harness = Harness::new(cx);
        harness.drop_on(start, file.clone(), cx);
        harness.wait_while_busy(cx);
        if start == RingAction::More {
            assert_eq!(harness.options(cx), ["Share", "Zip", "Rename"]);
            assert_eq!(harness.status(cx), "1 item");
            assert!(harness.requested().is_empty());
            harness.send(RingEvent::Picked(RingAction::Share), cx);
        }
        assert_eq!(harness.requested(), [("sharing", file.clone())]);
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
    harness.drop_on(RingAction::Privacy, folder.0.join("a.png"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("privacy", folder.0.join("a.png"))]);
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

#[gpui::test]
fn several_images_combine_into_one_file(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let photo = folder.add("ball-turned.jpg", "b.jpg");
    let paths = vec![folder.0.join("a.png"), photo];
    let harness = Harness::with(DropContext::Images, cx);
    harness.drop_all(RingAction::Combine, paths.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.options(cx), ["PDF", "Side by side", "Stacked"]);
    assert_eq!(harness.status(cx), "2 images");
    harness.send(RingEvent::Picked(RingAction::CombineToPdf), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "2 images combined");
    assert!(folder.0.join("a combined.pdf").exists());

    let harness = Harness::with(DropContext::Images, cx);
    harness.drop_all(RingAction::Join(JoinDirection::Stacked), paths, cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "2 joined");
    assert!(folder.0.join("a joined.png").exists());
}

#[gpui::test]
fn pdfs_use_their_own_tools(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let agreement = folder.add("agreement.pdf", "b.pdf");
    let scan = folder.add("scan.pdf", "c.pdf");
    let png = RingAction::ConvertTo(ImageFormat::Png);
    for (action, status, output) in [
        (png, "5 converted", "b PNG Pages/b page 1.png"),
        (RingAction::ConvertToWord, "2 converted", "b.docx"),
        (RingAction::Merge, "5 pages merged", "b merged.pdf"),
        (
            RingAction::Split,
            "4 pages split",
            "b Split Pages/b page 4.pdf",
        ),
        (RingAction::Searchable, "Now searchable", "c searchable.pdf"),
        (
            RingAction::Privacy,
            "Hidden in 1 of 2, double-check",
            "b private.pdf",
        ),
    ] {
        let harness = Harness::with(DropContext::Pdfs, cx);
        harness.drop_all(action, vec![agreement.clone(), scan.clone()], cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.status(cx), status);
        assert!(folder.0.join(output).exists(), "{output}");
    }
    let harness = Harness::with(DropContext::Pdf, cx);
    harness.drop_on(RingAction::Compress, scan, cx);
    harness.wait_while_busy(cx);
    assert!(harness.status(cx).starts_with("1 PDF, "));
    assert!(folder.0.join("c compressed.pdf").exists());
}

#[gpui::test]
fn one_pdf_opens_its_editors(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.add("agreement.pdf", "b.pdf");
    for (action, name) in [
        (RingAction::Edit, "pages"),
        (RingAction::Sign, "sign"),
        (RingAction::Privacy, "privacy"),
        (RingAction::Password, "password"),
    ] {
        assert!(opens_window(action, std::slice::from_ref(&file)));
        let harness = Harness::with(DropContext::Pdf, cx);
        harness.drop_on(action, file.clone(), cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.requested(), [(name, file.clone())]);
        assert!(harness.closed.get());
    }
}

#[gpui::test]
fn locked_pdfs_only_offer_to_remove_the_password(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let file = folder.add("locked.pdf", "b.pdf");
    for action in [
        RingAction::Convert,
        RingAction::Compress,
        RingAction::Edit,
        RingAction::Sign,
        RingAction::Privacy,
        RingAction::Searchable,
    ] {
        let harness = Harness::with(DropContext::Pdf, cx);
        harness.drop_on(action, file.clone(), cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.status(cx), "Remove its password first");
        assert!(harness.requested().is_empty());
    }
    let harness = Harness::with(DropContext::Pdf, cx);
    harness.drop_on(RingAction::More, file.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.options(cx), ["Share", "Zip", "Rename"]);

    let harness = Harness::with(DropContext::Pdf, cx);
    harness.drop_on(RingAction::Password, file, cx);
    harness.wait_while_busy(cx);
    let requests = harness.requests.borrow();
    assert!(matches!(
        &requests[..],
        [WindowRequest::Password(PasswordRequest::Pdf(source))] if source.task == PasswordTask::Remove
    ));
}

#[gpui::test]
fn each_kind_of_file_gets_its_own_ring(cx: &mut TestAppContext) {
    for (context, slices, third) in [
        (DropContext::Image, 8, "Crop"),
        (DropContext::Images, 8, "Combine"),
        (DropContext::Pdf, 8, "Edit"),
        (DropContext::Pdfs, 8, "Merge"),
        (DropContext::Word, 7, "Zip"),
        (DropContext::Writing, 6, "Rename"),
        (DropContext::Spreadsheets, 6, "Rename"),
        (DropContext::Slides, 7, "Zip"),
        (DropContext::Tables, 6, "Rename"),
        (DropContext::Json, 7, "Zip"),
        (DropContext::Markdown, 6, "Rename"),
        (DropContext::Text, 6, "Rename"),
        (DropContext::WebPages, 6, "Rename"),
        (DropContext::Documents, 6, "Rename"),
        (DropContext::Zips, 6, "Rename"),
        (DropContext::Folders, 6, "Rename"),
        (DropContext::File, 5, "AirDrop"),
        (DropContext::Files, 6, "Rename"),
    ] {
        let labels = Harness::with(context, cx).labels(cx);
        assert_eq!((labels.len(), labels[2].as_str()), (slices, third));
    }
}

#[gpui::test]
fn pdf_rings_keep_signing_and_privacy_under_more(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let agreement = folder.add("agreement.pdf", "b.pdf");
    let scan = folder.add("scan.pdf", "c.pdf");
    for (context, paths, third, options) in [
        (
            DropContext::Pdf,
            vec![scan.clone()],
            "Edit",
            &["Share", "Searchable", "Sign", "Privacy", "Zip", "Rename"][..],
        ),
        (
            DropContext::Pdfs,
            vec![agreement, scan],
            "Merge",
            &["Share", "Searchable", "Privacy", "Zip", "Rename"][..],
        ),
    ] {
        let harness = Harness::with(context, cx);
        assert_eq!(
            harness.labels(cx),
            [
                "Convert", "Compress", third, "Split", "Password", "AirDrop", "More", "Trash"
            ]
        );
        harness.drop_all(RingAction::More, paths, cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.options(cx), options);
        harness.send(RingEvent::Picked(RingAction::Privacy), cx);
        harness.wait_while_busy(cx);
        let opened = harness
            .requested()
            .iter()
            .any(|(name, _)| *name == "privacy");
        assert_eq!(opened, context == DropContext::Pdf);
    }
    assert!(folder.0.join("b private.pdf").exists());
}

#[gpui::test]
fn the_lock_opens_only_when_every_pdf_is_locked(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let plain = folder.add("agreement.pdf", "b.pdf");
    let locked = folder.add("locked.pdf", "c.pdf");
    let restricted = folder.add("restricted.pdf", "d.pdf");
    let missing = folder.0.join("missing.pdf");
    for (paths, opens) in [
        (vec![locked.clone()], true),
        (vec![locked.clone(), restricted], true),
        (vec![plain.clone()], false),
        (vec![plain, locked], false),
        (vec![missing], false),
    ] {
        let harness = Harness::with(drop_context(&paths), cx);
        let before = harness.labels(cx);
        harness.session.update(cx, |session, cx| {
            session.look_for_locks(paths.clone(), cx);
        });
        cx.run_until_parked();
        let icon = harness.ring.read_with(cx, |ring, _| {
            let mut items = ring.items().iter();
            let password = items.find(|item| item.action == RingAction::Password);
            password.unwrap().icon
        });
        assert_eq!(icon == unlock_item().icon, opens, "{paths:?}");
        assert_eq!(harness.labels(cx), before);
    }
}

fn all_actions(items: &[RingItem]) -> Vec<RingAction> {
    items
        .iter()
        .flat_map(|item| std::iter::once(item.action).chain(all_actions(&item.options)))
        .collect()
}

#[gpui::test]
fn every_option_in_a_ring_works_on_the_files_it_is_shown_for(_: &mut TestAppContext) {
    let folder = Folder::new();
    let word = folder.add("report.docx", "a.docx");
    let slides = folder.add("deck.pptx", "a.pptx");
    let book = folder.add("book.xlsx", "a.xlsx");
    let written = |name: &str, text: &str| {
        let path = folder.0.join(name);
        fs::write(&path, text).unwrap();
        path
    };
    let text = written("a.txt", "words");
    let table = written("a.csv", "a,b\n1,2\n");
    for (paths, context) in [
        (vec![word.clone()], DropContext::Word),
        (vec![slides], DropContext::Slides),
        (vec![book], DropContext::Spreadsheets),
        (vec![table], DropContext::Tables),
        (vec![text.clone()], DropContext::Text),
        (vec![written("a.json", "[{\"a\":1}]")], DropContext::Json),
        (vec![written("a.md", "# a")], DropContext::Markdown),
        (vec![written("a.html", "<p>a")], DropContext::WebPages),
        (vec![word, text], DropContext::Documents),
        (vec![written("a.bin", "a")], DropContext::File),
    ] {
        assert_eq!(drop_context(&paths), context);
        for action in all_actions(&items_for(context)) {
            if has_options(action) || action == RingAction::AirDrop {
                continue;
            }
            let ready = prepare(action, &paths).map(drop);
            let is_fine = match &ready {
                Ok(()) => true,
                Err(error) => {
                    action == RingAction::Compress && error.to_string() == "Already small"
                }
            };
            assert!(is_fine, "{context:?} {action:?} {ready:?}");
        }
    }
}

#[gpui::test]
fn tables_and_json_are_converted_from_the_ring(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let table = folder.0.join("b.csv");
    fs::write(&table, "a,b\n1,2\n").unwrap();
    let harness = Harness::with(DropContext::Tables, cx);
    harness.drop_on(RingAction::Convert, table, cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.options(cx), ["JSON", "Excel", "PDF"]);
    harness.send(
        RingEvent::Picked(RingAction::ConvertToTable(TableFormat::Json)),
        cx,
    );
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 converted");
    let json = folder.0.join("b.json");
    let harness = Harness::with(DropContext::Json, cx);
    let compact = RingAction::FormatJson(JsonStyle::Compact);
    harness.drop_on(compact, json, cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 file formatted");
    let text = fs::read_to_string(folder.0.join("b compact.json")).unwrap();
    assert_eq!(text, "[{\"a\":1,\"b\":2}]");
}

#[gpui::test]
fn zips_open_right_away_unless_they_are_locked(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let notes = folder.0.join("notes.txt");
    let harness = Harness::with(DropContext::Text, cx);
    harness.drop_on(RingAction::ZipPlain, notes.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 item zipped");
    let harness = Harness::with(DropContext::Zips, cx);
    harness.drop_on(RingAction::Unzip, folder.0.join("notes.zip"), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "1 file unzipped");
    assert!(folder.0.join("notes 2.txt").exists());

    let lock = ZipFiles {
        password: Some("pass".into()),
    };
    let plan = lock.plan(std::slice::from_ref(&notes)).unwrap();
    lock.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let locked = folder.0.join("notes locked.zip");
    let harness = Harness::with(DropContext::Zips, cx);
    harness.drop_on(RingAction::Unzip, locked.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("password", locked.clone())]);
    for zip in [folder.0.join("notes.zip"), locked] {
        let harness = Harness::with(DropContext::Zips, cx);
        harness.drop_on(RingAction::LookInside, zip.clone(), cx);
        harness.wait_while_busy(cx);
        assert_eq!(harness.requested(), [("inside", zip)]);
    }
    assert!(!folder.0.join("notes 3.txt").exists());
    let harness = Harness::with(DropContext::Text, cx);
    harness.drop_on(RingAction::ZipLocked, notes.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("password", notes)]);
}

#[gpui::test]
fn renaming_and_duplicates_ask_for_their_windows(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let notes = folder.0.join("notes.txt");
    let harness = Harness::with(DropContext::Folders, cx);
    harness.drop_on(RingAction::Rename, notes.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("rename", notes.clone())]);
    let harness = Harness::with(DropContext::Folders, cx);
    harness.drop_on(RingAction::Duplicates, folder.0.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.status(cx), "No duplicates");
    std::thread::sleep(Duration::from_millis(5));
    fs::write(folder.0.join("copy.txt"), "text").unwrap();
    let harness = Harness::with(DropContext::Folders, cx);
    harness.drop_on(RingAction::Duplicates, folder.0.clone(), cx);
    harness.wait_while_busy(cx);
    assert_eq!(harness.requested(), [("duplicates", notes)]);
}

#[gpui::test]
fn the_utility_ring_starts_a_tool_and_ignores_files(cx: &mut TestAppContext) {
    let ring = cx.new(|_| RingView::new(45.0, 144.0, utility_items()));
    let session = cx.new(|cx| Session::for_utilities(ring.clone(), cx));
    let started = Rc::new(RefCell::new(Vec::new()));
    let _requests = cx.update(|cx| {
        let started = started.clone();
        cx.subscribe(&session, move |_, request: &WindowRequest, _| {
            if let WindowRequest::Utility(action) = request {
                started.borrow_mut().push(*action);
            }
        })
    });
    session.read_with(cx, |session, _| {
        assert!(session.is_launching() && session.closes_on_outside_click());
    });
    let screen = UtilityAction::Screenshot(CaptureKind::Screen);
    let dropped = RingEvent::Dropped {
        action: RingAction::Utility(screen),
        paths: vec![PathBuf::from("/a.png")],
    };
    let picked = RingEvent::Picked(RingAction::Utility(screen));
    for event in [dropped, picked.clone(), picked] {
        ring.update(cx, |_, cx| cx.emit(event));
        cx.run_until_parked();
    }
    assert_eq!(*started.borrow(), [screen]);
    assert!(!session.read_with(cx, |session, _| session.is_launching()));
}
