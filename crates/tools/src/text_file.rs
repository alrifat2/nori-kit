use std::{fs, path::Path};

use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use nori_core::tool::ToolError;

pub fn read_text(path: &Path) -> Result<String, ToolError> {
    let bytes = fs::read(path).map_err(|error| ToolError::io(path, error))?;
    let encoding = match Encoding::for_bom(&bytes) {
        Some((encoding, _)) => encoding,
        None if std::str::from_utf8(&bytes).is_ok() => UTF_8,
        None if bytes.contains(&0) => return Err(ToolError::Failed("Not a text file".into())),
        None => WINDOWS_1252,
    };
    Ok(encoding.decode(&bytes).0.into_owned())
}

#[cfg(test)]
#[path = "text_file_test.rs"]
mod tests;
