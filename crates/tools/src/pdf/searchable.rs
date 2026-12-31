use std::path::{Path, PathBuf};

use nori_core::{
    output::StagedOutputs,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::pdf::PdfFile;

use super::{check_written, open_unlocked, plan_copies};

pub struct MakeSearchable;

impl Tool for MakeSearchable {
    fn id(&self) -> &str {
        "make-searchable"
    }

    fn name(&self) -> &str {
        "Searchable"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut scans = Vec::new();
        for input in inputs {
            if !pages_without_text(input, &open_unlocked(input)?)?.is_empty() {
                scans.push(input);
            }
        }
        if scans.is_empty() {
            return Err(ToolError::Failed("Already searchable".into()));
        }
        Ok(plan_copies(scans, "searchable"))
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        for (index, file) in plan.files.iter().enumerate() {
            let pdf = open_unlocked(&file.input)?;
            let scanned = pages_without_text(&file.input, &pdf)?;
            let mut found = false;
            for (done, page) in scanned.iter().enumerate() {
                cancel.check()?;
                found |= pdf
                    .make_searchable(*page)
                    .map_err(|error| ToolError::io(&file.input, error))?;
                let part = (done + 1) as f32 / scanned.len() as f32;
                progress((index as f32 + part) / plan.files.len() as f32);
            }
            if found {
                let temporary = outputs.stage(&file.output)?;
                pdf.save(&temporary)
                    .map_err(|error| ToolError::io(&file.output, error))?;
                check_written(&temporary, pdf.page_count())?;
            }
        }
        cancel.check()?;
        let outputs = outputs.publish()?;
        if outputs.is_empty() {
            return Err(ToolError::NoText);
        }
        Ok(Outcome {
            outputs,
            note: None,
        })
    }
}

fn pages_without_text(input: &Path, file: &PdfFile) -> Result<Vec<usize>, ToolError> {
    let mut pages = Vec::new();
    for index in 0..file.page_count() {
        let has_text = file
            .has_text(index)
            .map_err(|error| ToolError::io(input, error))?;
        if !has_text {
            pages.push(index);
        }
    }
    Ok(pages)
}

#[cfg(test)]
#[path = "searchable_test.rs"]
mod tests;
