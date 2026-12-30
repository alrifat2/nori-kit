use std::{
    cell::RefCell,
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn with(fixtures: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-convert-{}-{id}", std::process::id()));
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

fn to(format: ImageFormat) -> ConvertImage {
    ConvertImage { format }
}

#[test]
fn plan_names_outputs_without_touching_the_folder() {
    let folder = Folder::with(&[
        ("transparent.png", "a.png"),
        ("geotagged.jpg", "a.jpg"),
        ("geotagged.jpg", "b.jpg"),
        ("geotagged.jpg", "b.heic"),
    ]);
    let before = folder.names();
    let inputs = [
        folder.path("a.png"),
        folder.path("a.jpg"),
        folder.path("b.jpg"),
    ];
    let plan = to(ImageFormat::Heic).plan(&inputs).unwrap();
    let outputs: Vec<_> = plan.files.iter().map(|file| file.output.clone()).collect();
    assert_eq!(
        outputs,
        [
            folder.path("a.heic"),
            folder.path("a 2.heic"),
            folder.path("b 2.heic")
        ]
    );
    assert_eq!(plan.summary, "3 images");
    assert_eq!(folder.names(), before);
}

#[test]
fn plan_skips_files_already_in_the_format() {
    let folder = Folder::with(&[("transparent.png", "a.png"), ("geotagged.jpg", "b.jpg")]);
    let inputs = [folder.path("a.png"), folder.path("b.jpg")];
    let plan = to(ImageFormat::Png).plan(&inputs).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].input, inputs[1]);
    let error = to(ImageFormat::Png).plan(&inputs[..1]).unwrap_err();
    assert_eq!(error.to_string(), "Already PNG");
}

#[test]
fn plan_mentions_dropped_frames() {
    let folder = Folder::with(&[("animated.gif", "a.gif")]);
    let plan = to(ImageFormat::Png).plan(&[folder.path("a.gif")]).unwrap();
    assert_eq!(plan.summary, "1 image, 1st frame");
}

#[test]
fn plan_rejects_missing_and_unsupported_inputs() {
    let folder = Folder::with(&[]);
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let tool = to(ImageFormat::Png);
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    for name in ["notes.txt", "missing.png"] {
        assert!(matches!(
            tool.plan(&[folder.path(name)]),
            Err(ToolError::Unsupported(_))
        ));
    }
}

#[test]
fn converts_to_every_format_and_keeps_the_original() {
    let folder = Folder::with(&[("animated.gif", "a.gif")]);
    let original = fs::read(folder.path("a.gif")).unwrap();
    for format in ImageFormat::available() {
        let tool = to(format);
        let plan = tool.plan(&[folder.path("a.gif")]).unwrap();
        let progress = RefCell::new(Vec::new());
        let outcome = tool
            .run(
                &plan,
                &|fraction| progress.borrow_mut().push(fraction),
                &CancelToken::default(),
            )
            .unwrap();
        let info = image_info(&outcome.outputs[0]).unwrap();
        assert_eq!(info.type_identifier, format.type_identifier());
        assert_eq!(*progress.borrow(), [1.0]);
    }
    let mut names = vec!["a.gif", "a.heic", "a.jpg", "a.png"];
    if ImageFormat::Avif.is_writable() {
        names.insert(0, "a.avif");
    }
    assert_eq!(folder.names(), names);
    assert_eq!(fs::read(folder.path("a.gif")).unwrap(), original);
}

#[test]
fn cancelling_or_failing_leaves_no_outputs() {
    let folder = Folder::with(&[("transparent.png", "a.png"), ("transparent.png", "b.png")]);
    let tool = to(ImageFormat::Heic);
    let plan = tool
        .plan(&[folder.path("a.png"), folder.path("b.png")])
        .unwrap();

    let cancel = CancelToken::default();
    let cancelled = tool.run(&plan, &|_| cancel.cancel(), &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    assert_eq!(folder.names(), ["a.png", "b.png"]);

    fs::remove_file(folder.path("b.png")).unwrap();
    let failed = tool.run(&plan, &|_| {}, &CancelToken::default());
    assert!(matches!(failed, Err(ToolError::Io { .. })));
    assert_eq!(folder.names(), ["a.png"]);
}

#[test]
fn avif_images_convert_to_every_other_format() {
    if !ImageFormat::Avif.is_writable() {
        return;
    }
    let folder = Folder::with(&[("geotagged.jpg", "photo.jpg")]);
    let input = folder.path("a.avif");
    convert_image(&folder.path("photo.jpg"), &input, "public.avif").unwrap();
    for format in [ImageFormat::Heic, ImageFormat::Jpeg, ImageFormat::Png] {
        let tool = to(format);
        let plan = tool.plan(std::slice::from_ref(&input)).unwrap();
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        let info = image_info(&outcome.outputs[0]).unwrap();
        assert_eq!(info.type_identifier, format.type_identifier());
    }
    let error = to(ImageFormat::Avif).plan(&[input]).unwrap_err();
    assert_eq!(error.to_string(), "Already AVIF");
}
