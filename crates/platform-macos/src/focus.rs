use std::path::PathBuf;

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

    pub fn name(&self) -> Option<String> {
        self.0.localizedName().map(|name| name.to_string())
    }

    pub fn location(&self) -> Option<PathBuf> {
        self.0.bundleURL()?.to_file_path()
    }

    pub fn is_frontmost(&self) -> bool {
        self.0.isActive()
    }

    pub fn activate(&self) -> bool {
        self.0
            .activateWithOptions(NSApplicationActivationOptions::empty())
    }
}
