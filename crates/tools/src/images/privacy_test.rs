use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_core::crop::PixelRect;
use nori_platform_macos::image::convert_image;

use super::*;
use crate::{images::convert::ImageFormat, privacy::load_privacy_source};

struct Folder(PathBuf);

impl Folder {
    fn with(fixtures: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-protect-{}-{id}", std::process::id()));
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

const IMAGE: &str = "private-details.png";

fn run(inputs: &[PathBuf]) -> Outcome {
    let plan = ProtectImage::default().plan(inputs).unwrap();
    ProtectImage::default()
        .run(&plan, &|_| {}, &CancelToken::default())
        .unwrap()
}

#[test]
fn plan_keeps_the_format_and_leaves_the_folder_alone() {
    let folder = Folder::with(&[
        (IMAGE, "a.png"),
        ("geotagged.jpg", "b.JPG"),
        (IMAGE, "a private.png"),
    ]);
    let before = folder.names();
    let plan = ProtectImage::default()
        .plan(&[folder.path("a.png"), folder.path("b.JPG")])
        .unwrap();
    assert_eq!(plan.summary, "2 images");
    assert_eq!(plan.files[0].output, folder.path("a private 2.png"));
    assert_eq!(plan.files[1].output, folder.path("b private.JPG"));
    assert_eq!(folder.names(), before);
}

#[test]
fn plan_rejects_nothing_and_other_files() {
    let folder = Folder::with(&[("animated.gif", "a.gif")]);
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let plan = |inputs: &[PathBuf]| ProtectImage::default().plan(inputs);
    assert!(matches!(plan(&[]), Err(ToolError::NoInputs)));
    for name in ["notes.txt", "missing.png"] {
        assert!(matches!(
            plan(&[folder.path(name)]),
            Err(ToolError::Unsupported(_))
        ));
    }
    assert!(matches!(
        plan(&[folder.path("a.gif")]),
        Err(ToolError::Failed(_))
    ));
}

#[test]
fn every_image_gets_a_copy_and_the_note_says_what_was_hidden() {
    let folder = Folder::with(&[("geotagged.jpg", "a.jpg"), (IMAGE, "b.png")]);
    let original = fs::read(folder.path("b.png")).unwrap();
    let inputs = [folder.path("a.jpg"), folder.path("b.png")];
    for (inputs, note) in [
        (&inputs[..1], "Only metadata removed"),
        (&inputs[1..], "Hidden, double-check it"),
        (&inputs[..], "Hidden in 1 of 2, double-check"),
    ] {
        let outcome = run(inputs);
        assert_eq!(outcome.note.as_deref(), Some(note));
        assert_eq!(outcome.outputs.len(), inputs.len());
    }
    assert!(folder.path("a private.jpg").exists());
    assert!(folder.path("b private.png").exists());
    assert_eq!(fs::read(folder.path("b.png")).unwrap(), original);
}

#[test]
fn cancelling_or_failing_leaves_no_outputs() {
    let folder = Folder::with(&[(IMAGE, "a.png"), (IMAGE, "b.png")]);
    let tool = ProtectImage::default();
    let plan = tool
        .plan(&[folder.path("a.png"), folder.path("b.png")])
        .unwrap();
    let cancel = CancelToken::default();
    let cancelled = tool.run(&plan, &|_| cancel.cancel(), &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    assert_eq!(folder.names(), ["a.png", "b.png"]);

    fs::remove_file(folder.path("b.png")).unwrap();
    assert!(tool.run(&plan, &|_| {}, &CancelToken::default()).is_err());
    assert_eq!(folder.names(), ["a.png"]);
}

#[test]
fn avif_images_are_covered_and_stay_avif() {
    if !ImageFormat::Avif.is_writable() {
        return;
    }
    let folder = Folder::with(&[(IMAGE, "photo.png")]);
    let input = folder.path("a.avif");
    convert_image(&folder.path("photo.png"), &input, "public.avif").unwrap();
    let outcome = run(&[input]);
    assert_eq!(outcome.note.as_deref(), Some("Hidden, double-check it"));
    let output = folder.path("a private.avif");
    assert_eq!(outcome.outputs, std::slice::from_ref(&output));
    assert_eq!(image_info(&output).unwrap().type_identifier, "public.avif");
}

#[test]
fn chosen_areas_are_covered_instead_of_found_ones() {
    let folder = Folder::with(&[(IMAGE, "a.png"), (IMAGE, "b.png")]);
    let source = load_privacy_source(&[folder.path("a.png")]).unwrap();
    let image = source.page(0).unwrap();
    let size = image.size();
    let area = PrivateArea::Details(PixelRect {
        x: 0,
        y: 0,
        width: 50,
        height: 20,
    });
    for (chosen, note) in [
        (vec![area], "Hidden, double-check it"),
        (vec![], "Only metadata removed"),
    ] {
        let tool = ProtectImage {
            chosen: Some(chosen.clone()),
        };
        let both = [folder.path("a.png"), folder.path("b.png")];
        assert!(matches!(tool.plan(&both), Err(ToolError::Failed(_))));
        let plan = tool.plan(std::slice::from_ref(&source.path)).unwrap();
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        assert_eq!(outcome.note.as_deref(), Some(note));
        let saved = CleanImage::open(&outcome.outputs[0]).unwrap();
        let expected = image.preview(&chosen, size).unwrap();
        let shown = saved.preview(&[], size).unwrap();
        assert!(expected.iter().zip(&shown).all(|(a, b)| a.abs_diff(*b) < 3));
    }
}

#[test]
fn only_one_image_opens_for_marking() {
    let folder = Folder::with(&[(IMAGE, "a.png"), ("animated.gif", "a.gif")]);
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let load = |names: &[&str]| {
        let paths: Vec<_> = names.iter().map(|name| folder.path(name)).collect();
        load_privacy_source(&paths).map(|source| source.path)
    };
    assert_eq!(load(&["a.png"]).unwrap(), folder.path("a.png"));
    assert!(matches!(load(&[]), Err(ToolError::NoInputs)));
    assert!(matches!(
        load(&["notes.txt"]),
        Err(ToolError::Unsupported(_))
    ));
    assert!(matches!(load(&["a.gif"]), Err(ToolError::Failed(_))));
    assert!(matches!(
        load(&["a.png", "a.png"]),
        Err(ToolError::Failed(_))
    ));
}
