use std::path::PathBuf;

use nori_core::{
    context::FileKind,
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};

use super::{check_readable, pdf::printed};
use crate::{
    each::{counted, unique},
    images::{convert::ImageFormat, with_suffix},
};

const FORMAT: ImageFormat = ImageFormat::Png;

pub struct SlidesToPngs;

impl Tool for SlidesToPngs {
    fn id(&self) -> &str {
        "slides-to-pngs"
    }

    fn name(&self) -> &str {
        "Convert"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        for input in unique(inputs)? {
            check_readable(input, |kind| kind == FileKind::Slides)?;
            files.push(PlannedFile {
                input: input.clone(),
                output: names.folder(&with_suffix(input, "PNG Slides").with_extension("")),
                estimated_bytes: None,
            });
        }
        Ok(Plan {
            summary: counted(files.len(), "file"),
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
        let mut slides = 0;
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            let printed = printed(&file.input, cancel)?;
            let folder = outputs.stage_folder(&file.output)?;
            let count = printed.page_count();
            let digits = count.to_string().len();
            for slide in 0..count {
                cancel.check()?;
                let name = format!("slide {:0digits$}.{}", slide + 1, FORMAT.extension());
                printed
                    .save_page_image(slide, &folder.join(name), FORMAT.type_identifier())
                    .map_err(|error| ToolError::io(&file.output, error))?;
                let done = index as f32 + (slide + 1) as f32 / count as f32;
                progress(done / plan.files.len() as f32);
            }
            slides += count;
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: Some(format!("{} saved", counted(slides, "slide"))),
        })
    }
}

#[cfg(test)]
#[path = "slides_test.rs"]
mod tests;
