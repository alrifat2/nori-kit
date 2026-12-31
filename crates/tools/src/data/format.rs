use std::{fs, path::PathBuf};

use nori_core::{
    context::FileKind,
    json_text::{JsonStyle, restyled},
    output::OutputNames,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::kind::file_kind;

use super::records::check_json;
use crate::{
    each::{counted, run_each, unique},
    images::with_suffix,
    text_file::read_text,
};

pub struct FormatJson {
    pub style: JsonStyle,
}

impl Tool for FormatJson {
    fn id(&self) -> &str {
        match self.style {
            JsonStyle::Tidy => "tidy-json",
            JsonStyle::Compact => "compact-json",
        }
    }

    fn name(&self) -> &str {
        "Format"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let suffix = match self.style {
            JsonStyle::Tidy => "tidy",
            JsonStyle::Compact => "compact",
        };
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        for input in unique(inputs)? {
            if file_kind(input) != FileKind::Json {
                return Err(ToolError::Unsupported(input.clone()));
            }
            let text = read_text(input)?;
            check_json(&text)?;
            let extension = input.extension().and_then(|extension| extension.to_str());
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(&with_suffix(input, suffix), extension.unwrap_or("json")),
                estimated_bytes: Some(restyled(&text, self.style).len() as u64),
            });
        }
        Ok(Plan {
            summary: counted(files.len(), "file"),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        run_each(plan, progress, cancel, |input, output| {
            let text = read_text(input)?;
            check_json(&text)?;
            fs::write(output, restyled(&text, self.style))
                .map_err(|error| ToolError::io(output, error))
        })
    }
}

#[cfg(test)]
#[path = "format_test.rs"]
mod tests;
