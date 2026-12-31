use super::*;

#[test]
fn kinds_come_from_the_extension() {
    for (name, kind) in [
        ("a.PNG", FileKind::Image),
        ("a.heic", FileKind::Image),
        ("a.avif", FileKind::Image),
        ("a.pdf", FileKind::Pdf),
        ("a.PDF", FileKind::Pdf),
        ("a.txt", FileKind::Text),
        ("a.docx", FileKind::Word),
        ("a.XLSX", FileKind::Spreadsheet),
        ("a.csv", FileKind::Table),
        ("a.zip", FileKind::Zip),
        ("/usr", FileKind::Folder),
        ("/System/Applications/Calculator.app", FileKind::Other),
        ("a.mov", FileKind::Other),
        ("a", FileKind::Other),
        ("a.pdf/", FileKind::Pdf),
    ] {
        assert_eq!(file_kind(Path::new(name)), kind, "{name}");
    }
    assert_eq!(drop_context(&["a.pdf", "b.pdf"]), DropContext::Pdfs);
    assert_eq!(drop_context(&["a.pdf", "b.png"]), DropContext::Files);
}
