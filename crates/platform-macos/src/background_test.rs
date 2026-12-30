use std::{fs, path::PathBuf};

use super::*;
use crate::image::{Preview, everything, shown_size};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn keeps_the_subject_and_clears_the_rest() {
    for (name, sides, subject, empty) in [
        ("ball.png", (320, 200), (100, 80), (280, 100)),
        ("ball-turned.jpg", (200, 320), (120, 100), (100, 280)),
    ] {
        let output =
            std::env::temp_dir().join(format!("nori-cutout-{}-{name}.png", std::process::id()));
        let cutout = Cutout::find(&fixture(name)).unwrap().unwrap();
        cutout.save_png(&output).unwrap();
        let size = shown_size(&output).unwrap();
        let preview = Preview::load(&output, 1000).unwrap();
        let bytes = preview.draw(everything(size).placement(), size).unwrap();
        fs::remove_file(output).unwrap();
        assert_eq!((size.width, size.height), sides);
        let pixel = |(x, y): (u32, u32)| {
            let start = ((y * size.width + x) * 4) as usize;
            [0, 1, 2, 3].map(|channel| bytes[start + channel])
        };
        let [blue, _, red, alpha] = pixel(subject);
        assert!(red > 150 && blue < 100 && alpha == 255, "{name}");
        assert_eq!(pixel(empty)[3], 0, "{name}");
    }
}

#[test]
fn images_without_a_subject_have_no_cutout() {
    assert!(Cutout::find(&fixture("transparent.png")).unwrap().is_none());
    assert!(Cutout::find(&fixture("missing.png")).is_err());
}
