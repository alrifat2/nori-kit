use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{image::image_info, pdf_writer::PdfWriter};

use super::with_suffix;

pub struct CombineImages;

impl Tool for CombineImages {
    fn id(&self) -> &str {
        "combine-images"
    }

    fn name(&self) -> &str {
        "PDF"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let first = inputs.first().ok_or(ToolError::NoInputs)?;
        for input in inputs {
            image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
        }
        let output = OutputNames::default().beside(&with_suffix(first, "combined"), "pdf");
        let noun = if inputs.len() == 1 { "image" } else { "images" };
        Ok(Plan {
            summary: format!("{} {noun}", inputs.len()),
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
        let first = plan.files.first().ok_or(ToolError::NoInputs)?;
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(&first.output)?;
        let writer =
            PdfWriter::create(&temporary).map_err(|error| ToolError::io(&first.output, error))?;
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            writer
                .photo(&file.input)
                .map_err(|error| ToolError::io(&file.input, error))?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        writer.finish();
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "combine_test.rs"]
mod tests;
