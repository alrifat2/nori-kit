use super::*;
use crate::test_folder::TestFolder;

fn rewritten(folder: &TestFolder, format: TextFormat, name: &str) -> PathBuf {
    let tool = RewriteDocument { format };
    let plan = tool.plan(&folder.paths(&[name])).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    outcome.outputs[0].clone()
}

#[test]
fn word_files_become_plain_text() {
    let folder = TestFolder::with(&[("report.docx", "a.docx")]);
    let output = rewritten(&folder, TextFormat::Plain, "a.docx");
    assert_eq!(output, folder.path("a.txt"));
    let text = fs::read_to_string(output).unwrap();
    assert!(text.starts_with("Heading text") && text.contains("Closing words"));
}

#[test]
fn text_markdown_and_web_pages_become_word_files() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.txt"), b"Caf\xe9 plain").unwrap();
    fs::write(folder.path("b.md"), "# Café heading").unwrap();
    fs::write(folder.path("c.html"), "<p>Caf&eacute; page</p>").unwrap();
    for (name, words) in [
        ("a.txt", "Café plain"),
        ("b.md", "Café heading"),
        ("c.html", "Café page"),
    ] {
        let word = rewritten(&folder, TextFormat::Word, name);
        assert_eq!(word.extension().unwrap(), "docx");
        let word = word.file_name().unwrap().to_str().unwrap().to_owned();
        let text = rewritten(&folder, TextFormat::Plain, &word);
        assert_eq!(fs::read_to_string(text).unwrap().trim(), words);
    }
}

#[test]
fn pointless_conversions_and_cancelled_runs_leave_nothing() {
    let folder = TestFolder::with(&[("report.docx", "a.docx")]);
    let word = RewriteDocument {
        format: TextFormat::Word,
    };
    assert!(word.plan(&folder.paths(&["a.docx"])).is_err());
    let text = RewriteDocument {
        format: TextFormat::Plain,
    };
    let plan = text.plan(&folder.paths(&["a.docx"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        text.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names(), ["a.docx"]);
}
