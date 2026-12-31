use std::{
    fmt::Write as _,
    io::{self, Seek, Write},
};

use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use super::{Cell, Sheet};
use crate::docx::escaped;

pub const MOST_ROWS: usize = 1_048_576;
pub const MOST_COLUMNS: usize = 16_384;
pub const LONGEST_CELL: usize = 32_767;
const EXACT_DIGITS: usize = 15;
const WIDEST_COLUMN: usize = 60;
const NARROWEST_COLUMN: usize = 8;
const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
const PACKAGE_LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const WORKBOOK: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const WORKBOOK_LINKS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="12"/><name val="Arial"/></font><font><b/><sz val="12"/><name val="Arial"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs></styleSheet>"#;
const SHEET_START: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#;

pub fn save_workbook(sheet: &Sheet, output: impl Write + Seek) -> io::Result<()> {
    let mut package = ZipWriter::new(output);
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PACKAGE_LINKS),
        ("xl/workbook.xml", WORKBOOK),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_LINKS),
        ("xl/styles.xml", STYLES),
    ] {
        package.start_file(name, packed)?;
        package.write_all(content.as_bytes())?;
    }
    package.start_file("xl/worksheets/sheet1.xml", packed.large_file(true))?;
    package.write_all(SHEET_START.as_bytes())?;
    let mut text = String::new();
    for (index, width) in column_widths(sheet).into_iter().enumerate() {
        let number = index + 1;
        let _ = write!(
            text,
            r#"<col min="{number}" max="{number}" width="{width}" customWidth="1"/>"#
        );
    }
    text.push_str("</cols><sheetData>");
    for (index, row) in sheet.rows.iter().enumerate() {
        write_row(&mut text, index, row);
        package.write_all(text.as_bytes())?;
        text.clear();
    }
    package.write_all(b"</sheetData></worksheet>")?;
    package.finish()?;
    Ok(())
}

fn write_row(text: &mut String, index: usize, row: &[Cell]) {
    let number = index + 1;
    let style = if index == 0 { r#" s="1""# } else { "" };
    let _ = write!(text, r#"<row r="{number}">"#);
    for (column, cell) in row.iter().enumerate() {
        let place = format!("{}{number}", column_name(column));
        let _ = match cell {
            Cell::Empty => Ok(()),
            Cell::Number(value) if stays_exact(value) => {
                write!(text, r#"<c r="{place}"{style}><v>{value}</v></c>"#)
            }
            Cell::Bool(value) => {
                let value = u8::from(*value);
                write!(text, r#"<c r="{place}"{style} t="b"><v>{value}</v></c>"#)
            }
            Cell::Text(value) | Cell::Number(value) => write!(
                text,
                r#"<c r="{place}"{style} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                cell_text(value)
            ),
        };
    }
    text.push_str("</row>");
}

fn stays_exact(number: &str) -> bool {
    number.contains(['.', 'e', 'E'])
        || number.trim_start_matches('-').trim_end_matches('0').len() <= EXACT_DIGITS
}

fn cell_text(text: &str) -> String {
    let lines = text.lines().map(|line| {
        let parts = line.split('\t').map(escaped);
        parts.collect::<Vec<_>>().join("\t")
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn column_name(mut index: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(char::from(b'A' + (index % 26) as u8));
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    name.iter().rev().collect()
}

fn column_widths(sheet: &Sheet) -> Vec<usize> {
    let mut widths = vec![NARROWEST_COLUMN; sheet.width().max(1)];
    for row in &sheet.rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            let longest = cell.text().lines().map(|line| line.chars().count()).max();
            *width = (*width).max(longest.unwrap_or(0) + 2).min(WIDEST_COLUMN);
        }
    }
    widths
}

#[cfg(test)]
#[path = "workbook_test.rs"]
mod tests;
