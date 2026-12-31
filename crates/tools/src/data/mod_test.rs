use std::fs;

use super::*;
use crate::test_folder::TestFolder;

fn text(value: &str) -> Cell {
    Cell::Text(value.into())
}

fn number(value: &str) -> Cell {
    Cell::Number(value.into())
}

#[test]
fn delimited_files_keep_codes_as_text_and_quoted_lines_together() {
    let folder = TestFolder::with(&[]);
    let path = folder.path("a.csv");
    fs::write(
        &path,
        "code;price;note\n007;1.50;\"two\nlines; here\"\n12;;\n",
    )
    .unwrap();
    let sheets = read_sheets(&path).unwrap();
    assert_eq!(sheets.len(), 1);
    assert_eq!(
        sheets[0].rows[1..],
        [
            vec![text("007"), number("1.50"), text("two\nlines; here")],
            vec![number("12"), Cell::Empty, Cell::Empty],
        ]
    );
}

#[test]
fn workbooks_give_every_filled_sheet_with_readable_dates() {
    let folder = TestFolder::with(&[("book.xlsx", "a.xlsx")]);
    let sheets = read_sheets(&folder.path("a.xlsx")).unwrap();
    let names: Vec<_> = sheets.iter().map(|sheet| sheet.name.as_str()).collect();
    assert_eq!(names, ["Sales", "Notes/2026"]);
    assert_eq!(
        sheets[0].rows[1],
        [
            text("Region 0"),
            number("10.5"),
            text("2026-01-01"),
            Cell::Bool(true)
        ]
    );
    assert_eq!(sheets[0].rows[2][2], text("2026-01-02 14:30:00"));
}

#[test]
fn empty_and_damaged_files_are_refused() {
    let folder = TestFolder::with(&[("ball.png", "c.png")]);
    fs::write(folder.path("a.csv"), "").unwrap();
    fs::write(folder.path("b.xlsx"), "not a workbook").unwrap();
    for name in ["a.csv", "b.xlsx", "c.png"] {
        assert!(read_sheets(&folder.path(name)).is_err(), "{name}");
    }
}

#[test]
fn numbers_are_shown_with_the_digits_excel_shows() {
    for (value, shown) in [
        (0.1 + 0.2, "0.3"),
        (1200.0, "1200"),
        (-3.25, "-3.25"),
        (123456789012.0, "123456789012"),
        (1e25, "1e25"),
    ] {
        assert_eq!(shown_number(value), shown);
    }
}
