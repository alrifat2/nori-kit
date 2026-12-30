use std::path::Path;

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn plan_lists_each_item_once() {
    let inputs = [
        fixture("ball.png"),
        fixture("transparent.png"),
        fixture("ball.png"),
    ];
    let plan = plan_items(&inputs).unwrap();
    assert_eq!(plan.summary, "2 items");
    assert_eq!(items(&plan), inputs[..2]);
}

#[test]
fn plan_accepts_folders() {
    let plan = plan_items(&[fixture("")]).unwrap();
    assert_eq!(plan.summary, "1 item");
}

#[test]
fn plan_rejects_nothing_and_missing_files() {
    assert!(matches!(AirDropFiles.plan(&[]), Err(ToolError::NoInputs)));
    assert!(matches!(
        AirDropFiles.plan(&[fixture("ball.png"), fixture("missing.png")]),
        Err(ToolError::Io { .. })
    ));
}

#[test]
fn cancelled_run_never_opens_the_window() {
    let plan = plan_items(&[fixture("ball.png")]).unwrap();
    let cancel = CancelToken::default();
    cancel.cancel();
    let result = AirDropFiles.run(&plan, &|_| {}, &cancel);
    assert!(matches!(result, Err(ToolError::Cancelled)));
}
