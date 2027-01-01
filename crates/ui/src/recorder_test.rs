use std::{cell::Cell, rc::Rc};

use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn recording_counts_up_and_stops_once(cx: &mut TestAppContext) {
    let stops = Rc::new(Cell::new(0));
    let (view, cx) = cx.add_window_view(|_, cx| {
        let stops = stops.clone();
        cx.subscribe_self(move |_, _: &StopRecording, _| stops.set(stops.get() + 1))
            .detach();
        Recorder::default()
    });
    assert_eq!(view.read_with(cx, |view, _| view.status()), "Starting");
    view.update(cx, |view, cx| view.started(cx));
    assert_eq!(view.read_with(cx, |view, _| view.status()), "0:00");
    view.update(cx, |view, cx| {
        view.stop(cx);
        view.stop(cx);
        view.started(cx);
    });
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.status()), "Saving");
    assert_eq!(stops.get(), 1);
}

#[gpui::test]
fn a_recording_can_be_stopped_before_it_starts(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| Recorder::default());
    view.update(cx, |view, cx| view.stop(cx));
    assert_eq!(view.read_with(cx, |view, _| view.status()), "Saving");
}
