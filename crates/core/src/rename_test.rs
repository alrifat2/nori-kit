use std::path::Path;

use super::*;

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| Path::new("/nori-missing").join(name))
        .collect()
}

fn files(names: &[&str]) -> Vec<NamedItem> {
    let items = paths(names).into_iter().map(|path| NamedItem {
        path,
        is_folder: false,
    });
    items.collect()
}

#[test]
fn many_files_are_numbered_in_order_and_keep_their_extensions() {
    assert_eq!(
        renamed(&files(&["b.JPG", "a.png", "c"]), " Trip ").unwrap(),
        paths(&["Trip 1.JPG", "Trip 2.png", "Trip 3"])
    );
    let many = files(&["a.txt"; 12]);
    let names = renamed(&many, "Day").unwrap();
    assert_eq!(names[0], paths(&["Day 01.txt"])[0]);
    assert_eq!(names[11], paths(&["Day 12.txt"])[0]);
}

#[test]
fn one_file_takes_the_name_as_typed() {
    assert_eq!(
        renamed(&files(&["a.pdf"]), "v1.2 final").unwrap(),
        paths(&["v1.2 final.pdf"])
    );
}

#[test]
fn unusable_names_are_refused() {
    let one = files(&["a.pdf"]);
    for name in ["", "  ", "a/b", "a:b", ".hidden", &"x".repeat(300)] {
        assert!(renamed(&one, name).is_err(), "{name}");
    }
}

#[test]
fn a_dot_in_a_folder_name_is_not_an_extension() {
    let folder = NamedItem {
        path: PathBuf::from("/nori-missing/v1.2"),
        is_folder: true,
    };
    assert_eq!(renamed(&[folder], "v2").unwrap(), paths(&["v2"]));
}
