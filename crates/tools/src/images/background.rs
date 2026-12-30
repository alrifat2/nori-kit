use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{
    background::{Cutout, can_remove_background},
    image::image_info,
};

use super::with_suffix;

pub struct RemoveBackground;

impl Tool for RemoveBackground {
    fn id(&self) -> &str {
        "remove-background"
    }

    fn name(&self) -> &str {
        "Background"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        if !can_remove_background() {
            return Err(ToolError::Failed("Needs macOS 14".into()));
        }
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        for input in inputs {
            image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(&with_suffix(input, "no background"), "png"),
                estimated_bytes: None,
            });
        }
        let noun = if files.len() == 1 { "image" } else { "images" };
        Ok(Plan {
            summary: format!("{} {noun}", files.len()),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        let mut found_any = false;
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            let failed = |error| ToolError::io(&file.input, error);
            if let Some(cutout) = Cutout::find(&file.input).map_err(failed)? {
                cancel.check()?;
                let temporary = outputs.stage(&file.output)?;
                cutout.save_png(&temporary).map_err(failed)?;
                found_any = true;
            }
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        if !found_any {
            return Err(ToolError::NoSubject);
        }
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "background_test.rs"]
mod tests;
