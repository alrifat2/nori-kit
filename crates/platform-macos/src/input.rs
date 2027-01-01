use std::path::PathBuf;

use nori_core::drag::DragSample;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypeFileURL,
    NSScreen,
};
use objc2_foundation::{NSNumber, NSPointInRect, NSURL, ns_string};

fn drag_pasteboard() -> Retained<NSPasteboard> {
    NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag })
}

pub fn drag_sample() -> DragSample {
    DragSample {
        button_down: NSEvent::pressedMouseButtons() & 1 != 0,
        option_down: NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Option),
        pasteboard_change_count: drag_pasteboard().changeCount(),
    }
}

pub fn drag_has_files() -> bool {
    drag_pasteboard()
        .types()
        .is_some_and(|types| types.containsObject(unsafe { NSPasteboardTypeFileURL }))
}

pub fn dragged_files() -> Vec<PathBuf> {
    let items = drag_pasteboard().pasteboardItems();
    let files = items.iter().flatten().filter_map(|item| {
        let location = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
        NSURL::URLWithString(&location)?.to_file_path()
    });
    files.collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorPosition {
    pub display_id: u32,
    pub x: f64,
    pub y: f64,
    pub screen_width: f64,
    pub screen_height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub display_id: u32,
    pub width: f64,
    pub height: f64,
}

pub fn screens() -> Vec<Screen> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let screens = NSScreen::screens(mtm);
    let screens = screens.iter().filter_map(|screen| {
        let size = screen.frame().size;
        Some(Screen {
            display_id: display_id(&screen)?,
            width: size.width,
            height: size.height,
        })
    });
    screens.collect()
}

pub(crate) fn display_id(screen: &NSScreen) -> Option<u32> {
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?
        .downcast::<NSNumber>()
        .ok()?;
    Some(number.unsignedIntValue())
}

pub fn cursor_position() -> Option<CursorPosition> {
    let mtm = MainThreadMarker::new()?;
    let mouse = NSEvent::mouseLocation();
    let screen = NSScreen::screens(mtm)
        .iter()
        .find(|screen| NSPointInRect(mouse, screen.frame()))
        .or_else(|| NSScreen::mainScreen(mtm))?;
    let display_id = display_id(&screen)?;
    let frame = screen.frame();
    Some(CursorPosition {
        display_id,
        x: mouse.x - frame.origin.x,
        y: frame.origin.y + frame.size.height - mouse.y,
        screen_width: frame.size.width,
        screen_height: frame.size.height,
    })
}
