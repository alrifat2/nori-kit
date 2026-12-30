use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use nori_core::{
    crop::PixelSize,
    crop_board::CropEdit,
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::image::{Preview, crop_image, image_info, shown_size};

use super::{convert::ImageFormat, with_suffix};

const PREVIEW_SIDE: u32 = 4096;

#[derive(Clone)]
pub struct CropSource {
    pub path: PathBuf,
    pub size: PixelSize,
    pub preview: Arc<Preview>,
}

pub fn load_crop_source(inputs: &[PathBuf]) -> Result<CropSource, ToolError> {
    let (path, _) = croppable(inputs)?;
    let failed = |error| ToolError::io(path, error);
    Ok(CropSource {
        path: path.to_owned(),
        size: shown_size(path).map_err(failed)?,
        preview: Arc::new(Preview::load(path, PREVIEW_SIDE).map_err(failed)?),
    })
}

pub struct CropImage {
    pub edit: CropEdit,
}

impl Tool for CropImage {
    fn id(&self) -> &str {
        "crop-image"
    }

    fn name(&self) -> &str {
        "Crop"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let (input, format) = croppable(inputs)?;
        let size = shown_size(input).map_err(|error| ToolError::io(input, error))?;
        if !self.edit.fits(size) {
            return Err(ToolError::Failed("Outside the image".into()));
        }
        let extension = input
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(format.extension());
        Ok(Plan {
            summary: format!("{} × {}", self.edit.size.width, self.edit.size.height),
            files: vec![PlannedFile {
                input: input.to_owned(),
                output: OutputNames::default().beside(&with_suffix(input, "cropped"), extension),
                estimated_bytes: None,
            }],
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        for file in &plan.files {
            cancel.check()?;
            let (_, format) = croppable(std::slice::from_ref(&file.input))?;
            let temporary = outputs.stage(&file.output)?;
            crop_image(
                &file.input,
                &temporary,
                format.type_identifier(),
                &self.edit,
            )
            .map_err(|error| ToolError::io(&file.input, error))?;
        }
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
        })
    }
}

fn croppable(inputs: &[PathBuf]) -> Result<(&Path, ImageFormat), ToolError> {
    let input = match inputs {
        [] => return Err(ToolError::NoInputs),
        [input] => input,
        _ => return Err(ToolError::Failed("One image only".into())),
    };
    let info = image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
    let format = ImageFormat::from_type_identifier(&info.type_identifier)
        .ok_or_else(|| ToolError::Failed("JPEG, HEIC or PNG only".into()))?;
    Ok((input, format))
}

#[cfg(test)]
#[path = "crop_test.rs"]
mod tests;
