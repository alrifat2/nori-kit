use std::{fs, io, path::PathBuf};

use nori_core::tool::{Outcome, Plan, PlannedFile, ToolError};
use nori_platform_macos::sharing::Delivery;

pub mod airdrop;
pub mod duplicates;
pub mod look_inside;
pub mod rename;
pub mod share;
pub mod trash;
pub mod unzip;
pub mod zip;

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

fn delivered(result: io::Result<Delivery>) -> Result<Outcome, ToolError> {
    match result {
        Ok(Delivery::Sent) => Ok(Outcome {
            outputs: Vec::new(),
            note: None,
        }),
        Ok(Delivery::Cancelled) => Err(ToolError::Cancelled),
        Err(error) => Err(ToolError::Failed(error.to_string())),
    }
}
