use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_core::{
    rename::{NamedItem, renamed},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::moving::move_without_replacing;

use crate::each::{counted, unique};

pub struct RenameFiles {
    pub name: String,
}

pub fn load_rename_source(inputs: &[PathBuf]) -> Result<Vec<NamedItem>, ToolError> {
    let inputs = unique(inputs)?;
    let mut items = Vec::new();
    for input in &inputs {
        let details = fs::symlink_metadata(input).map_err(|error| ToolError::io(input, error))?;
        let inside_another = inputs
            .iter()
            .any(|other| other != input && input.starts_with(other));
        if inside_another {
            return Err(ToolError::Failed("Pick from one folder".into()));
        }
        items.push(NamedItem {
            path: input.to_path_buf(),
            is_folder: details.is_dir(),
        });
    }
    Ok(items)
}

impl Tool for RenameFiles {
    fn id(&self) -> &str {
        "rename-files"
    }

    fn name(&self) -> &str {
        "Rename"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let items = load_rename_source(inputs)?;
        let outputs =
            renamed(&items, &self.name).map_err(|message| ToolError::Failed(message.to_owned()))?;
        let inputs: Vec<_> = items.into_iter().map(|item| item.path).collect();
        if inputs == outputs {
            return Err(ToolError::Failed("That's the name already".into()));
        }
        let own: Vec<_> = inputs.iter().map(|input| key(input)).collect();
        for output in &outputs {
            if !own.contains(&key(output)) && fs::symlink_metadata(output).is_ok() {
                let name = output.file_name().unwrap_or_default().to_string_lossy();
                return Err(ToolError::Failed(format!("{name} already exists")));
            }
        }
        Ok(Plan {
            summary: format!("{} renamed", counted(inputs.len(), "item")),
            files: inputs
                .into_iter()
                .zip(outputs)
                .map(|(input, output)| PlannedFile {
                    input,
                    output,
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
        let waiting: Vec<_> = plan
            .files
            .iter()
            .map(|file| waiting_name(&file.input))
            .collect();
        let first = plan.files.iter().zip(&waiting);
        let first = first.map(|(file, waiting)| (file.input.as_path(), waiting.as_path()));
        let second = waiting.iter().zip(&plan.files);
        let second = second.map(|(waiting, file)| (waiting.as_path(), file.output.as_path()));
        let moves: Vec<_> = first.chain(second).collect();
        for (index, (from, to)) in moves.iter().enumerate() {
            let moved = cancel.check().and_then(|()| {
                move_without_replacing(from, to).map_err(|error| rename_error(to, error))
            });
            if let Err(error) = moved {
                undo(&moves[..index]);
                return Err(error);
            }
            progress((index + 1) as f32 / moves.len() as f32);
        }
        Ok(Outcome {
            outputs: plan.files.iter().map(|file| file.output.clone()).collect(),
            note: None,
        })
    }
}

fn undo(moves: &[(&Path, &Path)]) {
    for (from, to) in moves.iter().rev() {
        if let Err(error) = move_without_replacing(to, from) {
            eprintln!(
                "{} could not be renamed back to {}: {error}",
                to.display(),
                from.display()
            );
        }
    }
}

fn rename_error(to: &Path, error: io::Error) -> ToolError {
    if error.kind() == io::ErrorKind::AlreadyExists {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        ToolError::Failed(format!("{name} already exists"))
    } else {
        ToolError::io(to, error)
    }
}

fn waiting_name(input: &Path) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    input.with_file_name(format!(".nori-rename-{}-{id}", std::process::id()))
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

#[cfg(test)]
#[path = "rename_test.rs"]
mod tests;
