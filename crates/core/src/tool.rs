use std::{
    fmt, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::undo::UndoToken;

pub trait Tool: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError>;

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub summary: String,
    pub files: Vec<PlannedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub input: PathBuf,
    pub output: PathBuf,
    pub estimated_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub outputs: Vec<PathBuf>,
    pub undo: UndoToken,
}

impl Outcome {
    pub fn created(outputs: Vec<PathBuf>) -> Self {
        Self {
            undo: UndoToken::created(outputs.clone()),
            outputs,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<(), ToolError> {
        if self.is_cancelled() {
            Err(ToolError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug)]
pub enum ToolError {
    NoInputs,
    Unsupported(PathBuf),
    Cancelled,
    Io { path: PathBuf, source: io::Error },
    Failed(String),
}

impl ToolError {
    pub fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInputs => write!(f, "no files to work on"),
            Self::Unsupported(path) => write!(f, "unsupported file: {}", path.display()),
            Self::Cancelled => write!(f, "cancelled"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ToolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct ToolRegistry(Vec<Arc<dyn Tool>>);

impl ToolRegistry {
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> bool {
        let is_new = self.get(tool.id()).is_none();
        if is_new {
            self.0.push(tool);
        }
        is_new
    }

    pub fn get(&self, id: &str) -> Option<&Arc<dyn Tool>> {
        self.0.iter().find(|tool| tool.id() == id)
    }
}

#[cfg(test)]
#[path = "tool_test.rs"]
mod tests;
