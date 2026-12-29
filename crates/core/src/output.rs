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
        let path = candidates(&input.with_extension(extension))
            .find(|path| !self.taken.contains(&key(path)) && !occupied(path))
            .expect("candidate names are unlimited");
        self.taken.insert(key(&path));
        path
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn occupied(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

fn candidates(path: &Path) -> impl Iterator<Item = PathBuf> {
    let numbered = (2u64..).map(|number| {
        let mut name = path.file_stem().unwrap_or_default().to_owned();
        name.push(format!(" {number}"));
        if let Some(extension) = path.extension() {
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
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temporary);
    }
}

impl StagedOutputs {
    pub fn stage(&mut self, destination: &Path) -> Result<PathBuf, ToolError> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let mut name = OsString::from(format!(".nori-{}-{id}", std::process::id()));
            if let Some(extension) = destination.extension() {
                name.push(".");
                name.push(extension);
            }
            let temporary = destination.with_file_name(name);
            match create_new(&temporary) {
                Ok(()) => {
                    self.0.push(Staged {
                        temporary: temporary.clone(),
                        destination: destination.to_owned(),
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
                    for path in &published {
                        let _ = fs::remove_file(path);
                    }
                    return Err(ToolError::io(&staged.destination, error));
                }
            }
        }
        Ok(published)
    }
}

fn publish_one(staged: &Staged) -> io::Result<PathBuf> {
    for path in candidates(&staged.destination) {
        match create_new(&path) {
            Ok(()) => {
                return match fs::rename(&staged.temporary, &path) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        let _ = fs::remove_file(&path);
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

fn create_new(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

#[cfg(test)]
#[path = "output_test.rs"]
mod tests;
