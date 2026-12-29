use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use futures::{StreamExt, channel::mpsc};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription};
use nori_core::{
    job::{Job, JobEvent},
    tool::{Outcome, Plan, Tool, ToolError},
    undo::{Trash, UndoLog},
};
use nori_tools_images::convert::{ConvertImage, ImageFormat};

use crate::{
    items::{RingAction, RingItem, finished_items, format_items},
    ring::{RingEvent, RingView},
};

const MESSAGE_TIME: Duration = Duration::from_millis(1500);
const FINISHED_TIME: Duration = Duration::from_secs(6);
const HOVER_CHECK: Duration = Duration::from_secs(1);

pub type SharedTrash = Arc<dyn Trash + Send + Sync>;
pub type SharedUndoLog = Arc<Mutex<UndoLog>>;

enum Stage {
    Picking,
    Planning,
    Choosing(Vec<(ImageFormat, Plan)>),
    Running(Job),
    Finished,
    Undoing,
    Message,
}

pub struct SessionClosed;

pub struct Session {
    ring: Entity<RingView>,
    stage: Stage,
    undo_log: SharedUndoLog,
    trash: SharedTrash,
    _ring_events: Subscription,
}

impl EventEmitter<SessionClosed> for Session {}

impl Session {
    pub fn new(
        ring: Entity<RingView>,
        undo_log: SharedUndoLog,
        trash: SharedTrash,
        cx: &mut Context<Self>,
    ) -> Self {
        let ring_events = cx.subscribe(&ring, |session, _, event: &RingEvent, cx| match event {
            RingEvent::Dropped { action, paths } => session.dropped(*action, paths.clone(), cx),
            RingEvent::Picked(action) => session.picked(*action, cx),
            RingEvent::HubClicked => session.hub_clicked(cx),
        });
        Self {
            ring,
            stage: Stage::Picking,
            undo_log,
            trash,
            _ring_events: ring_events,
        }
    }

