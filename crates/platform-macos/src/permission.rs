use std::cell::OnceCell;

use objc2::{available, rc::Retained};
use objc2_app_kit::{NSPasteboard, NSPasteboardAccessBehavior, NSWorkspace};
use objc2_application_services::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_core_location::{CLAuthorizationStatus, CLLocationManager};
use objc2_foundation::{NSString, NSURL};

const SETTINGS: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_";

thread_local! {
    static LOCATION: OnceCell<Retained<CLLocationManager>> = const { OnceCell::new() };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    ScreenRecording,
    Accessibility,
    Location,
    Pasteboard,
}

impl Permission {
    pub fn is_granted(self) -> bool {
        match self {
            Self::ScreenRecording => CGPreflightScreenCaptureAccess(),
            Self::Accessibility => unsafe { AXIsProcessTrusted() },
            Self::Location => matches!(
                location_status(),
                CLAuthorizationStatus::AuthorizedAlways
                    | CLAuthorizationStatus::AuthorizedWhenInUse
            ),
            Self::Pasteboard => {
                !available!(macos = 15.4)
                    || NSPasteboard::generalPasteboard().accessBehavior()
                        == NSPasteboardAccessBehavior::AlwaysAllow
            }
        }
    }

    pub fn ask(self) {
        match self {
            Self::ScreenRecording => {
                CGRequestScreenCaptureAccess();
            }
            Self::Accessibility => {
                let options = CFDictionary::<CFString, CFBoolean>::from_slices(
                    &[unsafe { kAXTrustedCheckOptionPrompt }],
                    &[CFBoolean::new(true)],
                );
                unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
            }
            Self::Location => {
                if location_status() == CLAuthorizationStatus::NotDetermined {
                    with_location(|manager| unsafe { manager.requestWhenInUseAuthorization() });
                }
            }
            Self::Pasteboard => {
                if NSPasteboard::generalPasteboard().accessBehavior()
                    == NSPasteboardAccessBehavior::Default
                {
                    crate::clipboard::ask_to_read();
                }
            }
        }
    }

    pub fn open_settings(self) {
        let page = match self {
            Self::ScreenRecording => "ScreenCapture",
            Self::Accessibility => "Accessibility",
            Self::Location => "LocationServices",
            Self::Pasteboard => "Pasteboard",
        };
        let address = NSString::from_str(&format!("{SETTINGS}{page}"));
        if let Some(url) = NSURL::URLWithString(&address) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
}

fn with_location<Value>(act: impl FnOnce(&CLLocationManager) -> Value) -> Value {
    LOCATION.with(|manager| act(manager.get_or_init(|| unsafe { CLLocationManager::new() })))
}

fn location_status() -> CLAuthorizationStatus {
    with_location(|manager| unsafe { manager.authorizationStatus() })
}
