use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};

use super::{counted, open_unlocked, pages_in, plan_pages};
use crate::images::convert::ImageFormat;

const FORMAT: ImageFormat = ImageFormat::Png;

pub struct PdfToPngs;

impl Tool for PdfToPngs {
    fn id(&self) -> &str {
        "pdf-to-pngs"
    }

    fn name(&self) -> &str {
        "Convert"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut names = OutputNames::default();
        let mut files: Vec<PlannedFile> = Vec::new();
        for input in inputs {
            if files.iter().any(|file| file.input == *input) {
                continue;
            }
            let extension = FORMAT.extension();
            match open_unlocked(input)?.page_count() {
                1 => files.push(PlannedFile {
                    input: input.clone(),
                    output: names.beside(input, extension),
                    estimated_bytes: None,
                }),
                count => {
                    files.extend(plan_pages(&mut names, input, count, "PNG Pages", extension));
                }
            }
        }
        Ok(Plan {
            summary: counted(files.len(), "page"),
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
        let mut done = 0;
        for files in plan.files.chunk_by(|a, b| a.input == b.input) {
            let input = &files[0].input;
            let pdf = open_unlocked(input)?;
            if pdf.page_count() != files.len() {
                return Err(ToolError::Failed("The PDF changed".into()));
            }
            let pages = if let [file] = files {
                vec![outputs.stage(&file.output)?]
            } else {
                let folder = files[0].output.parent().unwrap_or(input);
                pages_in(&outputs.stage_folder(folder)?, files)
            };
            for (page, output) in pages.iter().enumerate() {
                cancel.check()?;
                pdf.save_page_image(page, output, FORMAT.type_identifier())
                    .map_err(|error| ToolError::io(input, error))?;
                done += 1;
                progress(done as f32 / plan.files.len() as f32);
            }
        }
        cancel.check()?;
        let saved = outputs.publish()?;
        let files = plan.files.chunk_by(|a, b| a.input == b.input);
        let saved = saved.into_iter().zip(files);
        Ok(Outcome {
            outputs: saved
                .flat_map(|(saved, files)| match files {
                    [_] => vec![saved],
                    files => pages_in(&saved, files),
                })
                .collect(),
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "convert_test.rs"]
mod tests;
