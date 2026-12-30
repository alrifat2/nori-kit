use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

pub struct FrontmostApp(Retained<NSRunningApplication>);

pub fn is_active() -> bool {
    NSRunningApplication::currentApplication().isActive()
}

impl FrontmostApp {
    pub fn current() -> Option<Self> {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(Self)
    }

    pub fn activate(&self) -> bool {
        self.0
            .activateWithOptions(NSApplicationActivationOptions::empty())
    }
}
