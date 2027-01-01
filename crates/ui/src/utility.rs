use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui::{
    AnyWindowHandle, App, AsyncApp, Bounds, ClipboardItem, Context, DisplayId, EventEmitter,
    Global, Pixels, Render, RenderImage, Size, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, prelude::*, px, size,
};
use nori_core::{
    capture::{CaptureKind, CaptureTarget},
    clipboard::{Clip, ClipHistory, Copied, PictureFormat, Source},
    color::Color,
    crop::PixelSize,
    job::{Job, JobEvent},
    tool::{CancelToken, Tool, ToolError},
};
use nori_platform_macos::{
    backdrop::{HiddenCursor, cover_screen, hide_native_frame, reduce_motion, stay_visible},
    capture::{Shot, can_record, can_take_shots, windows_on},
    clipboard::{ClipboardWatcher, copy},
    color::pick_color,
    focus::FrontmostApp,
    image::file_tile,
    input::{CursorPosition, Screen, screens},
    keyboard::{KeyboardLock, can_paste, press_paste},
    permission::Permission,
    wifi::joined_network,
};
use nori_tools::utility::{record::RecordScreen, screenshot::TakeScreenshot};

use crate::{
    clean_keyboard::{CleanKeyboard, clean_keyboard_window},
    clean_screen::CleanScreen,
    clipboard_editor::{ClipboardEditor, ClipboardEvent, clipboard_window},
    codes_editor::{CodesEditor, codes_window},
    editor::{EditorClosed, SHADOW_ROOM, picture, run_tool},
    items::UtilityAction,
    notice::{
        Notice, NoticeAction, NoticeClosed, NoticeView, PICTURE_HEIGHT, PICTURE_WIDTH,
        notice_window,
    },
    overlay::{open_editor, refocus},
    recorder::{Recorder, StopRecording, recorder_window},
    selector::{Selector, SelectorEvent},
    wifi_editor::{WifiEditor, wifi_window},
};

const CLIPBOARD_INTERVAL: Duration = Duration::from_millis(400);
const PASTE_CHECK: Duration = Duration::from_millis(30);
const PASTE_SETTLE: Duration = Duration::from_millis(200);
const PASTE_CHECKS: usize = 40;
const BOTTOM_GAP: f32 = 110.0;

#[derive(Default)]
struct Copies(ClipHistory);

impl Global for Copies {}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Screenshot,
    Record,
    Scan,
}

pub(crate) fn watch_clipboard(cx: &mut App) {
    cx.default_global::<Copies>();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut watcher = ClipboardWatcher::default();
        loop {
            cx.background_executor().timer(CLIPBOARD_INTERVAL).await;
            if let Some(clip) = watcher.new_clip() {
                let copied = Copied {
                    source: FrontmostApp::current().and_then(|app| source(&app)),
                    ..Copied::new(clip, SystemTime::now())
                };
                cx.update(|cx| cx.default_global::<Copies>().0.add(copied));
            }
        }
    })
    .detach();
}

fn source(app: &FrontmostApp) -> Option<Source> {
    Some(Source {
        name: app.name()?.into(),
        app: app.location()?,
    })
}

pub(crate) fn is_covering_the_screen(cx: &App) -> bool {
    has_window::<Selector>(cx) || has_window::<CleanScreen>(cx) || has_window::<CleanKeyboard>(cx)
}

pub(crate) fn start(
    action: UtilityAction,
    display: CursorPosition,
    previous_app: Option<Rc<FrontmostApp>>,
    cx: &mut App,
) {
    match action {
        UtilityAction::Screenshot(kind) => {
            start_capture(Purpose::Screenshot, kind, display, cx);
        }
        UtilityAction::Record(_) if has_window::<Recorder>(cx) => {
            show_notice(Notice::new("Already recording"), display, cx);
        }
        UtilityAction::Record(kind) => start_capture(Purpose::Record, kind, display, cx),
        UtilityAction::ScanCode => {
            start_capture(Purpose::Scan, CaptureKind::Area, display, cx);
        }
        UtilityAction::Clipboard => open_clipboard(display, previous_app, cx),
        UtilityAction::Color => start_color(display, cx),
        UtilityAction::CleanKeyboard => lock_keyboard(display, previous_app, cx),
        UtilityAction::CleanScreen => blacken_screens(display, previous_app, cx),
        UtilityAction::Wifi => open_wifi(display, previous_app, cx),
    }
}

