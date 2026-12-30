use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn common_formats_keep_transparency() {
    let format = |name| common_format(&fixture(name)).unwrap();
    assert_eq!(format("transparent.png"), ImageFormat::Png);
    assert_eq!(format("geotagged.jpg"), ImageFormat::Jpeg);
    assert!(common_format(&fixture("missing.avif")).is_err());
}

#[test]
fn extensions_only_change_with_the_format() {
    let extension = |saved| saved_extension(Path::new("a.AVIF"), ImageFormat::Avif, saved);
    assert_eq!(extension(ImageFormat::Avif), "AVIF");
    assert_eq!(extension(ImageFormat::Jpeg), "jpg");
    assert_eq!(extension(ImageFormat::Png), "png");
}
