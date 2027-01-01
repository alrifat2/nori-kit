use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, SystemTime},
};

use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

use super::*;

type Events = Rc<RefCell<Vec<ClipboardEvent>>>;

fn open(cx: &mut TestAppContext) -> (Entity<ClipboardEditor>, Events, &mut VisualTestContext) {
    let mut history = ClipHistory::default();
    for text in ["Lisbon", "Oslo", "Lima"] {
        history.add(Copied::new(Clip::Text(text.into()), SystemTime::now()));
    }
    open_with(history, cx)
}

fn open_with(
    history: ClipHistory,
    cx: &mut TestAppContext,
) -> (Entity<ClipboardEditor>, Events, &mut VisualTestContext) {
    cx.executor().allow_parking();
    let events = Events::default();
    let chosen = events.clone();
    let (view, cx) = cx.add_window_view(|window, cx| {
        cx.subscribe_self(move |_, event: &ClipboardEvent, _| {
            chosen.borrow_mut().push(event.clone())
        })
        .detach();
        ClipboardEditor::new(history, true, false, window, cx)
    });
    cx.simulate_resize(clipboard_window());
    cx.run_until_parked();
    (view, events, cx)
}

fn titles(view: &Entity<ClipboardEditor>, cx: &VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.titles())
}

fn chosen(text: &str) -> ClipboardEvent {
    ClipboardEvent::Chosen(Clip::Text(text.into()))
}

#[gpui::test]
fn typing_searches_and_enter_chooses(cx: &mut TestAppContext) {
    let (view, events, cx) = open(cx);
    assert_eq!(titles(&view, cx), ["“Lima”", "“Oslo”", "“Lisbon”"]);
    cx.simulate_input("li");
    cx.run_until_parked();
    assert_eq!(titles(&view, cx), ["“Lima”", "“Lisbon”"]);
    cx.simulate_keystrokes("down enter");
    assert_eq!(*events.borrow(), [chosen("Lisbon")]);
}

#[gpui::test]
fn arrows_stay_inside_the_list(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx);
    let selected = |cx: &VisualTestContext| view.read_with(cx, |view, _| view.selected());
    cx.simulate_keystrokes("up");
    assert_eq!(selected(cx), 0);
    cx.simulate_keystrokes("down down down down");
    assert_eq!(selected(cx), 2);
}

#[gpui::test]
fn clicking_a_row_chooses_it(cx: &mut TestAppContext) {
    let (_, events, cx) = open(cx);
    let second = point(px(100.0), px(LIST_TOP + ROW_HEIGHT * 1.5));
    cx.simulate_click(second, Modifiers::default());
    assert_eq!(*events.borrow(), [chosen("Oslo")]);
}

#[gpui::test]
fn clearing_empties_the_list(cx: &mut TestAppContext) {
    let (view, events, cx) = open(cx);
    view.update(cx, |view, cx| view.clear(cx));
    cx.run_until_parked();
    assert!(titles(&view, cx).is_empty());
    assert_eq!(*events.borrow(), [ClipboardEvent::Cleared]);
    cx.simulate_keystrokes("enter");
    assert_eq!(events.borrow().len(), 1);
}

fn mixed() -> ClipHistory {
    let mut history = ClipHistory::default();
    let hour = Duration::from_secs(60 * 60);
    for (clip, age) in [
        (Clip::Files(["/b.pdf".into()].into()), hour * 24 * 400),
        (Clip::Text("https://example.com".into()), hour * 3),
        (Clip::Text("Buy milk".into()), Duration::ZERO),
    ] {
        history.add(Copied::new(clip, SystemTime::now() - age));
    }
    history
}

#[gpui::test]
fn kinds_filter_the_list_together_with_the_search(cx: &mut TestAppContext) {
    let (view, _, cx) = open_with(mixed(), cx);
    assert_eq!(titles(&view, cx), ["“Buy milk”", "example.com", "b.pdf"]);
    let first_kind = point(px(PADDING + 5.0), px(KINDS_TOP + KINDS_HEIGHT / 2.0));
    cx.simulate_keystrokes("tab tab");
    assert_eq!(titles(&view, cx), ["“Buy milk”"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(titles(&view, cx), ["example.com"]);
    cx.simulate_keystrokes("shift-tab shift-tab");
    assert!(titles(&view, cx).is_empty());
    cx.simulate_click(first_kind, Modifiers::default());
    assert_eq!(titles(&view, cx).len(), 3);
    cx.simulate_input("b");
    assert_eq!(titles(&view, cx), ["“Buy milk”", "b.pdf"]);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(titles(&view, cx), ["b.pdf"]);
}

#[gpui::test]
fn rows_say_how_old_they_are(cx: &mut TestAppContext) {
    let (view, _, cx) = open_with(mixed(), cx);
    let details = view.read_with(cx, |view, _| view.details());
    assert_eq!(details[..2], ["Text · just now", "Link · 3 h ago"]);
    let year = local_time(SystemTime::now() - Duration::from_secs(60 * 60 * 24 * 400))
        .date
        .year;
    assert!(details[2].ends_with(&format!("/{year}")), "{details:?}");
}
