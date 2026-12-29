use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, DisplayId, Entity, Subscription,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, prelude::*, px,
    size,
};
use nori_core::drag::{DragAction, DragTracker};
use nori_platform_macos::{
    backdrop::style_ring_window,
    focus::FrontmostApp,
    input::{self, CursorPosition},
    trash::SystemTrash,
};

use crate::{
    items::default_items,
    ring::{RingEvent, RingView},
    session::{Session, SessionClosed, SharedUndoLog},
};

pub const INNER_RADIUS: f32 = 45.0;
pub const OUTER_RADIUS: f32 = 144.0;
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const CLOSE_DELAY: Duration = Duration::from_millis(400);
const REFOCUS_DELAY: Duration = Duration::from_millis(150);

struct OpenRing {
    window: AnyWindowHandle,
    session: Entity<Session>,
    center: CursorPosition,
    _events: [Subscription; 2],
}

#[derive(Clone, Default)]
pub struct Overlay {
    ring: Rc<RefCell<Option<OpenRing>>>,
    undo_log: SharedUndoLog,
}

impl Overlay {
    pub fn open(&self, cx: &mut App) {
        if self.session_is(Session::is_busy, cx) {
            return;
        }
        self.close(cx);
        let Some(cursor) = input::cursor_position() else {
            return;
        };
        let origin = point(
            px(cursor.x as f32 - OUTER_RADIUS),
            px(cursor.y as f32 - OUTER_RADIUS),
        );
        let side = px(OUTER_RADIUS * 2.0);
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
            ..Default::default()
        };
        let overlay = self.clone();
        cx.open_window(options, move |window, cx| {
            style_ring_window(window);
            let view = cx.new(|_| RingView::new(INNER_RADIUS, OUTER_RADIUS, default_items()));
            let session = cx.new(|cx| {
                Session::new(
                    view.clone(),
                    overlay.undo_log.clone(),
                    Arc::new(SystemTrash),
                    cx,
                )
            });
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
            *overlay.ring.borrow_mut() = Some(OpenRing {
                window: window.window_handle(),
                session,
                center: cursor,
                _events: [drops, closing],
            });
            view
        })
        .detach_and_log_err(cx);
    }

    pub fn close(&self, cx: &mut App) {
        let ring = self.ring.borrow_mut().take();
        if let Some(ring) = ring {
            let _ = ring
                .window
                .update(cx, |_, window, _| window.remove_window());
        }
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
        if self.session_is(Session::closes_on_outside_click, cx) && !self.contains_cursor() {
            self.close(cx);
        }
    }

    fn session_is(&self, check: impl Fn(&Session) -> bool, cx: &App) -> bool {
        self.ring
            .borrow()
            .as_ref()
            .is_some_and(|ring| check(ring.session.read(cx)))
    }

    fn contains_cursor(&self) -> bool {
        let ring = self.ring.borrow();
        let (Some(ring), Some(cursor)) = (ring.as_ref(), input::cursor_position()) else {
            return false;
        };
        let distance = (cursor.x - ring.center.x).hypot(cursor.y - ring.center.y);
        cursor.display_id == ring.center.display_id && distance <= f64::from(OUTER_RADIUS)
    }
}

fn refocus(app: Rc<FrontmostApp>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(REFOCUS_DELAY).await;
        app.activate();
    })
    .detach();
}
