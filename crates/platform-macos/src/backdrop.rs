use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly, available, rc::Retained, runtime::Bool};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSGlassEffectView, NSImage, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::NSRect;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn style_ring_window(window: &impl HasWindowHandle) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let Some(ns_window) = view.window() else {
        return;
    };
    let Some(content) = ns_window.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let backdrop = if available!(macos = 26.0) {
        glass_view(mtm, bounds)
    } else {
        blur_view(mtm, bounds)
    };
    content.addSubview_positioned_relativeTo(&backdrop, NSWindowOrderingMode::Below, None);
    ns_window.setHasShadow(false);
    ns_window.setHidesOnDeactivate(false);
}

fn glass_view(mtm: MainThreadMarker, bounds: NSRect) -> Retained<NSView> {
    let view = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), bounds);
    view.setCornerRadius(bounds.size.width / 2.0);
    view.into_super()
}

fn blur_view(mtm: MainThreadMarker, bounds: NSRect) -> Retained<NSView> {
    let view = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
    view.setMaterial(NSVisualEffectMaterial::HUDWindow);
    view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    view.setState(NSVisualEffectState::Active);
    let draw_circle = RcBlock::new(|rect: NSRect| {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect).fill();
        Bool::YES
    });
    let mask = NSImage::imageWithSize_flipped_drawingHandler(bounds.size, false, &draw_circle);
    view.setMaskImage(Some(&mask));
    view.into_super()
}
