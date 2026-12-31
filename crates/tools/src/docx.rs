use std::{
    fmt::Write as _,
    io::{self, Seek, Write},
};

use nori_core::reflow::{Align, Block, PageFlow, Paragraph, TextSpan};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const TWIPS: f32 = 20.0;
const EMUS: f32 = 12_700.0;
const LONGEST_PAGE: f32 = 1584.0;
const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/></Types>"#;
const PACKAGE_LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="Arial" w:cs="Arial"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:before="0" w:after="0"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style></w:styles>"#;
const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>"#;
const DOCUMENT_START: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>"#;
const PICTURE_LINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Default)]
pub struct WordFile {
    body: String,
    pictures: Vec<Vec<u8>>,
    section: Option<String>,
}

impl WordFile {
    pub fn add_page(&mut self, page: &PageFlow, pictures: Vec<Vec<u8>>) {
        if let Some(section) = self.section.take() {
            let _ = write!(
                self.body,
                r#"<w:p><w:pPr><w:spacing w:line="20" w:lineRule="exact"/><w:rPr><w:sz w:val="2"/></w:rPr>{section}</w:pPr></w:p>"#
            );
        }
        let first_picture = self.pictures.len();
        self.pictures.extend(pictures);
        let margins = page.margins;
        let room = (
            (page.width - margins.left - margins.right).max(1.0),
            (page.height - margins.top - margins.bottom).max(1.0),
        );
        for block in &page.blocks {
            match block {
                Block::Paragraph(paragraph) => write_paragraph(&mut self.body, paragraph),
                Block::Picture {
                    index,
                    indent,
                    above,
                    width,
                    height,
                } => {
                    let shrink = (room.0 / width).min(room.1 / height).min(1.0);
                    let indent = indent.min(room.0 - width * shrink).max(0.0);
                    let size = (width * shrink, height * shrink);
                    let number = first_picture + index + 1;
                    write_picture(&mut self.body, number, size, indent, *above);
                }
            }
        }
        self.section = Some(section(page));
    }

    pub fn save(self, output: impl Write + Seek) -> io::Result<()> {
        let mut package = ZipWriter::new(output);
        let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut links = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#,
        );
        for number in 1..=self.pictures.len() {
            let _ = write!(
                links,
                r#"<Relationship Id="picture{number}" Type="{PICTURE_LINK}/image" Target="media/picture{number}.jpg"/>"#
            );
        }
        links.push_str("</Relationships>");
        let section = self.section.unwrap_or_default();
        let document = format!(
            "{DOCUMENT_START}{}{section}</w:body></w:document>",
            self.body
        );
        for (name, content) in [
            ("[Content_Types].xml", CONTENT_TYPES),
            ("_rels/.rels", PACKAGE_LINKS),
            ("word/document.xml", &document),
            ("word/styles.xml", STYLES),
            ("word/settings.xml", SETTINGS),
            ("word/_rels/document.xml.rels", &links),
        ] {
            package.start_file(name, packed)?;
            package.write_all(content.as_bytes())?;
        }
        for (index, picture) in self.pictures.iter().enumerate() {
            package.start_file(format!("word/media/picture{}.jpg", index + 1), stored)?;
            package.write_all(picture)?;
        }
        package.finish()?;
        Ok(())
    }
}

fn twips(points: f32) -> i32 {
    (points * TWIPS).round() as i32
}

fn section(page: &PageFlow) -> String {
    let (width, height) = (page.width.min(LONGEST_PAGE), page.height.min(LONGEST_PAGE));
    let turned = if width > height {
        r#" w:orient="landscape""#
    } else {
        ""
    };
    let margins = page.margins;
    format!(
        r#"<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="{}" w:h="{}"{turned}/><w:pgMar w:top="{}" w:right="{}" w:bottom="{}" w:left="{}" w:header="0" w:footer="0" w:gutter="0"/></w:sectPr>"#,
        twips(width),
        twips(height),
        twips(margins.top),
        twips(margins.right),
        twips(margins.bottom),
        twips(margins.left),
    )
}

fn write_paragraph(body: &mut String, paragraph: &Paragraph) {
    body.push_str(r#"<w:p><w:pPr><w:widowControl w:val="0"/>"#);
    if !paragraph.tabs.is_empty() {
        body.push_str("<w:tabs>");
        for tab in &paragraph.tabs {
            let _ = write!(body, r#"<w:tab w:val="left" w:pos="{}"/>"#, twips(*tab));
        }
        body.push_str("</w:tabs>");
    }
    let _ = write!(body, r#"<w:spacing w:before="{}""#, twips(paragraph.above));
    if let Some(pitch) = paragraph.pitch {
        let _ = write!(body, r#" w:line="{}" w:lineRule="atLeast""#, twips(pitch));
    }
    let _ = write!(body, r#"/><w:ind w:left="{}""#, twips(paragraph.indent));
    let first = twips(paragraph.first_indent);
    match first {
        0 => {}
        1.. => {
            let _ = write!(body, r#" w:firstLine="{first}""#);
        }
        _ => {
            let _ = write!(body, r#" w:hanging="{}""#, -first);
        }
    }
    let align = match paragraph.align {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justified => "both",
    };
    let _ = write!(body, r#"/><w:jc w:val="{align}"/></w:pPr>"#);
    for span in &paragraph.spans {
        write_span(body, span);
    }
    body.push_str("</w:p>");
}

fn write_span(body: &mut String, span: &TextSpan) {
    let style = &span.style;
    let font = escaped(&style.font);
    let _ = write!(
        body,
        r#"<w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:eastAsia="{font}" w:cs="{font}"/>"#
    );
    if style.is_bold {
        body.push_str("<w:b/><w:bCs/>");
    }
    if style.is_italic {
        body.push_str("<w:i/><w:iCs/>");
    }
    let [red, green, blue] = style.color;
    let size = (style.size * 2.0).round().clamp(2.0, 3276.0) as u32;
    let _ = write!(
        body,
        r#"<w:color w:val="{red:02X}{green:02X}{blue:02X}"/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr>"#
    );
    for (index, part) in span.text.split('\t').enumerate() {
        if index > 0 {
            body.push_str("<w:tab/>");
        }
        if !part.is_empty() {
            let part = escaped(part);
            let _ = write!(body, r#"<w:t xml:space="preserve">{part}</w:t>"#);
        }
    }
    body.push_str("</w:r>");
}

fn write_picture(
    body: &mut String,
    number: usize,
    (width, height): (f32, f32),
    indent: f32,
    above: f32,
) {
    let (wide, tall) = ((width * EMUS) as i64, (height * EMUS) as i64);
    let _ = write!(
        body,
        r#"<w:p><w:pPr><w:widowControl w:val="0"/><w:spacing w:before="{}"/><w:ind w:left="{}"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{wide}" cy="{tall}"/><wp:docPr id="{number}" name="Picture {number}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{number}" name="picture{number}.jpg"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="picture{number}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{wide}" cy="{tall}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
        twips(above),
        twips(indent),
    );
}

pub(crate) fn escaped(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\u{fffe}' | '\u{ffff}' => {}
            letter if letter.is_control() => {}
            letter => safe.push(letter),
        }
    }
    safe
}

#[cfg(test)]
#[path = "docx_test.rs"]
mod tests;
