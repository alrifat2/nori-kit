use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use nori_core::{
    output::OutputNames,
    tool::{Plan, PlannedFile, ToolError},
};
use nori_platform_macos::{
    capture::captures_folder,
    date::{LocalTime, local_time},
};

pub mod record;
pub mod screenshot;

fn plan_capture(
    inputs: &[PathBuf],
    folder: Option<&Path>,
    kind: &str,
    extension: &str,
) -> Result<Plan, ToolError> {
    if let Some(input) = inputs.first() {
        return Err(ToolError::Unsupported(input.clone()));
    }
    let folder = folder
        .map(Path::to_owned)
        .or_else(captures_folder)
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| ToolError::Failed("No folder to save in".into()))?;
    let name = capture_name(kind, local_time(SystemTime::now()), extension);
    Ok(Plan {
        summary: format!("1 {}", kind.to_lowercase()),
        files: vec![PlannedFile {
            input: PathBuf::new(),
            output: OutputNames::default().beside(&folder.join(name), extension),
            estimated_bytes: None,
        }],
    })
}

fn capture_name(kind: &str, time: LocalTime, extension: &str) -> String {
    let LocalTime {
        date,
        hour,
        minute,
        second,
    } = time;
    format!(
        "{kind} {}-{:02}-{:02} at {hour:02}-{minute:02}-{second:02}.{extension}",
        date.year, date.month, date.day
    )
}

fn planned_output(plan: &Plan) -> Result<&Path, ToolError> {
    let file = plan.files.first().ok_or(ToolError::NoInputs)?;
    Ok(&file.output)
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
