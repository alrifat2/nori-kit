use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use block2::RcBlock;
use nori_core::{
    capture::{CaptureTarget, Frame, ScreenWindow, picture_size, video_size},
    crop::PixelSize,
};
use objc2::{
    AnyThread, DefinedClass, available, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGImage, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption, kCGWindowBounds, kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID,
};
use objc2_foundation::{
    NSArray, NSError, NSSearchPathDirectory, NSSearchPathDomainMask,
    NSSearchPathForDirectoriesInDomains, NSURL, NSUserDefaults, ns_string,
};
use objc2_image_io::{CGImageDestination, kCGImagePropertyDPIHeight, kCGImagePropertyDPIWidth};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRecordingOutput, SCRecordingOutputConfiguration,
    SCRecordingOutputDelegate, SCScreenshotManager, SCShareableContent, SCStream,
    SCStreamConfiguration, SCStreamDelegate, SCStreamErrorCode, SCWindow,
};

use crate::{
    codes::codes_in,
    image::{PNG_TYPE, encode_pixels},
    privacy::failed,
};

const POINTS_PER_INCH: f64 = 72.0;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_FINISH: Duration = Duration::from_secs(15);
const CHECK_TIME: Duration = Duration::from_millis(50);

pub fn can_take_shots() -> bool {
    available!(macos = 14.0)
}

pub fn can_record() -> bool {
    available!(macos = 15.0)
}

pub fn captures_folder() -> Option<PathBuf> {
    autoreleasepool(|_| {
        let chosen = NSUserDefaults::initWithSuiteName(
            NSUserDefaults::alloc(),
            Some(ns_string!("com.apple.screencapture")),
        )
        .and_then(|settings| settings.stringForKey(ns_string!("location")))
        .map(|folder| PathBuf::from(folder.stringByExpandingTildeInPath().to_string()));
        let desktop = || {
            NSSearchPathForDirectoriesInDomains(
                NSSearchPathDirectory::DesktopDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                true,
            )
            .firstObject()
            .map(|folder| PathBuf::from(folder.to_string()))
        };
        chosen.filter(|folder| folder.is_dir()).or_else(desktop)
    })
}

pub fn windows_on(display: u32) -> Vec<ScreenWindow> {
    autoreleasepool(|_| {
        let screen = frame_of(CGDisplayBounds(display));
        let options =
            CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
        let Some(windows) = CGWindowListCopyWindowInfo(options, 0) else {
            return Vec::new();
        };
        let windows = unsafe { windows.cast_unchecked::<CFDictionary<CFString, CFType>>() };
        let found = windows.iter().filter_map(|window| {
            let number = |key| window.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
            let is_ordinary = number(unsafe { kCGWindowLayer })? == 0;
            let is_ours = number(unsafe { kCGWindowOwnerPID })? == i64::from(std::process::id());
            if !is_ordinary || is_ours {
                return None;
            }
            let bounds = window
                .get(unsafe { kCGWindowBounds })?
                .downcast::<CFDictionary>()
                .ok()?;
            let mut rect = CGRect::default();
            unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) }.then_some(
                ScreenWindow {
                    id: number(unsafe { kCGWindowNumber })? as u32,
                    frame: frame_of(rect)
                        .moved(-screen.x, -screen.y)
                        .inside(screen.width, screen.height)?,
                },
            )
        });
        found.collect()
    })
}

