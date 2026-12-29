use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, DisplayId, Subscription, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, prelude::*, px, size,
};
use nori_core::drag::{DragAction, DragTracker};
use nori_platform_macos::{backdrop::attach_circular_backdrop, focus::FrontmostApp, input};

use crate::{
    items::default_items,
    ring::{RingDrop, RingView},
};

pub const INNER_RADIUS: f32 = 45.0;
pub const OUTER_RADIUS: f32 = 144.0;
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const CLOSE_DELAY: Duration = Duration::from_millis(400);
const REFOCUS_DELAY: Duration = Duration::from_millis(150);

struct OpenRing {
    window: AnyWindowHandle,
    _drops: Subscription,
}

#[derive(Clone, Default)]
pub struct Overlay(Rc<RefCell<Option<OpenRing>>>);

impl Overlay {
    pub fn open(&self, cx: &mut App) {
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
        let slot = self.0.clone();
        cx.open_window(options, move |window, cx| {
            attach_circular_backdrop(window);
            let view = cx.new(|_| RingView::new(INNER_RADIUS, OUTER_RADIUS, default_items()));
            let previous_app = FrontmostApp::current().map(Rc::new);
            let drops = cx.subscribe(&view, move |_, drop: &RingDrop, cx| {
                if let Some(app) = previous_app.clone() {
                    refocus(app, cx);
                }
                report_drop(drop);
            });
            *slot.borrow_mut() = Some(OpenRing {
                window: window.window_handle(),
                _drops: drops,
            });
            view
        })
        .detach_and_log_err(cx);
    }

    pub fn close(&self, cx: &mut App) {
        let ring = self.0.borrow_mut().take();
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
                match tracker.update(input::drag_sample(), input::drag_has_files) {
                    Some(DragAction::Open) => cx.update(|cx| self.open(cx)),
                    Some(DragAction::Release) => {
                        cx.background_executor().timer(CLOSE_DELAY).await;
                        cx.update(|cx| self.close(cx));
                    }
                    None => {}
                }
            }
        })
        .detach();
    }
}

fn refocus(app: Rc<FrontmostApp>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(REFOCUS_DELAY).await;
        app.activate();
    })
    .detach();
}

fn report_drop(drop: &RingDrop) {
    if let Some(label) = &drop.label {
        for path in &drop.paths {
            println!("{label}: {}", path.display());
        }
    }
}
