use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
};

use block2::RcBlock;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSColor, NSEvent, NSPanel, NSPopUpMenuWindowLevel,
    NSSharingService, NSSharingServiceDelegate, NSSharingServiceNameSendViaAirDrop,
    NSSharingServicePicker, NSSharingServicePickerDelegate, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSError, NSOperationQueue, NSRect, NSRectEdge, NSSize, NSURL, NSUserCancelledError,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    Cancelled,
}

type Answer = Sender<io::Result<Delivery>>;

struct Sharing {
    service: Retained<NSSharingService>,
    answer: RefCell<Option<Answer>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sharing]
    struct SharingDelegate;

    unsafe impl NSObjectProtocol for SharingDelegate {}

    unsafe impl NSSharingServiceDelegate for SharingDelegate {
        #[unsafe(method(sharingService:didShareItems:))]
        fn shared(&self, _: &NSSharingService, _: &NSArray) {
            self.finish(Ok(Delivery::Sent));
        }

        #[unsafe(method(sharingService:didFailToShareItems:error:))]
        fn failed(&self, _: &NSSharingService, _: &NSArray, error: &NSError) {
            self.finish(if error.code() == NSUserCancelledError {
                Ok(Delivery::Cancelled)
            } else {
                Err(io::Error::other(error.localizedDescription().to_string()))
            });
        }
    }
);

impl SharingDelegate {
    fn new(
        service: Retained<NSSharingService>,
        answer: Answer,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Sharing {
            service,
            answer: RefCell::new(Some(answer)),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn finish(&self, result: io::Result<Delivery>) {
        if let Some(answer) = self.ivars().answer.take() {
            let _ = answer.send(result);
        }
    }

    fn is_waiting(&self) -> bool {
        self.ivars().answer.borrow().is_some()
    }
}

struct Picking {
    picker: Retained<NSSharingServicePicker>,
    anchor: Retained<NSPanel>,
    answer: RefCell<Option<Answer>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Picking]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl NSSharingServicePickerDelegate for PickerDelegate {
        #[unsafe(method_id(sharingServicePicker:delegateForSharingService:))]
        fn delegate_for(
            &self,
            _: &NSSharingServicePicker,
            service: &NSSharingService,
        ) -> Option<Retained<ProtocolObject<dyn NSSharingServiceDelegate>>> {
            self.ivars().answer.take().map(|answer| {
                let delegate = SharingDelegate::new(service.retain(), answer, self.mtm());
                keep_until_answered(delegate.clone());
                ProtocolObject::from_retained(delegate)
            })
        }

        #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
        fn chose(&self, _: &NSSharingServicePicker, service: Option<&NSSharingService>) {
            self.ivars().anchor.orderOut(None);
            if service.is_none()
                && let Some(answer) = self.ivars().answer.take()
            {
                let _ = answer.send(Ok(Delivery::Cancelled));
            }
        }
    }
);

impl PickerDelegate {
    fn new(
        picker: Retained<NSSharingServicePicker>,
        anchor: Retained<NSPanel>,
        answer: Answer,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Picking {
            picker,
            anchor,
            answer: RefCell::new(Some(answer)),
        });
        unsafe { msg_send![super(this), init] }
    }
}

thread_local! {
    static OPEN: RefCell<Vec<Retained<SharingDelegate>>> = const { RefCell::new(Vec::new()) };
    static PICKER: RefCell<Option<Retained<PickerDelegate>>> = const { RefCell::new(None) };
}

fn keep_until_answered(delegate: Retained<SharingDelegate>) {
    OPEN.with_borrow_mut(|open| {
        open.retain(|delegate| delegate.is_waiting());
        open.push(delegate);
    });
}

pub fn can_airdrop(paths: &[PathBuf]) -> bool {
    autoreleasepool(|_| {
        airdrop_service()
            .zip(file_urls(paths))
            .is_some_and(|(service, urls)| unsafe { service.canPerformWithItems(Some(&urls)) })
    })
}

pub fn airdrop(paths: &[PathBuf]) -> io::Result<Delivery> {
    wait_for_answer(paths, open_airdrop)
}

pub fn share(paths: &[PathBuf]) -> io::Result<Delivery> {
    wait_for_answer(paths, open_picker)
}

fn wait_for_answer(
    paths: &[PathBuf],
    open: fn(&[PathBuf], Answer) -> io::Result<()>,
) -> io::Result<Delivery> {
    if MainThreadMarker::new().is_some() {
        return Err(io::Error::other("Sharing would block the main thread"));
    }
    let (answer, answered) = mpsc::channel();
    let paths = paths.to_vec();
    let open = RcBlock::new(move || {
        if let Err(error) = open(&paths, answer.clone()) {
            let _ = answer.send(Err(error));
        }
    });
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&open) };
    drop(open);
    answered
        .recv()
        .unwrap_or_else(|_| Err(io::Error::other("Sharing closed without an answer")))
}

fn open_airdrop(paths: &[PathBuf], answer: Answer) -> io::Result<()> {
    let unavailable = || io::Error::other("AirDrop is unavailable");
    let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
    let service = airdrop_service().ok_or_else(unavailable)?;
    let urls = file_urls(paths).ok_or(io::ErrorKind::InvalidFilename)?;
    let delegate = SharingDelegate::new(service, answer, mtm);
    let service = delegate.ivars().service.clone();
    service.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    keep_until_answered(delegate);
    unsafe { service.performWithItems(&urls) };
    Ok(())
}

fn open_picker(paths: &[PathBuf], answer: Answer) -> io::Result<()> {
    let unavailable = || io::Error::other("Sharing is unavailable");
    let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
    let urls = file_urls(paths).ok_or(io::ErrorKind::InvalidFilename)?;
    let anchor = anchor_at_cursor(mtm);
    let view = anchor.contentView().ok_or_else(unavailable)?;
    let picker =
        unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &urls) };
    let delegate = PickerDelegate::new(picker, anchor, answer, mtm);
    PICKER.set(Some(delegate.clone()));
    let Picking { picker, anchor, .. } = delegate.ivars();
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    NSApplication::sharedApplication(mtm).activate();
    anchor.orderFrontRegardless();
    picker.showRelativeToRect_ofView_preferredEdge(view.bounds(), &view, NSRectEdge::MinY);
    Ok(())
}

fn anchor_at_cursor(mtm: MainThreadMarker) -> Retained<NSPanel> {
    let anchor = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSEvent::mouseLocation(), NSSize::new(1.0, 1.0)),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    unsafe { anchor.setReleasedWhenClosed(false) };
    anchor.setHidesOnDeactivate(false);
    anchor.setOpaque(false);
    anchor.setBackgroundColor(Some(&NSColor::clearColor()));
    anchor.setHasShadow(false);
    anchor.setLevel(NSPopUpMenuWindowLevel);
    anchor.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    anchor
}

fn airdrop_service() -> Option<Retained<NSSharingService>> {
    NSSharingService::sharingServiceNamed(unsafe { NSSharingServiceNameSendViaAirDrop })
}

fn file_urls(paths: &[PathBuf]) -> Option<Retained<NSArray>> {
    let urls = paths
        .iter()
        .map(|path| file_url(path))
        .collect::<Option<Vec<_>>>()?;
    Some(NSArray::from_retained_slice(&urls))
}

fn file_url(path: &Path) -> Option<Retained<AnyObject>> {
    NSURL::from_file_path(path).map(|url| url.into_super().into_super())
}
