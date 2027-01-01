use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly, available, rc::Retained, runtime::Bool};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSCursor, NSGlassEffectView, NSImage, NSScreen, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowOrderingMode, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::input::display_id;

enum Material {
    Glass(Retained<NSGlassEffectView>),
    Blur(Retained<NSVisualEffectView>),
}

pub struct RingBackdrop {
    window: Retained<NSWindow>,
    material: Material,
    bounds: NSRect,
    diameter: f64,
}

impl RingBackdrop {
    pub fn attach(window: &impl HasWindowHandle, diameter: f32) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let window = native_window(window)?;
        let content = window.contentView()?;
        let bounds = content.bounds();
        let material = if available!(macos = 26.0) {
            let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), bounds);
            content.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, None);
            Material::Glass(glass)
        } else {
            let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
            blur.setMaterial(NSVisualEffectMaterial::HUDWindow);
            blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            blur.setState(NSVisualEffectState::Active);
            content.addSubview_positioned_relativeTo(&blur, NSWindowOrderingMode::Below, None);
            Material::Blur(blur)
        };
        window.setHasShadow(false);
        window.setHidesOnDeactivate(false);
        let backdrop = Self {
            window,
            material,
            bounds,
            diameter: diameter.into(),
        };
        backdrop.pose(1.0, 1.0);
        Some(backdrop)
    }

    pub fn pose(&self, scale: f32, opacity: f32) {
        let side = self.diameter * f64::from(scale);
        let size = NSSize::new(side, side);
        let origin = NSPoint::new(
            (self.bounds.size.width - size.width) / 2.0,
            (self.bounds.size.height - size.height) / 2.0,
        );
        let frame = NSRect::new(origin, size);
        match &self.material {
            Material::Glass(glass) => {
                glass.setFrame(frame);
                glass.setCornerRadius(size.width / 2.0);
            }
            Material::Blur(blur) => {
                blur.setFrame(frame);
                blur.setMaskImage(Some(&circle_image(size)));
            }
        }
        self.window.setAlphaValue(f64::from(opacity));
    }
}

pub fn stay_visible(window: &impl HasWindowHandle) {
    if let Some(window) = native_window(window) {
        window.setHidesOnDeactivate(false);
    }
}

pub fn hide_native_frame(window: &impl HasWindowHandle) {
    if let Some(window) = native_window(window) {
        window.setHasShadow(false);
    }
}

pub fn cover_screen(window: &impl HasWindowHandle, display: u32) {
    let (Some(mtm), Some(window)) = (MainThreadMarker::new(), native_window(window)) else {
        return;
    };
    let screen = NSScreen::screens(mtm)
        .iter()
        .find(|screen| display_id(screen) == Some(display));
    if let Some(screen) = screen {
        let view = window.firstResponder();
        window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        window.setHasShadow(false);
        window.setHidesOnDeactivate(false);
        window.setFrame_display(screen.frame(), true);
        window.makeFirstResponder(view.as_deref());
    }
}

pub struct HiddenCursor(());

impl HiddenCursor {
    pub fn hide() -> Self {
        NSCursor::hide();
        Self(())
    }
}

impl Drop for HiddenCursor {
    fn drop(&mut self) {
        NSCursor::unhide();
    }
}

fn native_window(window: &impl HasWindowHandle) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    view.window()
}

pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

fn circle_image(size: NSSize) -> Retained<NSImage> {
    let draw_circle = RcBlock::new(|rect: NSRect| {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithOvalInRect(rect).fill();
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw_circle)
}
