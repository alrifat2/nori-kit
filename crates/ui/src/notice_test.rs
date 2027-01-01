use std::{cell::Cell, rc::Rc};

use gpui::TestAppContext;

use super::*;

fn closes_after(notice: Notice, wait: Duration, cx: &mut TestAppContext) -> bool {
    let closed = Rc::new(Cell::new(false));
    let (_view, cx) = cx.add_window_view(|_, cx| {
        let closed = closed.clone();
        cx.subscribe_self(move |_, _: &NoticeClosed, _| closed.set(true))
            .detach();
        NoticeView::new(notice, false, cx)
    });
    cx.executor().advance_clock(wait);
    cx.run_until_parked();
    closed.get()
}

#[gpui::test]
fn notices_leave_on_their_own_and_stay_longer_with_a_button(cx: &mut TestAppContext) {
    let plain = Notice::new("Copied");
    let action = NoticeAction::OpenSettings(Permission::Accessibility);
    let asking = plain.clone().with(action);
    assert!(!closes_after(plain.clone(), SHORT_TIME / 2, cx));
    assert!(closes_after(plain, SHORT_TIME, cx));
    assert!(!closes_after(asking.clone(), SHORT_TIME, cx));
    assert!(closes_after(asking, LONG_TIME, cx));
}