fn start_capture(purpose: Purpose, kind: CaptureKind, display: CursorPosition, cx: &mut App) {
    let problem = match purpose {
        Purpose::Record if !can_record() => Some("Needs macOS 15"),
        _ if !can_take_shots() => Some("Needs macOS 14"),
        _ => None,
    };
    if let Some(problem) = problem {
        show_notice(Notice::new(problem), display, cx);
        return;
    }
    if !Permission::ScreenRecording.is_granted() {
        Permission::ScreenRecording.ask();
        let notice = Notice::new("Allow Screen Recording")
            .explained("Then reopen Nori")
            .with(NoticeAction::OpenSettings(Permission::ScreenRecording));
        show_notice(notice, display, cx);
        return;
    }
    if kind == CaptureKind::Screen {
        let target = CaptureTarget::Screen {
            display: display.display_id,
        };
        captured(purpose, target, display, cx);
        return;
    }
    let hint = match (purpose, kind) {
        (Purpose::Scan, _) => "Drag over a QR code",
        (Purpose::Record, CaptureKind::Window) => "Click a window to record",
        (Purpose::Record, _) => "Drag over the area to record",
        (_, CaptureKind::Window) => "Click a window",
        _ => "Drag over an area",
    };
    cover_every_screen(
        display,
        move |screen, window, cx| {
            let windows = match kind {
                CaptureKind::Window => windows_on(screen.display_id),
                _ => Vec::new(),
            };
            Selector::new(screen, kind, windows, hint, window, cx)
        },
        move |event: &SelectorEvent, cx| {
            if let SelectorEvent::Picked(target) = *event {
                captured(purpose, target, display, cx);
            }
        },
        cx,
    );
}

fn cover_every_screen<View, Event>(
    display: CursorPosition,
    build: impl Fn(Screen, &mut Window, &mut Context<View>) -> View + Clone + 'static,
    finished: impl Fn(&Event, &mut App) + Clone + 'static,
    cx: &mut App,
) where
    View: Render + EventEmitter<Event>,
    Event: Clone + 'static,
{
    for screen in screens() {
        let (build, finished) = (build.clone(), finished.clone());
        let options = WindowOptions {
            focus: screen.display_id == display.display_id,
            ..popup(
                Bounds::new(
                    point(px(0.0), px(0.0)),
                    size(px(screen.width as f32), px(screen.height as f32)),
                ),
                screen.display_id,
            )
        };
        cx.open_window(options, move |window, cx| {
            cover_screen(window, screen.display_id);
            let view = cx.new(|cx| build(screen, window, cx));
            cx.subscribe(&view, move |_, event: &Event, cx| {
                let (event, finished) = (event.clone(), finished.clone());
                cx.defer(move |cx| {
                    if close_windows::<View>(cx) {
                        finished(&event, cx);
                    }
                });
            })
            .detach();
            view
        })
        .detach_and_log_err(cx);
    }
}

fn close_windows<View: 'static>(cx: &mut App) -> bool {
    let windows: Vec<WindowHandle<View>> = cx
        .windows()
        .iter()
        .filter_map(AnyWindowHandle::downcast)
        .collect();
    for window in &windows {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    !windows.is_empty()
}

fn popup(bounds: Bounds<Pixels>, display_id: u32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        display_id: Some(DisplayId::new(display_id.into())),
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

fn bottom_popup(window_size: Size<Pixels>, display: CursorPosition) -> WindowOptions {
    let origin = point(
        (px(display.screen_width as f32) - window_size.width) / 2.0,
        px(display.screen_height as f32 - BOTTOM_GAP + SHADOW_ROOM) - window_size.height,
    );
    popup(Bounds::new(origin, window_size), display.display_id)
}

fn captured(purpose: Purpose, target: CaptureTarget, display: CursorPosition, cx: &mut App) {
    match purpose {
        Purpose::Screenshot => take_screenshot(target, display, cx),
        Purpose::Record => start_recording(target, display, cx),
        Purpose::Scan => scan_codes(target, display, cx),
    }
}

fn take_screenshot(target: CaptureTarget, display: CursorPosition, cx: &mut App) {
    let tool = Arc::new(TakeScreenshot {
        target,
        folder: None,
    });
    let taking = run_tool(tool, Vec::new(), CancelToken::default(), cx);
    cx.spawn(async move |cx: &mut AsyncApp| {
        let notice = match taking.await {
            Ok(outcome) => {
                let path = outcome.outputs[0].clone();
                let reading = cx.background_executor().spawn({
                    let path = path.clone();
                    async move { (fs::read(&path), thumbnail(&path)) }
                });
                let (bytes, picture) = reading.await;
                let is_copied = bytes.is_ok_and(|bytes| {
                    let clip = Clip::Picture {
                        format: PictureFormat::Png,
                        bytes: bytes.into(),
                    };
                    let is_copied = copy(&clip);
                    if is_copied {
                        cx.update(|cx| remember_screenshot(clip, &path, cx));
                    }
                    is_copied
                });
                Notice {
                    picture: picture.ok(),
                    ..screenshot_notice(path, is_copied)
                }
            }
            Err(error) => failed_notice("Screenshot", &error),
        };
        cx.update(|cx| show_notice(notice, display, cx));
    })
    .detach();
}

fn saved_notice(message: &'static str, outputs: Vec<PathBuf>) -> Notice {
    let notice = Notice::new(message);
    match outputs.into_iter().next() {
        Some(path) => notice
            .explained(saved_place(&path))
            .with(NoticeAction::ShowFile(path)),
        None => notice,
    }
}

fn screenshot_notice(path: PathBuf, is_copied: bool) -> Notice {
    if is_copied {
        saved_notice("Screenshot copied", vec![path])
    } else {
        saved_notice("Screenshot saved", vec![path]).explained("Couldn't copy it")
    }
}

fn remember_screenshot(clip: Clip, path: &Path, cx: &mut App) {
    let name = path.file_name().map(|name| name.to_string_lossy().into());
    cx.default_global::<Copies>().0.add(Copied {
        name,
        ..Copied::new(clip, SystemTime::now())
    });
}

fn saved_place(path: &Path) -> String {
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("Saved to {}", folder.to_string_lossy()),
        None => "Saved".to_owned(),
    }
}

