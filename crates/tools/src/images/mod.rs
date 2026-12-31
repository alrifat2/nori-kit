use std::path::{Path, PathBuf};

use nori_core::tool::ToolError;
use nori_platform_macos::image::{ImageInfo, has_transparency};

use convert::ImageFormat;

pub mod background;
pub mod combine;
pub mod compress;
pub mod convert;
pub mod crop;
pub mod join;
pub mod privacy;

pub(crate) fn with_suffix(input: &Path, suffix: &str) -> PathBuf {
    let mut name = input.file_stem().unwrap_or_default().to_owned();
    name.push(format!(" {suffix}.tmp"));
    input.with_file_name(name)
}

pub(crate) fn format_of(info: &ImageInfo) -> Result<ImageFormat, ToolError> {
    ImageFormat::from_type_identifier(&info.type_identifier)
        .ok_or_else(|| ToolError::Failed("JPEG, HEIC, PNG or AVIF only".into()))
}

fn saved_format(input: &Path, format: ImageFormat) -> Result<ImageFormat, ToolError> {
    if format.is_writable() {
        Ok(format)
    } else {
        common_format(input)
    }
}

fn common_format(input: &Path) -> Result<ImageFormat, ToolError> {
    let transparent = has_transparency(input).map_err(|error| ToolError::io(input, error))?;
    Ok(if transparent {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    })
}

fn saved_extension(input: &Path, format: ImageFormat, saved: ImageFormat) -> &str {
    input
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|_| saved == format)
        .unwrap_or(saved.extension())
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