fn frame_of(rect: CGRect) -> Frame {
    Frame {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

pub struct Shot {
    image: CFRetained<CGImage>,
    scale: f64,
}

impl Shot {
    pub fn take(target: &CaptureTarget) -> io::Result<Self> {
        autoreleasepool(|_| {
            let source = Source::find(target)?;
            let settings = source.settings(picture_size);
            unsafe { settings.setShowsCursor(false) };
            let image = wait_for(|answer| {
                let taken = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
                    let image = std::ptr::NonNull::new(image)
                        .map(|image| unsafe { CFRetained::retain(image) });
                    let _ = answer.send(image.ok_or_else(|| problem(error)));
                });
                unsafe {
                    SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                        &source.filter,
                        &settings,
                        Some(&taken),
                    )
                };
            })?;
            Ok(Self {
                image,
                scale: source.scale,
            })
        })
    }

    pub fn codes(&self) -> io::Result<Vec<String>> {
        autoreleasepool(|_| codes_in(&self.image))
    }

    pub fn save_png(&self, output: &Path) -> io::Result<()> {
        autoreleasepool(|_| {
            let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
            let kind = CFString::from_static_str(PNG_TYPE);
            let density = CFNumber::new_f64(POINTS_PER_INCH * self.scale);
            let properties = CFDictionary::<CFString, CFType>::from_slices(
                &[unsafe { kCGImagePropertyDPIWidth }, unsafe {
                    kCGImagePropertyDPIHeight
                }],
                &[density.as_ref(), density.as_ref()],
            );
            let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
            encode_pixels(&self.image, destination, properties.as_opaque())
        })
    }
}

struct Source {
    filter: Retained<SCContentFilter>,
    part: Option<Frame>,
    size: (f64, f64),
    scale: f64,
}

impl Source {
    fn find(target: &CaptureTarget) -> io::Result<Self> {
        let content = shareable_content()?;
        let (filter, part) = match *target {
            CaptureTarget::Window { id } => {
                let windows = unsafe { content.windows() };
                let window = windows
                    .iter()
                    .find(|window| unsafe { window.windowID() } == id)
                    .ok_or_else(|| io::Error::other("That window is gone"))?;
                (window_filter(&window), None)
            }
            CaptureTarget::Area { display, frame } => {
                (screen_filter(&content, display)?, Some(frame))
            }
            CaptureTarget::Screen { display } => (screen_filter(&content, display)?, None),
        };
        let whole = unsafe { filter.contentRect() }.size;
        Ok(Self {
            size: part.map_or((whole.width, whole.height), |part| {
                (part.width, part.height)
            }),
            scale: unsafe { filter.pointPixelScale() }.into(),
            filter,
            part,
        })
    }

    fn settings(&self, size: fn(f64, f64, f64) -> PixelSize) -> Retained<SCStreamConfiguration> {
        let size = size(self.size.0, self.size.1, self.scale);
        unsafe {
            let settings = SCStreamConfiguration::new();
            settings.setWidth(size.width as usize);
            settings.setHeight(size.height as usize);
            settings.setScalesToFit(true);
            settings.setIgnoreShadowsSingleWindow(true);
            if let Some(part) = self.part {
                settings.setSourceRect(CGRect::new(
                    CGPoint::new(part.x, part.y),
                    CGSize::new(part.width, part.height),
                ));
            }
            settings
        }
    }
}

fn window_filter(window: &SCWindow) -> Retained<SCContentFilter> {
    unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), window) }
}

fn screen_filter(
    content: &SCShareableContent,
    display: u32,
) -> io::Result<Retained<SCContentFilter>> {
    let displays = unsafe { content.displays() };
    let display: Retained<SCDisplay> = displays
        .iter()
        .find(|found| unsafe { found.displayID() } == display)
        .ok_or_else(|| io::Error::other("That screen is gone"))?;
    let ours = std::process::id() as i32;
    let apps = unsafe { content.applications() };
    let apps: Vec<_> = apps
        .iter()
        .filter(|app| unsafe { app.processID() } == ours)
        .collect();
    Ok(unsafe {
        SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::from_retained_slice(&apps),
            &NSArray::new(),
        )
    })
}

fn shareable_content() -> io::Result<Retained<SCShareableContent>> {
    wait_for(|answer| {
        let found = RcBlock::new(
            move |content: *mut SCShareableContent, error: *mut NSError| {
                let content = unsafe { Retained::retain(content) };
                let _ = answer.send(content.ok_or_else(|| problem(error)));
            },
        );
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                false, true, &found,
            )
        };
    })
}

fn wait_for<Value>(ask: impl FnOnce(Sender<io::Result<Value>>)) -> io::Result<Value> {
    let (answer, answered) = mpsc::channel();
    ask(answer);
    answered
        .recv_timeout(LONGEST_WAIT)
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}

