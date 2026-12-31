use std::path::PathBuf;

use nori_core::tool::{CancelToken, Outcome, Plan, Tool, ToolError};
use nori_platform_macos::sharing::share;

use super::{delivered, items, plan_items};

pub struct ShareFiles;

impl Tool for ShareFiles {
    fn id(&self) -> &str {
        "share-files"
    }

    fn name(&self) -> &str {
        "Share"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        plan_items(inputs)
    }

    fn run(
        &self,
        plan: &Plan,
        _: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        delivered(share(&items(plan)))
    }
}

#[cfg(test)]
#[path = "share_test.rs"]
mod tests;
