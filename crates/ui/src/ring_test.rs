use std::{cell::RefCell, rc::Rc};

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;

fn open(cx: &mut TestAppContext) -> (gpui::Entity<RingView>, &mut VisualTestContext) {
    let items = ["Upper right", "Lower right", "Lower left", "Upper left"]
        .map(|label| RingItem {
            label: label.into(),
            icon: None,
            action: RingAction::Convert,
        })
        .to_vec();
    cx.add_window_view(|_, _| RingView::new(40.0, 100.0, items))
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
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
