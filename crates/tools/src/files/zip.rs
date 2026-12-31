use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use nori_core::{
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::date::local_time;
use zip::{AesMode, CompressionMethod, DateTime, ZipWriter, write::SimpleFileOptions};

use super::plan_items;

pub(super) const CHUNK: usize = 1 << 20;
const LARGE_FILE: u64 = 4_000_000_000;
const FINDER_NOTES: &str = ".DS_Store";
const UNCHANGING: [&str; 14] = [
    "jpg", "jpeg", "heic", "png", "avif", "webp", "mp4", "mov", "m4a", "mp3", "zip", "gz", "7z",
    "dmg",
];

#[derive(Default)]
pub struct ZipFiles {
    pub password: Option<String>,
}

impl Tool for ZipFiles {
    fn id(&self) -> &str {
        "zip-files"
    }

    fn name(&self) -> &str {
        "Zip"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if self.password.as_ref().is_some_and(String::is_empty) {
            return Err(ToolError::Failed("Type a password".into()));
        }
        let outer: Vec<_> = inputs
            .iter()
            .filter(|input| {
                !inputs
                    .iter()
                    .any(|other| other != *input && input.starts_with(other))
            })
            .cloned()
            .collect();
        let mut plan = plan_items(&outer)?;
        let first = &plan.files[0].input;
        let mut name = match &plan.files[..] {
            [_] if first.is_dir() => first.file_name().unwrap_or_default().to_owned(),
            [_] => first.file_stem().unwrap_or_default().to_owned(),
            _ => OsString::from("Archive"),
        };
        if self.password.is_some() {
            name.push(" locked");
        }
        name.push(".zip");
        let output = OutputNames::default().beside(&first.with_file_name(name), "zip");
        for file in &mut plan.files {
            file.output = output.clone();
        }
        Ok(plan)
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let output = &plan.files.first().ok_or(ToolError::NoInputs)?.output;
        let entries = entries(plan, cancel)?;
        let total = entries.iter().map(|entry| entry.details.len()).sum::<u64>();
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(output)?;
        let failed = |error| ToolError::io(output, error);
        let mut package = ZipWriter::new(File::create(&temporary).map_err(failed)?);
        let mut done = 0;
        for entry in &entries {
            cancel.check()?;
            self.add(&mut package, entry, cancel, &mut |bytes| {
                done += bytes;
                progress(done as f32 / total.max(1) as f32);
            })?;
        }
        let file = package.finish().map_err(|error| failed(error.into()))?;
        file.sync_all().map_err(failed)?;
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

impl ZipFiles {
    fn add(
        &self,
        package: &mut ZipWriter<File>,
        entry: &Entry,
        cancel: &CancelToken,
        written: &mut dyn FnMut(u64),
    ) -> Result<(), ToolError> {
        let failed = |error| ToolError::io(&entry.path, error);
        let unpacked = |error: zip::result::ZipError| failed(error.into());
        let is_packed = entry
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| UNCHANGING.contains(&extension.to_ascii_lowercase().as_str()));
        let mut options = SimpleFileOptions::default()
            .compression_method(if is_packed {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            })
            .unix_permissions(entry.details.permissions().mode() & 0o777)
            .large_file(entry.details.len() > LARGE_FILE);
        if let Some(time) = zip_time(&entry.details) {
            options = options.last_modified_time(time);
        }
        if entry.details.is_dir() {
            return package
                .add_directory(entry.name.as_str(), options)
                .map_err(unpacked);
        }
        if let Some(password) = &self.password {
            options = options.with_aes_encryption(AesMode::Aes256, password);
        }
        if entry.details.is_symlink() {
            let target = fs::read_link(&entry.path).map_err(failed)?;
            return package
                .add_symlink(entry.name.as_str(), target.to_string_lossy(), options)
                .map_err(unpacked);
        }
        let mut file = File::open(&entry.path).map_err(failed)?;
        package
            .start_file(entry.name.as_str(), options)
            .map_err(unpacked)?;
        copy(&mut file, package, cancel, written, failed)
    }
}

pub(super) fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    cancel: &CancelToken,
    written: &mut dyn FnMut(u64),
    failed: impl Fn(io::Error) -> ToolError,
) -> Result<(), ToolError> {
    let mut chunk = vec![0; CHUNK];
    loop {
        cancel.check()?;
        let length = from.read(&mut chunk).map_err(&failed)?;
        if length == 0 {
            return Ok(());
        }
        to.write_all(&chunk[..length]).map_err(&failed)?;
        written(length as u64);
    }
}

struct Entry {
    path: PathBuf,
    name: String,
    details: Metadata,
}

fn entries(plan: &Plan, cancel: &CancelToken) -> Result<Vec<Entry>, ToolError> {
    let mut entries = Vec::new();
    let mut taken = HashSet::new();
    for file in &plan.files {
        let (stem, extension) = (file.input.file_stem(), file.input.extension());
        let stem = stem.unwrap_or_default().to_string_lossy();
        let ending = extension.map_or(String::new(), |extension| {
            format!(".{}", extension.to_string_lossy())
        });
        let numbered = (2u64..).map(|number| format!("{stem} {number}{ending}"));
        let name = std::iter::once(format!("{stem}{ending}"))
            .chain(numbered)
            .find(|name| taken.insert(name.to_lowercase()))
            .expect("numbered names are unlimited");
        collect(&file.input, name, &mut entries, cancel)?;
    }
    Ok(entries)
}

fn collect(
    path: &Path,
    name: String,
    entries: &mut Vec<Entry>,
    cancel: &CancelToken,
) -> Result<(), ToolError> {
    cancel.check()?;
    let failed = |error| ToolError::io(path, error);
    let details = fs::symlink_metadata(path).map_err(failed)?;
    let is_folder = details.is_dir();
    if is_folder || details.is_file() || details.is_symlink() {
        entries.push(Entry {
            path: path.to_owned(),
            name: name.clone(),
            details,
        });
    }
    if is_folder {
        let mut children = fs::read_dir(path)
            .and_then(Iterator::collect::<io::Result<Vec<_>>>)
            .map_err(failed)?;
        children.sort_by_key(fs::DirEntry::file_name);
        for child in children {
            if child.file_name() != FINDER_NOTES {
                let name = format!("{name}/{}", child.file_name().to_string_lossy());
                collect(&child.path(), name, entries, cancel)?;
            }
        }
    }
    Ok(())
}

fn zip_time(details: &Metadata) -> Option<DateTime> {
    let local = local_time(details.modified().ok()?);
    DateTime::from_date_and_time(
        u16::try_from(local.date.year).ok()?,
        local.date.month,
        local.date.day,
        local.hour,
        local.minute,
        local.second,
    )
    .ok()
}

#[cfg(test)]
#[path = "zip_test.rs"]
mod tests;
