use std::path::PathBuf;

use nori_core::{
    capture::CaptureTarget,
    output::StagedOutputs,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::capture::{Shot, can_take_shots};

use super::{plan_capture, planned_output};

pub struct TakeScreenshot {
    pub target: CaptureTarget,
    pub folder: Option<PathBuf>,
}

impl Tool for TakeScreenshot {
    fn id(&self) -> &str {
        "take-screenshot"
    }

    fn name(&self) -> &str {
        "Screenshot"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if !can_take_shots() {
            return Err(ToolError::Failed("Needs macOS 14".into()));
        }
        plan_capture(inputs, self.folder.as_deref(), "Screenshot", "png")
    }

    fn run(
        &self,
        plan: &Plan,
        _: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        let output = planned_output(plan)?;
        let shot =
            Shot::take(&self.target).map_err(|error| ToolError::Failed(error.to_string()))?;
        let mut staged = StagedOutputs::default();
        let temporary = staged.stage(output)?;
        shot.save_png(&temporary)
            .map_err(|error| ToolError::io(output, error))?;
        cancel.check()?;
        Ok(Outcome {
            outputs: staged.publish()?,
            note: None,
        })
    }
}
