use std::{
    fs::{self, File},
    io::Write,
};

use nori_core::tool::{CancelToken, Tool};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::*;
use crate::{files::zip::ZipFiles, test_folder::TestFolder};

fn make(folder: &TestFolder, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let path = folder.path(name);
    let mut package = ZipWriter::new(File::create(&path).unwrap());
    for (name, content) in files {
        let options = SimpleFileOptions::default();
        package.start_file(*name, options).unwrap();
        package.write_all(content.as_bytes()).unwrap();
    }
    package.finish().unwrap();
    path
}

fn shown(zip: &ZipInside) -> Vec<(&str, usize, u64)> {
    let items = zip.items.iter();
    items
        .map(|item| (&item.name[..], item.depth, item.bytes))
        .collect()
}

#[test]
fn folders_come_first_with_their_totals_and_nothing_is_written() {
    let folder = TestFolder::with(&[]);
    let zip = make(
        &folder,
        "a.zip",
        &[
            ("Zebra.txt", "four"),
            ("apple.txt", "a"),
            ("trip/day 10/c.txt", "cc"),
            ("trip/day 2/b.txt", "bbb"),
            ("trip/a.txt", "a"),
            ("__MACOSX/._z.txt", "noise"),
        ],
    );
    let inside = look_inside(&[zip]).unwrap();
    assert_eq!(
        shown(&inside.zips[0]),
        [
            ("trip", 0, 6),
            ("day 2", 1, 3),
            ("b.txt", 2, 3),
            ("day 10", 1, 2),
            ("c.txt", 2, 2),
            ("a.txt", 1, 1),
            ("apple.txt", 0, 1),
            ("Zebra.txt", 0, 4),
        ]
    );
    let folders = inside.zips[0].items.iter().filter(|item| item.is_folder);
    assert_eq!(folders.count(), 3);
    assert_eq!(inside.summary(), "5 files, 1 KB");
    assert_eq!(fs::read_dir(folder.path("")).unwrap().count(), 1);
}

#[test]
fn a_name_used_for_both_a_file_and_a_folder_is_shown_once() {
    let folder = TestFolder::with(&[]);
    let zip = make(
        &folder,
        "a.zip",
        &[("a", "x"), ("c/d", "x"), ("a/b", "x"), ("b", "x")],
    );
    let inside = look_inside(&[zip]).unwrap();
    let names: Vec<_> = inside.zips[0].items.iter().map(|item| &item.name).collect();
    assert_eq!(names, ["a", "b", "c", "d", "b"]);
}

#[test]
fn several_zips_are_kept_apart_and_counted_together() {
    let folder = TestFolder::with(&[]);
    let first = make(&folder, "a.zip", &[("a.txt", "a")]);
    let second = make(&folder, "b.zip", &[("b.txt", "b")]);
    let inside = look_inside(&[first.clone(), second.clone(), first.clone()]).unwrap();
    assert_eq!(inside.paths(), [first, second]);
    assert_eq!(shown(&inside.zips[1]), [("b.txt", 0, 1)]);
    assert_eq!(inside.files, 2);
}

#[test]
fn a_locked_zip_is_listed_without_its_password() {
    let folder = TestFolder::with(&[]);
    fs::write(folder.path("a.txt"), "words").unwrap();
    let tool = ZipFiles {
        password: Some("pass".into()),
    };
    let plan = tool.plan(&folder.paths(&["a.txt"])).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let inside = look_inside(&outcome.outputs).unwrap();
    assert!(inside.is_locked);
    assert_eq!(shown(&inside.zips[0]), [("a.txt", 0, 5)]);
    assert_eq!(inside.summary(), "1 file, 1 KB, locked");
}

#[test]
fn empty_damaged_and_other_files_are_refused() {
    let folder = TestFolder::with(&[]);
    let empty = make(&folder, "empty.zip", &[]);
    assert_eq!(
        look_inside(&[empty]).unwrap_err().to_string(),
        "Nothing inside"
    );
    fs::write(folder.path("bad.zip"), "not a zip").unwrap();
    assert_eq!(
        look_inside(&[folder.path("bad.zip")])
            .unwrap_err()
            .to_string(),
        "The zip is damaged"
    );
    fs::write(folder.path("a.txt"), "a").unwrap();
    assert!(matches!(
        look_inside(&[folder.path("a.txt")]),
        Err(ToolError::Unsupported(_))
    ));
    assert!(matches!(look_inside(&[]), Err(ToolError::NoInputs)));
}
