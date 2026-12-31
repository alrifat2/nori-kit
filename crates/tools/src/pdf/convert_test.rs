use std::fs;

use nori_platform_macos::image::{image_info, shown_size};

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("agreement.pdf", "a.pdf"),
        ("scan.pdf", "b.pdf"),
        ("ball.png", "c.png"),
    ])
}

#[test]
fn many_pages_go_in_a_folder_and_one_page_stays_beside_the_pdf() {
    let folder = folder();
    fs::create_dir(folder.path("a PNG Pages")).unwrap();
    fs::write(folder.path("b.png"), "taken").unwrap();
    let plan = PdfToPngs
        .plan(&folder.paths(&["a.pdf", "b.pdf", "a.pdf"]))
        .unwrap();
    assert_eq!(plan.summary, "5 pages");
    let outputs: Vec<_> = plan.files.iter().map(|file| file.output.clone()).collect();
    let expected = [
        "a PNG Pages 2/a page 1.png",
        "a PNG Pages 2/a page 2.png",
        "a PNG Pages 2/a page 3.png",
        "a PNG Pages 2/a page 4.png",
        "b 2.png",
    ];
    assert_eq!(outputs, folder.paths(&expected));
    assert_eq!(folder.names().len(), 5);

    let outcome = PdfToPngs
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(outcome.outputs, folder.paths(&expected));
    let size = |name: &str| {
        let size = shown_size(&folder.path(name)).unwrap();
        (size.width, size.height)
    };
    assert_eq!(size(expected[0]), (1700, 2200));
    assert_eq!(size(expected[2]), (1889, 1111));
    let info = image_info(&folder.path(expected[4])).unwrap();
    assert_eq!(info.type_identifier, "public.png");
    assert_eq!(fs::read(folder.path("b.png")).unwrap(), b"taken");
    assert_eq!(fs::read_dir(folder.path("a PNG Pages")).unwrap().count(), 0);
}

#[test]
fn other_files_are_refused_and_cancelling_leaves_nothing() {
    let folder = folder();
    assert!(matches!(PdfToPngs.plan(&[]), Err(ToolError::NoInputs)));
    assert!(PdfToPngs.plan(&folder.paths(&["a.pdf", "c.png"])).is_err());
    let plan = PdfToPngs.plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        PdfToPngs.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names(), ["a.pdf", "b.pdf", "c.png"]);
}
