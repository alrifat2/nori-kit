use std::{
    fs, io,
    path::{Path, PathBuf},
};

use lopdf::{Document, Object, ObjectId, xref::XrefEntry};
use nori_core::{
    output::OutputNames,
    tool::{Plan, PlannedFile, ToolError},
};
use nori_platform_macos::pdf::PdfFile;

use crate::images::with_suffix;

pub mod arrange;
pub mod compress;
pub mod convert;
mod jpeg;
pub mod merge;
mod page_marks;
pub mod password;
pub mod privacy;
pub mod searchable;
pub mod sign;
pub mod split;
pub mod word;

fn open(input: &Path) -> Result<PdfFile, ToolError> {
    fs::metadata(input).map_err(|error| ToolError::io(input, error))?;
    PdfFile::open(input).map_err(|_| ToolError::Failed("PDFs only".into()))
}

pub fn open_unlocked(input: &Path) -> Result<PdfFile, ToolError> {
    let file = open(input)?;
    if file.has_password() {
        return Err(ToolError::Failed("Remove its password first".into()));
    }
    if file.page_count() == 0 {
        return Err(ToolError::Failed("No pages".into()));
    }
    Ok(file)
}

pub fn open_one(inputs: &[PathBuf]) -> Result<(&PathBuf, PdfFile), ToolError> {
    match inputs {
        [] => Err(ToolError::NoInputs),
        [input] => Ok((input, open_unlocked(input)?)),
        _ => Err(ToolError::Failed("One PDF only".into())),
    }
}

fn load(input: &Path) -> Result<Document, ToolError> {
    if let Ok(mut document) = Document::load(input)
        && is_whole(&mut document)
    {
        return Ok(document);
    }
    let rebuilt = PdfFile::empty();
    let repaired = rebuilt
        .append(&open(input)?)
        .and_then(|()| rebuilt.data())
        .map_err(|error| ToolError::io(input, error))?;
    let document = Document::load_mem(&repaired).map_err(|error| unusable(input, error))?;
    only_whole(document)
}

fn only_whole(mut document: Document) -> Result<Document, ToolError> {
    if is_whole(&mut document) {
        Ok(document)
    } else {
        Err(ToolError::Failed("The PDF is damaged".into()))
    }
}

fn is_whole(document: &mut Document) -> bool {
    let has_unread_stream = document.objects.values().any(|object| {
        let Object::Stream(stream) = object else {
            return false;
        };
        let length = stream.dict.get(b"Length").ok();
        let length = length.and_then(|length| document.dereference(length).ok());
        let is_empty =
            length.is_some_and(|(_, length)| length.as_i64().is_ok_and(|size| size == 0));
        stream.start_position.is_some() && stream.content.is_empty() && !is_empty
    });
    let wanted = document.traverse_objects(|_| {});
    let is_lost = |id: &ObjectId| {
        let entry = document.reference_table.get(id.0);
        let is_listed = match entry {
            Some(XrefEntry::Normal { offset, generation }) => *offset > 0 && *generation == id.1,
            Some(XrefEntry::Compressed { .. }) => true,
            _ => false,
        };
        is_listed && !document.objects.contains_key(id)
    };
    !has_unread_stream && !wanted.iter().any(is_lost)
}

fn save_document(document: &mut Document, output: &Path) -> Result<(), ToolError> {
    document.max_id = document.objects.keys().map(|id| id.0).max().unwrap_or(0);
    document
        .save(output)
        .map(drop)
        .map_err(|error| ToolError::io(output, error))
}

fn unusable(input: &Path, error: lopdf::Error) -> ToolError {
    ToolError::io(input, io::Error::other(error))
}

fn check_written(output: &Path, pages: usize) -> Result<(), ToolError> {
    let file = PdfFile::open(output).map_err(|error| ToolError::io(output, error))?;
    if file.page_count() == pages {
        Ok(())
    } else {
        let error = io::Error::other("pages went missing while saving");
        Err(ToolError::io(output, error))
    }
}

fn counted(count: usize, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}

fn plan_pages(
    names: &mut OutputNames,
    input: &Path,
    count: usize,
    folder_name: &str,
    extension: &str,
) -> Vec<PlannedFile> {
    let folder = names.folder(&with_suffix(input, folder_name).with_extension(""));
    let digits = count.to_string().len();
    (1..=count)
        .map(|number| {
            let page = with_suffix(input, &format!("page {number:0digits$}"));
            let page = page.with_extension(extension);
            PlannedFile {
                input: input.to_owned(),
                output: folder.join(page.file_name().unwrap_or_default()),
                estimated_bytes: None,
            }
        })
        .collect()
}

fn pages_in(folder: &Path, files: &[PlannedFile]) -> Vec<PathBuf> {
    let names = files.iter().filter_map(|file| file.output.file_name());
    names.map(|name| folder.join(name)).collect()
}

fn plan_copies<'a>(inputs: impl IntoIterator<Item = &'a PathBuf>, suffix: &str) -> Plan {
    let mut names = OutputNames::default();
    let files: Vec<_> = inputs
        .into_iter()
        .map(|input| PlannedFile {
            input: input.clone(),
            output: names.beside(&with_suffix(input, suffix), "pdf"),
            estimated_bytes: None,
        })
        .collect();
    Plan {
        summary: counted(files.len(), "PDF"),
        files,
    }
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
