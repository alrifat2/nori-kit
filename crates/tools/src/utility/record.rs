use std::path::PathBuf;

use nori_core::{
    capture::CaptureTarget,
    output::StagedOutputs,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::capture::{can_record, record};

use super::{plan_capture, planned_output};

pub struct RecordScreen {
    pub target: CaptureTarget,
    pub folder: Option<PathBuf>,
    pub stop: CancelToken,
}

impl Tool for RecordScreen {
    fn id(&self) -> &str {
        "record-screen"
    }

    fn name(&self) -> &str {
        "Screen Record"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if !can_record() {
            return Err(ToolError::Failed("Needs macOS 15".into()));
        }
        plan_capture(inputs, self.folder.as_deref(), "Recording", "mp4")
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        let mut staged = StagedOutputs::default();
        let temporary = staged.stage(planned_output(plan)?)?;
        record(
            &self.target,
            &temporary,
            || progress(0.0),
            || self.stop.is_cancelled() || cancel.is_cancelled(),
        )
        .map_err(|error| ToolError::Failed(error.to_string()))?;
        cancel.check()?;
        Ok(Outcome {
            outputs: staged.publish()?,
            note: None,
        })
    }
}
