use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
};

use nori_core::{
    context::FileKind,
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::kind::file_kind;

use super::{
    Cell, Sheet, read_sheets,
    records::json_from_sheets,
    workbook::{LONGEST_CELL, MOST_COLUMNS, MOST_ROWS, save_workbook},
};
use crate::{
    each::{counted, unique},
    images::with_suffix,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableFormat {
    Csv,
    Json,
    Excel,
}

impl TableFormat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Json => "JSON",
            Self::Excel => "Excel",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Excel => "xlsx",
        }
    }

    fn own_kind(self) -> FileKind {
        match self {
            Self::Csv => FileKind::Table,
            Self::Json => FileKind::Json,
            Self::Excel => FileKind::Spreadsheet,
        }
    }
}

pub struct ConvertTable {
    pub format: TableFormat,
}

impl Tool for ConvertTable {
    fn id(&self) -> &str {
        match self.format {
            TableFormat::Csv => "convert-to-csv",
            TableFormat::Json => "convert-to-json",
            TableFormat::Excel => "convert-to-excel",
        }
    }

    fn name(&self) -> &str {
        self.format.name()
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let extension = self.format.extension();
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        for input in unique(inputs)? {
            if file_kind(input) == self.format.own_kind() {
                return Err(ToolError::Unsupported(input.clone()));
            }
            let sheets = read_sheets(input)?;
            self.check(&sheets)?;
            let outputs = if self.format == TableFormat::Csv && sheets.len() > 1 {
                let folder = names.folder(&with_suffix(input, "CSV Sheets").with_extension(""));
                sheet_files(&folder, &sheets)
            } else {
                vec![names.beside(input, extension)]
            };
            files.extend(outputs.into_iter().map(|output| PlannedFile {
                input: input.clone(),
                output,
                estimated_bytes: None,
            }));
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
        let mut outputs = StagedOutputs::default();
        let mut done = 0;
        let groups: Vec<_> = plan.files.chunk_by(|a, b| a.input == b.input).collect();
        for files in &groups {
            cancel.check()?;
            let input = &files[0].input;
            let sheets = read_sheets(input)?;
            if let [file] = files {
                let temporary = outputs.stage(&file.output)?;
                self.save(&sheets, &temporary)?;
            } else {
                if sheets.len() != files.len() {
                    return Err(ToolError::Failed("The file changed".into()));
                }
                let folder = files[0].output.parent().unwrap_or(input);
                let folder = outputs.stage_folder(folder)?;
                for (sheet, file) in sheets.iter().zip(*files) {
                    cancel.check()?;
                    let name = file.output.file_name().unwrap_or_default();
                    self.save(std::slice::from_ref(sheet), &folder.join(name))?;
                }
            }
            done += files.len();
            progress(done as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        let saved = outputs.publish()?;
        let outputs = saved
            .into_iter()
            .zip(groups)
            .flat_map(|(saved, files)| match files {
                [_] => vec![saved],
                files => files
                    .iter()
                    .filter_map(|file| Some(saved.join(file.output.file_name()?)))
                    .collect(),
            })
            .collect();
        Ok(Outcome {
            outputs,
            note: None,
        })
    }
}

impl ConvertTable {
    fn check(&self, sheets: &[Sheet]) -> Result<(), ToolError> {
        if self.format != TableFormat::Excel {
            return Ok(());
        }
        let is_long = |cell: &Cell| cell.text().encode_utf16().count() > LONGEST_CELL;
        let is_big = sheets.iter().any(|sheet| {
            sheet.rows.len() > MOST_ROWS
                || sheet.width() > MOST_COLUMNS
                || sheet.rows.iter().flatten().any(is_long)
        });
        if is_big {
            Err(ToolError::Failed("Too big for Excel".into()))
        } else {
            Ok(())
        }
    }

    fn save(&self, sheets: &[Sheet], output: &Path) -> Result<(), ToolError> {
        let sheet = sheets.first().ok_or(ToolError::NoInputs)?;
        match self.format {
            TableFormat::Csv => fs::write(output, delimited(sheet)),
            TableFormat::Json => fs::write(output, json_from_sheets(sheets)),
            TableFormat::Excel => File::create(output).and_then(|file| save_workbook(sheet, file)),
        }
        .map_err(|error| ToolError::io(output, error))
    }
}

fn delimited(sheet: &Sheet) -> Vec<u8> {
    let width = sheet.width();
    let mut writer = csv::Writer::from_writer(Vec::new());
    for row in &sheet.rows {
        let cells = row.iter().map(Cell::text);
        let missing = std::iter::repeat_n("", width - row.len());
        writer
            .write_record(cells.chain(missing))
            .expect("rows are filled to the same length in memory");
    }
    writer.into_inner().expect("memory can always be flushed")
}

fn sheet_files(folder: &Path, sheets: &[Sheet]) -> Vec<PathBuf> {
    let mut taken = HashSet::new();
    sheets
        .iter()
        .map(|sheet| {
            let name = sheet.name.trim_start_matches('.').replace(['/', ':'], "-");
            let numbered = (2u64..).map(|number| format!("{name} {number}"));
            let name = std::iter::once(name.clone())
                .chain(numbered)
                .find(|name| !name.is_empty() && taken.insert(name.to_lowercase()))
                .expect("numbered names are unlimited");
            folder.join(format!("{name}.csv"))
        })
        .collect()
}

#[cfg(test)]
#[path = "convert_test.rs"]
mod tests;
