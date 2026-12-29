use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    thread::{self, JoinHandle},
};

use crate::tool::{CancelToken, Outcome, Plan, Tool, ToolError};

#[derive(Debug)]
pub enum JobEvent {
    Progress(f32),
    Finished(Result<Outcome, ToolError>),
}

#[derive(Debug)]
pub struct Job {
    cancel: CancelToken,
    thread: JoinHandle<()>,
}

impl Job {
    pub fn start(
        tool: Arc<dyn Tool>,
        plan: Plan,
        on_event: impl Fn(JobEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let cancel = CancelToken::default();
        let thread = thread::Builder::new()
            .name(format!("nori-job-{}", tool.id()))
            .spawn({
                let cancel = cancel.clone();
                move || {
                    let progress =
                        |fraction: f32| on_event(JobEvent::Progress(fraction.clamp(0.0, 1.0)));
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        cancel.check()?;
                        tool.run(&plan, &progress, &cancel)
                    }))
                    .unwrap_or_else(|_| {
                        Err(ToolError::Failed(format!(
                            "{} stopped unexpectedly",
                            tool.name()
                        )))
                    });
                    on_event(JobEvent::Finished(result));
                }
            })?;
        Ok(Self { cancel, thread })
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn wait(self) {
        let _ = self.thread.join();
    }
}

#[cfg(test)]
#[path = "job_test.rs"]
mod tests;
