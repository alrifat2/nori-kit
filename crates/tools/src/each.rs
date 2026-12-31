use std::path::{Path, PathBuf};

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, ToolError},
};

pub fn unique(inputs: &[PathBuf]) -> Result<Vec<&PathBuf>, ToolError> {
    if inputs.is_empty() {
        return Err(ToolError::NoInputs);
    }
    let mut unique: Vec<&PathBuf> = Vec::new();
    for input in inputs {
        if !unique.contains(&input) {
            unique.push(input);
        }
    }
    Ok(unique)
}

pub fn plan_each(
    inputs: &[PathBuf],
    extension: &str,
    check: impl Fn(&Path) -> Result<(), ToolError>,
) -> Result<Plan, ToolError> {
    let mut names = OutputNames::default();
    let mut files = Vec::new();
    for input in unique(inputs)? {
        check(input)?;
        files.push(PlannedFile {
            input: input.clone(),
            output: names.beside(input, extension),
            estimated_bytes: None,
        });
    }
    Ok(Plan {
        summary: counted(files.len(), "file"),
        files,
    })
}

pub fn run_each(
    plan: &Plan,
    progress: &dyn Fn(f32),
    cancel: &CancelToken,
    make: impl Fn(&Path, &Path) -> Result<(), ToolError>,
) -> Result<Outcome, ToolError> {
    let mut outputs = StagedOutputs::default();
    for (index, file) in plan.files.iter().enumerate() {
        cancel.check()?;
        make(&file.input, &outputs.stage(&file.output)?)?;
        progress((index + 1) as f32 / plan.files.len() as f32);
    }
    cancel.check()?;
    Ok(Outcome {
        outputs: outputs.publish()?,
        note: None,
    })
}

pub fn counted(count: usize, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}
