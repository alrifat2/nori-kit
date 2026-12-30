use std::{
    cell::RefCell,
    sync::atomic::{AtomicUsize, Ordering},
};

use nori_platform_macos::image::{convert_image, has_transparency};

use super::*;

const SIDE: usize = 128;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("nori-compress-{}-{id}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn photo(&self, name: &str, format: ImageFormat) -> PathBuf {
        let bitmap = self.path("photo.bmp");
        fs::write(&bitmap, noisy_bitmap()).unwrap();
        convert_image(&bitmap, &self.path(name), format.type_identifier()).unwrap();
        fs::remove_file(bitmap).unwrap();
        self.path(name)
    }

    fn fixture(&self, fixture: &str) -> PathBuf {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(fixture);
        fs::copy(source, self.path(fixture)).unwrap();
        self.path(fixture)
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

fn noisy_bitmap() -> Vec<u8> {
    let pixels = SIDE * SIDE * 3;
    let mut bytes = b"BM".to_vec();
    for value in [54 + pixels as u32, 0, 54, 40, SIDE as u32, SIDE as u32] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    bytes.extend([0; 24]);
    let mut seed = 1u32;
    bytes.extend((0..pixels).map(|index| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (index / (SIDE * 3)) as u8 + (seed >> 26) as u8
    }));
    bytes
}

fn transparent_bitmap() -> Vec<u8> {
    let opaque = noisy_bitmap();
    let pixels = SIDE * SIDE * 4;
    let mut bytes = b"BM".to_vec();
    for value in [
        122 + pixels as u32,
        0,
        122,
        108,
        SIDE as u32,
        SIDE as u32,
        0x20_0001,
        3,
        pixels as u32,
        0,
        0,
        0,
        0,
        0x00ff_0000,
        0x0000_ff00,
        0x0000_00ff,
        0xff00_0000,
        0x7352_4742,
    ] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([0; 48]);
    for (index, color) in opaque[54..].as_chunks::<3>().0.iter().enumerate() {
        bytes.extend(color);
        bytes.push(if index % SIDE < SIDE / 2 { 0 } else { 255 });
    }
    bytes
}

#[test]
fn plan_names_outputs_without_touching_the_folder() {
    let folder = Folder::new();
    let inputs = [
        folder.photo("a.JPEG", ImageFormat::Jpeg),
        folder.photo("a.png", ImageFormat::Png),
        folder.photo("b.1.heic", ImageFormat::Heic),
    ];
    folder.photo("a compressed.jpg", ImageFormat::Jpeg);
    let before = folder.names();
    let plan = CompressImage.plan(&inputs).unwrap();
    let outputs: Vec<_> = plan.files.iter().map(|file| file.output.clone()).collect();
    assert_eq!(
        outputs,
        [
            folder.path("a compressed.JPEG"),
            folder.path("a compressed 2.jpg"),
            folder.path("b.1 compressed.heic"),
        ]
    );
    let original: u64 = inputs
        .iter()
        .map(|input| fs::metadata(input).unwrap().len())
        .sum();
    let compressed = plan
        .files
        .iter()
        .filter_map(|file| file.estimated_bytes)
        .sum();
    assert_eq!(
        plan.summary,
        format!(
            "3 images, {} → {}",
            size_label(original),
            size_label(compressed)
        )
    );
    assert_eq!(folder.names(), before);
}

#[test]
fn every_format_plans_a_smaller_file() {
    let folder = Folder::new();
    for (name, format) in [
        ("a.jpg", ImageFormat::Jpeg),
        ("a.heic", ImageFormat::Heic),
        ("a.png", ImageFormat::Png),
    ] {
        let input = folder.photo(name, format);
        let original = fs::metadata(&input).unwrap().len();
        let plan = CompressImage.plan(&[input]).unwrap();
        assert!(plan.files[0].estimated_bytes.unwrap() < original, "{name}");
    }
}

#[test]
fn plan_skips_images_that_would_not_shrink() {
    let folder = Folder::new();
    let small = folder.fixture("transparent.png");
    let large = folder.photo("a.jpg", ImageFormat::Jpeg);
    let tool = CompressImage;
    let plan = tool.plan(&[small.clone(), large.clone()]).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].input, large);
    let error = tool.plan(&[small]).unwrap_err();
    assert_eq!(error.to_string(), "Already small");
}

