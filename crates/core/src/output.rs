use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::tool::ToolError;

#[derive(Debug, Default)]
pub struct OutputNames {
    taken: HashSet<String>,
}

impl OutputNames {
    pub fn beside(&mut self, input: &Path, extension: &str) -> PathBuf {
        self.free(&input.with_extension(extension), Kind::File)
    }

    pub fn folder(&mut self, wanted: &Path) -> PathBuf {
        self.free(wanted, Kind::Folder)
    }

    fn free(&mut self, wanted: &Path, kind: Kind) -> PathBuf {
        let path = candidates(wanted, kind)
            .find(|path| !self.taken.contains(&key(path)) && !occupied(path))
            .expect("candidate names are unlimited");
        self.taken.insert(key(&path));
        path
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    File,
    Folder,
}

impl Kind {
    fn create_new(self, path: &Path) -> io::Result<()> {
        match self {
            Self::File => OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map(drop),
            Self::Folder => fs::create_dir(path),
        }
    }

    fn remove(self, path: &Path) {
        let _ = match self {
            Self::File => fs::remove_file(path),
            Self::Folder => fs::remove_dir_all(path),
        };
    }

    fn name_parts(self, path: &Path) -> (OsString, Option<OsString>) {
        let (stem, extension) = match self {
            Self::File => (path.file_stem(), path.extension()),
            Self::Folder => (path.file_name(), None),
        };
        (
            stem.unwrap_or_default().to_owned(),
            extension.map(OsString::from),
        )
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn occupied(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

fn candidates(path: &Path, kind: Kind) -> impl Iterator<Item = PathBuf> {
    let (stem, extension) = kind.name_parts(path);
    let numbered = (2u64..).map(move |number| {
        let mut name = stem.clone();
        name.push(format!(" {number}"));
        if let Some(extension) = &extension {
            name.push(".");
            name.push(extension);
        }
        path.with_file_name(name)
    });
    std::iter::once(path.to_owned()).chain(numbered)
}

#[derive(Debug, Default)]
pub struct StagedOutputs(Vec<Staged>);

#[derive(Debug)]
struct Staged {
    temporary: PathBuf,
    destination: PathBuf,
    kind: Kind,
}

impl Drop for Staged {
    fn drop(&mut self) {
        self.kind.remove(&self.temporary);
    }
}

impl StagedOutputs {
    pub fn stage(&mut self, destination: &Path) -> Result<PathBuf, ToolError> {
        self.stage_new(destination, Kind::File)
    }

    pub fn stage_folder(&mut self, destination: &Path) -> Result<PathBuf, ToolError> {
        self.stage_new(destination, Kind::Folder)
    }

    fn stage_new(&mut self, destination: &Path, kind: Kind) -> Result<PathBuf, ToolError> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let mut name = OsString::from(format!(".nori-{}-{id}", std::process::id()));
            if let (_, Some(extension)) = kind.name_parts(destination) {
                name.push(".");
                name.push(extension);
            }
            let temporary = destination.with_file_name(name);
            match kind.create_new(&temporary) {
                Ok(()) => {
                    self.0.push(Staged {
                        temporary: temporary.clone(),
                        destination: destination.to_owned(),
                        kind,
                    });
                    return Ok(temporary);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(ToolError::io(&temporary, error)),
            }
        }
    }

    pub fn publish(self) -> Result<Vec<PathBuf>, ToolError> {
        let mut published = Vec::new();
        for staged in &self.0 {
            match publish_one(staged) {
                Ok(path) => published.push(path),
                Err(error) => {
                    for (path, staged) in published.iter().zip(&self.0) {
                        staged.kind.remove(path);
                    }
                    return Err(ToolError::io(&staged.destination, error));
                }
            }
        }
        Ok(published)
    }
}

fn publish_one(staged: &Staged) -> io::Result<PathBuf> {
    for path in candidates(&staged.destination, staged.kind) {
        match staged.kind.create_new(&path) {
            Ok(()) => {
                return match fs::rename(&staged.temporary, &path) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        staged.kind.remove(&path);
                        Err(error)
                    }
                };
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!("candidate names are unlimited")
}

#[cfg(test)]
#[path = "output_test.rs"]
mod tests;
