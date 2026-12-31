use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

use nori_core::{
    context::FileKind,
    output::OutputNames,
    size::size_label,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::image::{StoredImage, has_transparency, is_upright, shrink_stored_image};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::{check_readable, is_package};
use crate::{
    each::{counted, run_each, unique},
    images::with_suffix,
    scratch::Scratch,
};

const LONGEST_SIDE: u32 = 2000;
const QUALITY: f64 = 0.6;
const WORTHWHILE: f64 = 0.95;
const JPEG_TYPE: &str = r#"<Default Extension="jpeg" ContentType="image/jpeg"/>"#;

pub struct CompressOffice;

impl Tool for CompressOffice {
    fn id(&self) -> &str {
        "compress-office"
    }

    fn name(&self) -> &str {
        "Compress"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let (mut before, mut after) = (0, 0);
        for input in unique(inputs)? {
            check_readable(input, |kind| {
                matches!(kind, FileKind::Word | FileKind::Slides)
            })?;
            if !is_package(input) {
                return Err(ToolError::Failed("Newer Office files only".into()));
            }
            let bytes = fs::metadata(input)
                .map_err(|error| ToolError::io(input, error))?
                .len();
            let estimate = compressed(input, &CancelToken::default())?.len() as u64;
            if estimate as f64 > bytes as f64 * WORTHWHILE {
                continue;
            }
            before += bytes;
            after += estimate;
            let extension = input.extension().and_then(|extension| extension.to_str());
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(
                    &with_suffix(input, "compressed"),
                    extension.unwrap_or_default(),
                ),
                estimated_bytes: Some(estimate),
            });
        }
        if files.is_empty() {
            return Err(ToolError::Failed("Already small".into()));
        }
        Ok(Plan {
            summary: format!(
                "{}, {} → {}",
                counted(files.len(), "file"),
                size_label(before),
                size_label(after)
            ),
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
            fs::write(output, compressed(input, cancel)?)
                .map_err(|error| ToolError::io(output, error))
        })
    }
}

struct Part {
    name: String,
    content: Vec<u8>,
}

fn compressed(input: &Path, cancel: &CancelToken) -> Result<Vec<u8>, ToolError> {
    let damaged = |error: zip::result::ZipError| {
        eprintln!("{} cannot be compressed: {error}", input.display());
        ToolError::Failed("The file is damaged".into())
    };
    let failed = |error| ToolError::io(input, error);
    let bytes = fs::read(input).map_err(failed)?;
    let mut package = ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;
    let mut parts = Vec::new();
    for index in 0..package.len() {
        let mut part = package.by_index(index).map_err(damaged)?;
        if part.is_dir() {
            continue;
        }
        let mut content = Vec::new();
        part.read_to_end(&mut content).map_err(failed)?;
        let name = part.name().map_err(damaged)?.into_owned();
        parts.push(Part { name, content });
    }
    let is_signed = parts
        .iter()
        .any(|part| part.name.starts_with("_xmlsignatures/"));
    if is_signed {
        return Err(ToolError::Failed("Signed files can't change".into()));
    }
    shrink_pictures(&mut parts, cancel)?;
    let mut package = ZipWriter::new(Cursor::new(Vec::new()));
    let packed = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9));
    for part in parts {
        package.start_file(part.name, packed).map_err(damaged)?;
        package.write_all(&part.content).map_err(failed)?;
    }
    Ok(package.finish().map_err(damaged)?.into_inner())
}

fn shrink_pictures(parts: &mut [Part], cancel: &CancelToken) -> Result<(), ToolError> {
    let scratch = Scratch::new()?;
    let mut renamed = HashMap::new();
    let names: Vec<_> = parts.iter().map(|part| part.name.clone()).collect();
    for part in parts.iter_mut() {
        cancel.check()?;
        let Some((stem, extension)) = part.name.rsplit_once('.') else {
            continue;
        };
        let is_png = extension.eq_ignore_ascii_case("png");
        let is_jpeg = ["jpg", "jpeg"].contains(&extension.to_ascii_lowercase().as_str());
        if !part.name.contains("/media/") || !(is_png || is_jpeg) {
            continue;
        }
        let new_name = format!("{stem}.jpeg");
        if is_png
            && names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&new_name))
        {
            continue;
        }
        let Some(small) = smaller(&scratch, &part.content)? else {
            continue;
        };
        part.content = small;
        if is_png {
            renamed.insert(file_name(&part.name), file_name(&new_name));
            part.name = new_name;
        }
    }
    if !renamed.is_empty() {
        point_to_new_names(parts, &renamed);
    }
    Ok(())
}

fn smaller(scratch: &Scratch, picture: &[u8]) -> Result<Option<Vec<u8>>, ToolError> {
    let path = scratch.write("picture", picture)?;
    if !is_upright(&path).unwrap_or(false) || has_transparency(&path).unwrap_or(true) {
        return Ok(None);
    }
    let shrunk = shrink_stored_image(&StoredImage::Jpeg(picture), LONGEST_SIDE, QUALITY);
    Ok(shrunk
        .ok()
        .map(|image| image.jpeg)
        .filter(|jpeg| (jpeg.len() as f64) < picture.len() as f64 * WORTHWHILE))
}

fn file_name(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_owned()
}

fn point_to_new_names(parts: &mut [Part], renamed: &HashMap<String, String>) {
    for part in parts {
        let is_types = part.name == "[Content_Types].xml";
        if !is_types && !part.name.ends_with(".rels") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&part.content) else {
            continue;
        };
        let mut text = text.to_owned();
        for (old, new) in renamed {
            text = text.replace(&format!("/media/{old}\""), &format!("/media/{new}\""));
            text = text.replace(&format!("\"media/{old}\""), &format!("\"media/{new}\""));
        }
        if is_types && !text.contains(r#"Extension="jpeg""#) {
            text = text.replacen("<Default ", &format!("{JPEG_TYPE}<Default "), 1);
        }
        part.content = text.into_bytes();
    }
}

#[cfg(test)]
#[path = "compress_test.rs"]
mod tests;
