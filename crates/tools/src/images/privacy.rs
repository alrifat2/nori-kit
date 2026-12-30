use std::{path::PathBuf, sync::Arc};

use nori_core::{
    output::{OutputNames, StagedOutputs},
    privacy::PrivateArea,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{image::image_info, privacy::CleanImage};

use super::{format_of, saved_extension, saved_format, with_suffix};

#[derive(Clone)]
pub struct PrivacySource {
    pub path: PathBuf,
    pub image: Arc<CleanImage>,
}

pub fn load_privacy_source(inputs: &[PathBuf]) -> Result<PrivacySource, ToolError> {
    let path = match inputs {
        [] => return Err(ToolError::NoInputs),
        [path] => path,
        _ => return Err(ToolError::Failed("One image only".into())),
    };
    let info = image_info(path).ok_or_else(|| ToolError::Unsupported(path.clone()))?;
    format_of(&info)?;
    let image = CleanImage::open(path).map_err(|error| ToolError::io(path, error))?;
    Ok(PrivacySource {
        path: path.clone(),
        image: Arc::new(image),
    })
}

#[derive(Debug, Default)]
pub struct ProtectImage {
    pub chosen: Option<Vec<PrivateArea>>,
}

impl Tool for ProtectImage {
    fn id(&self) -> &str {
        "protect-image"
    }

    fn name(&self) -> &str {
        "Privacy"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        if self.chosen.is_some() && inputs.len() > 1 {
            return Err(ToolError::Failed("One image only".into()));
        }
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let mut loses_frames = false;
        for input in inputs {
            let info = image_info(input).ok_or_else(|| ToolError::Unsupported(input.clone()))?;
            let format = format_of(&info)?;
            loses_frames |= info.frames > 1;
            let saved = saved_format(input, format)?;
            let extension = saved_extension(input, format, saved);
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(&with_suffix(input, "private"), extension),
                estimated_bytes: None,
            });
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
        let mut covered = 0;
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            let failed = |error| ToolError::io(&file.input, error);
            let info = image_info(&file.input)
                .ok_or_else(|| ToolError::Unsupported(file.input.clone()))?;
            let format = saved_format(&file.input, format_of(&info)?)?;
            let image = CleanImage::open(&file.input).map_err(failed)?;
            let areas = match &self.chosen {
                Some(areas) => areas.clone(),
                None => image.private_areas().map_err(failed)?,
            };
            cancel.check()?;
            let temporary = outputs.stage(&file.output)?;
            image
                .save(&temporary, format.type_identifier(), &areas)
                .map_err(failed)?;
            covered += usize::from(!areas.is_empty());
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        let note = match (covered, plan.files.len()) {
            (0, _) => "Only metadata removed".into(),
            (1, 1) => "Hidden, double-check it".into(),
            (covered, all) => format!("Hidden in {covered} of {all}, double-check"),
        };
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: Some(note),
        })
    }
}

#[cfg(test)]
#[path = "privacy_test.rs"]
mod tests;
