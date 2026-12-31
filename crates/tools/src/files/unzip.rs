use std::{
    ffi::OsStr,
    fs::{self, File, Permissions},
    io::{self, BufReader, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Component, Path, PathBuf},
};

use nori_core::{
    context::FileKind,
    date::Date,
    output::{OutputNames, StagedOutputs},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{
    date::{LocalTime, system_time},
    kind::file_kind,
    quarantine::Quarantine,
};
use zip::{ZipArchive, read::ZipFile, result::ZipError};

use super::zip::copy;
use crate::each::{counted, unique};

const LONGEST_LINK: u64 = 4096;

type Package = ZipArchive<BufReader<File>>;

#[derive(Default)]
pub struct UnzipFiles {
    pub password: Option<String>,
}

pub fn needs_password(inputs: &[PathBuf]) -> Result<bool, ToolError> {
    for input in inputs {
        if contents(input, &mut open(input)?)?.locked.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Tool for UnzipFiles {
    fn id(&self) -> &str {
        "unzip-files"
    }

    fn name(&self) -> &str {
        "Unzip"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let mut count = 0;
        for input in unique(inputs)? {
            let mut package = open(input)?;
            let contents = contents(input, &mut package)?;
            if let Some(index) = contents.locked {
                self.check_password(input, &mut package, index)?;
            }
            count += contents.file_count();
            files.push(PlannedFile {
                input: input.clone(),
                output: match contents.wrapping(input) {
                    Wrapping::File(name) => {
                        let path = input.with_file_name(name);
                        let extension = path.extension().and_then(OsStr::to_str);
                        names.beside(&path, extension.unwrap_or_default())
                    }
                    Wrapping::Folder(name) | Wrapping::New(name) => {
                        names.folder(&input.with_file_name(name))
                    }
                },
                estimated_bytes: Some(contents.bytes),
            });
        }
        Ok(Plan {
            summary: format!("{} unzipped", counted(count, "file")),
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
        let bytes = plan.files.iter().filter_map(|file| file.estimated_bytes);
        let total = bytes.sum::<u64>().max(1);
        let mut done = 0;
        for file in &plan.files {
            let mut package = open(&file.input)?;
            let contents = contents(&file.input, &mut package)?;
            let wrapping = contents.wrapping(&file.input);
            let target = match wrapping {
                Wrapping::File(_) => outputs.stage(&file.output)?,
                _ => outputs.stage_folder(&file.output)?,
            };
            let unpacking = Unpacking {
                input: &file.input,
                password: self.password.as_deref(),
                quarantine: Quarantine::of(&file.input)
                    .map_err(|error| ToolError::io(&file.input, error))?,
                cancel,
            };
            unpacking.unpack(&mut package, &contents, &wrapping, &target, &mut |bytes| {
                done += bytes;
                progress((done as f32 / total as f32).min(1.0));
            })?;
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

impl UnzipFiles {
    fn check_password(
        &self,
        input: &Path,
        package: &mut Package,
        index: usize,
    ) -> Result<(), ToolError> {
        let Some(password) = &self.password else {
            return Err(ToolError::Failed("Needs its password".into()));
        };
        package
            .by_index_decrypt(index, password.as_bytes())
            .map(drop)
            .map_err(|error| unusable(input, error))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EntryKind {
    Folder,
    File,
    Link,
}

pub(super) struct Entry {
    index: usize,
    pub(super) path: PathBuf,
    pub(super) kind: EntryKind,
    pub(super) bytes: u64,
}

pub(super) struct Contents {
    pub(super) entries: Vec<Entry>,
    pub(super) bytes: u64,
    pub(super) locked: Option<usize>,
}

enum Wrapping {
    File(PathBuf),
    Folder(PathBuf),
    New(PathBuf),
}

impl Contents {
    pub(super) fn file_count(&self) -> usize {
        let entries = self.entries.iter();
        entries
            .filter(|entry| entry.kind != EntryKind::Folder)
            .count()
    }

    fn wrapping(&self, input: &Path) -> Wrapping {
        let own_name = || PathBuf::from(input.file_stem().unwrap_or(OsStr::new("Archive")));
        let mut tops = self
            .entries
            .iter()
            .filter_map(|entry| entry.path.components().next());
        let Some(top) = tops.next() else {
            return Wrapping::New(own_name());
        };
        if tops.any(|other| other != top) {
            return Wrapping::New(own_name());
        }
        let top = PathBuf::from(top.as_os_str());
        match &self.entries[..] {
            [entry] if entry.path == top && entry.kind == EntryKind::File => Wrapping::File(top),
            [entry] if entry.path == top && entry.kind == EntryKind::Link => {
                Wrapping::New(own_name())
            }
            _ => Wrapping::Folder(top),
        }
    }
}

pub(super) fn open(input: &Path) -> Result<Package, ToolError> {
    if file_kind(input) != FileKind::Zip {
        return Err(ToolError::Unsupported(input.to_owned()));
    }
    let file = File::open(input).map_err(|error| ToolError::io(input, error))?;
    ZipArchive::new(BufReader::new(file)).map_err(|error| unusable(input, error))
}

pub(super) fn contents(input: &Path, package: &mut Package) -> Result<Contents, ToolError> {
    let mut contents = Contents {
        entries: Vec::new(),
        bytes: 0,
        locked: None,
    };
    for index in 0..package.len() {
        let file = package
            .by_index_raw(index)
            .map_err(|error| unusable(input, error))?;
        let path = file
            .enclosed_name()
            .ok_or_else(|| ToolError::Failed("Unsafe names inside".into()))?;
        let is_noise =
            path.starts_with("__MACOSX") || path.file_name().is_none_or(|name| name == ".DS_Store");
        if is_noise {
            continue;
        }
        let bytes = file.size();
        contents.bytes = contents.bytes.saturating_add(bytes);
        if file.encrypted() && contents.locked.is_none() {
            contents.locked = Some(index);
        }
        let kind = if file.is_dir() {
            EntryKind::Folder
        } else if file.is_symlink() {
            EntryKind::Link
        } else {
            EntryKind::File
        };
        contents.entries.push(Entry {
            index,
            path,
            kind,
            bytes,
        });
    }
    if contents.entries.is_empty() {
        return Err(ToolError::Failed("Nothing inside".into()));
    }
    Ok(contents)
}

struct Unpacking<'a> {
    input: &'a Path,
    password: Option<&'a str>,
    quarantine: Option<Quarantine>,
    cancel: &'a CancelToken,
}

impl Unpacking<'_> {
    fn unpack(
        &self,
        package: &mut Package,
        contents: &Contents,
        wrapping: &Wrapping,
        target: &Path,
        written: &mut dyn FnMut(u64),
    ) -> Result<(), ToolError> {
        let place = |entry: &Entry| match wrapping {
            Wrapping::File(_) => target.to_owned(),
            Wrapping::Folder(top) => {
                target.join(entry.path.strip_prefix(top).unwrap_or(Path::new("")))
            }
            Wrapping::New(_) => target.join(&entry.path),
        };
        let root = match wrapping {
            Wrapping::Folder(top) => top.clone(),
            _ => PathBuf::new(),
        };
        let of_kind = |kind| {
            contents
                .entries
                .iter()
                .filter(move |entry| entry.kind == kind)
        };
        for entry in of_kind(EntryKind::Folder) {
            let path = place(entry);
            fs::create_dir_all(&path).map_err(|error| ToolError::io(&path, error))?;
        }
        for entry in of_kind(EntryKind::File) {
            self.cancel.check()?;
            let path = place(entry);
            let mut file = self.entry(package, entry)?;
            let path = if matches!(wrapping, Wrapping::File(_)) {
                path
            } else {
                free_place(&path)?
            };
            let mut output = File::create(&path).map_err(|error| ToolError::io(&path, error))?;
            copy(&mut file, &mut output, self.cancel, written, |error| {
                self.unpack_error(error)
            })?;
            self.finish(&path, &file, &output)?;
        }
        for entry in of_kind(EntryKind::Link) {
            let path = place(entry);
            let mut link = Vec::new();
            self.entry(package, entry)?
                .take(LONGEST_LINK)
                .read_to_end(&mut link)
                .map_err(|error| self.unpack_error(error))?;
            let link = Path::new(OsStr::from_bytes(&link));
            let inside = entry.path.strip_prefix(&root).unwrap_or(&entry.path);
            if !stays_inside(link, inside) {
                return Err(ToolError::Failed("Unsafe links inside".into()));
            }
            make_parent(&path)?;
            symlink(link, &path).map_err(|error| ToolError::io(&path, error))?;
        }
        if let Some(quarantine) = &self.quarantine
            && target.is_dir()
        {
            quarantine
                .put_on(target)
                .map_err(|error| ToolError::io(target, error))?;
        }
        Ok(())
    }

    fn entry<'a>(
        &self,
        package: &'a mut Package,
        entry: &Entry,
    ) -> Result<ZipFile<'a, BufReader<File>>, ToolError> {
        match self.password {
            Some(password) => package.by_index_decrypt(entry.index, password.as_bytes()),
            None => package.by_index(entry.index),
        }
        .map_err(|error| unusable(self.input, error))
    }

    fn finish(
        &self,
        path: &Path,
        entry: &ZipFile<BufReader<File>>,
        output: &File,
    ) -> Result<(), ToolError> {
        let failed = |error| ToolError::io(path, error);
        if let Some(quarantine) = &self.quarantine {
            quarantine.put_on(path).map_err(failed)?;
        }
        let modified = entry.last_modified().and_then(|time| {
            system_time(LocalTime {
                date: Date {
                    year: i32::from(time.year()),
                    month: time.month(),
                    day: time.day(),
                },
                hour: time.hour(),
                minute: time.minute(),
                second: time.second(),
            })
        });
        if let Some(modified) = modified {
            output.set_modified(modified).map_err(failed)?;
        }
        if let Some(mode) = entry.unix_mode() {
            let mode = Permissions::from_mode(mode & 0o777 | 0o600);
            output.set_permissions(mode).map_err(failed)?;
        }
        Ok(())
    }

    fn unpack_error(&self, error: io::Error) -> ToolError {
        match error.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput if self.password.is_some() => {
                ToolError::Failed("Wrong password".into())
            }
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput => damaged(),
            _ => ToolError::io(self.input, error),
        }
    }
}

fn free_place(path: &Path) -> Result<PathBuf, ToolError> {
    make_parent(path)?;
    let extension = path.extension().and_then(OsStr::to_str);
    Ok(OutputNames::default().beside(path, extension.unwrap_or_default()))
}

fn make_parent(path: &Path) -> Result<(), ToolError> {
    let parent = path.parent().unwrap_or(path);
    fs::create_dir_all(parent).map_err(|error| ToolError::io(parent, error))
}

fn stays_inside(link: &Path, from: &Path) -> bool {
    let mut depth = from.components().count().saturating_sub(1);
    let mut went_down = false;
    for part in link.components() {
        match part {
            Component::Normal(_) => went_down = true,
            Component::ParentDir if went_down || depth == 0 => return false,
            Component::ParentDir => depth -= 1,
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

fn damaged() -> ToolError {
    ToolError::Failed("The zip is damaged".into())
}

fn unusable(input: &Path, error: ZipError) -> ToolError {
    match error {
        ZipError::InvalidPassword => ToolError::Failed("Wrong password".into()),
        ZipError::UnsupportedArchive(_) => ToolError::Failed("Can't open this kind of zip".into()),
        ZipError::Io(error) if error.kind() != io::ErrorKind::UnexpectedEof => {
            ToolError::io(input, error)
        }
        _ => damaged(),
    }
}

#[cfg(test)]
#[path = "unzip_test.rs"]
mod tests;
