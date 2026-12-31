use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use block2::{DynBlock, RcBlock};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSBackingStoreType, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSError, NSLocale, NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKWebView, WKWebViewConfiguration,
    WKWebsiteDataStore,
};

const LETTER: (f64, f64) = (612.0, 792.0);
const A4: (f64, f64) = (595.0, 842.0);
const LETTER_REGIONS: [&str; 12] = [
    "US", "CA", "MX", "CO", "CL", "VE", "PH", "PR", "GT", "CR", "PA", "DO",
];
const LONGEST_PRINT: Duration = Duration::from_secs(180);
const CHECK_INTERVAL: Duration = Duration::from_millis(30);
const ONLY_LOCAL: &str = r#"[
    {"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
    {"trigger": {"url-filter": "^file:"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}}
]"#;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Margins {
    pub fn all(side: f64) -> Self {
        Self {
            top: side,
            right: side,
            bottom: side,
            left: side,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paper {
    pub width: f64,
    pub height: f64,
    pub margins: Margins,
}

impl Paper {
    pub fn usual(margin: f64) -> Self {
        let region = NSLocale::currentLocale().regionCode();
        let is_letter =
            region.is_some_and(|region| LETTER_REGIONS.contains(&region.to_string().as_str()));
        let (width, height) = if is_letter { LETTER } else { A4 };
        Self {
            width,
            height,
            margins: Margins::all(margin),
        }
    }

    pub fn turned(self) -> Self {
        Self {
            width: self.height,
            height: self.width,
            ..self
        }
    }

    pub fn room(self) -> f64 {
        self.width - self.margins.left - self.margins.right
    }
}

type Answer = Sender<io::Result<()>>;

struct Printing {
    output: PathBuf,
    paper: Paper,
    view: Retained<WKWebView>,
    window: Retained<NSWindow>,
    answer: RefCell<Option<Answer>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Printing]
    struct Printer;

    unsafe impl NSObjectProtocol for Printer {}

    unsafe impl WKNavigationDelegate for Printer {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let url = unsafe { action.request() }.URL();
            let is_local = url.is_some_and(|url| {
                url.isFileURL()
                    || url
                        .scheme()
                        .is_some_and(|scheme| scheme.to_string() == "about")
            });
            decide.call((if is_local {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn loaded(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            if self.ivars().answer.borrow().is_some()
                && let Err(error) = self.print()
            {
                self.finish(Err(error));
            }
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.finish(Err(described(error)));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_early(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.finish(Err(described(error)));
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn stopped(&self, _: &WKWebView) {
            self.finish(Err(io::Error::other("the page stopped loading")));
        }
    }

    impl Printer {
        #[unsafe(method(printed:succeeded:context:))]
        fn printed(&self, _: &NSPrintOperation, succeeded: bool, _: *mut std::ffi::c_void) {
            self.finish(if succeeded {
                Ok(())
            } else {
                Err(io::Error::other("the page cannot be printed"))
            });
        }
    }
);

thread_local! {
    static OPEN: RefCell<Vec<Retained<Printer>>> = const { RefCell::new(Vec::new()) };
}

impl Printer {
    fn print(&self) -> io::Result<()> {
        let Printing {
            output,
            paper,
            view,
            window,
            ..
        } = self.ivars();
        let destination = NSURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
        let info = NSPrintInfo::new();
        info.setPaperSize(NSSize::new(paper.width, paper.height));
        info.setTopMargin(paper.margins.top);
        info.setRightMargin(paper.margins.right);
        info.setBottomMargin(paper.margins.bottom);
        info.setLeftMargin(paper.margins.left);
        info.setHorizontallyCentered(false);
        info.setVerticallyCentered(false);
        unsafe {
            info.setJobDisposition(NSPrintSaveJob);
            let key = ProtocolObject::from_ref(NSPrintJobSavingURL);
            info.dictionary().setObject_forKey(&destination, key);
        }
        let printing = unsafe { view.printOperationWithPrintInfo(&info) };
        printing.setShowsPrintPanel(false);
        printing.setShowsProgressPanel(false);
        printing.setJobTitle(Some(ns_string!("")));
        if let Some(sheet) = printing.view() {
            sheet.setFrame(whole(*paper));
        }
        unsafe {
            printing.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                window,
                Some(self),
                Some(sel!(printed:succeeded:context:)),
                std::ptr::null_mut(),
            );
        }
        Ok(())
    }

    fn finish(&self, result: io::Result<()>) {
        if let Some(answer) = self.ivars().answer.take() {
            let _ = answer.send(result);
            on_main_queue(|| {
                let finished: Vec<_> = OPEN.with_borrow_mut(|open| {
                    open.extract_if(.., |printer| printer.ivars().answer.borrow().is_none())
                        .collect()
                });
                drop(finished);
            });
        }
    }
}

pub fn print_page(
    page: &Path,
    output: &Path,
    paper: Paper,
    is_cancelled: &dyn Fn() -> bool,
) -> io::Result<()> {
    if MainThreadMarker::new().is_some() {
        return Err(io::Error::other("Printing would block the main thread"));
    }
    let (answer, answered) = mpsc::channel();
    let (page, output) = (page.to_owned(), output.to_owned());
    on_main_queue(move || {
        let (page, output, answer) = (page.clone(), output.clone(), answer.clone());
        with_local_rules(move |rules| {
            let opened = rules.and_then(|rules| open(&page, &output, paper, &rules, &answer));
            if let Err(error) = opened {
                let _ = answer.send(Err(error));
            }
        });
    });
    let started = Instant::now();
    loop {
        match answered.recv_timeout(CHECK_INTERVAL) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other("the page closed without an answer"));
            }
            Err(RecvTimeoutError::Timeout) if is_cancelled() => {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Err(RecvTimeoutError::Timeout) if started.elapsed() > LONGEST_PRINT => {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn open(
    page: &Path,
    output: &Path,
    paper: Paper,
    rules: &WKContentRuleList,
    answer: &Answer,
) -> io::Result<()> {
    let mtm = MainThreadMarker::new().ok_or(io::ErrorKind::Unsupported)?;
    let url = NSURL::from_file_path(page).ok_or(io::ErrorKind::InvalidFilename)?;
    let everything = NSURL::from_file_path("/").ok_or(io::ErrorKind::InvalidFilename)?;
    let view = unsafe {
        let setup = WKWebViewConfiguration::new(mtm);
        setup.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        setup
            .defaultWebpagePreferences()
            .setAllowsContentJavaScript(false);
        setup.userContentController().addContentRuleList(rules);
        WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), whole(paper), &setup)
    };
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            whole(paper),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            true,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setContentView(Some(&view));
    let printer = Printer::alloc(mtm).set_ivars(Printing {
        output: output.to_owned(),
        paper,
        view: view.clone(),
        window,
        answer: RefCell::new(Some(answer.clone())),
    });
    let printer: Retained<Printer> = unsafe { msg_send![super(printer), init] };
    unsafe { view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*printer))) };
    OPEN.with_borrow_mut(|open| open.push(printer));
    unsafe { view.loadFileURL_allowingReadAccessToURL(&url, &everything) }
        .map(drop)
        .ok_or_else(|| io::Error::other("the page cannot be opened"))
}

fn with_local_rules(ready: impl Fn(io::Result<Retained<WKContentRuleList>>) + 'static) {
    let store = MainThreadMarker::new()
        .and_then(|mtm| unsafe { WKContentRuleListStore::defaultStore(mtm) });
    let Some(store) = store else {
        ready(Err(io::Error::other("the network cannot be blocked")));
        return;
    };
    let compiled = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
        let rules = unsafe { Retained::retain(rules) };
        ready(rules.ok_or_else(|| {
            unsafe { error.as_ref() }.map_or_else(
                || io::Error::other("the network cannot be blocked"),
                described,
            )
        }));
    });
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(ns_string!("nori-only-local")),
            Some(&NSString::from_str(ONLY_LOCAL)),
            Some(&compiled),
        );
    }
}

fn on_main_queue(work: impl Fn() + Send + 'static) {
    let work = RcBlock::new(work);
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&work) };
}

fn whole(paper: Paper) -> NSRect {
    NSRect::new(NSPoint::ZERO, NSSize::new(paper.width, paper.height))
}

fn described(error: &NSError) -> io::Error {
    io::Error::other(error.localizedDescription().to_string())
}

#[cfg(test)]
#[path = "web_page_test.rs"]
mod tests;