    pub fn is_picking(&self) -> bool {
        matches!(self.stage, Stage::Picking)
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.stage,
            Stage::Planning | Stage::Running(_) | Stage::Undoing
        )
    }

    pub fn closes_on_outside_click(&self) -> bool {
        !self.is_picking() && !self.is_busy()
    }

    fn dropped(&mut self, action: RingAction, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        match (action, &self.stage) {
            (RingAction::Convert, Stage::Picking) => self.plan_conversions(paths, cx),
            (RingAction::ComingSoon, Stage::Picking) => self.finish_with_message("Coming soon", cx),
            _ => {}
        }
    }

    fn picked(&mut self, action: RingAction, cx: &mut Context<Self>) {
        match (action, &self.stage) {
            (RingAction::Convert, Stage::Picking) => self.set_status("Drop a file", cx),
            (RingAction::ComingSoon, Stage::Picking) => self.set_status("Coming soon", cx),
            (RingAction::ConvertTo(format), Stage::Choosing(plans)) => {
                let plan = plans.iter().find(|(candidate, _)| *candidate == format);
                if let Some((_, plan)) = plan {
                    self.convert(format, plan.clone(), cx);
                }
            }
            (RingAction::Undo, Stage::Finished) => self.undo(cx),
            (RingAction::Done, Stage::Finished) => cx.emit(SessionClosed),
            _ => {}
        }
    }

    fn hub_clicked(&mut self, cx: &mut Context<Self>) {
        if let Stage::Running(job) = &self.stage {
            job.cancel();
            self.set_status("Stopping", cx);
        } else if !self.is_busy() {
            cx.emit(SessionClosed);
        }
    }

    fn plan_conversions(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.stage = Stage::Planning;
        self.show(Vec::new(), "Reading", cx);
        let planning = cx.background_executor().spawn(async move {
            ImageFormat::ALL.map(|format| (format, ConvertImage { format }.plan(&paths)))
        });
        cx.spawn(async move |session, cx| {
            let results = planning.await;
            let _ = session.update(cx, |session, cx| session.planned(results, cx));
        })
        .detach();
    }

    fn planned(
        &mut self,
        results: [(ImageFormat, Result<Plan, ToolError>); 3],
        cx: &mut Context<Self>,
    ) {
        let mut plans = Vec::new();
        let mut failure = None;
        for (format, result) in results {
            match result {
                Ok(plan) => plans.push((format, plan)),
                Err(error) => failure = Some(error),
            }
        }
        if let Some((_, plan)) = plans.iter().max_by_key(|(_, plan)| plan.files.len()) {
            let summary = plan.summary.clone();
            let items = format_items(plans.iter().map(|(format, _)| *format));
            self.stage = Stage::Choosing(plans);
            self.show(items, summary, cx);
        } else if let Some(error) = failure {
            self.finish_with_error(&error, cx);
        }
    }

    fn convert(&mut self, format: ImageFormat, plan: Plan, cx: &mut Context<Self>) {
        let (sender, mut events) = mpsc::unbounded();
        let job = Job::start(Arc::new(ConvertImage { format }), plan, move |event| {
            let _ = sender.unbounded_send(event);
        });
        match job {
            Ok(job) => self.stage = Stage::Running(job),
            Err(error) => {
                self.finish_with_error(&ToolError::Failed(error.to_string()), cx);
                return;
            }
        }
        self.show(Vec::new(), "0%", cx);
        cx.spawn(async move |session, cx| {
            while let Some(event) = events.next().await {
                let _ = session.update(cx, |session, cx| match event {
                    JobEvent::Progress(fraction) => {
                        session.set_status(format!("{:.0}%", fraction * 100.0), cx)
                    }
                    JobEvent::Finished(Ok(outcome)) => session.converted(format, outcome, cx),
                    JobEvent::Finished(Err(error)) => session.finish_with_error(&error, cx),
                });
            }
        })
        .detach();
    }

    fn converted(&mut self, format: ImageFormat, outcome: Outcome, cx: &mut Context<Self>) {
        self.undo_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("Convert to {}", format.name()), outcome.undo);
        self.stage = Stage::Finished;
        self.show(
            finished_items(),
            format!("{} converted", outcome.outputs.len()),
            cx,
        );
        self.close_after(FINISHED_TIME, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Undoing;
        self.show(Vec::new(), "Undoing", cx);
        let undo_log = self.undo_log.clone();
        let trash = self.trash.clone();
        let undoing = cx.background_executor().spawn(async move {
            undo_log
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .undo_last(trash.as_ref())
        });
        cx.spawn(async move |session, cx| {
            let result = undoing.await;
            let _ = session.update(cx, |session, cx| match result {
                Ok(_) => session.finish_with_message("Undone", cx),
                Err(error) => {
                    eprintln!("Undo failed: {error}");
                    session.stage = Stage::Finished;
                    session.show(finished_items(), "Undo failed", cx);
                    session.close_after(FINISHED_TIME, cx);
                }
            });
        })
        .detach();
    }

    fn finish_with_error(&mut self, error: &ToolError, cx: &mut Context<Self>) {
        let message = match error {
            ToolError::Cancelled => "Cancelled",
            ToolError::Unsupported(_) => "Images only",
            ToolError::NoInputs => "No files",
            ToolError::Io { .. } | ToolError::Failed(_) => "Failed",
        };
        if !matches!(error, ToolError::Cancelled) {
            eprintln!("Convert failed: {error}");
        }
        self.finish_with_message(message, cx);
    }

    fn finish_with_message(&mut self, message: &'static str, cx: &mut Context<Self>) {
        self.stage = Stage::Message;
        self.show(Vec::new(), message, cx);
        self.close_after(MESSAGE_TIME, cx);
    }

    fn close_after(&self, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |session, cx| {
            cx.background_executor().timer(delay).await;
            loop {
                let waiting = session.update(cx, |session, cx| {
                    let in_use = matches!(session.stage, Stage::Finished)
                        && session.ring.read(cx).is_hovered();
                    if !in_use && session.closes_on_outside_click() {
                        cx.emit(SessionClosed);
                    }
                    in_use
                });
                if !waiting.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(HOVER_CHECK).await;
            }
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
