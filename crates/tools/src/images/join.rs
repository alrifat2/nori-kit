use std::path::PathBuf;

use nori_core::{
    join::JoinDirection,
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::image::{image_info, join_images, shown_size};

use super::{common_format, convert::ImageFormat, format_of, with_suffix};

pub struct JoinImages {
    pub direction: JoinDirection,
}

impl Tool for JoinImages {
    fn id(&self) -> &str {
        "join-images"
    }

    fn name(&self) -> &str {
        "Join"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let first = inputs.first().ok_or(ToolError::NoInputs)?;
        if inputs.len() < 2 {
            return Err(ToolError::Failed("Pick 2 or more".into()));
        }
        let mut sizes = Vec::new();
        for input in inputs {
            image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
            sizes.push(shown_size(input).map_err(|error| ToolError::io(input, error))?);
        }
        let (size, _) = self.direction.place(&sizes);
        let format = joined_format(inputs)?;
        let output =
            OutputNames::default().beside(&with_suffix(first, "joined"), format.extension());
        Ok(Plan {
            summary: format!("{} × {}", size.width, size.height),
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
        cancel.check()?;
        let first = plan.files.first().ok_or(ToolError::NoInputs)?;
        let inputs: Vec<_> = plan.files.iter().map(|file| file.input.clone()).collect();
        let format = joined_format(&inputs)?;
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(&first.output)?;
        join_images(
            &inputs,
            &temporary,
            format.type_identifier(),
            self.direction,
        )
        .map_err(|error| ToolError::io(&first.input, error))?;
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

fn joined_format(inputs: &[PathBuf]) -> Result<ImageFormat, ToolError> {
    let mut formats = Vec::new();
    for input in inputs {
        let info = image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
        formats.push(format_of(&info).ok());
    }
    if let Some(format) = formats[0]
        && format.is_writable()
        && formats.iter().all(|other| *other == Some(format))
    {
        return Ok(format);
    }
    for input in inputs {
        if common_format(input)? == ImageFormat::Png {
            return Ok(ImageFormat::Png);
        }
    }
    Ok(ImageFormat::Jpeg)
}

#[cfg(test)]
#[path = "join_test.rs"]
mod tests;
