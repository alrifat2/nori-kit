use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use nori_core::{
    context::FileKind,
    tool::{CancelToken, ToolError},
};
use nori_platform_macos::{
    converter::{TextFormat, office_preview, rewrite_text},
    kind::file_kind,
    web_page::{Margins, Paper},
};
use regex::Regex;

use super::{
    fonts::office_fonts,
    is_package,
    markdown::page_from_markdown,
    page_breaks::{copy_with_marks, marks_to_breaks},
    shown_cells::copy_with_shown_cells,
    unreadable,
};
use crate::{
    data::{Cell, Sheet, read_sheets},
    docx::escaped,
    scratch::Scratch,
    text_file::read_text,
};

const PAGE_MARGIN: f64 = 72.0;
const SHEET_MARGIN: f64 = 36.0;
const TRUE_COLORS: &str = "*{-webkit-print-color-adjust:exact!important}";
const TRUE_SIZE: f64 = 1.25;
const DOCUMENT_STYLE: &str = "body{margin:0!important}body>div{width:auto!important;padding:0!important;min-height:0!important}";
const SLIDE_STYLE: &str = "html,body{margin:0!important;background:none!important}div.loading-slide{display:none!important}div.slide{margin:0!important;break-after:page;box-shadow:none!important}";
const SHEET_STYLE: &str = "body{margin:0!important}tr{break-inside:avoid}";
const TEXT_STYLE: &str = "body{margin:0}pre{margin:0;font:11px Menlo;line-height:1.45;white-space:pre-wrap;overflow-wrap:anywhere;tab-size:4}";
const TABLE_STYLE: &str = "table{border-collapse:collapse;font:10px 'Helvetica Neue'}td,th{border:0.5px solid #c8c8c8;padding:3px 6px;text-align:left;vertical-align:top;white-space:pre-wrap}th{background:#f2f2f2}td.number{text-align:right}h2{font:600 13px 'Helvetica Neue';margin:0 0 8px}";
const LETTER_WIDTH: f64 = 5.6;
const CELL_PADDING: f64 = 14.0;
const WIDEST_CELL: usize = 48;

static SLIDE_SIZE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"div\.slide, div\.loading-slide \{ width: ?([\d.]+)(?:px)?; ?height: ?([\d.]+)")
        .expect("the pattern is valid")
});
static SHEET_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<a href="([^"/]+\.html)"></a>"#).expect("the pattern is valid"));
static SHEET_WIDTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<table style="width:([\d.]+)"#).expect("the pattern is valid"));

pub struct PrintablePage {
    pub path: PathBuf,
    pub paper: Paper,
}

pub fn printable_pages(
    input: &Path,
    scratch: &Scratch,
    cancel: &CancelToken,
) -> Result<Vec<PrintablePage>, ToolError> {
    match file_kind(input) {
        FileKind::Word => word_pages(input, scratch, cancel),
        FileKind::Writing if has_extension(input, "doc") => {
            let page = previewed(input, input, scratch, cancel)?;
            restyled(&page, document_style(), Paper::usual(PAGE_MARGIN), |page| {
                page
            })
            .map(one)
        }
        FileKind::Writing => {
            let word = scratch.path("writing.docx");
            rewrite_text(input, &word, TextFormat::Word, &|| cancel.is_cancelled())
                .map_err(|error| unreadable(input, error))?;
            word_pages(&word, scratch, cancel)
        }
        FileKind::Slides => slide_pages(input, scratch, cancel),
        FileKind::Spreadsheet if has_extension(input, "ods") => table_pages(input, scratch),
        FileKind::Spreadsheet => sheet_pages(input, scratch, cancel),
        FileKind::Table => table_pages(input, scratch),
        FileKind::Markdown => {
            let page = page_from_markdown(&read_text(input)?, input);
            let path = scratch.write("markdown.html", page)?;
            Ok(one(PrintablePage {
                path,
                paper: Paper::usual(PAGE_MARGIN),
            }))
        }
        FileKind::Text => {
            let text = escaped_lines(&read_text(input)?);
            let page = format!(
                r#"<meta charset="utf-8"><style>{}{TEXT_STYLE}</style><pre>{text}</pre>"#,
                true_size(TRUE_SIZE)
            );
            Ok(one(PrintablePage {
                path: scratch.write("text.html", page)?,
                paper: Paper::usual(PAGE_MARGIN),
            }))
        }
        FileKind::WebPage => Ok(one(PrintablePage {
            path: fs::canonicalize(input).map_err(|error| ToolError::io(input, error))?,
            paper: Paper::usual(SHEET_MARGIN),
        })),
        _ => Err(ToolError::Unsupported(input.to_owned())),
    }
}

