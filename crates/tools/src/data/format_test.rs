use super::*;
use crate::test_folder::TestFolder;

#[test]
fn json_is_tidied_or_packed_beside_the_original() {
    let folder = TestFolder::with(&[]);
    let messy = "{\"b\":1.10,\n \"a\":[ ]}";
    fs::write(folder.path("a.json"), messy).unwrap();
    for (style, name, text) in [
        (
            JsonStyle::Tidy,
            "a tidy.json",
            "{\n  \"b\": 1.10,\n  \"a\": []\n}\n",
        ),
        (
            JsonStyle::Compact,
            "a compact.json",
            "{\"b\":1.10,\"a\":[]}",
        ),
    ] {
        let tool = FormatJson { style };
        let plan = tool.plan(&folder.paths(&["a.json"])).unwrap();
        assert_eq!(plan.files[0].output, folder.path(name));
        assert_eq!(plan.files[0].estimated_bytes, Some(text.len() as u64));
        tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        assert_eq!(fs::read_to_string(folder.path(name)).unwrap(), text);
    }
    assert_eq!(fs::read_to_string(folder.path("a.json")).unwrap(), messy);
}

#[test]
fn broken_json_and_other_files_are_refused() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.json"), "{\"a\": }").unwrap();
    fs::write(folder.path("b.txt"), "{}").unwrap();
    let tool = FormatJson {
        style: JsonStyle::Tidy,
    };
    let error = tool.plan(&folder.paths(&["a.json"])).unwrap_err();
    assert_eq!(error.to_string(), "Mistake on line 1");
    assert!(tool.plan(&folder.paths(&["b.txt"])).is_err());
    assert!(tool.plan(&[]).is_err());
}
