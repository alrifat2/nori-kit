use std::path::PathBuf;

use nori_core::{
    output::{OutputNames, StagedOutputs},
    pages::PlacedPage,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};

use super::{counted, open_unlocked, pages_in, plan_pages};

#[derive(Default)]
pub struct SplitPdfs {
    pub chosen: Option<Vec<PlacedPage>>,
}

impl SplitPdfs {
    fn pages(&self, count: usize) -> Vec<PlacedPage> {
        self.chosen
            .clone()
            .unwrap_or_else(|| PlacedPage::unchanged(count))
    }
}

impl Tool for SplitPdfs {
    fn id(&self) -> &str {
        "split-pdfs"
    }

    fn name(&self) -> &str {
        "Split"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        if self.chosen.is_some() && inputs.len() > 1 {
            return Err(ToolError::Failed("One PDF only".into()));
        }
        let mut names = OutputNames::default();
        let mut files: Vec<PlannedFile> = Vec::new();
        for input in inputs {
            let count = self.pages(open_unlocked(input)?.page_count()).len();
            if count < 2 || files.iter().any(|file| file.input == *input) {
                continue;
            }
            files.extend(plan_pages(&mut names, input, count, "Split Pages", "pdf"));
        }
        if files.is_empty() {
            return Err(ToolError::Failed("Only 1 page".into()));
        }
        Ok(Plan {
            summary: format!("{} split", counted(files.len(), "page")),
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
        let mut done = 0;
        for files in plan.files.chunk_by(|a, b| a.input == b.input) {
            let input = &files[0].input;
            let failed = |error| ToolError::io(input, error);
            let pdf = open_unlocked(input)?;
            let pages = self.pages(pdf.page_count());
            if pages.len() != files.len() {
                return Err(ToolError::Failed("The PDF changed".into()));
            }
            let folder = files[0].output.parent().unwrap_or(input);
            let temporary = outputs.stage_folder(folder)?;
            for (file, page) in files.iter().zip(pages) {
                cancel.check()?;
                let name = file.output.file_name().unwrap_or_default();
                pdf.single_page(page)
                    .and_then(|single| single.save(&temporary.join(name)))
                    .map_err(failed)?;
                done += 1;
                progress(done as f32 / plan.files.len() as f32);
            }
        }
        cancel.check()?;
        let folders = outputs.publish()?;
        let files = plan.files.chunk_by(|a, b| a.input == b.input);
        let saved = folders.iter().zip(files);
        let saved = saved.flat_map(|(folder, files)| pages_in(folder, files));
        Ok(Outcome {
            outputs: saved.collect(),
            note: None,
        })
    }
}

#[cfg(test)]
#[path = "split_test.rs"]
mod tests;
