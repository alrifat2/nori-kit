use std::{cell::RefCell, rc::Rc};

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use nori_core::context::DropContext;

use crate::items::items_for;

fn open(cx: &mut TestAppContext) -> (gpui::Entity<RingView>, &mut VisualTestContext) {
    let items = ["Upper right", "Lower right", "Lower left", "Upper left"]
        .map(|label| RingItem {
            label: label.into(),
            icon: None,
            action: RingAction::Convert,
            options: Vec::new(),
        })
        .to_vec();
    cx.add_window_view(|_, _| RingView::new(40.0, 100.0, items))
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(OPTIONS_MARGIN + x), px(OPTIONS_MARGIN + y))
}

#[gpui::test]
fn dropping_files_reports_the_slice_under_the_cursor(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let drops = Rc::new(RefCell::new(Vec::new()));
    let subscription = cx.update(|_, cx| {
        let drops = drops.clone();
        cx.subscribe(&view, move |_, drop: &RingEvent, _| {
            drops.borrow_mut().push(drop.clone())
        })
    });

    let lower_right = at(150.0, 150.0);
    let path = PathBuf::from("/fixture/a.png");
    cx.simulate_event(FileDropEvent::Entered {
        position: at(150.0, 50.0),
        paths: ExternalPaths([path.clone()].into_iter().collect()),
    });
    assert_eq!(view.read_with(cx, |view, _| view.selected()), Some(0));

    cx.simulate_event(FileDropEvent::Pending {
        position: lower_right,
    });
    assert_eq!(view.read_with(cx, |view, _| view.selected()), Some(1));

    cx.simulate_event(FileDropEvent::Submit {
        position: lower_right,
    });
    assert_eq!(
        *drops.borrow(),
        [RingEvent::Dropped {
            action: RingAction::Convert,
            paths: vec![path],
        }]
    );
    drop(subscription);
}

#[gpui::test]
fn hovering_selects_and_the_hub_clears(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_mouse_move(at(50.0, 150.0), None, Modifiers::default());
    assert_eq!(view.read_with(cx, |view, _| view.selected()), Some(2));
    cx.simulate_mouse_move(at(100.0, 100.0), None, Modifiers::default());
    assert_eq!(view.read_with(cx, |view, _| view.selected()), None);
}

#[gpui::test]
fn dragging_out_of_the_window_clears_the_selection(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_event(FileDropEvent::Entered {
        position: at(150.0, 50.0),
        paths: ExternalPaths::default(),
    });
    assert_eq!(view.read_with(cx, |view, _| view.selected()), Some(0));
    cx.simulate_event(FileDropEvent::Exited);
    assert_eq!(view.read_with(cx, |view, _| view.selected()), None);
}

#[gpui::test]
fn clicks_pick_slices_or_the_hub_but_not_the_corners(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&view, move |_, event: &RingEvent, _| {
            events.borrow_mut().push(event.clone())
        })
    });
    for position in [at(150.0, 50.0), at(100.0, 100.0), at(3.0, 3.0)] {
        cx.simulate_click(position, Modifiers::default());
    }
    assert_eq!(
        *events.borrow(),
        [
            RingEvent::Picked(RingAction::Convert),
            RingEvent::HubClicked
        ]
    );
    drop(subscription);
}

fn open_default(cx: &mut TestAppContext) -> (gpui::Entity<RingView>, &mut VisualTestContext) {
    cx.add_window_view(|_, _| RingView::new(45.0, 144.0, items_for(DropContext::Image)))
}

fn on_ring(angle: f32, distance: f32) -> Point<Pixels> {
    let (dx, dy) = offset_at(angle, distance);
    at(144.0 + dx, 144.0 + dy)
}

const CONVERT: f32 = TAU / 16.0;
const COMPRESS: f32 = TAU * 3.0 / 16.0;

#[gpui::test]
fn hovering_convert_fans_out_formats_until_another_slice(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let state = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            (
                view.selected(),
                view.options().len(),
                view.selected_option(),
            )
        })
    };
    cx.simulate_mouse_move(on_ring(CONVERT, 180.0), None, Modifiers::default());
    assert_eq!(state(cx), (None, 0, None));
    cx.simulate_mouse_move(on_ring(CONVERT, 100.0), None, Modifiers::default());
    assert_eq!(state(cx), (Some(0), 4, None));
    cx.simulate_mouse_move(on_ring(CONVERT - 0.18, 180.0), None, Modifiers::default());
    assert_eq!(state(cx), (Some(0), 4, Some(1)));
    cx.simulate_mouse_move(on_ring(CONVERT + 0.18, 180.0), None, Modifiers::default());
    assert_eq!(state(cx), (Some(0), 4, Some(2)));
    cx.simulate_mouse_move(on_ring(COMPRESS, 100.0), None, Modifiers::default());
    assert_eq!(state(cx), (Some(1), 0, None));
}

#[gpui::test]
fn dropping_on_an_option_reports_its_action(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let drops = Rc::new(RefCell::new(Vec::new()));
    let subscription = cx.update(|_, cx| {
        let drops = drops.clone();
        cx.subscribe(&view, move |_, drop: &RingEvent, _| {
            drops.borrow_mut().push(drop.clone())
        })
    });
    let path = PathBuf::from("/fixture/a.png");
    cx.simulate_event(FileDropEvent::Entered {
        position: on_ring(CONVERT, 100.0),
        paths: ExternalPaths([path.clone()].into_iter().collect()),
    });
    let option = on_ring(CONVERT - 0.18, 180.0);
    cx.simulate_event(FileDropEvent::Pending { position: option });
    cx.simulate_event(FileDropEvent::Submit { position: option });
    let expected = items_for(DropContext::Image)[0].options[1].action;
    assert_eq!(
        *drops.borrow(),
        [RingEvent::Dropped {
            action: expected,
            paths: vec![path],
        }]
    );
    drop(subscription);
}

#[gpui::test]
fn held_options_ignore_the_other_slices(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    view.update(cx, |view, cx| {
        view.hold_options(RingAction::Convert, None, "1 image", cx)
    });
    cx.simulate_mouse_move(on_ring(COMPRESS, 100.0), None, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(view.selected(), Some(0));
        assert_eq!(view.options().len(), 4);
        assert!(view.covers(0.0, 100.0));
        assert!(!view.covers(0.0, 180.0));
    });
}

#[gpui::test]
fn switching_tools_shrinks_one_fan_while_the_next_grows(cx: &mut TestAppContext) {
    let mut items = items_for(DropContext::Image);
    items[1].options = items[0].options.clone();
    let (view, cx) = cx.add_window_view(|_, _| RingView::new(45.0, 144.0, items));
    view.update(cx, |view, cx| view.pop_items(cx));
    cx.simulate_mouse_move(on_ring(CONVERT, 100.0), None, Modifiers::default());
    std::thread::sleep(Duration::from_millis(30));
    cx.simulate_mouse_move(on_ring(COMPRESS, 100.0), None, Modifiers::default());
    view.read_with(cx, |view, _| {
        assert_eq!(view.fan.as_ref().unwrap().slice, 1);
        assert_eq!(view.closing_fans.len(), 1);
    });
    cx.simulate_mouse_move(on_ring(CONVERT, 100.0), None, Modifiers::default());
    view.read_with(cx, |view, _| {
        let fan = view.fan.as_ref().unwrap();
        assert_eq!(fan.slice, 0);
        assert!(fan.openness.at(Instant::now()) > 0.0);
    });
}
