use std::io::{Cursor, Read};

use nori_core::reflow::{Margins, TextStyle};
use zip::ZipArchive;

use super::*;

fn page(blocks: Vec<Block>) -> PageFlow {
    PageFlow {
        width: 612.0,
        height: 792.0,
        margins: Margins {
            left: 72.0,
            top: 72.0,
            right: 72.0,
            bottom: 36.0,
        },
        blocks,
    }
}

fn paragraph(text: &str) -> Paragraph {
    Paragraph {
        spans: vec![TextSpan {
            text: text.into(),
            style: TextStyle {
                font: "Open Sans".into(),
                size: 10.5,
                is_bold: true,
                is_italic: false,
                color: [255, 0, 10],
            },
        }],
        align: Align::Justified,
        indent: 18.0,
        first_indent: -18.0,
        above: 6.0,
        pitch: Some(14.0),
        tabs: vec![100.0],
    }
}

fn saved(word: WordFile) -> ZipArchive<Cursor<Vec<u8>>> {
    let mut bytes = Cursor::new(Vec::new());
    word.save(&mut bytes).unwrap();
    ZipArchive::new(bytes).unwrap()
}

fn part(package: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> String {
    let mut text = String::new();
    let mut file = package.by_name(name).unwrap();
    file.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn text_keeps_its_look_and_place() {
    let mut word = WordFile::default();
    let text = "Fish & <chips>\t\"now\"\u{7}";
    word.add_page(&page(vec![Block::Paragraph(paragraph(text))]), Vec::new());
    let document = part(&mut saved(word), "word/document.xml");
    for expected in [
        r#"<w:t xml:space="preserve">Fish &amp; &lt;chips&gt;</w:t><w:tab/>"#,
        r#"<w:t xml:space="preserve">&quot;now&quot;</w:t>"#,
        r#"w:ascii="Open Sans""#,
        r#"<w:b/><w:bCs/><w:color w:val="FF000A"/><w:sz w:val="21"/>"#,
        r#"<w:tab w:val="left" w:pos="2000"/>"#,
        r#"<w:spacing w:before="120" w:line="280" w:lineRule="atLeast"/>"#,
        r#"<w:ind w:left="360" w:hanging="360"/><w:jc w:val="both"/>"#,
        r#"<w:pgSz w:w="12240" w:h="15840"/>"#,
    ] {
        assert!(document.contains(expected), "{expected} in {document}");
    }
    assert!(!document.contains("<w:i/>"));
}

#[test]
fn every_page_is_a_section_with_its_own_pictures() {
    let picture = |width| Block::Picture {
        index: 0,
        indent: 400.0,
        above: 0.0,
        width,
        height: 50.0,
    };
    let mut word = WordFile::default();
    word.add_page(&page(vec![picture(100.0)]), vec![vec![1]]);
    word.add_page(&page(Vec::new()), Vec::new());
    word.add_page(&page(vec![picture(936.0)]), vec![vec![2]]);
    let mut package = saved(word);
    let document = part(&mut package, "word/document.xml");
    assert_eq!(document.matches("<w:sectPr>").count(), 3);
    assert!(document.ends_with("</w:sectPr></w:body></w:document>"));
    assert!(document.contains(r#"<w:ind w:left="7360"/>"#));
    assert!(document.contains(r#"r:embed="picture1""#));
    assert!(document.contains(r#"r:embed="picture2""#));
    assert!(document.contains(r#"<wp:extent cx="5943600""#));
    let links = part(&mut package, "word/_rels/document.xml.rels");
    assert!(links.contains(r#"Id="picture2""#));
    let mut stored = Vec::new();
    let mut file = package.by_name("word/media/picture2.jpg").unwrap();
    file.read_to_end(&mut stored).unwrap();
    assert_eq!(stored, [2]);
}
