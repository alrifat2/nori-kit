use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, DisplayId, Entity, Subscription, Task,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, prelude::*, px,
    size,
};
use nori_core::{
    drag::{DragAction, DragTracker},
    geometry::keep_inside,
};
use nori_platform_macos::{
    backdrop::{RingBackdrop, reduce_motion},
    focus::FrontmostApp,
    input::{self, CursorPosition},
};

use crate::{
    items::default_items,
    motion::{self, CLOSING_TIME, OPENING_TIME, Pose},
    ring::{OPTIONS_MARGIN, RingEvent, RingView},
    session::{Session, SessionClosed},
};

pub const INNER_RADIUS: f32 = 45.0;
pub const OUTER_RADIUS: f32 = 144.0;
pub const CANVAS_RADIUS: f32 = OUTER_RADIUS + OPTIONS_MARGIN;
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const CLOSE_DELAY: Duration = Duration::from_millis(400);
const REFOCUS_DELAY: Duration = Duration::from_millis(150);

struct OpenRing {
    window: AnyWindowHandle,
    view: Entity<RingView>,
    backdrop: Rc<Option<RingBackdrop>>,
    session: Entity<Session>,
    center: CursorPosition,
    _opening: Task<()>,
    _events: [Subscription; 2],
}

#[derive(Clone, Default)]
pub struct Overlay(Rc<RefCell<Option<OpenRing>>>);

impl Overlay {
    pub fn open(&self, cx: &mut App) {
        if self.session_is(Session::is_busy, cx) {
            return;
        }
        self.close(cx);
        let Some(cursor) = input::cursor_position() else {
            return;
        };
        let canvas = f64::from(CANVAS_RADIUS);
        let center = CursorPosition {
            x: keep_inside(cursor.x, canvas, cursor.screen_width),
            y: keep_inside(cursor.y, canvas, cursor.screen_height),
            ..cursor
        };
        let origin = point(
            px(center.x as f32 - CANVAS_RADIUS),
            px(center.y as f32 - CANVAS_RADIUS),
        );
        let side = px(CANVAS_RADIUS * 2.0);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(side, side),
            ))),
            titlebar: None,
            focus: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            display_id: Some(DisplayId::new(cursor.display_id.into())),
            window_background: WindowBackgroundAppearance::Transparent,
            inactive_frame_interval: None,
            ..Default::default()
        };
        let overlay = self.clone();
        cx.open_window(options, move |window, cx| {
            let backdrop = Rc::new(RingBackdrop::attach(window, OUTER_RADIUS * 2.0));
            let view = cx.new(|cx| {
                let mut ring = RingView::new(INNER_RADIUS, OUTER_RADIUS, default_items());
                if !reduce_motion() {
                    ring.pop_items(cx);
                }
                ring
            });
            let session = cx.new(|cx| Session::new(view.clone(), cx));
            let previous_app = FrontmostApp::current().map(Rc::new);
            let drops = cx.subscribe(&view, move |_, event: &RingEvent, cx| {
                if let (RingEvent::Dropped { .. }, Some(app)) = (event, previous_app.clone()) {
                    refocus(app, cx);
                }
            });
            let closing = cx.subscribe(&session, {
                let overlay = overlay.clone();
                move |_, _: &SessionClosed, cx| {
                    let overlay = overlay.clone();
                    cx.defer(move |cx| overlay.close(cx));
                }
            });
            *overlay.0.borrow_mut() = Some(OpenRing {
                window: window.window_handle(),
                view: view.clone(),
                _opening: animate(
                    view.clone(),
                    backdrop.clone(),
                    OPENING_TIME,
                    motion::opening,
                    cx,
                ),
                backdrop,
                session,
                center,
                _events: [drops, closing],
            });
            view
        })
        .detach_and_log_err(cx);
    }

    pub fn close(&self, cx: &mut App) {
        let ring = self.0.borrow_mut().take();
        let Some(ring) = ring else {
            return;
        };
        let window = ring.window;
        let closing = animate(
            ring.view.clone(),
            ring.backdrop.clone(),
            CLOSING_TIME,
            motion::closing,
            cx,
        );
        cx.spawn(async move |cx: &mut AsyncApp| {
            closing.await;
            let _ = window.update(cx, |_, window, _| window.remove_window());
        })
        .detach();
    }

    pub fn follow_drags(self, cx: &mut App) {
        cx.spawn(async move |cx: &mut AsyncApp| {
            let mut tracker = DragTracker::default();
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                let sample = input::drag_sample();
                if sample.button_down {
                    cx.update(|cx| self.close_on_outside_click(cx));
                }
                match tracker.update(sample, input::drag_has_files) {
                    Some(DragAction::Open) => cx.update(|cx| self.open(cx)),
                    Some(DragAction::Release) => {
                        cx.background_executor().timer(CLOSE_DELAY).await;
                        cx.update(|cx| {
                            if self.session_is(Session::is_picking, cx) {
                                self.close(cx);
                            }
                        });
                    }
                    None => {}
                }
            }
        })
        .detach();
    }

    fn close_on_outside_click(&self, cx: &mut App) {
        if self.session_is(Session::closes_on_outside_click, cx) && !self.contains_cursor(cx) {
            self.close(cx);
        }
    }

    fn session_is(&self, check: impl Fn(&Session) -> bool, cx: &App) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|ring| check(ring.session.read(cx)))
    }

    fn contains_cursor(&self, cx: &App) -> bool {
        let ring = self.0.borrow();
        let (Some(ring), Some(cursor)) = (ring.as_ref(), input::cursor_position()) else {
            return false;
        };
        let dx = (cursor.x - ring.center.x) as f32;
        let dy = (cursor.y - ring.center.y) as f32;
        cursor.display_id == ring.center.display_id && ring.view.read(cx).covers(dx, dy)
    }
}

fn animate(
    view: Entity<RingView>,
    backdrop: Rc<Option<RingBackdrop>>,
    length: Duration,
    pose_at: fn(Duration) -> Pose,
    cx: &mut App,
) -> Task<()> {
    let still = reduce_motion();
    let started = Instant::now();
    let apply = move |elapsed: Duration, cx: &mut App| {
        let mut pose = pose_at(elapsed);
        if still {
            pose.scale = 1.0;
        }
        if let Some(backdrop) = backdrop.as_ref() {
            backdrop.pose(pose.scale, pose.opacity);
        }
        view.update(cx, |ring, cx| ring.set_scale(pose.scale, cx));
    };
    apply(Duration::ZERO, cx);
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(FRAME_INTERVAL).await;
            let elapsed = started.elapsed();
            cx.update(|cx| apply(elapsed, cx));
            if elapsed >= length {
                break;
            }
        }
    })
}

fn refocus(app: Rc<FrontmostApp>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(REFOCUS_DELAY).await;
        app.activate();
    })
    .detach();
}
