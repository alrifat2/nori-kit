use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};

use super::*;

fn open(cx: &mut TestAppContext) -> (Entity<TextField>, &mut VisualTestContext) {
    let (field, cx) = cx.add_window_view(|_, cx| TextField::new("First name", cx));
    cx.update(|window, cx| {
        let focus = field.read(cx).focus_handle().clone();
        focus.focus(window, cx);
    });
    cx.run_until_parked();
    (field, cx)
}

fn text(field: &Entity<TextField>, cx: &VisualTestContext) -> String {
    field.read_with(cx, |field, _| field.text())
}

#[gpui::test]
fn typing_pasting_and_erasing_change_the_text(cx: &mut TestAppContext) {
    let (field, cx) = open(cx);
    cx.simulate_input("Ada");
    assert_eq!(text(&field, cx), "Ada");
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&field, cx), "Ad");
    cx.write_to_clipboard(ClipboardItem::new_string("d\nie".into()));
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(text(&field, cx), "Addie");
    cx.simulate_keystrokes("cmd-backspace");
    assert_eq!(text(&field, cx), "");
    cx.simulate_input(&"a".repeat(60));
    assert_eq!(text(&field, cx).len(), LONGEST);
}

#[gpui::test]
fn accents_are_shown_while_they_are_composed(cx: &mut TestAppContext) {
    let (field, cx) = open(cx);
    cx.simulate_input("Zo");
    field.update_in(cx, |field, window, cx| {
        field.replace_and_mark_text_in_range(None, "¨", None, window, cx);
        assert_eq!(field.marked_text_range(window, cx), Some(2..3));
    });
    assert_eq!(text(&field, cx), "Zo¨");
    field.update_in(cx, |field, window, cx| {
        field.replace_text_in_range(None, "ë", window, cx);
        assert_eq!(field.marked_text_range(window, cx), None);
    });
    assert_eq!(text(&field, cx), "Zoë");
}
