use super::*;
use crate::test_folder::TestFolder;

fn names(path: &Path) -> Vec<String> {
    let package = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut names: Vec<_> = package
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    names.sort();
    names
}

fn part(path: &Path, name: &str) -> String {
    let mut package = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    package
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn pictures_shrink_and_every_link_still_finds_them() {
    let folder = TestFolder::with(&[("deck.pptx", "a.pptx")]);
    let input = folder.path("a.pptx");
    let plan = CompressOffice.plan(std::slice::from_ref(&input)).unwrap();
    assert_eq!(plan.files[0].output, folder.path("a compressed.pptx"));
    let outcome = CompressOffice
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    let output = &outcome.outputs[0];
    let size = fs::metadata(output).unwrap().len();
    assert_eq!(plan.files[0].estimated_bytes, Some(size));
    assert!(size < fs::metadata(&input).unwrap().len());
    assert_eq!(names(output).len(), names(&input).len());
    let pictures: Vec<_> = names(output)
        .into_iter()
        .filter(|name| name.contains("/media/"))
        .collect();
    assert!(pictures.iter().all(|name| name.ends_with(".jpeg")));
    let links = names(output)
        .into_iter()
        .filter(|name| name.ends_with(".rels"))
        .map(|name| part(output, &name))
        .collect::<String>();
    assert!(!links.contains(".png\"") && links.contains(&file_name(&pictures[0])));
    assert_eq!(
        part(output, "[Content_Types].xml")
            .matches("\"jpeg\"")
            .count(),
        1
    );
}

#[test]
fn small_old_and_other_files_are_refused() {
    let folder = TestFolder::with(&[("report.docx", "a.docx"), ("ball.png", "b.png")]);
    fs::write(folder.path("c.ppt"), "old").unwrap();
    let refusal = |name: &str| {
        let refused = CompressOffice.plan(&folder.paths(&[name])).unwrap_err();
        refused.to_string()
    };
    assert_eq!(refusal("a.docx"), "Already small");
    assert_eq!(refusal("c.ppt"), "Newer Office files only");
    assert!(refusal("b.png").starts_with("unsupported"));
}

#[test]
fn see_through_pictures_are_left_alone() {
    let folder = TestFolder::with(&[("transparent.png", "a.png")]);
    let picture = fs::read(folder.path("a.png")).unwrap();
    assert!(
        smaller(&Scratch::new().unwrap(), &picture)
            .unwrap()
            .is_none()
    );
}
