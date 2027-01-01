use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use futures::{StreamExt, channel::mpsc, future::join_all};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription};
use nori_core::{
    context::DropContext,
    job::{Job, JobEvent},
    rename::NamedItem,
    tool::{CancelToken, Plan, Tool, ToolError},
};
use nori_platform_macos::{converter::TextFormat, kind::drop_context};
use nori_tools::{
    data::{convert::ConvertTable, format::FormatJson},
    documents::{
        compress::CompressOffice, markdown::MarkdownToHtml, pdf::ConvertToPdf,
        rewrite::RewriteDocument, slides::SlidesToPngs,
    },
    files::{
        airdrop::AirDropFiles,
        duplicates::{Duplicates, find_duplicates},
        look_inside::{Inside, look_inside},
        rename::load_rename_source,
        share::ShareFiles,
        trash::TrashFiles,
        unzip::{UnzipFiles, needs_password},
        zip::ZipFiles,
    },
    images::{
        background::RemoveBackground,
        combine::CombineImages,
        compress::CompressImage,
        convert::{ConvertImage, ImageFormat},
        crop::load_crop_source,
        join::JoinImages,
        privacy::ProtectImage,
    },
    pdf::{
        arrange::{PagesSource, load_pages_source},
        compress::CompressPdf,
        convert::PdfToPngs,
        merge::MergePdfs,
        password::{PasswordTask, load_password_source, password_task},
        privacy::ProtectPdf,
        searchable::MakeSearchable,
        split::SplitPdfs,
        word::PdfToWord,
    },
    privacy::load_privacy_source,
};

use crate::{
    crop_editor::CropRequest,
    items::{RingAction, RingItem, UtilityAction, unlock_item},
    motion::CELEBRATION_TIME,
    password_editor::PasswordRequest,
    privacy_editor::PrivacyRequest,
    ring::{RingEvent, RingView},
};

const MESSAGE_TIME: Duration = Duration::from_millis(1500);

enum Stage {
    Picking,
    Launching,
    Planning,
    Choosing(Vec<Choice>),
    Running(Job),
    Closing,
}

struct Choice {
    item: RingItem,
    ready: Ready,
}

#[derive(Clone)]
enum Ready {
    Run { tool: Arc<dyn Tool>, plan: Plan },
    Open(WindowRequest),
}

#[derive(Clone)]
pub enum WindowRequest {
    Crop(CropRequest),
    Privacy(PrivacyRequest),
    Pages(PagesSource),
    Sign(PagesSource),
    Password(PasswordRequest),
    Rename(Vec<NamedItem>),
    Duplicates(Duplicates),
    Inside(Inside),
    Sharing { tool: Arc<dyn Tool>, plan: Plan },
    Utility(UtilityAction),
}

impl Ready {
    fn plan(&self) -> Option<&Plan> {
        match self {
            Self::Run { plan, .. } | Self::Open(WindowRequest::Sharing { plan, .. }) => Some(plan),
            Self::Open(_) => None,
        }
    }
}

fn tool_for(action: RingAction, paths: &[PathBuf]) -> Option<Arc<dyn Tool>> {
    let context = drop_context(paths);
    let is_pdf = context.is_pdf();
    let is_office = matches!(context, DropContext::Word | DropContext::Slides);
    Some(match action {
        RingAction::ConvertTo(ImageFormat::Png) if is_pdf => Arc::new(PdfToPngs),
        RingAction::ConvertTo(_) if is_pdf => return None,
        RingAction::ConvertTo(ImageFormat::Png) if context == DropContext::Slides => {
            Arc::new(SlidesToPngs)
        }
        RingAction::ConvertToWord if is_pdf => Arc::new(PdfToWord),
        RingAction::ConvertToWord => Arc::new(RewriteDocument {
            format: TextFormat::Word,
        }),
        RingAction::ConvertToText => Arc::new(RewriteDocument {
            format: TextFormat::Plain,
        }),
        RingAction::ConvertToPdf => Arc::new(ConvertToPdf),
        RingAction::ConvertToHtml => Arc::new(MarkdownToHtml),
        RingAction::ConvertToTable(format) => Arc::new(ConvertTable { format }),
        RingAction::FormatJson(style) => Arc::new(FormatJson { style }),
        RingAction::ZipPlain => Arc::new(ZipFiles::default()),
        RingAction::Unzip => Arc::new(UnzipFiles::default()),
        RingAction::ConvertTo(format) => Arc::new(ConvertImage { format }),
        RingAction::Compress if is_pdf => Arc::new(CompressPdf),
        RingAction::Compress if is_office => Arc::new(CompressOffice),
        RingAction::Compress => Arc::new(CompressImage),
        RingAction::Background => Arc::new(RemoveBackground),
        RingAction::Privacy if is_pdf => Arc::new(ProtectPdf::default()),
        RingAction::Privacy => Arc::new(ProtectImage::default()),
        RingAction::CombineToPdf => Arc::new(CombineImages),
        RingAction::Join(direction) => Arc::new(JoinImages { direction }),
        RingAction::Merge => Arc::new(MergePdfs),
        RingAction::Split => Arc::new(SplitPdfs::default()),
        RingAction::Searchable => Arc::new(MakeSearchable),
        RingAction::Trash => Arc::new(TrashFiles),
        RingAction::AirDrop => Arc::new(AirDropFiles),
        RingAction::Share => Arc::new(ShareFiles),
        RingAction::Convert
        | RingAction::Combine
        | RingAction::Crop
        | RingAction::Edit
        | RingAction::Sign
        | RingAction::Password
        | RingAction::Format
        | RingAction::Zip
        | RingAction::ZipLocked
        | RingAction::Rename
        | RingAction::Duplicates
        | RingAction::LookInside
        | RingAction::More
        | RingAction::Utility(_) => return None,
    })
}