fn problem(error: *mut NSError) -> io::Error {
    unsafe { Retained::retain(error) }
        .map_or_else(|| io::Error::other("the screen cannot be captured"), failed)
}

enum RecordingEvent {
    Started,
    Finished,
    Stopped { problem: Option<String> },
    Failed(String),
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = Sender<RecordingEvent>]
    struct RecordingDelegate;

    unsafe impl NSObjectProtocol for RecordingDelegate {}

    unsafe impl SCRecordingOutputDelegate for RecordingDelegate {
        #[unsafe(method(recordingOutputDidStartRecording:))]
        fn started(&self, _: &SCRecordingOutput) {
            self.tell(RecordingEvent::Started);
        }

        #[unsafe(method(recordingOutput:didFailWithError:))]
        fn failed(&self, _: &SCRecordingOutput, error: &NSError) {
            self.tell(RecordingEvent::Failed(error.localizedDescription().to_string()));
        }

        #[unsafe(method(recordingOutputDidFinishRecording:))]
        fn finished(&self, _: &SCRecordingOutput) {
            self.tell(RecordingEvent::Finished);
        }
    }

    unsafe impl SCStreamDelegate for RecordingDelegate {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            let was_asked = error.code() == SCStreamErrorCode::UserStopped.0;
            self.tell(RecordingEvent::Stopped {
                problem: (!was_asked).then(|| error.localizedDescription().to_string()),
            });
        }
    }
);

impl RecordingDelegate {
    fn new(events: Sender<RecordingEvent>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(events);
        unsafe { msg_send![super(this), init] }
    }

    fn tell(&self, event: RecordingEvent) {
        let _ = self.ivars().send(event);
    }
}

pub fn record(
    target: &CaptureTarget,
    output: &Path,
    started: impl Fn(),
    should_stop: impl Fn() -> bool,
) -> io::Result<()> {
    autoreleasepool(|_| {
        let source = Source::find(target)?;
        let settings = source.settings(video_size);
        let url = NSURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
        fs::remove_file(output).or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        })?;
        let (sender, events) = mpsc::channel();
        let delegate = RecordingDelegate::new(sender);
        let (stream, _recording) = unsafe {
            let file = SCRecordingOutputConfiguration::new();
            file.setOutputURL(&url);
            let recording = SCRecordingOutput::initWithConfiguration_delegate(
                SCRecordingOutput::alloc(),
                &file,
                ProtocolObject::from_ref(&*delegate),
            );
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &source.filter,
                &settings,
                Some(ProtocolObject::from_ref(&*delegate)),
            );
            stream
                .addRecordingOutput_error(&recording)
                .map_err(failed)?;
            (stream, recording)
        };
        wait_for(|answer| {
            let begun = RcBlock::new(move |error: *mut NSError| {
                let _ = answer.send(if error.is_null() {
                    Ok(())
                } else {
                    Err(problem(error))
                });
            });
            unsafe { stream.startCaptureWithCompletionHandler(Some(&begun)) };
        })?;
        let mut stopped_at = None;
        let mut stop_problem = None;
        loop {
            match events.recv_timeout(CHECK_TIME) {
                Ok(RecordingEvent::Started) => started(),
                Ok(RecordingEvent::Finished) => return Ok(()),
                Ok(RecordingEvent::Failed(message)) => return Err(io::Error::other(message)),
                Ok(RecordingEvent::Stopped { problem }) => {
                    stop_problem = problem;
                    stopped_at = Some(Instant::now());
                }
                Err(RecvTimeoutError::Disconnected) => return Err(problem(std::ptr::null_mut())),
                Err(RecvTimeoutError::Timeout) => {}
            }
            match stopped_at {
                None if should_stop() => {
                    unsafe { stream.stopCaptureWithCompletionHandler(None) };
                    stopped_at = Some(Instant::now());
                }
                Some(stopped) if stopped.elapsed() > LONGEST_FINISH => {
                    return Err(stop_problem
                        .map_or_else(|| io::ErrorKind::TimedOut.into(), io::Error::other));
                }
                _ => {}
            }
        }
    })
}

#[cfg(test)]
#[path = "capture_test.rs"]
mod tests;
