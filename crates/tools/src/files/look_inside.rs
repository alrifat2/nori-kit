use std::{
    cmp::Ordering,
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use nori_core::{names::natural_order, size::size_label, tool::ToolError};

use super::unzip::{Contents, EntryKind, contents, open};
use crate::each::{counted, unique};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsideItem {
    pub name: String,
    pub depth: usize,
    pub is_folder: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipInside {
    pub path: PathBuf,
    pub items: Vec<InsideItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    pub zips: Vec<ZipInside>,
    pub files: usize,
    pub bytes: u64,
    pub is_locked: bool,
}

impl Inside {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.zips.iter().map(|zip| zip.path.clone()).collect()
    }

    pub fn summary(&self) -> String {
        let locked = if self.is_locked { ", locked" } else { "" };
        format!(
            "{}, {}{locked}",
            counted(self.files, "file"),
            size_label(self.bytes)
        )
    }
}

pub fn look_inside(inputs: &[PathBuf]) -> Result<Inside, ToolError> {
    let mut inside = Inside {
        zips: Vec::new(),
        files: 0,
        bytes: 0,
        is_locked: false,
    };
    for input in unique(inputs)? {
        let contents = contents(input, &mut open(input)?)?;
        inside.files += contents.file_count();
        inside.bytes = inside.bytes.saturating_add(contents.bytes);
        inside.is_locked |= contents.locked.is_some();
        inside.zips.push(ZipInside {
            path: input.clone(),
            items: items(&contents),
        });
    }
    Ok(inside)
}

#[derive(Default)]
struct Node {
    is_folder: bool,
    bytes: u64,
}

fn items(contents: &Contents) -> Vec<InsideItem> {
    let mut nodes: BTreeMap<&Path, Node> = BTreeMap::new();
    for entry in &contents.entries {
        let node = nodes.entry(&entry.path).or_default();
        if entry.kind == EntryKind::Folder {
            node.is_folder = true;
            continue;
        }
        node.bytes = node.bytes.saturating_add(entry.bytes);
        let folders = entry.path.ancestors().skip(1);
        for folder in folders.filter(|folder| !folder.as_os_str().is_empty()) {
            let folder = nodes.entry(folder).or_default();
            folder.is_folder = true;
            folder.bytes = folder.bytes.saturating_add(entry.bytes);
        }
    }
    let mut nodes: Vec<_> = nodes.into_iter().collect();
    nodes.sort_by(|a, b| tree_order((a.0, a.1.is_folder), (b.0, b.1.is_folder)));
    let items = nodes.into_iter().map(|(path, node)| InsideItem {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        depth: path.components().count() - 1,
        is_folder: node.is_folder,
        bytes: node.bytes,
    });
    items.collect()
}

fn tree_order(a: (&Path, bool), b: (&Path, bool)) -> Ordering {
    let (mut a_parts, mut b_parts) = (a.0.components(), b.0.components());
    loop {
        let (a_part, b_part) = match (a_parts.next(), b_parts.next()) {
            (Some(a_part), Some(b_part)) => (a_part, b_part),
            (a_part, b_part) => return a_part.is_some().cmp(&b_part.is_some()),
        };
        if a_part == b_part {
            continue;
        }
        let a_is_folder = a.1 || !a_parts.as_path().as_os_str().is_empty();
        let b_is_folder = b.1 || !b_parts.as_path().as_os_str().is_empty();
        let (a_name, b_name) = (a_part.as_os_str(), b_part.as_os_str());
        return b_is_folder
            .cmp(&a_is_folder)
            .then_with(|| natural_order(&a_name.to_string_lossy(), &b_name.to_string_lossy()))
            .then_with(|| a_name.cmp(b_name));
    }
}

#[cfg(test)]
#[path = "look_inside_test.rs"]
mod tests;
