use std::{cell::Cell, rc::Rc};

use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

use super::*;

fn open(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<CleanScreen>,
    Rc<Cell<u32>>,
    &mut VisualTestContext,
) {
    let closes = Rc::new(Cell::new(0));
    let counted = closes.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        cx.subscribe_self(move |_, _: &EditorClosed, _| counted.set(counted.get() + 1))
            .detach();
        CleanScreen::new(None, window, cx)
    });
    (view, closes, cx)
}

#[gpui::test]
fn only_escape_or_a_click_ends_it(cx: &mut TestAppContext) {
    let (_, closes, cx) = open(cx);
    let middle = point(px(50.0), px(50.0));
    cx.simulate_keystrokes("a space enter");
    cx.simulate_mouse_move(middle, None, Modifiers::default());
    assert_eq!(closes.get(), 0);
    cx.simulate_keystrokes("escape");
    assert_eq!(closes.get(), 1);
    cx.simulate_click(middle, Modifiers::default());
    assert_eq!(closes.get(), 2);
}

#[gpui::test]
fn the_hint_goes_away(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx);
    assert!(view.read_with(cx, |view, _| view.shows_hint));
    cx.executor().advance_clock(HINT_TIME);
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, _| view.shows_hint));
}
