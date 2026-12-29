use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::image::{convert_image, image_info};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Heic,
    Jpeg,
    Png,
}

impl ImageFormat {
    pub const ALL: [Self; 3] = [Self::Heic, Self::Jpeg, Self::Png];

    pub fn name(self) -> &'static str {
        match self {
            Self::Heic => "HEIC",
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
        }
    }

    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Heic => "heic",
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }

    pub(super) fn from_type_identifier(identifier: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.type_identifier() == identifier)
    }

    pub(super) fn type_identifier(self) -> &'static str {
        match self {
            Self::Heic => "public.heic",
            Self::Jpeg => "public.jpeg",
            Self::Png => "public.png",
        }
    }
}

pub struct ConvertImage {
    pub format: ImageFormat,
}

impl Tool for ConvertImage {
    fn id(&self) -> &str {
        "convert-image"
    }

    fn name(&self) -> &str {
        "Convert"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let mut loses_frames = false;
        for input in inputs {
            let info = image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
            if info.type_identifier == self.format.type_identifier() {
                continue;
            }
            loses_frames |= info.frames > 1;
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(input, self.format.extension()),
                estimated_bytes: None,
            });
        }
        if files.is_empty() {
            return Err(ToolError::Failed(format!("Already {}", self.format.name())));
        }
        let noun = if files.len() == 1 { "image" } else { "images" };
        let note = if loses_frames { ", 1st frame" } else { "" };
        Ok(Plan {
            summary: format!("{} {noun}{note}", files.len()),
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
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            let temporary = outputs.stage(&file.output)?;
            convert_image(&file.input, &temporary, self.format.type_identifier())
                .map_err(|error| ToolError::io(&file.input, error))?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
        })
    }
}

#[cfg(test)]
#[path = "convert_test.rs"]
mod tests;
