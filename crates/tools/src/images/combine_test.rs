use std::fs;

use nori_platform_macos::pdf::PdfFile;

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("ball.png", "b.png"),
        ("ball-turned.jpg", "a.jpg"),
        ("agreement.pdf", "c.pdf"),
    ])
}

#[test]
fn images_become_pages_in_the_given_order() {
    let folder = folder();
    let plan = CombineImages
        .plan(&folder.paths(&["b.png", "a.jpg"]))
        .unwrap();
    assert_eq!(plan.summary, "2 images");
    assert!(
        plan.files
            .iter()
            .all(|file| file.output == folder.path("b combined.pdf"))
    );
    assert_eq!(folder.names().len(), 3);
    let outcome = CombineImages
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert_eq!(outcome.outputs, [folder.path("b combined.pdf")]);
    assert_eq!(PdfFile::open(&outcome.outputs[0]).unwrap().page_count(), 2);
}

#[test]
fn names_never_collide_and_only_images_are_accepted() {
    let folder = folder();
    fs::write(folder.path("b combined.pdf"), "taken").unwrap();
    let plan = CombineImages.plan(&folder.paths(&["b.png"])).unwrap();
    assert_eq!(plan.files[0].output, folder.path("b combined 2.pdf"));
    assert!(matches!(
        CombineImages.plan(&folder.paths(&["b.png", "c.pdf"])),
        Err(ToolError::Unsupported(_))
    ));
    assert!(matches!(CombineImages.plan(&[]), Err(ToolError::NoInputs)));
}

#[test]
fn cancelling_or_failing_leaves_nothing_behind() {
    let folder = folder();
    let plan = CombineImages
        .plan(&folder.paths(&["b.png", "a.jpg"]))
        .unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        CombineImages.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    fs::remove_file(folder.path("a.jpg")).unwrap();
    assert!(
        CombineImages
            .run(&plan, &|_| {}, &CancelToken::default())
            .is_err()
    );
    assert_eq!(folder.names(), ["b.png", "c.pdf"]);
}