fn one(page: PrintablePage) -> Vec<PrintablePage> {
    vec![page]
}

fn has_extension(input: &Path, wanted: &str) -> bool {
    input
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
}

fn true_size(zoom: f64) -> String {
    format!("html{{zoom:{zoom}}}{TRUE_COLORS}")
}

fn document_style() -> String {
    format!("{}{}{DOCUMENT_STYLE}", true_size(TRUE_SIZE), office_fonts())
}

fn previewed(
    input: &Path,
    source: &Path,
    scratch: &Scratch,
    cancel: &CancelToken,
) -> Result<PathBuf, ToolError> {
    office_preview(source, scratch.folder(), &|| cancel.is_cancelled())
        .map_err(|error| unreadable(input, error))
}

fn restyled(
    page: &Path,
    style: String,
    paper: Paper,
    change: impl FnOnce(String) -> String,
) -> Result<PrintablePage, ToolError> {
    let failed = |error| ToolError::io(page, error);
    let mut content = change(fs::read_to_string(page).map_err(failed)?);
    let _ = write!(content, "<style>{style}</style>");
    fs::write(page, content).map_err(failed)?;
    Ok(PrintablePage {
        path: page.to_owned(),
        paper,
    })
}

fn word_pages(
    input: &Path,
    scratch: &Scratch,
    cancel: &CancelToken,
) -> Result<Vec<PrintablePage>, ToolError> {
    let marked = scratch.path("marked.docx");
    let copy = copy_with_marks(input, &marked).map_err(|error| unreadable(input, error))?;
    let page = previewed(input, &marked, scratch, cancel)?;
    let paper = copy.paper.unwrap_or_else(|| Paper::usual(PAGE_MARGIN));
    let page = restyled(&page, document_style(), paper, |page| {
        marks_to_breaks(&page, copy.letter)
    })?;
    Ok(one(page))
}

fn slide_pages(
    input: &Path,
    scratch: &Scratch,
    cancel: &CancelToken,
) -> Result<Vec<PrintablePage>, ToolError> {
    let page = previewed(input, input, scratch, cancel)?;
    let content = fs::read_to_string(&page).map_err(|error| ToolError::io(&page, error))?;
    let size = SLIDE_SIZE.captures(&content).and_then(|found| {
        let side = |index| found.get(index)?.as_str().parse::<f64>().ok();
        side(1).zip(side(2))
    });
    let (width, height) = size.unwrap_or((960.0, 540.0));
    let paper = Paper {
        width,
        height,
        margins: Margins::all(0.0),
    };
    let style = format!("{}{}{SLIDE_STYLE}", true_size(TRUE_SIZE), office_fonts());
    restyled(&page, style, paper, |page| page).map(one)
}

