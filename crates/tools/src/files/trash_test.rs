use std::{
    os::unix::fs::symlink,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-trash-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(self.unique(name));
        fs::write(&path, name).unwrap();
        path
    }

    fn unique(&self, name: &str) -> String {
        format!("{}-{name}", self.0.file_name().unwrap().to_str().unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(inputs: &[PathBuf]) -> Result<Outcome, ToolError> {
    let plan = TrashFiles.plan(inputs)?;
    TrashFiles.run(&plan, &|_| {}, &CancelToken::default())
}

fn take_out(trashed: &Path) {
    if trashed.is_dir() && !trashed.is_symlink() {
        fs::remove_dir_all(trashed).unwrap();
    } else {
        fs::remove_file(trashed).unwrap();
    }
}

#[test]
fn plan_points_at_the_trash_and_moves_nothing() {
    let folder = Folder::new();
    let inputs = [folder.file("a.txt"), folder.file("b.txt")];
    let plan = TrashFiles.plan(&inputs).unwrap();
    assert_eq!(plan.summary, "2 items");
    for (file, input) in plan.files.iter().zip(&inputs) {
        assert_eq!(file.input, *input);
        assert_eq!(file.output.file_name(), input.file_name());
        assert!(!file.output.starts_with(&folder.0));
        assert!(input.exists());
    }
}

#[test]
fn plan_counts_repeated_and_nested_items_once() {
    let folder = Folder::new();
    let inner = folder.file("a.txt");
    let inputs = [inner.clone(), folder.0.clone(), folder.0.clone(), inner];
    let plan = TrashFiles.plan(&inputs).unwrap();
    assert_eq!(plan.summary, "1 item");
    assert_eq!(plan.files[0].input, folder.0);
}

#[test]
fn plan_rejects_nothing_missing_and_already_trashed() {
    let folder = Folder::new();
    assert!(matches!(TrashFiles.plan(&[]), Err(ToolError::NoInputs)));
    let missing = folder.0.join("missing.txt");
    assert!(matches!(
        TrashFiles.plan(&[folder.file("a.txt"), missing]),
        Err(ToolError::Io { .. })
    ));

    let trashed = run(&[folder.file("b.txt")]).unwrap().outputs.remove(0);
    let error = TrashFiles.plan(std::slice::from_ref(&trashed)).unwrap_err();
    take_out(&trashed);
    assert_eq!(error.to_string(), "Already in Trash");
}

#[test]
fn files_and_folders_keep_their_contents_in_the_trash() {
    let folder = Folder::new();
    let file = folder.file("a.txt");
    let directory = folder.0.join(folder.unique("directory"));
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("inner.txt"), "inner").unwrap();

    let outputs = run(&[file.clone(), directory.clone()]).unwrap().outputs;
    let contents = fs::read_to_string(&outputs[0]).unwrap();
    let inner = fs::read_to_string(outputs[1].join("inner.txt")).unwrap();
    outputs.iter().for_each(|output| take_out(output));
    assert_eq!((contents.as_str(), inner.as_str()), ("a.txt", "inner"));
    assert!(!file.exists() && !directory.exists());
}

#[test]
fn same_name_never_replaces_what_is_in_the_trash() {
    let folder = Folder::new();
    let first = run(&[folder.file("a.txt")]).unwrap().outputs.remove(0);
    let second = run(&[folder.file("a.txt")]).unwrap().outputs.remove(0);
    let both_exist = first.exists() && second.exists();
    take_out(&first);
    take_out(&second);
    assert!(both_exist);
    assert_ne!(first, second);
}

#[test]
fn links_are_trashed_without_their_targets() {
    let folder = Folder::new();
    let target = folder.file("a.txt");
    let link = folder.0.join(folder.unique("link"));
    symlink(&target, &link).unwrap();
    let trashed = run(std::slice::from_ref(&link)).unwrap().outputs.remove(0);
    let is_link = trashed.is_symlink();
    take_out(&trashed);
    assert!(is_link && !link.is_symlink());
    assert!(target.exists());
}

#[test]
fn stopping_early_reports_only_what_moved() {
    let folder = Folder::new();
    let inputs = [folder.file("a.txt"), folder.file("b.txt")];
    let plan = TrashFiles.plan(&inputs).unwrap();

    let cancel = CancelToken::default();
    let outputs = TrashFiles
        .run(&plan, &|_| cancel.cancel(), &cancel)
        .unwrap()
        .outputs;
    outputs.iter().for_each(|output| take_out(output));
    assert_eq!(outputs.len(), 1);
    assert!(!inputs[0].exists() && inputs[1].exists());

    let cancelled = TrashFiles.run(&plan, &|_| {}, &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    let failed = TrashFiles.run(&plan, &|_| {}, &CancelToken::default());
    assert!(matches!(failed, Err(ToolError::Io { .. })));
    assert!(inputs[1].exists());
}
