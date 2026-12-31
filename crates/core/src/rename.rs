use std::path::PathBuf;

const LONGEST_NAME: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedItem {
    pub path: PathBuf,
    pub is_folder: bool,
}

impl NamedItem {
    fn kept_extension(&self) -> Option<&str> {
        self.path.extension()?.to_str().filter(|_| !self.is_folder)
    }
}

pub fn renamed(items: &[NamedItem], name: &str) -> Result<Vec<PathBuf>, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name");
    }
    if name.contains(['/', ':', '\0']) {
        return Err("Leave out / and :");
    }
    if name.starts_with('.') {
        return Err("Start with a letter");
    }
    let digits = items.len().to_string().len();
    let names: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut wanted = name.to_owned();
            if items.len() > 1 {
                wanted.push_str(&format!(" {:0digits$}", index + 1));
            }
            if let Some(extension) = item.kept_extension() {
                wanted.push('.');
                wanted.push_str(extension);
            }
            item.path.with_file_name(wanted)
        })
        .collect();
    let is_long = |path: &PathBuf| {
        path.file_name()
            .is_some_and(|name| name.len() > LONGEST_NAME)
    };
    if names.iter().any(is_long) {
        return Err("That's too long");
    }
    Ok(names)
}

#[cfg(test)]
#[path = "rename_test.rs"]
mod tests;