fn sheet_pages(
    input: &Path,
    scratch: &Scratch,
    cancel: &CancelToken,
) -> Result<Vec<PrintablePage>, ToolError> {
    let source = if is_package(input) {
        let copy = scratch.path("sheets.xlsx");
        copy_with_shown_cells(input, &copy).map_err(|error| unreadable(input, error))?;
        copy
    } else {
        input.to_owned()
    };
    let overview = previewed(input, &source, scratch, cancel)?;
    let content = fs::read_to_string(&overview).map_err(|error| ToolError::io(&overview, error))?;
    let mut sheets: Vec<_> = SHEET_LINK
        .captures_iter(&content)
        .map(|found| overview.with_file_name(&found[1]))
        .collect();
    if sheets.is_empty() {
        sheets.push(overview);
    }
    let mut pages = Vec::new();
    for sheet in sheets {
        cancel.check()?;
        let content = fs::read_to_string(&sheet).map_err(|error| ToolError::io(&sheet, error))?;
        if !content.contains("<td") && !content.contains("<img") {
            continue;
        }
        let width = SHEET_WIDTH
            .captures(&content)
            .and_then(|found| found[1].parse().ok())
            .unwrap_or(0.0);
        let (paper, zoom) = fitting(width);
        let style = format!("{}{}{SHEET_STYLE}", true_size(zoom), office_fonts());
        pages.push(restyled(&sheet, style, paper, |page| page)?);
    }
    if pages.is_empty() {
        return Err(ToolError::Failed("Nothing inside".into()));
    }
    Ok(pages)
}

fn fitting(width: f64) -> (Paper, f64) {
    let upright = Paper::usual(SHEET_MARGIN);
    let paper = if width > upright.room() {
        upright.turned()
    } else {
        upright
    };
    (paper, TRUE_SIZE * (paper.room() / width.max(1.0)).min(1.0))
}

fn table_pages(input: &Path, scratch: &Scratch) -> Result<Vec<PrintablePage>, ToolError> {
    let sheets = read_sheets(input)?;
    let is_named = sheets.len() > 1;
    let mut pages = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let (paper, zoom) = fitting(estimated_width(sheet));
        let name = if is_named {
            format!("<h2>{}</h2>", escaped(&sheet.name))
        } else {
            String::new()
        };
        let page = format!(
            r#"<!doctype html><meta charset="utf-8"><style>{}{SHEET_STYLE}{TABLE_STYLE}</style>{name}{}"#,
            true_size(zoom),
            table_from(sheet)
        );
        pages.push(PrintablePage {
            path: scratch.write(&format!("table-{index}.html"), page)?,
            paper,
        });
    }
    Ok(pages)
}

fn estimated_width(sheet: &Sheet) -> f64 {
    let mut widths = vec![0; sheet.width()];
    for row in &sheet.rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            let longest = cell.text().lines().map(|line| line.chars().count()).max();
            *width = (*width).max(longest.unwrap_or(0).min(WIDEST_CELL));
        }
    }
    let letters: usize = widths.iter().sum();
    letters as f64 * LETTER_WIDTH + widths.len() as f64 * CELL_PADDING
}

fn table_from(sheet: &Sheet) -> String {
    let mut table = String::from("<table>");
    let width = sheet.width();
    for (index, row) in sheet.rows.iter().enumerate() {
        table.push_str(if index == 0 { "<thead><tr>" } else { "<tr>" });
        for column in 0..width {
            let cell = row.get(column).unwrap_or(&Cell::Empty);
            let (start, end) = match cell {
                _ if index == 0 => ("<th>", "</th>"),
                Cell::Number(_) => (r#"<td class="number">"#, "</td>"),
                _ => ("<td>", "</td>"),
            };
            table.push_str(start);
            table.push_str(&escaped_lines(cell.text()));
            table.push_str(end);
        }
        table.push_str(if index == 0 { "</tr></thead>" } else { "</tr>" });
    }
    table.push_str("</table>");
    table
}

fn escaped_lines(text: &str) -> String {
    let lines = text.lines().map(|line| {
        let parts = line.split('\t').map(escaped);
        parts.collect::<Vec<_>>().join("\t")
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
#[path = "printable_test.rs"]
mod tests;
