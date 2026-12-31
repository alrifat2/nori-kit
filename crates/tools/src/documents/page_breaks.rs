use std::{io, path::Path, sync::LazyLock};

use nori_platform_macos::web_page::{Margins, Paper};
use regex::Regex;

use super::package_copy::copy_package;

const DOCUMENT: &str = "word/document.xml";
const SETTINGS_END: &str = "</w:pPr>";
const TWIPS: f64 = 20.0;
const SHORTEST_SIDE: f64 = 72.0;
const LONGEST_SIDE: f64 = 5000.0;
const PRIVATE_LETTERS: std::ops::RangeInclusive<char> = '\u{e5c0}'..='\u{e5ff}';
const BREAK: &str = r#"<span style="display:block;break-after:page"></span>"#;

static TYPED_BREAK: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"<w:br\s[^>]*w:type="page"[^>]*?/>"#));
static BREAK_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"<w:pageBreakBefore(\s+w:val="(1|true|on)")?\s*/>"#));
static PAGE_SIZE: LazyLock<Regex> = LazyLock::new(|| pattern(r"<w:pgSz\s[^>]*>"));
static PAGE_MARGINS: LazyLock<Regex> = LazyLock::new(|| pattern(r"<w:pgMar\s[^>]*>"));

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is valid")
}

pub struct MarkedCopy {
    pub letter: char,
    pub paper: Option<Paper>,
}

pub fn copy_with_marks(input: &Path, output: &Path) -> io::Result<MarkedCopy> {
    let mut found = None;
    copy_package(
        input,
        output,
        |name| name == DOCUMENT,
        |document| {
            let letter = PRIVATE_LETTERS
                .into_iter()
                .find(|letter| !document.contains(*letter))
                .ok_or_else(|| io::Error::other("the page breaks cannot be marked"))?;
            found = Some(MarkedCopy {
                letter,
                paper: paper_of(document),
            });
            Ok(with_marks(document, letter))
        },
    )?;
    found.ok_or_else(|| io::Error::other("the document has no text"))
}

pub fn marks_to_breaks(page: &str, letter: char) -> String {
    page.replace(letter, BREAK)
        .replace(&format!("&#{};", u32::from(letter)), BREAK)
}

fn with_marks(document: &str, letter: char) -> String {
    let run = format!("<w:r><w:t>{letter}</w:t></w:r>");
    let document = TYPED_BREAK.replace_all(document, format!("<w:t>{letter}</w:t>"));
    let mut next_sections = document.split("<w:sectPr").skip(2).map(|section| {
        let section = section.split("</w:sectPr>").next().unwrap_or(section);
        section.contains(r#"<w:type w:val="continuous""#)
    });
    let mut marked = String::with_capacity(document.len());
    for paragraph in document.split_inclusive("</w:p>") {
        let Some((settings, text)) = paragraph.split_once(SETTINGS_END) else {
            marked.push_str(paragraph);
            continue;
        };
        marked.push_str(settings);
        marked.push_str(SETTINGS_END);
        if BREAK_BEFORE.is_match(settings) {
            marked.push_str(&run);
        }
        let ends_section = settings.contains("<w:sectPr") && next_sections.next() == Some(false);
        match text.strip_suffix("</w:p>").filter(|_| ends_section) {
            Some(text) => {
                marked.push_str(text);
                marked.push_str(&run);
                marked.push_str("</w:p>");
            }
            None => marked.push_str(text),
        }
    }
    marked
}

fn paper_of(document: &str) -> Option<Paper> {
    let size = PAGE_SIZE.find_iter(document).last()?.as_str();
    let side = |name| Some(points(size, name)?.clamp(SHORTEST_SIDE, LONGEST_SIDE));
    let (width, height) = (side("w")?, side("h")?);
    let margins = PAGE_MARGINS.find_iter(document).last();
    let margin = |name, side: f64| {
        let points = margins.and_then(|margins| points(margins.as_str(), name));
        points.unwrap_or(SHORTEST_SIDE).abs().min(side / 3.0)
    };
    Some(Paper {
        width,
        height,
        margins: Margins {
            top: margin("top", height),
            right: margin("right", width),
            bottom: margin("bottom", height),
            left: margin("left", width),
        },
    })
}

fn points(tag: &str, name: &str) -> Option<f64> {
    let (_, value) = tag.split_once(&format!(" w:{name}=\""))?;
    let (value, _) = value.split_once('"')?;
    Some(value.parse::<f64>().ok()? / TWIPS)
}

#[cfg(test)]
#[path = "page_breaks_test.rs"]
mod tests;
