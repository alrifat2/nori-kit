use std::{cell::Cell, rc::Rc};

use gpui::{Modifiers, TestAppContext, point};

use super::*;

#[gpui::test]
fn keys_do_nothing_and_unlock_closes(cx: &mut TestAppContext) {
    let closed = Rc::new(Cell::new(false));
    let (_, cx) = cx.add_window_view(|window, cx| {
        let closed = closed.clone();
        cx.subscribe_self(move |_, _: &EditorClosed, _| closed.set(true))
            .detach();
        CleanKeyboard::new(None, false, window, cx)
    });
    let window_size = clean_keyboard_window();
    cx.simulate_resize(window_size);
    cx.simulate_keystrokes("escape enter space a cmd-w");
    assert!(!closed.get());
    cx.simulate_click(
        point(window_size.width / 2.0, window_size.height - px(50.0)),
        Modifiers::default(),
    );
    assert!(closed.get());
}