fn has_options(action: RingAction) -> bool {
    matches!(
        action,
        RingAction::Convert
            | RingAction::Combine
            | RingAction::Format
            | RingAction::Zip
            | RingAction::More
    )
}

pub fn opens_window(action: RingAction, paths: &[PathBuf]) -> bool {
    match action {
        RingAction::Crop
        | RingAction::Edit
        | RingAction::Sign
        | RingAction::Password
        | RingAction::ZipLocked
        | RingAction::Unzip
        | RingAction::Rename
        | RingAction::Duplicates
        | RingAction::LookInside
        | RingAction::AirDrop
        | RingAction::Share => true,
        RingAction::Privacy => paths.len() == 1,
        _ => false,
    }
}

fn prepare(action: RingAction, paths: &[PathBuf]) -> Result<Ready, ToolError> {
    let opens_window = opens_window(action, paths);
    let request = match (action, tool_for(action, paths)) {
        (RingAction::Crop, _) => WindowRequest::Crop(CropRequest(load_crop_source(paths)?)),
        (RingAction::Privacy, _) if opens_window => {
            WindowRequest::Privacy(PrivacyRequest(load_privacy_source(paths)?))
        }
        (RingAction::Edit, _) => WindowRequest::Pages(load_pages_source(paths)?),
        (RingAction::Sign, _) => WindowRequest::Sign(load_pages_source(paths)?),
        (RingAction::Password, _) => {
            WindowRequest::Password(PasswordRequest::Pdf(load_password_source(paths)?))
        }
        (RingAction::ZipLocked, _) => WindowRequest::Password(PasswordRequest::Zip(paths.to_vec())),
        (RingAction::Unzip, _) if needs_password(paths)? => {
            WindowRequest::Password(PasswordRequest::Unzip(paths.to_vec()))
        }
        (RingAction::Rename, _) => WindowRequest::Rename(load_rename_source(paths)?),
        (RingAction::Duplicates, _) => {
            WindowRequest::Duplicates(find_duplicates(paths, &CancelToken::default())?)
        }
        (RingAction::LookInside, _) => WindowRequest::Inside(look_inside(paths)?),
        (_, Some(tool)) => {
            let plan = tool.plan(paths)?;
            if !opens_window || action == RingAction::Unzip {
                return Ok(Ready::Run { tool, plan });
            }
            WindowRequest::Sharing { tool, plan }
        }
        (_, None) => return Err(ToolError::NoInputs),
    };
    Ok(Ready::Open(request))
}

pub struct SessionClosed;

pub struct Session {
    ring: Entity<RingView>,
    stage: Stage,
    _ring_events: Subscription,
}

impl EventEmitter<SessionClosed> for Session {}
impl EventEmitter<WindowRequest> for Session {}

impl Session {
    pub fn new(ring: Entity<RingView>, cx: &mut Context<Self>) -> Self {
        let ring_events = cx.subscribe(&ring, |session, _, event: &RingEvent, cx| match event {
            RingEvent::Dropped { action, paths } => session.dropped(*action, paths.clone(), cx),
            RingEvent::Picked(action) => session.picked(*action, cx),
            RingEvent::HubClicked => session.hub_clicked(cx),
        });
        Self {
            ring,
            stage: Stage::Picking,
            _ring_events: ring_events,
        }
    }

