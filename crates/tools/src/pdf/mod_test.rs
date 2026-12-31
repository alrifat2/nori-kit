use nori_core::{
    crop::PixelSize,
    tool::{CancelToken, Tool},
};

use super::{
    password::{ChangePassword, PasswordTask},
    *,
};
use crate::test_folder::TestFolder;

fn refusal<T>(result: Result<T, ToolError>) -> String {
    result.err().unwrap().to_string()
}

#[test]
fn only_readable_pdfs_without_a_password_are_opened() {
    let folder = TestFolder::with(&[
        ("agreement.pdf", "a.pdf"),
        ("locked.pdf", "b.pdf"),
        ("ball.png", "c.pdf"),
    ]);
    assert_eq!(
        open_unlocked(&folder.path("a.pdf")).unwrap().page_count(),
        4
    );
    assert_eq!(
        refusal(open_unlocked(&folder.path("b.pdf"))),
        "Remove its password first"
    );
    assert_eq!(refusal(open_unlocked(&folder.path("c.pdf"))), "PDFs only");
    assert!(matches!(
        open_unlocked(&folder.path("missing.pdf")),
        Err(ToolError::Io { .. })
    ));
    let two = folder.paths(&["a.pdf", "a.pdf"]);
    assert_eq!(refusal(open_one(&two)), "One PDF only");
    assert!(matches!(open_one(&[]), Err(ToolError::NoInputs)));
}

#[test]
fn a_saved_pdf_must_have_every_page() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    assert!(check_written(&folder.path("a.pdf"), 4).is_ok());
    assert!(check_written(&folder.path("a.pdf"), 5).is_err());
}

#[test]
fn saved_documents_count_only_the_objects_they_hold() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let mut document = load(&folder.path("a.pdf")).unwrap();
    let last = document.max_id;
    document.max_id += 5;
    let output = folder.path("b.pdf");
    save_document(&mut document, &output).unwrap();
    let saved = load(&output).unwrap();
    let size = saved.trailer.get(b"Size").unwrap().as_i64().unwrap();
    assert_eq!(size, i64::from(last) + 1);
}

fn damage(path: &Path, entry: &[u8], before_end: u8) {
    let mut bytes = fs::read(path).unwrap();
    for at in 0..bytes.len() {
        let next = |word: &[u8]| {
            let mut texts = bytes[at..].windows(word.len());
            texts.position(|text| text == word).unwrap_or(usize::MAX)
        };
        if bytes[at..].starts_with(b"/Length ") && next(b"stream") < next(b"endobj") {
            let digits = bytes[at + 8..].iter();
            let digits = digits.take_while(|byte| byte.is_ascii_digit()).count();
            bytes[at..at + 8 + digits].fill(b' ');
            bytes[at..at + entry.len()].copy_from_slice(entry);
        } else if bytes[at..].starts_with(b"\nendstream") {
            bytes[at] = before_end;
        }
    }
    fs::write(path, bytes).unwrap();
}

fn different_pixels(one: &PdfFile, other: &PdfFile, page: usize) -> usize {
    let size = PixelSize {
        width: 600,
        height: 600,
    };
    let (one, other) = (one.preview(page, size), other.preview(page, size));
    let (one, other) = (one.unwrap(), other.unwrap());
    let pairs = one.iter().zip(&other);
    pairs.filter(|(a, b)| a.abs_diff(**b) > 40).count()
}

#[test]
fn damaged_streams_never_become_blank_pages() {
    for (entry, before_end) in [
        (&b"/Length 0"[..], b'\n'),
        (b"/Length 0", b' '),
        (b"", b'\n'),
    ] {
        let folder = TestFolder::with(&[("agreement.pdf", "a.pdf"), ("agreement.pdf", "b.pdf")]);
        let (damaged, output) = (folder.path("a.pdf"), folder.path("c.pdf"));
        damage(&damaged, entry, before_end);
        save_document(&mut load(&damaged).unwrap(), &output).unwrap();
        let sound = PdfFile::open(&folder.path("b.pdf")).unwrap();
        let saved = PdfFile::open(&output).unwrap();
        assert_eq!(saved.page_count(), 4);
        assert_eq!(saved.bookmarks().unwrap(), sound.bookmarks().unwrap());
        assert_eq!(saved.links().unwrap(), sound.links().unwrap());
        for page in 0..4 {
            assert_eq!(saved.text(page).unwrap(), sound.text(page).unwrap());
            assert!(different_pixels(&saved, &sound, page) < 100, "page {page}");
        }
    }
}

#[test]
fn damaged_pdfs_with_a_password_are_refused() {
    let folder = TestFolder::with(&[("locked.pdf", "a.pdf")]);
    damage(&folder.path("a.pdf"), b"/Length 0", b' ');
    let tool = ChangePassword {
        task: PasswordTask::Remove,
        password: "open-word".into(),
    };
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    let result = tool.run(&plan, &|_| {}, &CancelToken::default());
    assert_eq!(refusal(result), "The PDF is damaged");
    assert_eq!(folder.names(), ["a.pdf"]);
}

#[test]
fn references_to_objects_that_were_never_written_are_not_damage() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let mut document = load(&folder.path("a.pdf")).unwrap();
    let missing = document.max_id + 1;
    document
        .trailer
        .set("Extra", Object::Reference((missing, 0)));
    for (offset, whole) in [(0, true), (90, false)] {
        let entry = XrefEntry::Normal {
            offset,
            generation: 0,
        };
        document.reference_table.insert(missing, entry);
        assert_eq!(is_whole(&mut document), whole);
    }
}
