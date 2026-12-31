use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, Metadata},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    os::{macos::fs::MetadataExt as _, unix::fs::MetadataExt as _},
    path::{Path, PathBuf},
    time::SystemTime,
};

use nori_core::{
    size::size_label,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{
    kind::is_package,
    trash::{move_to_trash, trash_folder},
};

use crate::each::{counted, unique};

const COMPARED: usize = 1 << 16;
const ONLY_IN_CLOUD: u32 = 0x4000_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copies {
    pub kept: PathBuf,
    pub extras: Vec<PathBuf>,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Duplicates {
    pub sets: Vec<Copies>,
}

impl Duplicates {
    pub fn count(&self) -> usize {
        self.sets.iter().map(|set| set.extras.len()).sum()
    }

    pub fn bytes(&self) -> u64 {
        let bytes = self
            .sets
            .iter()
            .map(|set| set.bytes * set.extras.len() as u64);
        bytes.sum()
    }

    pub fn summary(&self) -> String {
        let noun = if self.count() == 1 { "copy" } else { "copies" };
        format!(
            "{} extra {noun}, {}",
            self.count(),
            size_label(self.bytes())
        )
    }
}

pub fn find_duplicates(inputs: &[PathBuf], cancel: &CancelToken) -> Result<Duplicates, ToolError> {
    let inputs = unique(inputs)?;
    if inputs.len() == 1 && !inputs[0].is_dir() {
        return Err(ToolError::Failed("Pick 2 or more".into()));
    }
    let mut files = Vec::new();
    for input in inputs {
        let details = fs::symlink_metadata(input).map_err(|error| ToolError::io(input, error))?;
        collect(input, details, &mut files, cancel)?;
    }
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.identity));
    let mut by_size: BTreeMap<u64, Vec<Found>> = BTreeMap::new();
    for file in files {
        by_size.entry(file.bytes).or_default().push(file);
    }
    let mut sets = Vec::new();
    for (bytes, files) in by_size
        .into_iter()
        .rev()
        .filter(|(_, files)| files.len() > 1)
    {
        for mut same in identical(files, cancel)? {
            same.sort_by(|a, b| a.rank().cmp(&b.rank()));
            let mut paths = same.into_iter().map(|file| file.path);
            if let Some(kept) = paths.next() {
                sets.push(Copies {
                    kept,
                    extras: paths.collect(),
                    bytes,
                });
            }
        }
    }
    if sets.is_empty() {
        return Err(ToolError::Failed("No duplicates".into()));
    }
    Ok(Duplicates { sets })
}

struct Found {
    path: PathBuf,
    bytes: u64,
    created: SystemTime,
    identity: (u64, u64),
}

impl Found {
    fn rank(&self) -> (SystemTime, usize, &Path) {
        (self.created, self.path.as_os_str().len(), &self.path)
    }
}

fn collect(
    path: &Path,
    details: Metadata,
    files: &mut Vec<Found>,
    cancel: &CancelToken,
) -> Result<(), ToolError> {
    cancel.check()?;
    if details.is_file() {
        if details.len() > 0 && details.st_flags() & ONLY_IN_CLOUD == 0 {
            files.push(Found {
                path: path.to_owned(),
                bytes: details.len(),
                created: details.created().unwrap_or(SystemTime::UNIX_EPOCH),
                identity: (details.dev(), details.ino()),
            });
        }
        return Ok(());
    }
    if !details.is_dir() || is_package(path) {
        return Ok(());
    }
    let children = match fs::read_dir(path) {
        Ok(children) => children,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
        Err(error) => return Err(ToolError::io(path, error)),
    };
    for child in children.flatten() {
        let is_hidden = child.file_name().as_encoded_bytes().starts_with(b".");
        if let Ok(details) = child.metadata()
            && !is_hidden
        {
            collect(&child.path(), details, files, cancel)?;
        }
    }
    Ok(())
}

fn identical(files: Vec<Found>, cancel: &CancelToken) -> Result<Vec<Vec<Found>>, ToolError> {
    let mut groups: Vec<(u64, Vec<Found>)> = Vec::new();
    for file in files {
        cancel.check()?;
        let Ok(start) = start_of(&file.path) else {
            continue;
        };
        let mut home = None;
        for (index, (other_start, group)) in groups.iter().enumerate() {
            if *other_start == start && same_content(&file.path, &group[0].path, cancel)? {
                home = Some(index);
                break;
            }
        }
        match home {
            Some(index) => groups[index].1.push(file),
            None => groups.push((start, vec![file])),
        }
    }
    let groups = groups.into_iter().map(|(_, group)| group);
    Ok(groups.filter(|group| group.len() > 1).collect())
}

fn start_of(path: &Path) -> io::Result<u64> {
    let mut start = Vec::new();
    File::open(path)?
        .take(COMPARED as u64)
        .read_to_end(&mut start)?;
    let mut hasher = DefaultHasher::new();
    start.hash(&mut hasher);
    Ok(hasher.finish())
}

fn same_content(a: &Path, b: &Path, cancel: &CancelToken) -> Result<bool, ToolError> {
    let (Ok(mut a), Ok(mut b)) = (File::open(a), File::open(b)) else {
        return Ok(false);
    };
    let (mut from_a, mut from_b) = (vec![0; COMPARED], vec![0; COMPARED]);
    loop {
        cancel.check()?;
        let (Ok(length), Ok(other)) = (fill(&mut a, &mut from_a), fill(&mut b, &mut from_b)) else {
            return Ok(false);
        };
        if from_a[..length] != from_b[..other] {
            return Ok(false);
        }
        if length < COMPARED {
            return Ok(true);
        }
    }
}

fn fill(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut length = 0;
    while length < buffer.len() {
        match file.read(&mut buffer[length..])? {
            0 => break,
            count => length += count,
        }
    }
    Ok(length)
}

pub struct TrashDuplicates {
    pub found: Duplicates,
}

impl Tool for TrashDuplicates {
    fn id(&self) -> &str {
        "trash-duplicates"
    }

    fn name(&self) -> &str {
        "Duplicates"
    }

    fn plan(&self, _: &[PathBuf]) -> Result<Plan, ToolError> {
        let mut files = Vec::new();
        for extra in self.found.sets.iter().flat_map(|set| &set.extras) {
            let folder =
                trash_folder(extra).map_err(|_| ToolError::Failed("No Trash here".into()))?;
            files.push(PlannedFile {
                input: extra.clone(),
                output: folder.join(extra.file_name().unwrap_or_default()),
                estimated_bytes: None,
            });
        }
        if files.is_empty() {
            return Err(ToolError::Failed("No duplicates".into()));
        }
        Ok(Plan {
            summary: self.found.summary(),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = Vec::new();
        for (index, file) in plan.files.iter().enumerate() {
            let set = self.found.sets.iter();
            let kept = set
                .filter(|set| set.extras.contains(&file.input))
                .map(|set| &set.kept)
                .next();
            let is_copy = match kept {
                Some(kept) => same_content(&file.input, kept, cancel)?,
                None => false,
            };
            if is_copy {
                let trashed = move_to_trash(&file.input)
                    .map_err(|error| ToolError::io(&file.input, error))?;
                outputs.push(trashed.unwrap_or_else(|| file.output.clone()));
            }
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        if outputs.is_empty() {
            return Err(ToolError::Failed("The files changed".into()));
        }
        Ok(Outcome {
            note: Some(format!("{} moved to Trash", counted(outputs.len(), "file"))),
            outputs,
        })
    }
}

#[cfg(test)]
#[path = "duplicates_test.rs"]
mod tests;
