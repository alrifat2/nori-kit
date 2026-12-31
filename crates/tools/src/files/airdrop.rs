use std::path::PathBuf;

use nori_core::tool::{CancelToken, Outcome, Plan, Tool, ToolError};
use nori_platform_macos::sharing::{airdrop, can_airdrop};

use super::{delivered, items, plan_items};

pub struct AirDropFiles;

impl Tool for AirDropFiles {
    fn id(&self) -> &str {
        "airdrop-files"
    }

    fn name(&self) -> &str {
        "AirDrop"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let plan = plan_items(inputs)?;
        if can_airdrop(&items(&plan)) {
            Ok(plan)
        } else {
            Err(ToolError::Failed("AirDrop is off".into()))
        }
    }

    fn run(
        &self,
        plan: &Plan,
        _: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        delivered(airdrop(&items(plan)))
    }
}

#[cfg(test)]
#[path = "airdrop_test.rs"]
mod tests;