fn thumbnail(path: &Path) -> io::Result<Arc<RenderImage>> {
    let size = PixelSize {
        width: (PICTURE_WIDTH * 2.0) as u32,
        height: (PICTURE_HEIGHT * 2.0) as u32,
    };
    picture(size, file_tile(path, size)?)
}

fn failed_notice(name: &str, error: &ToolError) -> Notice {
    eprintln!("{name} failed: {error}");
    Notice::new(format!("{name} failed"))
}

fn start_recording(target: CaptureTarget, display: CursorPosition, cx: &mut App) {
    let stop = CancelToken::default();
    let tool = Arc::new(RecordScreen {
        target,
        folder: None,
        stop: stop.clone(),
    });
    let plan = match tool.plan(&[]) {
        Ok(plan) => plan,
        Err(error) => {
            show_notice(failed_notice("Recording", &error), display, cx);
            return;
        }
    };
    let options = bottom_popup(recorder_window(), display);
    let opened = cx.open_window(options, move |window, cx| {
        stay_visible(window);
        hide_native_frame(window);
        let view = cx.new(|_| Recorder::default());
        cx.subscribe(&view, move |_, _: &StopRecording, _| stop.cancel())
            .detach();
        view
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let window = match opened.await {
            Ok(window) => window,
            Err(error) => {
                eprintln!("The recorder did not open: {error}");
                return;
            }
        };
        let (sender, mut events) = mpsc::unbounded();
        let job = Job::start(tool, plan, move |event| {
            let _ = sender.unbounded_send(event);
        });
        let mut notice = job
            .err()
            .map(|error| failed_notice("Recording", &ToolError::Failed(error.to_string())));
        while let Some(event) = events.next().await {
            match event {
                JobEvent::Progress(_) => {
                    let _ = window.update(cx, |recorder, _, cx| recorder.started(cx));
                }
                JobEvent::Finished(Ok(outcome)) => {
                    notice = Some(saved_notice("Recording saved", outcome.outputs));
                }
                JobEvent::Finished(Err(error)) => {
                    notice = Some(failed_notice("Recording", &error));
                }
            }
        }
        let _ = window.update(cx, |_, window, _| window.remove_window());
        if let Some(notice) = notice {
            cx.update(|cx| show_notice(notice, display, cx));
        }
    })
    .detach();
}

fn scan_codes(target: CaptureTarget, display: CursorPosition, cx: &mut App) {
    let previous_app = FrontmostApp::current().map(Rc::new);
    let reading = cx
        .background_executor()
        .spawn(async move { Shot::take(&target)?.codes() });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let result = reading.await;
        cx.update(|cx| match result {
            Ok(codes) if codes.is_empty() => {
                show_notice(Notice::new("No QR code found"), display, cx);
            }
            Ok(codes) => {
                let window_size = codes_window(codes.len());
                let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
                    CodesEditor::new(codes, animates, window, cx)
                };
                open_editor(window_size, build, display, previous_app, cx);
            }
            Err(error) => {
                let error = ToolError::Failed(error.to_string());
                show_notice(failed_notice("Scan", &error), display, cx);
            }
        });
    })
    .detach();
}

fn start_color(display: CursorPosition, cx: &mut App) {
    let (sender, picked) = oneshot::channel::<Option<Color>>();
    pick_color(move |color| {
        let _ = sender.send(color);
    });
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Ok(Some(color)) = picked.await {
            cx.update(|cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(color.hex()));
                let notice = Notice {
                    color: Some(color),
                    ..Notice::new(format!("{} copied", color.hex()))
                };
                show_notice(notice, display, cx);
            });
        }
    })
    .detach();
}

