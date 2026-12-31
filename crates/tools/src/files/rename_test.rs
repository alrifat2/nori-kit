use super::*;
use crate::test_folder::TestFolder;

fn folder(names: &[&str]) -> TestFolder {
    let folder = TestFolder::with(&[]);
    for name in names {
        fs::write(folder.path(name), name).unwrap();
    }
    folder
}

fn tool(name: &str) -> RenameFiles {
    RenameFiles { name: name.into() }
}

#[test]
fn files_trade_names_without_losing_anything() {
    let folder = folder(&["Trip 2.txt", "Trip 1.txt", "other.JPG"]);
    let inputs = folder.paths(&["Trip 2.txt", "Trip 1.txt", "other.JPG"]);
    let plan = tool("Trip").plan(&inputs).unwrap();
    assert_eq!(plan.summary, "3 items renamed");
    assert_eq!(folder.names(), ["Trip 1.txt", "Trip 2.txt", "other.JPG"]);
    tool("Trip")
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    let read = |name: &str| fs::read_to_string(folder.path(name)).unwrap();
    assert_eq!(folder.names(), ["Trip 1.txt", "Trip 2.txt", "Trip 3.JPG"]);
    assert_eq!(read("Trip 1.txt"), "Trip 2.txt");
    assert_eq!(read("Trip 2.txt"), "Trip 1.txt");
}

#[test]
fn only_the_case_can_change() {
    let folder = folder(&["photo.txt"]);
    let plan = tool("Photo").plan(&folder.paths(&["photo.txt"])).unwrap();
    tool("Photo")
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(folder.names(), ["Photo.txt"]);
}

#[test]
fn taken_and_unusable_names_are_refused() {
    let folder = folder(&["a.txt", "b.txt"]);
    let refusal = |name: &str| {
        let refused = tool(name).plan(&folder.paths(&["a.txt"])).unwrap_err();
        refused.to_string()
    };
    assert_eq!(refusal("b"), "b.txt already exists");
    assert_eq!(refusal("a"), "That's the name already");
    assert_eq!(refusal(""), "Type a name");
    assert!(tool("x").plan(&[]).is_err());
    assert!(tool("x").plan(&folder.paths(&["missing"])).is_err());
}

#[test]
fn a_rename_that_cannot_finish_puts_everything_back() {
    let folder = folder(&["a.txt", "b.txt"]);
    let inputs = folder.paths(&["a.txt", "b.txt"]);
    let before = ["Trip 2.txt", "a.txt", "b.txt"];
    let plan = tool("Trip").plan(&inputs).unwrap();
    fs::write(folder.path("Trip 2.txt"), "new").unwrap();
    let error = tool("Trip")
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap_err();
    assert_eq!(error.to_string(), "Trip 2.txt already exists");
    assert_eq!(folder.names(), before);
    let cancel = CancelToken::default();
    let stop = |done: f32| {
        if done >= 0.5 {
            cancel.cancel();
        }
    };
    assert!(tool("Trip").run(&plan, &stop, &cancel).is_err());
    assert_eq!(folder.names(), before);
}
