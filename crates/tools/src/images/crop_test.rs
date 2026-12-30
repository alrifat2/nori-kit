use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_platform_macos::image::convert_image;

use super::*;

const EDIT: CropEdit = CropEdit {
    degrees: 0.0,
    center: (4.0, 3.0),
    size: PixelSize {
        width: 6,
        height: 4,
    },
};

struct Folder(PathBuf);

impl Folder {
    fn with(fixtures: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("nori-crop-{}-{id}", std::process::id()));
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
fn plan_describes_the_crop_without_touching_the_folder() {
    let folder = Folder::with(&[
        ("transparent.png", "a.png"),
        ("transparent.png", "a cropped.png"),
    ]);
    let plan = CropImage { edit: EDIT }
        .plan(&[folder.path("a.png")])
        .unwrap();
    assert_eq!(plan.summary, "6 × 4");
    assert_eq!(plan.files[0].output, folder.path("a cropped 2.png"));
    assert_eq!(folder.names(), ["a cropped.png", "a.png"]);
}

#[test]
fn plan_rejects_what_cannot_be_cropped() {
    let folder = Folder::with(&[("transparent.png", "a.png"), ("animated.gif", "a.gif")]);
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let tool = CropImage { edit: EDIT };
    let message = |inputs: &[PathBuf]| tool.plan(inputs).unwrap_err().to_string();
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    assert!(matches!(
        tool.plan(&[folder.path("notes.txt")]),
        Err(ToolError::Unsupported(_))
    ));
    assert_eq!(
        message(&[folder.path("a.gif")]),
        "JPEG, HEIC, PNG or AVIF only"
    );
    assert_eq!(
        message(&[folder.path("a.png"), folder.path("a.png")]),
        "One image only"
    );
    let outside = CropImage {
        edit: CropEdit {
            center: (40.0, 3.0),
            ..EDIT
        },
    };
    let error = outside.plan(&[folder.path("a.png")]).unwrap_err();
    assert_eq!(error.to_string(), "Outside the image");
}

#[test]
fn crops_beside_the_original_in_the_same_format() {
    let folder = Folder::with(&[("transparent.png", "a.png"), ("geotagged.jpg", "b.JPG")]);
    let original = fs::read(folder.path("b.JPG")).unwrap();
    for name in ["a.png", "b.JPG"] {
        let tool = CropImage { edit: EDIT };
        let plan = tool.plan(&[folder.path(name)]).unwrap();
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        let output = &outcome.outputs[0];
        assert_eq!(
            image_info(output).unwrap().type_identifier,
            image_info(&folder.path(name)).unwrap().type_identifier
        );
        let size = shown_size(output).unwrap();
        assert_eq!((size.width, size.height), (6, 4));
    }
    assert_eq!(
        folder.names(),
        ["a cropped.png", "a.png", "b cropped.JPG", "b.JPG"]
    );
    assert_eq!(fs::read(folder.path("b.JPG")).unwrap(), original);
}

#[test]
fn cancelling_or_failing_leaves_no_outputs() {
    let folder = Folder::with(&[("transparent.png", "a.png")]);
    let tool = CropImage { edit: EDIT };
    let plan = tool.plan(&[folder.path("a.png")]).unwrap();
    let cancel = CancelToken::default();
    let cancelled = tool.run(&plan, &|_| cancel.cancel(), &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    assert_eq!(folder.names(), ["a.png"]);

    fs::remove_file(folder.path("a.png")).unwrap();
    assert!(tool.run(&plan, &|_| {}, &CancelToken::default()).is_err());
    assert!(folder.names().is_empty());
}

#[test]
fn crop_sources_carry_the_upright_size_and_a_preview() {
    let folder = Folder::with(&[("geotagged.jpg", "a.jpg")]);
    let source = load_crop_source(&[folder.path("a.jpg")]).unwrap();
    assert_eq!((source.size.width, source.size.height), (8, 16));
    assert!(source.preview.draw(EDIT.placement(), EDIT.size).is_ok());
}

#[test]
fn avif_images_are_cropped_upright_and_stay_avif() {
    if !ImageFormat::Avif.is_writable() {
        return;
    }
    let folder = Folder::with(&[("geotagged.jpg", "photo.jpg")]);
    let input = folder.path("a.avif");
    convert_image(&folder.path("photo.jpg"), &input, "public.avif").unwrap();
    let source = load_crop_source(std::slice::from_ref(&input)).unwrap();
    assert_eq!((source.size.width, source.size.height), (8, 16));
    for degrees in [0.0, 90.0] {
        let edit = CropEdit {
            degrees,
            center: (4.0, 8.0),
            size: PixelSize {
                width: 4,
                height: 4,
            },
        };
        let edit = if degrees == 0.0 {
            edit
        } else {
            CropEdit {
                center: (8.0, 4.0),
                ..edit
            }
        };
        let tool = CropImage { edit };
        let plan = tool.plan(std::slice::from_ref(&input)).unwrap();
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        let output = &outcome.outputs[0];
        assert_eq!(image_info(output).unwrap().type_identifier, "public.avif");
        let size = shown_size(output).unwrap();
        assert_eq!((size.width, size.height), (4, 4));
    }
    assert_eq!(
        folder.names(),
        ["a cropped 2.avif", "a cropped.avif", "a.avif", "photo.jpg"]
    );
}
