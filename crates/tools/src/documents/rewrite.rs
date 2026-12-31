use std::{
    fs,
    path::{Path, PathBuf},
};

use nori_core::{
    context::FileKind,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::{
    converter::{TextFormat, rewrite_text},
    kind::file_kind,
};

use super::{check_readable, markdown::page_from_markdown, unreadable};
use crate::{
    each::{plan_each, run_each},
    scratch::Scratch,
    text_file::read_text,
};

pub struct RewriteDocument {
    pub format: TextFormat,
}

impl RewriteDocument {
    fn accepts(&self, kind: FileKind) -> bool {
        match self.format {
            TextFormat::Word => matches!(
                kind,
                FileKind::Writing | FileKind::Markdown | FileKind::Text | FileKind::WebPage
            ),
            TextFormat::Plain => {
                matches!(kind, FileKind::Word | FileKind::Writing | FileKind::WebPage)
            }
        }
    }

    fn rewrite(&self, input: &Path, output: &Path, cancel: &CancelToken) -> Result<(), ToolError> {
        let scratch = Scratch::new()?;
        let source = match file_kind(input) {
            FileKind::Markdown => {
                scratch.write("a.html", page_from_markdown(&read_text(input)?, input))?
            }
            FileKind::Text => scratch.write("a.txt", read_text(input)?)?,
            _ => input.to_owned(),
        };
        let made = scratch.path("made").with_extension(self.format.extension());
        rewrite_text(&source, &made, self.format, &|| cancel.is_cancelled())
            .map_err(|error| unreadable(input, error))?;
        fs::copy(&made, output)
            .map(drop)
            .map_err(|error| ToolError::io(output, error))
    }
}

impl Tool for RewriteDocument {
    fn id(&self) -> &str {
        match self.format {
            TextFormat::Word => "document-to-word",
            TextFormat::Plain => "document-to-text",
        }
    }

    fn name(&self) -> &str {
        match self.format {
            TextFormat::Word => "Word",
            TextFormat::Plain => "Text",
        }
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        plan_each(inputs, self.format.extension(), |input| {
            check_readable(input, |kind| self.accepts(kind))
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        run_each(plan, progress, cancel, |input, output| {
            self.rewrite(input, output, cancel)
        })
    }
}

#[cfg(test)]
#[path = "rewrite_test.rs"]
mod tests;
