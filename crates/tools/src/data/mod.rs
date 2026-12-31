use std::path::Path;

use calamine::{Data, Reader, open_workbook_auto};
use nori_core::{
    context::FileKind,
    table::{delimiter_of, is_exact_number},
    tool::ToolError,
};
use nori_platform_macos::kind::file_kind;

use crate::text_file::read_text;

pub mod convert;
pub mod format;
mod records;
mod workbook;

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(String),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

impl Sheet {
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }
}

impl Cell {
    pub fn text(&self) -> &str {
        match self {
            Self::Empty => "",
            Self::Text(text) | Self::Number(text) => text,
            Self::Bool(true) => "true",
            Self::Bool(false) => "false",
        }
    }
}

pub fn read_sheets(input: &Path) -> Result<Vec<Sheet>, ToolError> {
    let sheets = match file_kind(input) {
        FileKind::Table => vec![Sheet {
            name: "Sheet1".into(),
            rows: read_delimited(&read_text(input)?)?,
        }],
        FileKind::Json => vec![Sheet {
            name: "Sheet1".into(),
            rows: records::rows_from_json(&read_text(input)?)?,
        }],
        FileKind::Spreadsheet => read_workbook(input)?,
        _ => return Err(ToolError::Unsupported(input.to_owned())),
    };
    let filled: Vec<_> = sheets
        .into_iter()
        .filter(|sheet| !sheet.rows.is_empty())
        .collect();
    if filled.is_empty() {
        return Err(ToolError::Failed("Nothing inside".into()));
    }
    Ok(filled)
}

fn read_delimited(text: &str) -> Result<Vec<Vec<Cell>>, ToolError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter_of(text))
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|_| ToolError::Failed("The table is damaged".into()))?;
        rows.push(record.iter().map(typed).collect());
    }
    Ok(rows)
}

fn typed(text: &str) -> Cell {
    if text.is_empty() {
        Cell::Empty
    } else if is_exact_number(text) {
        Cell::Number(text.to_owned())
    } else {
        Cell::Text(text.to_owned())
    }
}

fn read_workbook(input: &Path) -> Result<Vec<Sheet>, ToolError> {
    let unreadable = |error: calamine::Error| {
        eprintln!("The spreadsheet cannot be read: {error}");
        ToolError::Failed("Can't read this file".into())
    };
    let mut workbook = open_workbook_auto(input).map_err(unreadable)?;
    let mut sheets = Vec::new();
    for name in workbook.sheet_names() {
        let Some(range) = workbook.worksheet_range(&name).ok() else {
            continue;
        };
        let rows = range
            .rows()
            .map(|row| row.iter().map(cell).collect())
            .collect();
        sheets.push(Sheet { name, rows });
    }
    Ok(sheets)
}

fn cell(data: &Data) -> Cell {
    match data {
        Data::Empty => Cell::Empty,
        Data::Int(number) => Cell::Number(number.to_string()),
        Data::Float(number) => Cell::Number(shown_number(*number)),
        Data::Bool(value) => Cell::Bool(*value),
        Data::String(text) if text.is_empty() => Cell::Empty,
        Data::String(text) | Data::DateTimeIso(text) | Data::DurationIso(text) => {
            Cell::Text(text.clone())
        }
        Data::DateTime(moment) if moment.is_duration() => {
            let seconds = (moment.as_f64() * 86_400.0).round() as i64;
            let (minutes, second) = (seconds / 60, seconds % 60);
            Cell::Text(format!("{}:{:02}:{second:02}", minutes / 60, minutes % 60))
        }
        Data::DateTime(moment) => {
            let (year, month, day, hour, minute, second, _) = moment.to_ymd_hms_milli();
            let date = format!("{year:04}-{month:02}-{day:02}");
            let time = format!("{hour:02}:{minute:02}:{second:02}");
            Cell::Text(match (moment.as_f64() < 1.0, time.as_str()) {
                (true, _) => time,
                (false, "00:00:00") => date,
                (false, _) => format!("{date} {time}"),
            })
        }
        Data::Error(error) => Cell::Text(error.to_string()),
    }
}

fn shown_number(number: f64) -> String {
    let rounded = format!("{number:.14e}").parse().unwrap_or(number);
    if rounded.abs() < 1e21 {
        rounded.to_string()
    } else {
        format!("{rounded:e}")
    }
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
