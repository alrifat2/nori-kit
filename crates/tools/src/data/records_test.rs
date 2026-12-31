use super::*;

fn texts(rows: Vec<Vec<Cell>>) -> Vec<String> {
    let rows = rows.iter().map(|row| {
        let cells: Vec<_> = row.iter().map(Cell::text).collect();
        cells.join("|")
    });
    rows.collect()
}

#[test]
fn objects_become_rows_with_columns_in_the_order_they_appear() {
    let json = r#"[
        {"name": "Tea", "price": 1.50, "size": {"cup": "small", "ml": 200}},
        {"price": 2, "name": "Café \"au lait\"", "tags": ["hot", {"a": 1}], "sold": true},
        {"name": null}
    ]"#;
    assert_eq!(
        texts(rows_from_json(json).unwrap()),
        [
            "name|price|size.cup|size.ml|tags|sold",
            "Tea|1.50|small|200||",
            "Café \"au lait\"|2|||[\"hot\",{\"a\":1}]|true",
            "|||||",
        ]
    );
}

#[test]
fn wrapped_lists_single_objects_and_plain_values_work_too() {
    for (json, rows) in [
        (r#"{"items": [{"a": 1}, {"a": 2}]}"#, vec!["a", "1", "2"]),
        (r#"{"a": 1, "b": [1, 2]}"#, vec!["a|b", "1|[1,2]"]),
        (r#"["x", 3, false]"#, vec!["value", "x", "3", "false"]),
        ("[]", vec![]),
    ] {
        assert_eq!(texts(rows_from_json(json).unwrap()), rows, "{json}");
    }
    assert!(rows_from_json("3").is_err());
}

#[test]
fn mistakes_name_their_line() {
    let error = check_json("{\n\"a\": 1,\n}").unwrap_err();
    assert_eq!(error.to_string(), "Mistake on line 3");
}

#[test]
fn rows_become_objects_and_sheets_keep_their_names() {
    let sheet = |name: &str| Sheet {
        name: name.into(),
        rows: vec![
            vec![Cell::Text("id".into()), Cell::Empty],
            vec![Cell::Text("007".into()), Cell::Number("1.50".into())],
            vec![Cell::Bool(true)],
        ],
    };
    assert_eq!(
        restyled(&json_from_sheets(&[sheet("a")]), JsonStyle::Compact),
        r#"[{"id":"007","column 2":1.50},{"id":true,"column 2":null}]"#
    );
    let both = restyled(
        &json_from_sheets(&[sheet("a"), sheet("b \"2\"")]),
        JsonStyle::Compact,
    );
    assert!(both.starts_with(r#"{"a":[{"id""#) && both.contains(r#","b \"2\"":["#));
    check_json(&both).unwrap();
}
