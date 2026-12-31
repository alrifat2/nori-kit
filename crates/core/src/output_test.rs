use super::*;
use crate::test_dir::TestDir;

#[test]
fn names_avoid_existing_files_and_each_other() {
    let dir = TestDir::new();
    let input = dir.file("a.png", "");
    dir.file("a.heic", "");
    let mut names = OutputNames::default();
    assert_eq!(names.beside(&input, "heic"), dir.path().join("a 2.heic"));
    assert_eq!(
        names.beside(&dir.path().join("A.jpg"), "heic"),
        dir.path().join("A 3.heic")
    );
    assert_eq!(names.beside(&input, "png"), dir.path().join("a 2.png"));
    assert_eq!(dir.names(), ["a.heic", "a.png"]);
}

#[test]
fn publishing_never_overwrites() {
    let dir = TestDir::new();
    let destination = dir.path().join("a.txt");
    let mut outputs = StagedOutputs::default();
    let temporary = outputs.stage(&destination).unwrap();
    fs::write(temporary, "new").unwrap();
    dir.file("a.txt", "original");

    let published = outputs.publish().unwrap();

    assert_eq!(published, [dir.path().join("a 2.txt")]);
    assert_eq!(fs::read_to_string(&destination).unwrap(), "original");
    assert_eq!(fs::read_to_string(&published[0]).unwrap(), "new");
    assert_eq!(dir.names(), ["a 2.txt", "a.txt"]);
}

#[test]
fn dropping_staged_outputs_leaves_nothing() {
    let dir = TestDir::new();
    let mut outputs = StagedOutputs::default();
    outputs.stage(&dir.path().join("a.txt")).unwrap();
    assert_eq!(dir.names().len(), 1);
    drop(outputs);
    assert!(dir.names().is_empty());
}

#[test]
fn failed_publish_removes_the_whole_batch() {
    let dir = TestDir::new();
    let mut outputs = StagedOutputs::default();
    outputs.stage(&dir.path().join("a.txt")).unwrap();
    let second = outputs.stage(&dir.path().join("b.txt")).unwrap();
    fs::remove_file(second).unwrap();
    assert!(matches!(outputs.publish(), Err(ToolError::Io { .. })));
    assert!(dir.names().is_empty());
}

#[test]
fn folders_are_published_whole_beside_existing_ones() {
    let dir = TestDir::new();
    let wanted = dir.path().join("v1.2 Pages");
    fs::create_dir(&wanted).unwrap();
    fs::write(wanted.join("mine.txt"), "original").unwrap();
    let second = dir.path().join("v1.2 Pages 2");
    assert_eq!(OutputNames::default().folder(&wanted), second);

    let mut outputs = StagedOutputs::default();
    let temporary = outputs.stage_folder(&wanted).unwrap();
    fs::write(temporary.join("page.txt"), "new").unwrap();
    assert_eq!(outputs.publish().unwrap(), std::slice::from_ref(&second));

    assert_eq!(fs::read_to_string(second.join("page.txt")).unwrap(), "new");
    assert_eq!(fs::read_dir(&wanted).unwrap().count(), 1);
    assert_eq!(dir.names(), ["v1.2 Pages", "v1.2 Pages 2"]);
}

#[test]
fn unfinished_folders_are_removed_with_their_contents() {
    let dir = TestDir::new();
    let mut outputs = StagedOutputs::default();
    let first = outputs.stage_folder(&dir.path().join("a")).unwrap();
    fs::write(first.join("page.txt"), "new").unwrap();
    let second = outputs.stage_folder(&dir.path().join("b")).unwrap();
    fs::remove_dir(second).unwrap();
    assert!(matches!(outputs.publish(), Err(ToolError::Io { .. })));
    assert!(dir.names().is_empty());
}