#[test]
fn plan_rejects_missing_and_unsupported_inputs() {
    let folder = Folder::new();
    fs::write(folder.path("notes.txt"), "not an image").unwrap();
    let tool = CompressImage;
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    for name in ["notes.txt", "missing.png"] {
        assert!(matches!(
            tool.plan(&[folder.path(name)]),
            Err(ToolError::Unsupported(_))
        ));
    }
    let error = tool.plan(&[folder.fixture("animated.gif")]).unwrap_err();
    assert_eq!(error.to_string(), "JPEG, HEIC, PNG or AVIF only");
}

#[test]
fn compresses_to_the_planned_size_and_keeps_the_originals() {
    let folder = Folder::new();
    let inputs = [
        folder.photo("a.jpg", ImageFormat::Jpeg),
        folder.photo("b.png", ImageFormat::Png),
    ];
    let originals = inputs.clone().map(|input| fs::read(input).unwrap());
    let tool = CompressImage;
    let plan = tool.plan(&inputs).unwrap();
    let progress = RefCell::new(Vec::new());
    let outcome = tool
        .run(
            &plan,
            &|fraction| progress.borrow_mut().push(fraction),
            &CancelToken::default(),
        )
        .unwrap();
    assert_eq!(*progress.borrow(), [0.5, 1.0]);
    for ((output, file), format) in outcome
        .outputs
        .iter()
        .zip(&plan.files)
        .zip([ImageFormat::Jpeg, ImageFormat::Jpeg])
    {
        let info = image_info(output).unwrap();
        assert_eq!(info.type_identifier, format.type_identifier());
        let written = fs::metadata(output).unwrap().len();
        let estimate = file.estimated_bytes.unwrap();
        assert!(written.abs_diff(estimate) * 20 <= estimate);
    }
    assert_eq!(
        folder.names(),
        ["a compressed.jpg", "a.jpg", "b compressed.jpg", "b.png"]
    );
    assert_eq!(inputs.map(|input| fs::read(input).unwrap()), originals);
}

#[test]
fn cancelling_or_failing_leaves_no_outputs() {
    let folder = Folder::new();
    let inputs = [
        folder.photo("a.jpg", ImageFormat::Jpeg),
        folder.photo("b.jpg", ImageFormat::Jpeg),
    ];
    let tool = CompressImage;
    let plan = tool.plan(&inputs).unwrap();

    let cancel = CancelToken::default();
    let cancelled = tool.run(&plan, &|_| cancel.cancel(), &cancel);
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
    assert_eq!(folder.names(), ["a.jpg", "b.jpg"]);

    fs::remove_file(&inputs[1]).unwrap();
    let failed = tool.run(&plan, &|_| {}, &CancelToken::default());
    assert!(matches!(failed, Err(ToolError::Unsupported(_))));
    assert_eq!(folder.names(), ["a.jpg"]);
}

#[test]
fn transparent_png_stays_a_transparent_png() {
    let folder = Folder::new();
    let bitmap = folder.path("photo.bmp");
    let input = folder.path("a.png");
    fs::write(&bitmap, transparent_bitmap()).unwrap();
    convert_image(&bitmap, &input, "public.png").unwrap();
    fs::remove_file(bitmap).unwrap();
    assert!(has_transparency(&input).unwrap());

    let tool = CompressImage;
    let plan = tool.plan(std::slice::from_ref(&input)).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let output = folder.path("a compressed.png");
    assert_eq!(outcome.outputs, std::slice::from_ref(&output));
    assert_eq!(image_info(&output).unwrap().type_identifier, "public.png");
    assert!(has_transparency(&output).unwrap());
    assert!(fs::metadata(output).unwrap().len() < fs::metadata(input).unwrap().len());
    assert_eq!(folder.names(), ["a compressed.png", "a.png"]);
}

#[test]
fn avif_images_are_compressed_as_avif() {
    if !ImageFormat::Avif.is_writable() {
        return;
    }
    let folder = Folder::new();
    let input = folder.photo("a.avif", ImageFormat::Avif);
    let tool = CompressImage;
    let plan = tool.plan(std::slice::from_ref(&input)).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let output = folder.path("a compressed.avif");
    assert_eq!(outcome.outputs, std::slice::from_ref(&output));
    assert_eq!(image_info(&output).unwrap().type_identifier, "public.avif");
    assert!(fs::metadata(output).unwrap().len() < fs::metadata(input).unwrap().len());
}
