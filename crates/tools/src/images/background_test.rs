use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_platform_macos::image::{can_write, convert_image, has_transparency};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn with(fixtures: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("nori-background-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        for (fixture, name) in fixtures {
            let source = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures")
                .join(fixture);
            fs::copy(source, folder.join(name)).unwrap();
        }
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn plan_names_png_outputs_without_touching_the_folder() {
    let folder = Folder::with(&[
        ("ball-turned.jpg", "a.jpg"),
        ("ball.png", "a.png"),
        ("ball.png", "a no background.png"),
    ]);
    let before = folder.names();
    let plan = RemoveBackground
        .plan(&[folder.path("a.jpg"), folder.path("a.png")])
        .unwrap();
    assert_eq!(plan.summary, "2 images");
    assert_eq!(plan.files[0].output, folder.path("a no background 2.png"));
    assert_eq!(plan.files[1].output, folder.path("a no background 3.png"));
    assert_eq!(folder.names(), before);
}

#[test]
fn plan_rejects_nothing_and_other_files() {
    let folder = Folder::with(&[]);
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let plan = |inputs: &[PathBuf]| RemoveBackground.plan(inputs);
    assert!(matches!(plan(&[]), Err(ToolError::NoInputs)));
    for name in ["notes.txt", "missing.png"] {
        assert!(matches!(
            plan(&[folder.path(name)]),
            Err(ToolError::Unsupported(_))
        ));
    }
}

#[test]
fn images_without_a_subject_are_skipped() {
    let folder = Folder::with(&[("transparent.png", "a.png"), ("ball-turned.jpg", "b.jpg")]);
    let original = fs::read(folder.path("b.jpg")).unwrap();
    let run = |names: &[&str]| {
        let inputs: Vec<_> = names.iter().map(|name| folder.path(name)).collect();
        let plan = RemoveBackground.plan(&inputs)?;
        RemoveBackground.run(&plan, &|_| {}, &CancelToken::default())
    };
    assert!(matches!(run(&["a.png"]), Err(ToolError::NoSubject)));
    assert_eq!(folder.names(), ["a.png", "b.jpg"]);

    let output = folder.path("b no background.png");
    let outcome = run(&["a.png", "b.jpg"]).unwrap();
    assert_eq!(outcome.outputs, std::slice::from_ref(&output));
    assert!(has_transparency(&output).unwrap());
    assert_eq!(folder.names(), ["a.png", "b no background.png", "b.jpg"]);
    assert_eq!(fs::read(folder.path("b.jpg")).unwrap(), original);
}

#[test]
fn cancelling_or_failing_leaves_no_outputs() {
    let folder = Folder::with(&[("ball.png", "a.png"), ("ball.png", "b.png")]);
    let plan = RemoveBackground
        .plan(&[folder.path("a.png"), folder.path("b.png")])
        .unwrap();
    let cancel = CancelToken::default();
    let cancelled = RemoveBackground.run(&plan, &|_| cancel.cancel(), &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    assert_eq!(folder.names(), ["a.png", "b.png"]);

    fs::remove_file(folder.path("b.png")).unwrap();
    let failed = RemoveBackground.run(&plan, &|_| {}, &CancelToken::default());
    assert!(matches!(failed, Err(ToolError::Io { .. })));
    assert_eq!(folder.names(), ["a.png"]);
}

#[test]
fn avif_images_become_transparent_pngs() {
    if !can_write("public.avif") {
        return;
    }
    let folder = Folder::with(&[("ball-turned.jpg", "photo.jpg")]);
    let input = folder.path("a.avif");
    convert_image(&folder.path("photo.jpg"), &input, "public.avif").unwrap();
    let plan = RemoveBackground.plan(&[input]).unwrap();
    RemoveBackground
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap();
    assert!(has_transparency(&folder.path("a no background.png")).unwrap());
}
