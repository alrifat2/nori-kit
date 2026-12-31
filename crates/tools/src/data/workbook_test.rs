use std::{fs::File, io::Cursor};

use calamine::{Data, Reader, Xlsx};

use super::*;
use crate::test_folder::TestFolder;

#[test]
fn a_saved_workbook_reads_back_the_same() {
    let long_number = "12345678901234567890";
    let sheet = Sheet {
        name: "Sheet1".into(),
        rows: vec![
            vec![Cell::Text("id".into()), Cell::Text("note <&>".into())],
            vec![
                Cell::Number("1.5".into()),
                Cell::Text(" two\nlines ".into()),
            ],
            vec![Cell::Empty, Cell::Bool(false)],
            vec![Cell::Number(long_number.into())],
        ],
    };
    let mut bytes = Cursor::new(Vec::new());
    save_workbook(&sheet, &mut bytes).unwrap();
    let mut workbook = Xlsx::new(bytes).unwrap();
    let range = workbook.worksheet_range("Sheet1").unwrap();
    let rows: Vec<_> = range.rows().map(<[Data]>::to_vec).collect();
    let text = |value: &str| Data::String(value.into());
    assert_eq!(
        rows,
        [
            vec![text("id"), text("note <&>")],
            vec![Data::Float(1.5), text(" two\nlines ")],
            vec![Data::Empty, Data::Bool(false)],
            vec![text(long_number), Data::Empty],
        ]
    );
}

#[test]
fn quick_look_can_open_a_saved_workbook() {
    let folder = TestFolder::with(&[]);
    let sheet = Sheet {
        name: "Sheet1".into(),
        rows: vec![vec![Cell::Text("Region".into())]],
    };
    let path = folder.path("a.xlsx");
    save_workbook(&sheet, File::create(&path).unwrap()).unwrap();
    let page =
        nori_platform_macos::converter::office_preview(&path, path.parent().unwrap(), &|| false);
    assert!(
        std::fs::read_to_string(page.unwrap())
            .unwrap()
            .contains("Region")
    );
}

#[test]
fn columns_are_named_like_excel_names_them() {
    for (index, name) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
        assert_eq!(column_name(index), name);
    }
}
