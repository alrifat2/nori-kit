use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use nori_core::{context::FileKind, tool::ToolError};
use nori_platform_macos::kind::file_kind;

pub mod compress;
mod fonts;
pub mod markdown;
mod package_copy;
mod page_breaks;
pub mod pdf;
mod printable;
pub mod rewrite;
mod shown_cells;
pub mod slides;

const LOCKED_OFFICE: [u8; 4] = [0xd0, 0xcf, 0x11, 0xe0];
const PACKAGE: [u8; 4] = *b"PK\x03\x04";

fn is_package(input: &Path) -> bool {
    let extension = input.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| {
        ["docx", "docm", "xlsx", "xlsm", "pptx", "pptm", "ppsx"]
            .contains(&extension.to_ascii_lowercase().as_str())
    })
}

fn check_readable(input: &Path, is_supported: impl Fn(FileKind) -> bool) -> Result<(), ToolError> {
    if !is_supported(file_kind(input)) {
        return Err(ToolError::Unsupported(input.to_owned()));
    }
    let mut start = Vec::new();
    File::open(input)
        .and_then(|file| file.take(4).read_to_end(&mut start))
        .map_err(|error| ToolError::io(input, error))?;
    if !is_package(input) || start == PACKAGE {
        Ok(())
    } else if start == LOCKED_OFFICE {
        Err(ToolError::Failed("Remove its password first".into()))
    } else {
        Err(ToolError::Failed("The file is damaged".into()))
    }
}

fn unreadable(input: &Path, error: io::Error) -> ToolError {
    match error.kind() {
        io::ErrorKind::Interrupted => ToolError::Cancelled,
        _ => {
            eprintln!("{} cannot be converted: {error}", input.display());
            ToolError::Failed("Can't read this file".into())
        }
    }
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
