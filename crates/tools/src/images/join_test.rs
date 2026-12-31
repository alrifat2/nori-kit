use nori_platform_macos::image::has_transparency;

use super::*;
use crate::test_folder::TestFolder;

const SIDE: JoinImages = JoinImages {
    direction: JoinDirection::SideBySide,
};
const STACK: JoinImages = JoinImages {
    direction: JoinDirection::Stacked,
};

fn folder() -> TestFolder {
    TestFolder::with(&[
        ("ball.png", "a.png"),
        ("ball-turned.jpg", "b.jpg"),
        ("transparent.png", "c.png"),
        ("ball-turned.jpg", "d.jpg"),
        ("agreement.pdf", "e.pdf"),
    ])
}

#[test]
fn both_directions_match_the_planned_size() {
    let folder = folder();
    let inputs = folder.paths(&["b.jpg", "d.jpg"]);
    let one = shown_size(&inputs[0]).unwrap();
    for (tool, width, height) in [
        (SIDE, one.width * 2, one.height),
        (STACK, one.width, one.height * 2),
    ] {
        let plan = tool.plan(&inputs).unwrap();
        assert_eq!(plan.summary, format!("{width} × {height}"));
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        assert_eq!(outcome.outputs.len(), 1);
        let size = shown_size(&outcome.outputs[0]).unwrap();
        assert_eq!((size.width, size.height), (width, height));
    }
    assert!(folder.path("b joined.jpg").exists());
    assert!(folder.path("b joined 2.jpg").exists());
}

#[test]
fn transparency_is_kept_and_mixed_photos_become_jpeg() {
    let folder = folder();
    let join = |names: &[&str]| {
        let plan = SIDE.plan(&folder.paths(names)).unwrap();
        let outcome = SIDE.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        outcome.outputs[0].clone()
    };
    let clear = join(&["c.png", "b.jpg"]);
    assert_eq!(clear, folder.path("c joined.png"));
    assert!(has_transparency(&clear).unwrap());
    assert_eq!(join(&["a.png", "b.jpg"]), folder.path("a joined.jpg"));
}

#[test]
fn one_file_and_other_files_are_refused() {
    let folder = folder();
    assert!(matches!(SIDE.plan(&[]), Err(ToolError::NoInputs)));
    assert!(matches!(
        SIDE.plan(&folder.paths(&["a.png"])),
        Err(ToolError::Failed(_))
    ));
    assert!(matches!(
        SIDE.plan(&folder.paths(&["a.png", "e.pdf"])),
        Err(ToolError::Unsupported(_))
    ));
}

#[test]
fn a_cancelled_join_writes_nothing() {
    let folder = folder();
    let plan = STACK.plan(&folder.paths(&["a.png", "b.jpg"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        STACK.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names().len(), 5);
}
