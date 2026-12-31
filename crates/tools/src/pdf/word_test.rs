use std::{fs, io::Read};

use lopdf::{Object, Stream, dictionary};
use zip::ZipArchive;

use super::*;
use crate::test_folder::TestFolder;

fn converted(folder: &TestFolder, name: &str) -> (String, usize) {
    let plan = PdfToWord.plan(&folder.paths(&[name])).unwrap();
    let outcome = PdfToWord
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    let mut package = ZipArchive::new(File::open(&outcome.outputs[0]).unwrap()).unwrap();
    let pictures = package
        .file_names()
        .filter_map(Result::ok)
        .filter(|name| name.starts_with("word/media/"))
        .count();
    let mut document = String::new();
    let mut part = package.by_name("word/document.xml").unwrap();
    part.read_to_string(&mut document).unwrap();
    (document, pictures)
}

fn drawn(folder: &TestFolder, name: &str, content: &str) {
    let mut document = Document::load(folder.path("a.pdf")).unwrap();
    let page = document.page_iter().next().unwrap();
    let fonts = dictionary! {
        "F1" => dictionary! {
            "Type" => "Font",
            "Subtype" => "TrueType",
            "BaseFont" => "NoSuchFont-BoldItalic",
            "Encoding" => "WinAnsiEncoding",
            "FirstChar" => 32,
            "LastChar" => 126,
            "Widths" => vec![Object::Integer(500); 95],
            "FontDescriptor" => dictionary! {
                "Type" => "FontDescriptor",
                "FontName" => "NoSuchFont-BoldItalic",
                "Flags" => 32,
                "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 900.into()],
                "ItalicAngle" => 0,
                "Ascent" => 800,
                "Descent" => -200,
                "CapHeight" => 700,
                "StemV" => 80,
            },
        },
    };
    let content = document.add_object(Stream::new(dictionary! {}, content.into()));
    let page = document
        .get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    page.set("Contents", content);
    page.set(
        "Resources",
        dictionary! { "Font" => Object::Dictionary(fonts) },
    );
    document.save(folder.path(name)).unwrap();
}

#[test]
fn text_becomes_editable_and_names_never_collide() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf"), ("ball.png", "c.png")]);
    fs::write(folder.path("a.docx"), "taken").unwrap();
    let plan = PdfToWord.plan(&folder.paths(&["a.pdf", "a.pdf"])).unwrap();
    assert_eq!(plan.summary, "1 PDF");
    assert_eq!(plan.files[0].output, folder.path("a 2.docx"));
    let (document, _) = converted(&folder, "a.pdf");
    for text in ["Sample agreement", "sam.sample@example.com"] {
        assert!(document.contains(text), "{text}");
    }
    assert_eq!(document.matches("<w:sectPr>").count(), 4);
    assert!(document.contains(r#"w:orient="landscape""#));
    assert_eq!(fs::read(folder.path("a.docx")).unwrap(), b"taken");
}

#[test]
fn a_scan_is_read_and_a_photo_is_kept() {
    let folder = TestFolder::with(&[("scan.pdf", "b.pdf"), ("geotagged.pdf", "c.pdf")]);
    let (scan, _) = converted(&folder, "b.pdf");
    assert!(scan.contains("<w:t "));
    let (_, pictures) = converted(&folder, "c.pdf");
    assert_eq!(pictures, 1);
}

#[test]
fn missing_fonts_keep_their_name_and_weight() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    drawn(
        &folder,
        "b.pdf",
        "BT /F1 14 Tf 72 700 Td (Strong words) Tj ET",
    );
    let (document, _) = converted(&folder, "b.pdf");
    let strong = &document[..document.find("Strong").unwrap()];
    let look = &strong[strong.rfind("<w:rPr>").unwrap()..];
    assert!(look.contains(r#"w:ascii="No Such Font""#), "{look}");
    assert!(look.contains("<w:b/>") && look.contains("<w:i/>"));
}

#[test]
fn logos_are_kept_but_backgrounds_and_rules_are_not() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    let text = "BT /F1 14 Tf 72 500 Td (Some words here) Tj ET";
    let logo = "0 0 1 rg 72 600 60 60 re f 1 0 0 rg 90 620 20 20 re f";
    let backdrop = "0.9 g 0 0 612 792 re f 0 g";
    let rule = "72 480 m 500 480 l S";
    let blank = "1 g 300 300 50 50 re f 0 g";
    for (content, expected) in [
        (format!("{logo} {text}"), 1),
        (format!("{backdrop} {text} {rule}"), 0),
        (format!("{blank} {text}"), 0),
    ] {
        drawn(&folder, "b.pdf", &content);
        assert_eq!(converted(&folder, "b.pdf").1, expected, "{content}");
    }
}

#[test]
fn a_page_too_small_to_read_is_kept_as_a_picture() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    drawn(&folder, "b.pdf", "1 0 0 rg 2 2 4 4 re f");
    let mut document = Document::load(folder.path("b.pdf")).unwrap();
    let page = document.page_iter().next().unwrap();
    let page = document
        .get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    let small = vec![0.into(), 0.into(), 8.into(), 8.into()];
    page.set("MediaBox", small.clone());
    page.set("CropBox", small);
    document.save(folder.path("c.pdf")).unwrap();
    let (document, pictures) = converted(&folder, "c.pdf");
    assert_eq!(pictures, 1);
    assert!(document.contains("Contact details"));
}

#[test]
fn empty_pages_stay_empty() {
    let folder = TestFolder::with(&[("agreement.pdf", "a.pdf")]);
    drawn(&folder, "b.pdf", "");
    let (document, _) = converted(&folder, "b.pdf");
    assert!(document.contains("Contact details"));
    assert_eq!(document.matches("<w:sectPr>").count(), 4);
}

#[test]
fn other_files_are_refused_and_cancelling_leaves_nothing() {
    let folder = TestFolder::with(&[
        ("agreement.pdf", "a.pdf"),
        ("ball.png", "b.png"),
        ("locked.pdf", "c.pdf"),
    ]);
    assert!(matches!(PdfToWord.plan(&[]), Err(ToolError::NoInputs)));
    assert!(PdfToWord.plan(&folder.paths(&["b.png"])).is_err());
    assert!(PdfToWord.plan(&folder.paths(&["c.pdf"])).is_err());
    let plan = PdfToWord.plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(PdfToWord.run(&plan, &stop, &cancel).is_err());
    assert_eq!(folder.names(), ["a.pdf", "b.png", "c.pdf"]);
}
