use std::path::Path;

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn plan_accepts_files_and_folders_once_each() {
    let inputs = [fixture("ball.png"), fixture(""), fixture("ball.png")];
    let plan = ShareFiles.plan(&inputs).unwrap();
    assert_eq!(plan.summary, "2 items");
    assert_eq!(items(&plan), inputs[..2]);
}

#[test]
fn plan_rejects_nothing_and_missing_files() {
    assert!(matches!(ShareFiles.plan(&[]), Err(ToolError::NoInputs)));
    assert!(matches!(
        ShareFiles.plan(&[fixture("ball.png"), fixture("missing.png")]),
        Err(ToolError::Io { .. })
    ));
}

#[test]
fn cancelled_run_never_opens_the_share_sheet() {
    let plan = ShareFiles.plan(&[fixture("ball.png")]).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    let result = ShareFiles.run(&plan, &|_| {}, &cancel);
    assert!(matches!(result, Err(ToolError::Cancelled)));
}
