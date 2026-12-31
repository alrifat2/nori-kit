use std::{io::Write, time::Duration};

use zip::{ZipWriter, write::SimpleFileOptions};

use super::*;
use crate::{files::zip::ZipFiles, test_folder::TestFolder};

fn make(folder: &TestFolder, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let path = folder.path(name);
    let mut package = ZipWriter::new(File::create(&path).unwrap());
    for (name, content) in files {
        let options = SimpleFileOptions::default();
        if let Some(target) = content.strip_prefix("-> ") {
            package.add_symlink(*name, target, options).unwrap();
        } else {
            package.start_file(*name, options).unwrap();
            package.write_all(content.as_bytes()).unwrap();
        }
    }
    package.finish().unwrap();
    path
}

fn unzipped(input: &Path) -> Result<Vec<PathBuf>, ToolError> {
    let tool = UnzipFiles::default();
    let plan = tool.plan(&[input.to_owned()])?;
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default())?;
    Ok(outcome.outputs)
}

#[test]
fn loose_files_get_a_folder_and_a_single_item_does_not() {
    let folder = TestFolder::with(&[]);
    let noise = ("__MACOSX/._a.txt", "x");
    let loose = make(
        &folder,
        "loose.zip",
        &[("a.txt", "a"), ("b/c.txt", "c"), noise],
    );
    let wrapped = make(
        &folder,
        "wrapped.zip",
        &[("top/a.txt", "a"), ("top/b", "b"), noise],
    );
    let single = make(&folder, "single.zip", &[("a.txt", "a"), noise]);
    fs::write(folder.path("a.txt"), "taken").unwrap();
    assert_eq!(unzipped(&loose).unwrap(), [folder.path("loose")]);
    assert_eq!(fs::read(folder.path("loose/b/c.txt")).unwrap(), b"c");
    assert!(!folder.path("loose/__MACOSX").exists());
    assert_eq!(unzipped(&wrapped).unwrap(), [folder.path("top")]);
    assert_eq!(fs::read(folder.path("top/a.txt")).unwrap(), b"a");
    assert_eq!(unzipped(&single).unwrap(), [folder.path("a 2.txt")]);
    assert_eq!(fs::read(folder.path("a.txt")).unwrap(), b"taken");
}

#[test]
fn a_zipped_folder_comes_back_with_its_links_times_and_permissions() {
    let folder = TestFolder::with(&[]);
    fs::create_dir_all(folder.path("app/inner")).unwrap();
    let script = folder.path("app/inner/run.sh");
    fs::write(&script, "echo").unwrap();
    fs::set_permissions(&script, Permissions::from_mode(0o755)).unwrap();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    File::options()
        .write(true)
        .open(&script)
        .unwrap()
        .set_modified(time)
        .unwrap();
    symlink("inner/run.sh", folder.path("app/link")).unwrap();
    let tool = ZipFiles::default();
    let plan = tool.plan(&folder.paths(&["app"])).unwrap();
    tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    assert_eq!(
        unzipped(&folder.path("app.zip")).unwrap(),
        [folder.path("app 2")]
    );
    let details = fs::metadata(folder.path("app 2/link")).unwrap();
    assert_eq!(details.permissions().mode() & 0o777, 0o755);
    assert_eq!(details.modified().unwrap(), time);
    assert_eq!(
        fs::read_link(folder.path("app 2/link")).unwrap(),
        Path::new("inner/run.sh")
    );
}

#[test]
fn unsafe_names_and_links_are_refused_and_leave_nothing() {
    let folder = TestFolder::with(&[]);
    for (index, files) in [
        vec![("../out.txt", "x")],
        vec![("a", "x"), ("b/link", "-> ../../out")],
        vec![("a", "x"), ("link", "-> /etc")],
        vec![("a", "x"), ("b/c/link", "-> d/../../../..")],
    ]
    .iter()
    .enumerate()
    {
        let input = make(&folder, &format!("{index}.zip"), files);
        assert!(unzipped(&input).is_err(), "{files:?}");
    }
    assert_eq!(folder.names(), ["0.zip", "1.zip", "2.zip", "3.zip"]);
}

#[test]
fn a_locked_zip_asks_for_the_right_password() {
    let folder = TestFolder::with(&[("ball.png", "a.png")]);
    let lock = ZipFiles {
        password: Some("pass".into()),
    };
    let plan = lock.plan(&folder.paths(&["a.png"])).unwrap();
    lock.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let locked = folder.paths(&["a locked.zip"]);
    assert!(needs_password(&locked).unwrap());
    let refusal = |password: Option<&str>| {
        let password = password.map(String::from);
        let refused = UnzipFiles { password }.plan(&locked).unwrap_err();
        refused.to_string()
    };
    assert_eq!(refusal(None), "Needs its password");
    assert_eq!(refusal(Some("wrong")), "Wrong password");
    let tool = UnzipFiles {
        password: Some("pass".into()),
    };
    let plan = tool.plan(&locked).unwrap();
    tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    assert_eq!(
        fs::read(folder.path("a 2.png")).unwrap(),
        fs::read(folder.path("a.png")).unwrap()
    );
}

#[test]
fn names_that_differ_only_in_case_are_both_kept() {
    let folder = TestFolder::with(&[]);
    let input = make(&folder, "a.zip", &[("README", "1"), ("readme", "2")]);
    let output = unzipped(&input).unwrap().remove(0);
    assert_eq!(fs::read_dir(output).unwrap().count(), 2);
}

#[test]
fn damaged_and_other_files_are_refused() {
    let folder = TestFolder::with(&[("ball.png", "a.png")]);
    fs::write(folder.path("b.zip"), "not a zip").unwrap();
    for name in ["a.png", "b.zip", "missing.zip"] {
        let inputs = folder.paths(&[name]);
        assert!(UnzipFiles::default().plan(&inputs).is_err(), "{name}");
    }
    assert!(!needs_password(&[make(&folder, "c.zip", &[("a", "a")])]).unwrap());
}
