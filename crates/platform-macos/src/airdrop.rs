use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender},
};

use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSSharingService, NSSharingServiceDelegate, NSSharingServiceNameSendViaAirDrop,
};
use objc2_foundation::{NSArray, NSError, NSOperationQueue, NSURL, NSUserCancelledError};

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

thread_local! {
    static OPEN: RefCell<Vec<Retained<SharingDelegate>>> = const { RefCell::new(Vec::new()) };
}

pub fn can_send(paths: &[PathBuf]) -> bool {
    autoreleasepool(|_| {
        airdrop()
            .zip(file_urls(paths))
            .is_some_and(|(service, urls)| unsafe { service.canPerformWithItems(Some(&urls)) })
    })
}

pub fn send(paths: &[PathBuf]) -> io::Result<Delivery> {
    if MainThreadMarker::new().is_some() {
        return Err(io::Error::other("AirDrop would block the main thread"));
    }
    let (answer, answered) = mpsc::channel();
    let paths = paths.to_vec();
    let open = RcBlock::new(move || {
        if let Err(error) = open_window(&paths, answer.clone()) {
            let _ = answer.send(Err(error));
        }
    });
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&open) };
    drop(open);
    answered
        .recv()
        .unwrap_or_else(|_| Err(io::Error::other("AirDrop closed without an answer")))
}

fn open_window(paths: &[PathBuf], answer: Answer) -> io::Result<()> {
    let unavailable = || io::Error::other("AirDrop is unavailable");
    let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
    let service = airdrop().ok_or_else(unavailable)?;
    let urls = file_urls(paths).ok_or(io::ErrorKind::InvalidFilename)?;
    let delegate = SharingDelegate::new(service, answer, mtm);
    let service = delegate.ivars().service.clone();
    service.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    OPEN.with_borrow_mut(|open| {
        open.retain(|delegate| delegate.is_waiting());
        open.push(delegate);
    });
    unsafe { service.performWithItems(&urls) };
    Ok(())
}

fn airdrop() -> Option<Retained<NSSharingService>> {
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
