use std::{cell::RefCell, rc::Rc};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};

use super::*;

const SCREEN: Screen = Screen {
    display_id: 7,
    width: 800.0,
    height: 600.0,
};

type Events = Rc<RefCell<Vec<SelectorEvent>>>;

fn open(
    kind: CaptureKind,
    cx: &mut TestAppContext,
) -> (Entity<Selector>, Events, &mut VisualTestContext) {
    let window = |id, x, side| ScreenWindow {
        id,
        frame: Frame {
            x,
            y: x,
            width: side,
            height: side,
        },
    };
    let windows = vec![window(1, 50.0, 100.0), window(2, 0.0, 300.0)];
    let events = Events::default();
    let (view, cx) = cx.add_window_view(|window, cx| {
        let events = events.clone();
        cx.subscribe_self(move |_, event, _| events.borrow_mut().push(*event))
            .detach();
        Selector::new(SCREEN, kind, windows, "Hint", window, cx)
    });
    cx.run_until_parked();
    (view, events, cx)
}

fn drag(from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
    let at = |(x, y)| point(px(x), px(y));
    let none = Modifiers::default();
    cx.simulate_mouse_down(at(from), MouseButton::Left, none);
    cx.simulate_mouse_move(at(to), MouseButton::Left, none);
    cx.simulate_mouse_up(at(to), MouseButton::Left, none);
}

#[gpui::test]
fn dragging_picks_an_area_on_that_screen(cx: &mut TestAppContext) {
    let (view, events, cx) = open(CaptureKind::Area, cx);
    drag((200.0, 150.0), (100.0, 50.0), cx);
    assert_eq!(
        *events.borrow(),
        [SelectorEvent::Picked(CaptureTarget::Area {
            display: 7,
            frame: Frame {
                x: 100.0,
                y: 50.0,
                width: 100.0,
                height: 100.0
            },
        })]
    );
    assert_eq!(view.read_with(cx, |view, _| view.frame()), None);
}

#[gpui::test]
fn a_plain_click_keeps_waiting_for_an_area(cx: &mut TestAppContext) {
    let (_, events, cx) = open(CaptureKind::Area, cx);
    drag((200.0, 150.0), (201.0, 150.0), cx);
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn the_area_stops_at_the_edge_of_the_screen(cx: &mut TestAppContext) {
    let (_, events, cx) = open(CaptureKind::Area, cx);
    drag((700.0, 500.0), (900.0, 650.0), cx);
    let SelectorEvent::Picked(CaptureTarget::Area { frame, .. }) = events.borrow()[0] else {
        panic!("an area should be picked");
    };
    assert_eq!((frame.width, frame.height), (100.0, 100.0));
}

#[gpui::test]
fn hovering_finds_the_front_window_and_clicking_picks_it(cx: &mut TestAppContext) {
    let (view, events, cx) = open(CaptureKind::Window, cx);
    cx.simulate_mouse_move(point(px(60.0), px(60.0)), None, Modifiers::default());
    let width = view.read_with(cx, |view, _| view.frame().unwrap().width);
    assert_eq!(width, 100.0);
    cx.simulate_click(point(px(700.0), px(500.0)), Modifiers::default());
    assert!(events.borrow().is_empty());
    cx.simulate_click(point(px(200.0), px(200.0)), Modifiers::default());
    assert_eq!(
        *events.borrow(),
        [SelectorEvent::Picked(CaptureTarget::Window { id: 2 })]
    );
}

#[gpui::test]
fn escape_and_a_right_click_cancel(cx: &mut TestAppContext) {
    let (_, events, cx) = open(CaptureKind::Area, cx);
    cx.simulate_keystrokes("a escape");
    cx.simulate_mouse_down(
        point(px(9.0), px(9.0)),
        MouseButton::Right,
        Modifiers::default(),
    );
    assert_eq!(
        *events.borrow(),
        [SelectorEvent::Cancelled, SelectorEvent::Cancelled]
    );
}
