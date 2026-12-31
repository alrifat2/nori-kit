use std::{path::PathBuf, sync::Arc, time::Duration};

use futures::{StreamExt, channel::mpsc, future::join_all};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription};
use nori_core::{
    job::{Job, JobEvent},
    tool::{Plan, Tool, ToolError},
};
use nori_tools::{
    files::{airdrop::AirDropFiles, share::ShareFiles, trash::TrashFiles},
    images::{
        background::RemoveBackground,
        compress::CompressImage,
        convert::ConvertImage,
        crop::load_crop_source,
        privacy::{ProtectImage, load_privacy_source},
    },
};

use crate::{
    crop_editor::CropRequest,
    items::{RingAction, RingItem},
    motion::CELEBRATION_TIME,
    privacy_editor::PrivacyRequest,
    ring::{RingEvent, RingView},
};

const MESSAGE_TIME: Duration = Duration::from_millis(1500);

enum Stage {
    Picking,
    Planning,
    Choosing(Vec<Choice>),
    Running(Job),
    Closing,
}

#[derive(Clone)]
struct Choice {
    item: RingItem,
    tool: Arc<dyn Tool>,
    plan: Plan,
}

fn tool_for(action: RingAction) -> Option<Arc<dyn Tool>> {
    match action {
        RingAction::ConvertTo(format) => Some(Arc::new(ConvertImage { format })),
        RingAction::Compress => Some(Arc::new(CompressImage)),
        RingAction::Background => Some(Arc::new(RemoveBackground)),
        RingAction::Privacy => Some(Arc::new(ProtectImage::default())),
        RingAction::Trash => Some(Arc::new(TrashFiles)),
        RingAction::AirDrop => Some(Arc::new(AirDropFiles)),
        RingAction::Share => Some(Arc::new(ShareFiles)),
        RingAction::Convert | RingAction::Crop | RingAction::More => None,
    }
}

pub fn opens_window(action: RingAction, paths: &[PathBuf]) -> bool {
    match action {
        RingAction::Crop | RingAction::AirDrop | RingAction::Share => true,
        RingAction::Privacy => paths.len() == 1,
        _ => false,
    }
}

pub struct SessionClosed;

#[derive(Clone)]
pub struct SharingRequest {
    pub tool: Arc<dyn Tool>,
    pub plan: Plan,
}

pub struct Session {
    ring: Entity<RingView>,
    stage: Stage,
    _ring_events: Subscription,
}

impl EventEmitter<SessionClosed> for Session {}
impl EventEmitter<SharingRequest> for Session {}
impl EventEmitter<CropRequest> for Session {}
impl EventEmitter<PrivacyRequest> for Session {}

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

    pub fn is_picking(&self) -> bool {
        matches!(self.stage, Stage::Picking)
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
        let opens_window = opens_window(action, &paths);
        match (action, tool_for(action)) {
            (RingAction::Crop, _) => {
                self.open_window(move || load_crop_source(&paths).map(CropRequest), cx)
            }
            (RingAction::Privacy, _) if opens_window => {
                self.open_window(move || load_privacy_source(&paths).map(PrivacyRequest), cx)
            }
            (_, Some(tool)) if opens_window => self.open_window(
                move || {
                    let plan = tool.plan(&paths)?;
                    Ok(SharingRequest { tool, plan })
                },
                cx,
            ),
            (_, Some(tool)) => self.run_dropped(action, tool, paths, cx),
            (_, None) => self.plan_options(action, paths, cx),
        }
    }

    fn picked(&mut self, action: RingAction, cx: &mut Context<Self>) {
        match (action, &self.stage) {
            (_, Stage::Picking) => self.set_status("Drop a file", cx),
            (_, Stage::Choosing(choices)) => {
                let choice = choices.iter().find(|choice| choice.item.action == action);
                if let Some(Choice { tool, plan, .. }) = choice.cloned() {
                    if action == RingAction::Share {
                        self.close_with(SharingRequest { tool, plan }, cx);
                    } else {
                        self.run(action, tool, plan, cx);
                    }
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

    fn open_window<Request: Send + 'static>(
        &mut self,
        load: impl FnOnce() -> Result<Request, ToolError> + Send + 'static,
        cx: &mut Context<Self>,
    ) where
        Self: EventEmitter<Request>,
    {
        self.stage = Stage::Planning;
        self.show(Vec::new(), "Reading", cx);
        self.ring.update(cx, |ring, cx| ring.start_working(cx));
        let loading = cx.background_executor().spawn(async move { load() });
        cx.spawn(async move |session, cx| {
            let result = loading.await;
            let _ = session.update(cx, |session, cx| match result {
                Ok(request) => session.close_with(request, cx),
                Err(error) => session.planning_failed(error, cx),
            });
        })
        .detach();
    }

    fn close_with<Request: 'static>(&mut self, request: Request, cx: &mut Context<Self>)
    where
        Self: EventEmitter<Request>,
    {
        self.stage = Stage::Closing;
        cx.emit(request);
        cx.emit::<SessionClosed>(SessionClosed);
    }

    fn run_dropped(
        &mut self,
        action: RingAction,
        tool: Arc<dyn Tool>,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.stage = Stage::Planning;
        self.show(Vec::new(), "Reading", cx);
        self.ring.update(cx, |ring, cx| ring.start_working(cx));
        let planning = cx.background_executor().spawn({
            let tool = tool.clone();
            async move { tool.plan(&paths) }
        });
        cx.spawn(async move |session, cx| {
            let result = planning.await;
            let _ = session.update(cx, |session, cx| match result {
                Ok(plan) => session.run(action, tool, plan, cx),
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
        let planning = join_all(options.into_iter().filter_map(|item| {
            let tool = tool_for(item.action)?;
            let paths = paths.clone();
            Some(cx.background_executor().spawn(async move {
                let plan = tool.plan(&paths)?;
                Ok(Choice { item, tool, plan })
            }))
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
        if let Some(largest) = choices.iter().max_by_key(|choice| choice.plan.files.len()) {
            let summary = largest.plan.summary.clone();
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
        let planned = plan.files.len();
        let (working, done) = match action {
            RingAction::Compress => ("Compressing", plan.summary.clone()),
            RingAction::Background => ("Removing", "Background removed".into()),
            RingAction::Privacy => ("Checking", "Metadata removed".into()),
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
            ToolError::Unsupported(_) => "Images only",
            ToolError::NoInputs => "No files",
            ToolError::NoSubject => "No subject found",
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
