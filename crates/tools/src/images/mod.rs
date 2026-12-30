use std::path::{Path, PathBuf};

pub mod background;
pub mod compress;
pub mod convert;
pub mod crop;

fn with_suffix(input: &Path, suffix: &str) -> PathBuf {
    let mut name = input.file_stem().unwrap_or_default().to_owned();
    name.push(format!(" {suffix}.tmp"));
    input.with_file_name(name)
}