fn open_clipboard(display: CursorPosition, previous_app: Option<Rc<FrontmostApp>>, cx: &mut App) {
    let history = cx.default_global::<Copies>().0.clone();
    let can_read = Permission::Pasteboard.is_granted();
    let target = previous_app.clone();
    let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
        cx.subscribe_self(move |_, event: &ClipboardEvent, cx| match event {
            ClipboardEvent::Chosen(clip) => {
                cx.emit(EditorClosed);
                let (clip, target) = (clip.clone(), target.clone());
                cx.defer(move |cx| paste(clip, target, display, cx));
            }
            ClipboardEvent::Cleared => cx.default_global::<Copies>().0.clear(),
        })
        .detach();
        ClipboardEditor::new(history, can_read, animates, window, cx)
    };
    open_editor(clipboard_window(), build, display, previous_app, cx);
}

fn paste(clip: Clip, app: Option<Rc<FrontmostApp>>, display: CursorPosition, cx: &mut App) {
    if !copy(&clip) {
        show_notice(Notice::new("Couldn't copy"), display, cx);
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        if let Some(app) = app.filter(|_| can_paste()) {
            for _ in 0..PASTE_CHECKS {
                cx.background_executor().timer(PASTE_CHECK).await;
                if app.is_frontmost() && cx.update(|cx| !has_window::<ClipboardEditor>(cx)) {
                    cx.background_executor().timer(PASTE_SETTLE).await;
                    press_paste();
                    return;
                }
            }
        }
        let notice = Notice::new("Copied. Press ⌘V to paste");
        cx.update(|cx| show_notice(notice, display, cx));
    })
    .detach();
}

fn has_window<View: 'static>(cx: &App) -> bool {
    let windows = cx.windows();
    let mut windows = windows.iter();
    windows.any(|window| window.downcast::<View>().is_some())
}

fn lock_keyboard(display: CursorPosition, previous_app: Option<Rc<FrontmostApp>>, cx: &mut App) {
    if !Permission::Accessibility.is_granted() {
        Permission::Accessibility.ask();
        let notice = Notice::new("Allow Accessibility")
            .explained("So Nori can lock the keys")
            .with(NoticeAction::OpenSettings(Permission::Accessibility));
        show_notice(notice, display, cx);
        return;
    }
    match KeyboardLock::start() {
        Ok(lock) => {
            let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
                CleanKeyboard::new(Some(lock), animates, window, cx)
            };
            open_editor(clean_keyboard_window(), build, display, previous_app, cx);
        }
        Err(error) => {
            eprintln!("The keyboard was not locked: {error}");
            show_notice(Notice::new("Couldn't lock the keyboard"), display, cx);
        }
    }
}

fn blacken_screens(display: CursorPosition, previous_app: Option<Rc<FrontmostApp>>, cx: &mut App) {
    cx.activate(true);
    cover_every_screen(
        display,
        |_, window, cx| CleanScreen::new(Some(HiddenCursor::hide()), window, cx),
        move |_: &EditorClosed, cx| {
            if let Some(app) = previous_app.clone() {
                refocus(app, cx);
            }
        },
        cx,
    );
}

fn open_wifi(display: CursorPosition, previous_app: Option<Rc<FrontmostApp>>, cx: &mut App) {
    let looking = cx.background_executor().spawn(async { joined_network() });
    cx.spawn(async move |cx: &mut AsyncApp| {
        let network = looking.await;
        cx.update(|cx| {
            if network
                .as_ref()
                .is_some_and(|network| network.name.is_none())
            {
                Permission::Location.ask();
            }
            let build = move |animates, window: &mut Window, cx: &mut Context<_>| {
                WifiEditor::new(network, animates, window, cx)
            };
            open_editor(wifi_window(), build, display, previous_app, cx);
        });
    })
    .detach();
}

fn show_notice(notice: Notice, display: CursorPosition, cx: &mut App) {
    close_windows::<NoticeView>(cx);
    let options = bottom_popup(notice_window(), display);
    cx.open_window(options, move |window, cx| {
        stay_visible(window);
        hide_native_frame(window);
        let handle = window.window_handle();
        let view = cx.new(|cx| NoticeView::new(notice, !reduce_motion(), cx));
        cx.subscribe(&view, move |_, _: &NoticeClosed, cx| {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        })
        .detach();
        view
    })
    .detach_and_log_err(cx);
}

#[cfg(test)]
#[path = "utility_test.rs"]
mod tests;
