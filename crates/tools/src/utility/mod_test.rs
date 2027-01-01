use std::fs;

use nori_core::{
    capture::CaptureTarget,
    date::Date,
    tool::{CancelToken, Tool},
};

use super::{record::RecordScreen, screenshot::TakeScreenshot, *};
use crate::test_folder::TestFolder;

const SCREEN: CaptureTarget = CaptureTarget::Screen { display: u32::MAX };

fn tools(folder: PathBuf) -> [(Box<dyn Tool>, &'static str, &'static str); 2] {
    [
        (
            Box::new(TakeScreenshot {
                target: SCREEN,
                folder: Some(folder.clone()),
            }),
            "1 screenshot",
            "png",
        ),
        (
            Box::new(RecordScreen {
                target: SCREEN,
                folder: Some(folder),
                stop: CancelToken::default(),
            }),
            "1 recording",
            "mp4",
        ),
    ]
}

#[test]
fn captures_are_named_after_the_moment() {
    let time = LocalTime {
        date: Date {
            year: 2026,
            month: 3,
            day: 9,
        },
        hour: 7,
        minute: 5,
        second: 30,
    };
    assert_eq!(
        capture_name("Screenshot", time, "png"),
        "Screenshot 2026-03-09 at 07-05-30.png"
    );
}

#[test]
fn plans_pick_a_free_name_in_the_folder_and_touch_nothing() {
    let folder = TestFolder::with(&[]);
    for (tool, summary, extension) in tools(folder.path("")) {
        let plan = tool.plan(&[]).unwrap();
        let output = planned_output(&plan).unwrap();
        assert_eq!(plan.summary, summary);
        assert_eq!(output.extension().unwrap(), extension);
        assert_eq!(output.parent(), Some(folder.path("").as_path()));
        assert_eq!(plan.files[0].estimated_bytes, None);
    }
    assert!(folder.names().is_empty());
}

#[test]
fn a_taken_name_gets_a_number() {
    let folder = TestFolder::with(&[]);
    let names: Vec<_> = (0..4)
        .map(|_| {
            let plan = plan_capture(&[], Some(&folder.path("")), "Screenshot", "png").unwrap();
            let output = planned_output(&plan).unwrap().to_owned();
            assert!(!output.exists());
            fs::write(&output, "taken").unwrap();
            output
        })
        .collect();
    assert_eq!(folder.names().len(), names.len());
}

#[test]
fn files_and_missing_folders_are_refused() {
    let folder = TestFolder::with(&[]);
    for (tool, ..) in tools(folder.path("")) {
        let file = PathBuf::from("/a.png");
        assert!(matches!(
            tool.plan(std::slice::from_ref(&file)),
            Err(ToolError::Unsupported(path)) if path == file
        ));
    }
    for (tool, ..) in tools(folder.path("missing")) {
        assert!(matches!(tool.plan(&[]), Err(ToolError::Failed(_))));
    }
}

#[test]
fn a_cancelled_capture_leaves_nothing_behind() {
    let folder = TestFolder::with(&[]);
    let cancel = CancelToken::default();
    cancel.cancel();
    for (tool, ..) in tools(folder.path("")) {
        let plan = tool.plan(&[]).unwrap();
        assert!(matches!(
            tool.run(&plan, &|_| {}, &cancel),
            Err(ToolError::Cancelled)
        ));
    }
    assert!(folder.names().is_empty());
}
