use std::{io::Cursor, os::unix::fs::symlink};

use zip::ZipArchive;

use super::*;
use crate::test_folder::TestFolder;

fn zipped(folder: &TestFolder, tool: ZipFiles, names: &[&str]) -> PathBuf {
    let plan = tool.plan(&folder.paths(names)).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    assert_eq!(outcome.outputs, [plan.files[0].output.clone()]);
    outcome.outputs[0].clone()
}

fn names(path: &Path) -> Vec<String> {
    let package = ZipArchive::new(File::open(path).unwrap()).unwrap();
    package
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect()
}

#[test]
fn a_folder_is_zipped_whole_without_finder_notes() {
    let folder = TestFolder::with(&[]);
    fs::create_dir_all(folder.path("v1.2/inner/empty")).unwrap();
    fs::write(folder.path("v1.2/inner/a.txt"), "words ".repeat(500)).unwrap();
    fs::write(folder.path("v1.2/.DS_Store"), "x").unwrap();
    symlink("inner/a.txt", folder.path("v1.2/link")).unwrap();
    let output = zipped(&folder, ZipFiles::default(), &["v1.2", "v1.2/inner"]);
    assert_eq!(output, folder.path("v1.2.zip"));
    assert_eq!(
        names(&output),
        [
            "v1.2/",
            "v1.2/inner/",
            "v1.2/inner/a.txt",
            "v1.2/inner/empty/",
            "v1.2/link"
        ]
    );
    assert!(fs::metadata(&output).unwrap().len() < 1500);
}

#[test]
fn files_with_the_same_name_are_all_kept() {
    let folder = TestFolder::with(&[]);
    for name in ["x", "y"] {
        fs::create_dir(folder.path(name)).unwrap();
        fs::write(folder.path(&format!("{name}/a.txt")), name).unwrap();
    }
    fs::write(folder.path("x/Archive.zip"), "taken").unwrap();
    let output = zipped(&folder, ZipFiles::default(), &["x/a.txt", "y/a.txt"]);
    assert_eq!(output, folder.path("x/Archive 2.zip"));
    assert_eq!(names(&output), ["a.txt", "a 2.txt"]);
}

#[test]
fn a_locked_zip_opens_only_with_its_password() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.txt"), "secret words").unwrap();
    let lock = |password: &str| ZipFiles {
        password: Some(password.into()),
    };
    assert!(lock("").plan(&folder.paths(&["a.txt"])).is_err());
    let output = zipped(&folder, lock("pass"), &["a.txt"]);
    assert_eq!(output, folder.path("a locked.zip"));
    let bytes = fs::read(output).unwrap();
    assert!(!bytes.windows(6).any(|part| part == b"secret"));
    let mut package = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert!(package.by_index(0).is_err());
    assert!(package.by_index_decrypt(0, b"wrong").is_err());
    let mut text = String::new();
    package
        .by_index_decrypt(0, b"pass")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "secret words");
}

#[test]
fn missing_files_fail_and_cancelling_leaves_nothing() {
    let folder = TestFolder::with(&[("ball.png", "a.png")]);
    let tool = ZipFiles::default();
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    assert!(tool.plan(&folder.paths(&["missing"])).is_err());
    let plan = tool.plan(&folder.paths(&["a.png"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        tool.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names(), ["a.png"]);
}
