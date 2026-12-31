use std::path::PathBuf;

use nori_core::{
    output::StagedOutputs,
    pages::PlacedPage,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};

use super::{check_written, counted, open_one, plan_copies};

#[derive(Clone)]
pub struct PagesSource {
    pub path: PathBuf,
    pub pages: Vec<(f64, f64)>,
}

pub fn load_pages_source(inputs: &[PathBuf]) -> Result<PagesSource, ToolError> {
    let (path, file) = open_one(inputs)?;
    let pages = (0..file.page_count())
        .map(|index| file.page_points(index))
        .collect::<Result<_, _>>()
        .map_err(|error| ToolError::io(path, error))?;
    Ok(PagesSource {
        path: path.clone(),
        pages,
    })
}

pub struct ArrangePages {
    pub pages: Vec<PlacedPage>,
    pub pulls_out: bool,
}

impl Tool for ArrangePages {
    fn id(&self) -> &str {
        "arrange-pages"
    }

    fn name(&self) -> &str {
        "Edit"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let (input, file) = open_one(inputs)?;
        let count = file.page_count();
        if self.pages.is_empty() || self.pages.iter().any(|placed| placed.page >= count) {
            return Err(ToolError::Failed("No such page".into()));
        }
        let suffix = if self.pulls_out { "pages" } else { "edited" };
        Ok(Plan {
            summary: counted(self.pages.len(), "page"),
            ..plan_copies([input], suffix)
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        let file = plan.files.first().ok_or(ToolError::NoInputs)?;
        let failed = |error| ToolError::io(&file.input, error);
        let (_, pdf) = open_one(std::slice::from_ref(&file.input))?;
        pdf.arrange(&self.pages).map_err(failed)?;
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(&file.output)?;
        pdf.save(&temporary).map_err(failed)?;
        check_written(&temporary, self.pages.len())?;
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "arrange_test.rs"]
mod tests;