    pub fn for_utilities(ring: Entity<RingView>, cx: &mut Context<Self>) -> Self {
        Self {
            stage: Stage::Launching,
            ..Self::new(ring, cx)
        }
    }

    pub fn look_for_locks(&self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let looking = cx
            .background_executor()
            .spawn(async move { password_task(&paths) });
        let ring = self.ring.downgrade();
        cx.spawn(async move |_, cx| {
            if let Ok(PasswordTask::Remove) = looking.await {
                let _ = ring.update(cx, |ring, cx| ring.replace_item(unlock_item(), cx));
            }
        })
        .detach();
    }

    pub fn is_picking(&self) -> bool {
        matches!(self.stage, Stage::Picking)
    }

    pub fn is_launching(&self) -> bool {
        matches!(self.stage, Stage::Launching)
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.stage, Stage::Planning | Stage::Running(_))
    }

    pub fn closes_on_outside_click(&self) -> bool {
        !self.is_picking() && !self.is_busy()
    }

    fn dropped(&mut self, action: RingAction, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.is_picking() {
            return;
        }
        if has_options(action) {
            self.plan_options(action, paths, cx);
        } else {
            self.prepare_dropped(action, paths, cx);
        }
    }

    fn picked(&mut self, action: RingAction, cx: &mut Context<Self>) {
        match &self.stage {
            Stage::Picking => self.set_status("Drop a file", cx),
            Stage::Launching => {
                if let RingAction::Utility(action) = action {
                    self.stage = Stage::Closing;
                    cx.emit(WindowRequest::Utility(action));
                    cx.emit(SessionClosed);
                }
            }
            Stage::Choosing(choices) => {
                let choice = choices.iter().find(|choice| choice.item.action == action);
                if let Some(ready) = choice.map(|choice| choice.ready.clone()) {
                    self.start(action, ready, cx);
                }
            }
            _ => {}
        }
    }

    fn hub_clicked(&mut self, cx: &mut Context<Self>) {
        if let Stage::Running(job) = &self.stage {
            job.cancel();
            self.set_status("Stopping", cx);
        } else {
            cx.emit(SessionClosed);
        }
    }

    fn start(&mut self, action: RingAction, ready: Ready, cx: &mut Context<Self>) {
        match ready {
            Ready::Run { tool, plan } => self.run(action, tool, plan, cx),
            Ready::Open(request) => {
                self.stage = Stage::Closing;
                cx.emit(request);
                cx.emit(SessionClosed);
            }
        }
    }

    fn prepare_dropped(&mut self, action: RingAction, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.stage = Stage::Planning;
        self.show(Vec::new(), "Reading", cx);
        self.ring.update(cx, |ring, cx| ring.start_working(cx));
        let preparing = cx
            .background_executor()
            .spawn(async move { prepare(action, &paths) });
        cx.spawn(async move |session, cx| {
            let result = preparing.await;
            let _ = session.update(cx, |session, cx| match result {
                Ok(ready) => session.start(action, ready, cx),
                Err(error) => session.planning_failed(error, cx),
            });
        })
        .detach();
    }

    fn plan_options(&mut self, group: RingAction, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.stage = Stage::Planning;
        self.ring.update(cx, |ring, cx| {
            ring.hold_options(group, None, "Reading", cx);
            ring.start_working(cx);
        });
        let options = self.ring.read(cx).options().to_vec();
        let paths: Arc<[PathBuf]> = paths.into();
        let planning = join_all(options.into_iter().map(|item| {
            let paths = paths.clone();
            cx.background_executor().spawn(async move {
                let ready = prepare(item.action, &paths)?;
                Ok(Choice { item, ready })
            })
        }));
        cx.spawn(async move |session, cx| {
            let results = planning.await;
            let _ = session.update(cx, |session, cx| session.planned(group, results, cx));
        })
        .detach();
    }

    fn planned(
        &mut self,
        group: RingAction,
        results: Vec<Result<Choice, ToolError>>,
        cx: &mut Context<Self>,
    ) {
        let mut choices = Vec::new();
        let mut failure = None;
        for result in results {
            match result {
                Ok(choice) => choices.push(choice),
                Err(error) => failure = Some(error),
            }
        }
        if !choices.is_empty() {
            let plans = choices
                .iter()
                .rev()
                .filter_map(|choice| choice.ready.plan());
            let summary = plans
                .max_by_key(|plan| plan.files.len())
                .map(|plan| plan.summary.clone())
                .unwrap_or_default();
            let items = choices.iter().map(|choice| choice.item.clone()).collect();
            self.stage = Stage::Choosing(choices);
            self.ring.update(cx, |ring, cx| {
                ring.hold_options(group, Some(items), summary, cx)
            });
        } else if let Some(error) = failure {
            self.planning_failed(error, cx);
        }
    }

    fn planning_failed(&mut self, error: ToolError, cx: &mut Context<Self>) {
        match error {
            ToolError::Failed(message) => self.finish_with_message(message, cx),
            error => self.finish_with_error(&error, cx),
        }
    }

    fn run(&mut self, action: RingAction, tool: Arc<dyn Tool>, plan: Plan, cx: &mut Context<Self>) {
        let outputs: HashSet<_> = plan.files.iter().map(|file| &file.output).collect();
        let planned = outputs.len();
        let (working, done) = match action {
            RingAction::Compress => ("Compressing", plan.summary.clone()),
            RingAction::Background => ("Removing", "Background removed".into()),
            RingAction::Privacy => ("Checking", "Metadata removed".into()),
            RingAction::Merge => ("Merging", plan.summary.clone()),
            RingAction::Split => ("Splitting", plan.summary.clone()),
            RingAction::Searchable => ("Reading", "Now searchable".into()),
            RingAction::CombineToPdf => ("Combining", format!("{} combined", plan.summary)),
            RingAction::Join(_) => ("Joining", format!("{} joined", plan.files.len())),
            RingAction::ZipPlain => ("Zipping", format!("{} zipped", plan.summary)),
            RingAction::Unzip => ("Unzipping", plan.summary.clone()),
            RingAction::FormatJson(_) => ("Formatting", format!("{} formatted", plan.summary)),
            RingAction::Trash => ("Moving", format!("{} trashed", plan.summary)),
            _ => ("Converting", format!("{planned} converted")),
        };
        let (sender, mut events) = mpsc::unbounded();
        let job = Job::start(tool, plan, move |event| {
            let _ = sender.unbounded_send(event);
        });
        match job {
            Ok(job) => self.stage = Stage::Running(job),
            Err(error) => {
                self.finish_with_error(&ToolError::Failed(error.to_string()), cx);
                return;
            }
        }
        self.show(Vec::new(), working, cx);
        self.ring.update(cx, |ring, cx| ring.start_working(cx));
        cx.spawn(async move |session, cx| {
            while let Some(event) = events.next().await {
                let _ = session.update(cx, |session, cx| match event {
                    JobEvent::Progress(fraction) => {
                        session.ring.update(cx, |ring, cx| {
                            ring.set_progress(fraction, cx);
                            ring.set_status(format!("{:.0}%", fraction * 100.0), cx);
                        });
                    }
                    JobEvent::Finished(Ok(outcome)) if outcome.outputs.len() < planned => {
                        let finished = outcome.outputs.len();
                        session.finish_with_message(format!("{finished} of {planned} done"), cx);
                    }
                    JobEvent::Finished(Ok(outcome)) => {
                        session.succeeded(outcome.note.unwrap_or_else(|| done.clone()), cx)
                    }
                    JobEvent::Finished(Err(error)) => session.finish_with_error(&error, cx),
                });
            }
        })
        .detach();
    }

    fn succeeded(&mut self, status: String, cx: &mut Context<Self>) {
        self.stage = Stage::Closing;
        self.ring.update(cx, |ring, cx| ring.celebrate(status, cx));
        self.close_after(CELEBRATION_TIME, cx);
    }

    fn finish_with_error(&mut self, error: &ToolError, cx: &mut Context<Self>) {
        let message = match error {
            ToolError::Cancelled => "Cancelled",
            ToolError::Unsupported(_) => "Can't use this file",
            ToolError::NoInputs => "No files",
            ToolError::NoSubject => "No subject found",
            ToolError::NoText => "No text found",
            ToolError::Io { .. } | ToolError::Failed(_) => "Failed",
        };
        if !matches!(error, ToolError::Cancelled) {
            eprintln!("Tool failed: {error}");
        }
        self.finish_with_message(message, cx);
    }

    fn finish_with_message(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.stage = Stage::Closing;
        self.show(Vec::new(), message, cx);
        self.close_after(MESSAGE_TIME, cx);
    }

    fn close_after(&self, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |session, cx| {
            cx.background_executor().timer(delay).await;
            let _ = session.update(cx, |_, cx| cx.emit(SessionClosed));
        })
        .detach();
    }

    fn show(&self, items: Vec<RingItem>, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.ring
            .update(cx, |ring, cx| ring.show(items, status, cx));
    }

    fn set_status(&self, status: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.ring.update(cx, |ring, cx| ring.set_status(status, cx));
    }
}

#[cfg(test)]
#[path = "session_test.rs"]
mod tests;
