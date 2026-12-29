use std::{
    fs,
    path::{Path, PathBuf},
};

use nori_core::{
    output::{OutputNames, StagedOutputs},
    size::size_label,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::image::{compress_image, compressed_size, has_transparency, image_info};

use super::convert::ImageFormat;

const QUALITY: f64 = 0.75;

pub struct CompressImage;

impl Tool for CompressImage {
    fn id(&self) -> &str {
        "compress-image"
    }

    fn name(&self) -> &str {
        "Compress"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut sources = Vec::new();
        for input in inputs {
            let info = image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
            let format = ImageFormat::from_type_identifier(&info.type_identifier)
                .ok_or_else(|| ToolError::Failed("JPEG, HEIC or PNG only".into()))?;
            sources.push((input, format, info.frames));
        }

        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let mut original_bytes = 0;
        let mut compressed_bytes = 0;
        let mut loses_frames = false;
        for (input, format, frames) in sources {
            let target = compressed_format(input, format)?;
            let bytes = fs::metadata(input)
                .map_err(|error| ToolError::io(input, error))?
                .len();
            let estimate = compressed_size(input, target.type_identifier(), QUALITY)
                .map_err(|error| ToolError::io(input, error))?;
            if estimate >= bytes {
                continue;
            }
            original_bytes += bytes;
            compressed_bytes += estimate;
            loses_frames |= frames > 1;
            let extension = input
                .extension()
                .and_then(|extension| extension.to_str())
                .filter(|_| target == format)
                .unwrap_or(target.extension());
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(&compressed_name(input), extension),
                estimated_bytes: Some(estimate),
            });
        }
        if files.is_empty() {
            return Err(ToolError::Failed("Already small".into()));
        }
        let noun = if files.len() == 1 { "image" } else { "images" };
        let frame_note = if loses_frames { ", 1st frame" } else { "" };
        Ok(Plan {
            summary: format!(
                "{} {noun}, {} → {}{frame_note}",
                files.len(),
                size_label(original_bytes),
                size_label(compressed_bytes)
            ),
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
            let format = image_info(&file.input)
                .and_then(|info| ImageFormat::from_type_identifier(&info.type_identifier))
                .ok_or_else(|| ToolError::Unsupported(file.input.clone()))?;
            let target = compressed_format(&file.input, format)?;
            let temporary = outputs.stage(&file.output)?;
            compress_image(&file.input, &temporary, target.type_identifier(), QUALITY)
                .map_err(|error| ToolError::io(&file.input, error))?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
        })
    }
}

fn compressed_format(input: &Path, format: ImageFormat) -> Result<ImageFormat, ToolError> {
    if format != ImageFormat::Png {
        return Ok(format);
    }
    let transparent = has_transparency(input).map_err(|error| ToolError::io(input, error))?;
    Ok(if transparent {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    })
}

fn compressed_name(input: &Path) -> PathBuf {
    let mut name = input.file_stem().unwrap_or_default().to_owned();
    name.push(" compressed.tmp");
    input.with_file_name(name)
}

#[cfg(test)]
#[path = "compress_test.rs"]
mod tests;
