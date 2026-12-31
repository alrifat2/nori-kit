use std::path::{Path, PathBuf};

use nori_core::{
    context::FileKind,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::{pdf::PdfFile, web_page::print_page};

use super::{check_readable, printable::printable_pages, unreadable};
use crate::{
    each::{plan_each, run_each},
    scratch::Scratch,
};

pub struct ConvertToPdf;

impl Tool for ConvertToPdf {
    fn id(&self) -> &str {
        "convert-to-pdf"
    }

    fn name(&self) -> &str {
        "PDF"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        plan_each(inputs, "pdf", |input| {
            check_readable(input, FileKind::becomes_pdf)
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        run_each(plan, progress, cancel, |input, output| {
            printed(input, cancel)?
                .save(output)
                .map_err(|error| ToolError::io(output, error))
        })
    }
}

pub fn printed(input: &Path, cancel: &CancelToken) -> Result<PdfFile, ToolError> {
    let scratch = Scratch::new()?;
    let mut whole: Option<PdfFile> = None;
    for (index, page) in printable_pages(input, &scratch, cancel)?.iter().enumerate() {
        cancel.check()?;
        let part = scratch.path(&format!("printed-{index}.pdf"));
        print_page(&page.path, &part, page.paper, &|| cancel.is_cancelled())
            .map_err(|error| unreadable(input, error))?;
        let part = PdfFile::open(&part).map_err(|error| unreadable(input, error))?;
        match &whole {
            Some(whole) => whole
                .append(&part)
                .map_err(|error| unreadable(input, error))?,
            None => whole = Some(part),
        }
    }
    whole
        .filter(|whole| whole.page_count() > 0)
        .ok_or_else(|| ToolError::Failed("Nothing inside".into()))
}

#[cfg(test)]
#[path = "pdf_test.rs"]
mod tests;
