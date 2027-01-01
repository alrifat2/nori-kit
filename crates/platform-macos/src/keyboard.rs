use std::{
    cell::RefCell,
    ffi::c_void,
    io,
    ptr::{self, NonNull},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use nori_core::hotkey::ModifierSample;
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType,
    CGPreflightPostEventAccess,
};

const MEDIA_KEYS: u32 = 14;
const MEDIA_KEY_SUBTYPE: i16 = 8;
const V_KEY: u16 = 9;
const CHECK_SECONDS: f64 = 0.05;

pub fn key_presses() -> u32 {
    event_count(CGEventType::KeyDown)
}

pub fn modifier_sample() -> ModifierSample {
    let held = NSEvent::modifierFlags_class();
    let others = NSEventModifierFlags::Shift
        | NSEventModifierFlags::Control
        | NSEventModifierFlags::Function;
    let clicks = [
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
    ];
    ModifierSample {
        command: held.contains(NSEventModifierFlags::Command),
        option: held.contains(NSEventModifierFlags::Option),
        others: held.intersects(others) || NSEvent::pressedMouseButtons() != 0,
        presses: clicks
            .into_iter()
            .map(event_count)
            .fold(key_presses(), u32::wrapping_add),
    }
}

fn event_count(kind: CGEventType) -> u32 {
    CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind)
}

pub fn can_paste() -> bool {
    CGPreflightPostEventAccess()
}

pub fn press_paste() {
    for is_down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, V_KEY, is_down);
        CGEvent::set_flags(event.as_deref(), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::SessionEventTap, event.as_deref());
    }
}

thread_local! {
    static TAP: RefCell<Option<CFRetained<CFMachPort>>> = const { RefCell::new(None) };
}

pub struct KeyboardLock(Arc<AtomicBool>);

impl KeyboardLock {
    pub fn start() -> io::Result<Self> {
        let unlocked = Arc::new(AtomicBool::new(false));
        let (sender, started) = mpsc::channel();
        thread::Builder::new().name("nori-keyboard".into()).spawn({
            let unlocked = unlocked.clone();
            move || {
                let is_locked = lock_keys();
                let _ = sender.send(is_locked);
                while is_locked && !unlocked.load(Ordering::Relaxed) {
                    let mode = unsafe { kCFRunLoopDefaultMode };
                    CFRunLoop::run_in_mode(mode, CHECK_SECONDS, false);
                }
                if let Some(tap) = TAP.take() {
                    CGEvent::tap_enable(&tap, false);
                    tap.invalidate();
                }
            }
        })?;
        match started.recv() {
            Ok(true) => Ok(Self(unlocked)),
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        }
    }
}

impl Drop for KeyboardLock {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn lock_keys() -> bool {
    let events = [
        CGEventType::KeyDown.0,
        CGEventType::KeyUp.0,
        CGEventType::FlagsChanged.0,
        MEDIA_KEYS,
    ];
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            events.into_iter().fold(0, |mask, event| mask | 1 << event),
            Some(swallow),
            ptr::null_mut(),
        )
    };
    let Some(tap) = tap else {
        return false;
    };
    let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0);
    let Some((run_loop, source)) = CFRunLoop::current().zip(source) else {
        return false;
    };
    run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    CGEvent::tap_enable(&tap, true);
    TAP.set(Some(tap));
    true
}

unsafe extern "C-unwind" fn swallow(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    if matches!(
        kind,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        TAP.with_borrow(|tap| {
            if let Some(tap) = tap {
                CGEvent::tap_enable(tap, true);
            }
        });
    }
    let is_something_else = kind.0 == MEDIA_KEYS
        && !NSEvent::eventWithCGEvent(unsafe { event.as_ref() })
            .is_some_and(|event| event.subtype().0 == MEDIA_KEY_SUBTYPE);
    if is_something_else {
        event.as_ptr()
    } else {
        ptr::null_mut()
    }
}
