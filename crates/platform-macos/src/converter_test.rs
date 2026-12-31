use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("nori-converter-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn text_becomes_a_word_file_that_can_be_previewed_and_read_back() {
    let folder = Folder::new();
    let path = |name: &str| folder.0.join(name);
    fs::write(path("a.txt"), "Café menu\nSecond line\n").unwrap();
    let go_on = || false;
    rewrite_text(&path("a.txt"), &path("a.docx"), TextFormat::Word, &go_on).unwrap();
    let page = office_preview(&path("a.docx"), &folder.0, &go_on).unwrap();
    assert!(fs::read_to_string(page).unwrap().contains("Second"));
    rewrite_text(&path("a.docx"), &path("b.txt"), TextFormat::Plain, &go_on).unwrap();
    let text = fs::read_to_string(path("b.txt")).unwrap();
    assert_eq!(text.trim_end(), "Café menu\nSecond line");
}

#[test]
fn unreadable_files_fail_and_cancelling_stops() {
    let folder = Folder::new();
    let path = folder.0.join("broken.docx");
    fs::write(&path, "not a document").unwrap();
    assert!(office_preview(&path, &folder.0, &|| false).is_err());
    let error = office_preview(&path, &folder.0, &|| true).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}
