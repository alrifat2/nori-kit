use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};

use super::{check_written, counted, open_unlocked};
use crate::images::with_suffix;

pub struct MergePdfs;

impl Tool for MergePdfs {
    fn id(&self) -> &str {
        "merge-pdfs"
    }

    fn name(&self) -> &str {
        "Merge"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let first = inputs.first().ok_or(ToolError::NoInputs)?;
        if inputs.len() < 2 {
            return Err(ToolError::Failed("Pick 2 or more".into()));
        }
        let mut pages = 0;
        for input in inputs {
            pages += open_unlocked(input)?.page_count();
        }
        let output = OutputNames::default().beside(&with_suffix(first, "merged"), "pdf");
        Ok(Plan {
            summary: format!("{} merged", counted(pages, "page")),
            files: inputs
                .iter()
                .map(|input| PlannedFile {
                    input: input.clone(),
                    output: output.clone(),
                    estimated_bytes: None,
                })
                .collect(),
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let (first, others) = plan.files.split_first().ok_or(ToolError::NoInputs)?;
        let merged = open_unlocked(&first.input)?;
        for (index, file) in others.iter().enumerate() {
            cancel.check()?;
            merged
                .append(&open_unlocked(&file.input)?)
                .map_err(|error| ToolError::io(&file.input, error))?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(&first.output)?;
        merged
            .save(&temporary)
            .map_err(|error| ToolError::io(&first.output, error))?;
        check_written(&temporary, merged.page_count())?;
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "merge_test.rs"]
mod tests;
