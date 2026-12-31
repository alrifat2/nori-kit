use std::{collections::HashMap, fmt};

use nori_core::{
    json_text::{JsonStyle, restyled},
    table::field_names,
    tool::ToolError,
};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::value::RawValue;

use super::{Cell, Sheet};

struct Fields<'a>(Vec<(String, &'a RawValue)>);

impl<'de: 'a, 'a> Deserialize<'de> for Fields<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder;

        impl<'de> Visitor<'de> for InOrder {
            type Value = Vec<(String, &'de RawValue)>;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(fields)
            }
        }

        deserializer.deserialize_map(InOrder).map(Self)
    }
}

pub fn check_json(text: &str) -> Result<(), ToolError> {
    parsed::<&RawValue>(text).map(drop)
}

fn parsed<'a, T: Deserialize<'a>>(text: &'a str) -> Result<T, ToolError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| {
        ToolError::Failed(match error.line() {
            0 => "Not valid JSON".into(),
            line => format!("Mistake on line {line}"),
        })
    })
}

pub fn rows_from_json(text: &str) -> Result<Vec<Vec<Cell>>, ToolError> {
    let whole: &RawValue = parsed(text)?;
    let mut table = Table::default();
    for item in items(whole)? {
        let mut row = Vec::new();
        if item.get().starts_with('{') {
            flatten("", item, &mut row)?;
        } else {
            row.push(("value".to_owned(), cell(item)?));
        }
        table.add(row);
    }
    Ok(table.rows())
}

fn items(whole: &RawValue) -> Result<Vec<&RawValue>, ToolError> {
    if whole.get().starts_with('[') {
        return parsed(whole.get());
    }
    if !whole.get().starts_with('{') {
        return Err(ToolError::Failed("Not a list of items".into()));
    }
    let Fields(fields) = parsed(whole.get())?;
    let mut lists = fields
        .iter()
        .filter(|(_, value)| value.get().starts_with('['));
    match (lists.next(), lists.next()) {
        (Some((_, list)), None) if fields.len() == 1 => parsed(list.get()),
        _ => Ok(vec![whole]),
    }
}

fn flatten(prefix: &str, item: &RawValue, row: &mut Vec<(String, Cell)>) -> Result<(), ToolError> {
    let Fields(fields) = parsed(item.get())?;
    for (name, value) in fields {
        let name = format!("{prefix}{name}");
        if value.get().starts_with('{') {
            flatten(&format!("{name}."), value, row)?;
        } else {
            row.push((name, cell(value)?));
        }
    }
    Ok(())
}

fn cell(value: &RawValue) -> Result<Cell, ToolError> {
    let raw = value.get();
    Ok(match raw.as_bytes().first() {
        Some(b'"') => match parsed::<String>(raw)? {
            text if text.is_empty() => Cell::Empty,
            text => Cell::Text(text),
        },
        Some(b'n') | None => Cell::Empty,
        Some(b't') => Cell::Bool(true),
        Some(b'f') => Cell::Bool(false),
        Some(b'[' | b'{') => Cell::Text(restyled(raw, JsonStyle::Compact)),
        Some(_) => Cell::Number(raw.to_owned()),
    })
}

#[derive(Default)]
struct Table {
    names: Vec<String>,
    places: HashMap<String, usize>,
    rows: Vec<Vec<Cell>>,
}

impl Table {
    fn add(&mut self, fields: Vec<(String, Cell)>) {
        let mut row = vec![Cell::Empty; self.names.len()];
        for (name, cell) in fields {
            let next = self.names.len();
            let place = *self.places.entry(name.clone()).or_insert(next);
            if place == next {
                self.names.push(name);
                row.push(Cell::Empty);
            }
            row[place] = cell;
        }
        self.rows.push(row);
    }

    fn rows(self) -> Vec<Vec<Cell>> {
        if self.names.is_empty() {
            return Vec::new();
        }
        let width = self.names.len();
        let header = self.names.into_iter().map(Cell::Text).collect();
        let rows = self.rows.into_iter().map(|mut row| {
            row.resize(width, Cell::Empty);
            row
        });
        std::iter::once(header).chain(rows).collect()
    }
}

pub fn json_from_sheets(sheets: &[Sheet]) -> String {
    let text = match sheets {
        [sheet] => json_from_rows(sheet),
        sheets => {
            let parts = sheets
                .iter()
                .map(|sheet| format!("{}:{}", quoted(&sheet.name), json_from_rows(sheet)));
            format!("{{{}}}", parts.collect::<Vec<_>>().join(","))
        }
    };
    restyled(&text, JsonStyle::Tidy)
}

fn json_from_rows(sheet: &Sheet) -> String {
    let Some((header, rows)) = sheet.rows.split_first() else {
        return "[]".into();
    };
    let header: Vec<_> = header.iter().map(|cell| cell.text().to_owned()).collect();
    let names: Vec<_> = field_names(&header, sheet.width())
        .iter()
        .map(|name| quoted(name))
        .collect();
    let items = rows.iter().map(|row| {
        let fields = names.iter().enumerate().map(|(index, name)| {
            let value = match row.get(index).unwrap_or(&Cell::Empty) {
                Cell::Empty => "null".into(),
                Cell::Text(text) => quoted(text),
                Cell::Number(number) => number.clone(),
                Cell::Bool(value) => value.to_string(),
            };
            format!("{name}:{value}")
        });
        format!("{{{}}}", fields.collect::<Vec<_>>().join(","))
    });
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
#[path = "records_test.rs"]
mod tests;
