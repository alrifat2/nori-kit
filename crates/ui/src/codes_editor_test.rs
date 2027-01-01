use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;

const LINK: &str = "https://example.com/menu";

fn open(cx: &mut TestAppContext) -> (Entity<CodesEditor>, &mut VisualTestContext) {
    let codes = vec!["Table 4".into(), LINK.into()];
    cx.add_window_view(|window, cx| CodesEditor::new(codes, false, window, cx))
}

#[gpui::test]
fn codes_can_be_copied(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_keystrokes("cmd-c");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Table 4"));
    assert_eq!(view.read_with(cx, |view, _| view.status()), "Copied");
}

#[gpui::test]
fn only_web_links_are_opened(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |view, cx| view.open(0, cx));
    assert_eq!(cx.opened_url(), None);
    view.update(cx, |view, cx| view.open(1, cx));
    assert_eq!(cx.opened_url().as_deref(), Some(LINK));
}
