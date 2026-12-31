use super::*;
use crate::test_folder::TestFolder;

fn converted(format: TableFormat, inputs: &[PathBuf]) -> Outcome {
    let tool = ConvertTable { format };
    let plan = tool.plan(inputs).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let planned: Vec<_> = plan.files.into_iter().map(|file| file.output).collect();
    assert_eq!(outcome.outputs, planned);
    outcome
}

#[test]
fn a_table_becomes_json_and_excel_and_comes_back() {
    let folder = TestFolder::with(&[]);
    let csv = "id,name,price\n007,\"Tea, green\",1.5\n8,Milk,\n";
    fs::write(folder.path("a.csv"), csv).unwrap();
    fs::write(folder.path("a.json"), "taken").unwrap();
    converted(TableFormat::Json, &folder.paths(&["a.csv"]));
    let json = fs::read_to_string(folder.path("a 2.json")).unwrap();
    assert!(json.contains("\"id\": \"007\"") && json.contains("\"price\": 1.5"));
    assert!(json.contains("\"price\": null"));
    assert_eq!(fs::read(folder.path("a.json")).unwrap(), b"taken");

    converted(TableFormat::Excel, &folder.paths(&["a.csv"]));
    converted(TableFormat::Csv, &folder.paths(&["a.xlsx", "a 2.json"]));
    assert_eq!(fs::read_to_string(folder.path("a 2.csv")).unwrap(), csv);
    assert_eq!(fs::read_to_string(folder.path("a 2 2.csv")).unwrap(), csv);
}

#[test]
fn many_sheets_go_in_a_folder_with_safe_names() {
    let folder = TestFolder::with(&[("book.xlsx", "a.xlsx")]);
    let outcome = converted(TableFormat::Csv, &folder.paths(&["a.xlsx"]));
    assert_eq!(
        outcome.outputs,
        folder.paths(&["a CSV Sheets/Sales.csv", "a CSV Sheets/Notes-2026.csv"])
    );
    let notes = fs::read_to_string(&outcome.outputs[1]).unwrap();
    assert_eq!(notes, "\"a, b\",\"say \"\"hi\"\"\"\n,3\n");
    converted(TableFormat::Json, &folder.paths(&["a.xlsx"]));
}

#[test]
fn unsuitable_files_are_refused_and_cancelling_leaves_nothing() {
    let folder = TestFolder::with(&[("ball.png", "b.png")]);
    fs::write(folder.path("a.csv"), "a\n1\n").unwrap();
    let tool = ConvertTable {
        format: TableFormat::Csv,
    };
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    for name in ["a.csv", "b.png"] {
        assert!(tool.plan(&folder.paths(&[name])).is_err(), "{name}");
    }
    let tool = ConvertTable {
        format: TableFormat::Json,
    };
    let plan = tool.plan(&folder.paths(&["a.csv"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        tool.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names(), ["a.csv", "b.png"]);
}

#[test]
fn tables_excel_cannot_hold_are_refused_before_running() {
    let folder = TestFolder::with(&[]);
    fs::write(
        folder.path("a.csv"),
        format!("a\n{}\n", "x".repeat(LONGEST_CELL + 1)),
    )
    .unwrap();
    let tool = ConvertTable {
        format: TableFormat::Excel,
    };
    let error = tool.plan(&folder.paths(&["a.csv"])).unwrap_err();
    assert_eq!(error.to_string(), "Too big for Excel");
}
