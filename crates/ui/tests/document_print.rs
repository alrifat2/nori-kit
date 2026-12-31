use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use gpui::ActivationPolicy;
use nori_core::tool::{CancelToken, Outcome, Tool, ToolError};
use nori_platform_macos::pdf::PdfFile;
use nori_tools::documents::{pdf::ConvertToPdf, slides::SlidesToPngs};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("nori-print-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        for name in ["report.docx", "deck.pptx", "book.xlsx", "ball.png"] {
            fs::copy(fixtures.join(name), folder.join(name)).unwrap();
        }
        fs::write(
            folder.join("notes.md"),
            "# Picture notes\n\nSome `code` and a picture:\n\n![](ball.png)\n\n<script>document.body.innerHTML = 'SCRIPT RAN'</script>\n",
        )
        .unwrap();
        fs::write(folder.join("plain.txt"), "Plain café words\n".repeat(120)).unwrap();
        let columns: Vec<_> = (1..=30).map(|number| format!("Column {number}")).collect();
        let row: Vec<_> = (1..=30).map(|number| format!("{number}.5")).collect();
        let table = format!("{}\n{}\n", columns.join(","), row.join(","));
        fs::write(folder.join("wide.csv"), table).unwrap();
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(tool: &dyn Tool, input: PathBuf) -> Result<Outcome, ToolError> {
    let plan = tool.plan(&[input])?;
    tool.run(&plan, &|_| {}, &CancelToken::default())
}

fn printed(folder: &Folder, name: &str) -> PdfFile {
    let outcome = run(&ConvertToPdf, folder.path(name)).unwrap();
    let kept = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("print-{name}.pdf"));
    fs::copy(&outcome.outputs[0], kept).unwrap();
    PdfFile::open(&outcome.outputs[0]).unwrap()
}

fn text(file: &PdfFile, page: usize) -> String {
    let text = file.text(page).unwrap();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_documents(folder: &Folder) {
    let report = printed(folder, "report.docx");
    let last = report.page_count() - 1;
    assert!(text(&report, 0).contains("1. First 2. Second a) Nested"));
    assert!(text(&report, last).starts_with("After the break"));
    let (width, height) = report.page_points(0).unwrap();
    assert!((width - 595.3).abs() < 1.0 && (height - 841.9).abs() < 1.0);

    let deck = printed(folder, "deck.pptx");
    assert_eq!(deck.page_count(), 5);
    assert_eq!(deck.page_points(0).unwrap(), (720.0, 540.0));
    assert!(text(&deck, 1).contains("Overview"));

    let book = printed(folder, "book.xlsx");
    assert_eq!(book.page_count(), 2);
    assert!(text(&book, 0).contains("Region 0") && text(&book, 1).contains("a, b"));

    let notes = printed(folder, "notes.md");
    assert!(text(&notes, 0).contains("Picture notes"));
    assert!(!text(&notes, 0).contains("SCRIPT RAN"));

    let plain = printed(folder, "plain.txt");
    assert!(plain.page_count() > 1 && text(&plain, 1).contains("Plain café words"));

    let wide = printed(folder, "wide.csv");
    assert_eq!(wide.page_count(), 1);
    assert!(text(&wide, 0).contains("Column 30"));
    let (width, height) = wide.page_points(0).unwrap();
    assert!(width > height);
}

fn check_slides(folder: &Folder) {
    let outcome = run(&SlidesToPngs, folder.path("deck.pptx")).unwrap();
    assert_eq!(outcome.note.as_deref(), Some("5 slides saved"));
    let slides = fs::read_dir(folder.path("deck PNG Slides")).unwrap();
    assert_eq!(slides.count(), 5);
}

fn check_nothing_is_fetched(folder: &Folder) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let was_reached = Arc::new(AtomicBool::new(false));
    thread::spawn({
        let was_reached = was_reached.clone();
        move || {
            for _ in server.incoming() {
                was_reached.store(true, Ordering::Relaxed);
            }
        }
    });
    let page = format!(
        r#"<meta http-equiv="refresh" content="0;url=http://{address}/refresh"><link rel="stylesheet" href="http://{address}/style.css"><style>@import "http://{address}/more.css";body{{background:url(http://{address}/back.png)}}</style><p>Quiet page</p><img src="http://{address}/pixel.png"><iframe src="http://{address}/frame"></iframe><script src="http://{address}/script.js"></script>"#
    );
    fs::write(folder.path("tracker.html"), &page).unwrap();
    fs::write(folder.path("tracker.md"), &page).unwrap();
    assert!(text(&printed(folder, "tracker.html"), 0).contains("Quiet page"));
    printed(folder, "tracker.md");
    thread::sleep(Duration::from_millis(300));
    assert!(!was_reached.load(Ordering::Relaxed), "a page went online");
}

fn check_cancelling(folder: &Folder) {
    let plan = ConvertToPdf.plan(&[folder.path("plain.txt")]).unwrap();
    let before = fs::read_dir(&folder.0).unwrap().count();
    let cancel = CancelToken::default();
    let stopping = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        stopping.cancel();
    });
    let result = ConvertToPdf.run(&plan, &|_| {}, &cancel);
    assert!(matches!(result, Err(ToolError::Cancelled)));
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), before);
}

fn main() {
    let result = Arc::new(Mutex::new(None));
    let finished = result.clone();
    gpui_platform::application().run(move |cx| {
        cx.set_activation_policy(ActivationPolicy::Accessory);
        let working = cx.background_executor().spawn(async move {
            thread::spawn(|| {
                let folder = Folder::new();
                check_documents(&folder);
                check_slides(&folder);
                check_nothing_is_fetched(&folder);
                check_cancelling(&folder);
            })
            .join()
            .is_ok()
        });
        cx.spawn(async move |cx| {
            let passed = working.await;
            *finished.lock().unwrap() = Some(passed);
            if !passed {
                std::process::exit(1);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert_eq!(*result.lock().unwrap(), Some(true));
}
