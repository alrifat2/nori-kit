use std::{fs, path::PathBuf};

use nori_core::tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError};
use nori_platform_macos::airdrop::{Delivery, can_send, send};

pub struct AirDropFiles;

impl Tool for AirDropFiles {
    fn id(&self) -> &str {
        "airdrop-files"
    }

    fn name(&self) -> &str {
        "AirDrop"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let plan = plan_items(inputs)?;
        if can_send(&items(&plan)) {
            Ok(plan)
        } else {
            Err(ToolError::Failed("AirDrop is off".into()))
        }
    }

    fn run(
        &self,
        plan: &Plan,
        _: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        match send(&items(plan)) {
            Ok(Delivery::Sent) => Ok(Outcome {
                outputs: Vec::new(),
                note: None,
            }),
            Ok(Delivery::Cancelled) => Err(ToolError::Cancelled),
            Err(error) => Err(ToolError::Failed(error.to_string())),
        }
    }
}

fn plan_items(inputs: &[PathBuf]) -> Result<Plan, ToolError> {
    if inputs.is_empty() {
        return Err(ToolError::NoInputs);
    }
    let mut files: Vec<PlannedFile> = Vec::new();
    for input in inputs {
        fs::metadata(input).map_err(|error| ToolError::io(input, error))?;
        if files.iter().all(|file| file.input != *input) {
            files.push(PlannedFile {
                input: input.clone(),
                output: input.clone(),
                estimated_bytes: None,
            });
        }
    }
    let noun = if files.len() == 1 { "item" } else { "items" };
    Ok(Plan {
        summary: format!("{} {noun}", files.len()),
        files,
    })
}

fn items(plan: &Plan) -> Vec<PathBuf> {
    plan.files.iter().map(|file| file.input.clone()).collect()
}

#[cfg(test)]
#[path = "airdrop_test.rs"]
mod tests;
