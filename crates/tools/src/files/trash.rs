use std::{fs, path::PathBuf};

use nori_core::tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError};
use nori_platform_macos::trash::{move_to_trash, trash_folder};

pub struct TrashFiles;

impl Tool for TrashFiles {
    fn id(&self) -> &str {
        "trash-files"
    }

    fn name(&self) -> &str {
        "Trash"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut files: Vec<PlannedFile> = Vec::new();
        for input in inputs {
            fs::symlink_metadata(input).map_err(|error| ToolError::io(input, error))?;
            let inside_another = inputs
                .iter()
                .any(|other| other != input && input.starts_with(other));
            if inside_another || files.iter().any(|file| file.input == *input) {
                continue;
            }
            let folder =
                trash_folder(input).map_err(|_| ToolError::Failed("No Trash here".into()))?;
            if input.starts_with(&folder) {
                return Err(ToolError::Failed("Already in Trash".into()));
            }
            let name = input
                .file_name()
                .ok_or_else(|| ToolError::Failed("Can't be trashed".into()))?;
            files.push(PlannedFile {
                input: input.clone(),
                output: folder.join(name),
                estimated_bytes: None,
            });
        }
        let noun = if files.len() == 1 { "item" } else { "items" };
        Ok(Plan {
            summary: format!("{} {noun}", files.len()),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = Vec::new();
        for file in &plan.files {
            let moved = cancel.check().and_then(|()| {
                move_to_trash(&file.input).map_err(|error| ToolError::io(&file.input, error))
            });
            match moved {
                Ok(trashed) => outputs.push(trashed.unwrap_or_else(|| file.output.clone())),
                Err(error) if outputs.is_empty() => return Err(error),
                Err(_) => break,
            }
            progress(outputs.len() as f32 / plan.files.len() as f32);
        }
        Ok(Outcome {
            outputs,
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "trash_test.rs"]
mod tests;
