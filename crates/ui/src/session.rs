use std::{path::PathBuf, sync::Arc, time::Duration};

use futures::{StreamExt, channel::mpsc};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription};
use nori_core::{
    job::{Job, JobEvent},
    tool::{Outcome, Plan, Tool, ToolError},
};
use nori_tools::images::convert::{ConvertImage, ImageFormat};

use crate::{
    items::{RingAction, RingItem, format_items},
    motion::CELEBRATION_TIME,
    ring::{RingEvent, RingView},
};

const MESSAGE_TIME: Duration = Duration::from_millis(1500);

enum Stage {
    Picking,
    Planning,
    Choosing(Vec<(ImageFormat, Plan)>),
    Running(Job),
    Closing,
}

pub struct SessionClosed;

pub struct Session {
    ring: Entity<RingView>,
    stage: Stage,
    _ring_events: Subscription,
}

impl EventEmitter<SessionClosed> for Session {}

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
        self.ring.update(cx, |ring, cx| ring.start_working(cx));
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
        self.show(Vec::new(), "Converting", cx);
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
                    JobEvent::Finished(Ok(outcome)) => session.converted(&outcome, cx),
                    JobEvent::Finished(Err(error)) => session.finish_with_error(&error, cx),
                });
            }
        })
        .detach();
    }

    fn converted(&mut self, outcome: &Outcome, cx: &mut Context<Self>) {
        self.stage = Stage::Closing;
        let status = format!("{} converted", outcome.outputs.len());
        self.ring.update(cx, |ring, cx| ring.celebrate(status, cx));
        self.close_after(CELEBRATION_TIME, cx);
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
