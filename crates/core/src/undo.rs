use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::tool::ToolError;

pub trait Trash {
    fn trash(&self, path: &Path) -> io::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoToken {
    created: Vec<PathBuf>,
}

impl UndoToken {
    pub fn created(paths: Vec<PathBuf>) -> Self {
        Self { created: paths }
    }

    fn undo(&mut self, trash: &dyn Trash) -> Result<(), ToolError> {
        while let Some(path) = self.created.last() {
            let already_gone = matches!(
                fs::symlink_metadata(path),
                Err(error) if error.kind() == io::ErrorKind::NotFound
            );
            if !already_gone {
                trash
                    .trash(path)
                    .map_err(|error| ToolError::io(path, error))?;
            }
            self.created.pop();
        }
        Ok(())
    }
}

#[derive(Debug)]
struct UndoEntry {
    label: String,
    token: UndoToken,
}

#[derive(Debug, Default)]
pub struct UndoLog(Vec<UndoEntry>);

impl UndoLog {
    pub fn push(&mut self, label: impl Into<String>, token: UndoToken) {
        self.0.push(UndoEntry {
            label: label.into(),
            token,
        });
    }

    pub fn next_label(&self) -> Option<&str> {
        self.0.last().map(|entry| entry.label.as_str())
    }

    pub fn undo_last(&mut self, trash: &dyn Trash) -> Result<Option<String>, ToolError> {
        let Some(entry) = self.0.last_mut() else {
            return Ok(None);
        };
        entry.token.undo(trash)?;
        Ok(self.0.pop().map(|entry| entry.label))
    }
}

#[cfg(test)]
#[path = "undo_test.rs"]
mod tests;
