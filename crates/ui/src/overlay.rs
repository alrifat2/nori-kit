use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc};
use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, Context, DisplayId, Entity, EventEmitter, Render,
    Subscription, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, point, prelude::*, px, size,
};
use nori_core::{
    crop::PixelSize,
    drag::{DragAction, DragTracker},
    geometry::keep_inside,
    job::{Job, JobEvent},
    tool::ToolError,
};
use nori_platform_macos::{
    backdrop::{RingBackdrop, reduce_motion, stay_visible},
    focus::{FrontmostApp, is_active},
    input::{self, CursorPosition},
};

use crate::{
    crop_editor::{CONTROLS, CropEditor, CropRequest},
    editor::{EditorClosed, EditorLayout},
    items::default_items,
    motion::{self, CLOSING_TIME, OPENING_TIME, Pose},
    privacy_editor::{PrivacyEditor, PrivacyRequest},
    ring::{OPTIONS_MARGIN, RingEvent, RingView},
    session::{Session, SessionClosed, SharingRequest, opens_window},
};

pub const INNER_RADIUS: f32 = 45.0;
pub const OUTER_RADIUS: f32 = 144.0;
pub const CANVAS_RADIUS: f32 = OUTER_RADIUS + OPTIONS_MARGIN;
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const FRAME_INTERVAL: Duration = Duration::from_millis(8);
const CLOSE_DELAY: Duration = Duration::from_millis(400);
const REFOCUS_DELAY: Duration = Duration::from_millis(150);

type WaitingApp = Rc<RefCell<Option<Rc<FrontmostApp>>>>;

struct OpenRing {
    window: AnyWindowHandle,
    view: Entity<RingView>,
    backdrop: Rc<Option<RingBackdrop>>,
    session: Entity<Session>,
    center: CursorPosition,
    waiting_app: WaitingApp,
    _opening: Task<()>,
    _events: [Subscription; 5],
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
            let waiting_app = WaitingApp::default();
            let drops = cx.subscribe(&view, {
                let waiting_app = waiting_app.clone();
                move |_, event: &RingEvent, cx| {
                    if let (RingEvent::Dropped { action, paths }, Some(app)) =
                        (event, previous_app.clone())
                    {
                        if opens_window(*action, paths) {
                            waiting_app.replace(Some(app));
                        } else {
                            refocus(app, cx);
                        }
                    }
                }
            });
            let crops = cx.subscribe(&session, {
                let waiting_app = waiting_app.clone();
                move |_, request: &CropRequest, cx| {
                    let (request, app) = (request.clone(), waiting_app.take());
                    let layout = editor_layout(request.0.size, center, CONTROLS);
                    let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
                        CropEditor::new(request, layout, animates, window, cx)
                    };
                    cx.defer(move |cx| open_editor(layout, build, center, app, cx));
                }
            });
            let markings = cx.subscribe(&session, {
                let waiting_app = waiting_app.clone();
                move |_, request: &PrivacyRequest, cx| {
                    let (request, app) = (request.clone(), waiting_app.take());
                    let layout = editor_layout(request.0.image.size(), center, 0.0);
                    let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
                        PrivacyEditor::new(request, layout, animates, window, cx)
                    };
                    cx.defer(move |cx| open_editor(layout, build, center, app, cx));
                }
            });
            let sharing = cx.subscribe(&session, {
                let waiting_app = waiting_app.clone();
                move |_, request: &SharingRequest, cx| {
                    let request = request.clone();
                    let app = waiting_app
                        .take()
                        .or_else(|| FrontmostApp::current().map(Rc::new));
                    cx.defer(move |cx| open_sharing(request, app, cx));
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
                waiting_app,
                _events: [drops, closing, crops, markings, sharing],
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
        if let Some(app) = ring.waiting_app.take() {
            refocus(app, cx);
        }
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

fn editor_layout(image: PixelSize, display: CursorPosition, controls: f32) -> EditorLayout {
    let screen = size(display.screen_width as f32, display.screen_height as f32);
    EditorLayout::new(image, screen, controls)
}

fn open_editor<Editor: Render + EventEmitter<EditorClosed>>(
    layout: EditorLayout,
    build: impl FnOnce(bool, &mut Window, &mut Context<Editor>) -> Editor + 'static,
    display: CursorPosition,
    previous_app: Option<Rc<FrontmostApp>>,
    cx: &mut App,
) {
    let screen = size(display.screen_width as f32, display.screen_height as f32);
    let origin = point(
        (px(screen.width) - layout.window.width) / 2.0,
        (px(screen.height) - layout.window.height) / 2.0,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, layout.window))),
        titlebar: None,
        focus: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        display_id: Some(DisplayId::new(display.display_id.into())),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let app_on_failure = previous_app.clone();
    let opened = cx.open_window(options, move |window, cx| {
        stay_visible(window);
        let editor = cx.new(|cx| build(!reduce_motion(), window, cx));
        let handle = window.window_handle();
        cx.subscribe(&editor, move |_, _: &EditorClosed, cx| {
            let previous_app = previous_app.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                if let Some(app) = previous_app {
                    refocus(app, cx);
                }
            });
        })
        .detach();
        editor
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Err(error) = opened.await {
            eprintln!("The editor did not open: {error}");
            if let Some(app) = app_on_failure {
                cx.update(|cx| refocus(app, cx));
            }
        }
    })
    .detach();
}

fn open_sharing(request: SharingRequest, previous_app: Option<Rc<FrontmostApp>>, cx: &mut App) {
    let (sender, mut events) = mpsc::unbounded();
    let job = Job::start(request.tool, request.plan, move |event| {
        let _ = sender.unbounded_send(event);
    });
    if let Err(error) = job {
        eprintln!("Sharing did not open: {error}");
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(event) = events.next().await {
            if let JobEvent::Finished(Err(error)) = event
                && !matches!(error, ToolError::Cancelled)
            {
                eprintln!("Tool failed: {error}");
            }
        }
        if let Some(app) = previous_app.filter(|_| is_active()) {
            cx.update(|cx| refocus(app, cx));
        }
    })
    .detach();
}

fn refocus(app: Rc<FrontmostApp>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(REFOCUS_DELAY).await;
        app.activate();
    })
    .detach();
}
