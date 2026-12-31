use std::{fs, path::PathBuf};

use objc2_core_foundation::CFString;
use objc2_image_io::{
    kCGImagePropertyGPSDictionary, kCGImagePropertyGPSLatitude, kCGImagePropertyTIFFDictionary,
    kCGImagePropertyTIFFOrientation,
};

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn output(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nori-image-{}-{name}", std::process::id()))
}

fn number(dictionary: &CFDictionary<CFString, CFType>, key: &CFString) -> f64 {
    let value = dictionary.get(key).unwrap();
    value.downcast_ref::<CFNumber>().unwrap().as_f64().unwrap()
}

#[test]
fn reads_type_and_frame_count() {
    let gif = image_info(&fixture("animated.gif")).unwrap();
    assert_eq!(gif.type_identifier, "com.compuserve.gif");
    assert_eq!(gif.frames, 2);
    assert_eq!(
        image_info(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")),
        None
    );
}

#[test]
fn knows_which_formats_can_be_written() {
    assert!(can_write("public.jpeg"));
    assert!(!can_write("org.webmproject.webp"));
}

#[test]
fn keeps_location_and_orientation() {
    for extension in ["heic", "avif"] {
        let kind = format!("public.{extension}");
        if can_write(&kind) {
            keeps_location_and_orientation_in(&kind, extension);
        }
    }
}

fn shown_colors(path: &Path) -> Vec<[bool; 3]> {
    let (size, bytes) = whole(path);
    [(1, 1), (3, 1), (1, 3), (3, 3)]
        .map(|(x, y)| color_at(size, &bytes, size.width * x / 4, size.height * y / 4))
        .to_vec()
}

#[test]
fn avif_copies_of_turned_photos_look_the_same() {
    if !can_write(AVIF_TYPE) {
        return;
    }
    let (plain, turned, saved) = (
        output("avif.bmp"),
        output("avif-turned.png"),
        output("avif-saved.avif"),
    );
    fs::write(&plain, bitmap(80, 48)).unwrap();
    for orientation in 1..=8 {
        oriented_copy(&plain, &turned, orientation);
        convert_image(&turned, &saved, AVIF_TYPE).unwrap();
        assert_eq!(shown_size(&saved).unwrap(), shown_size(&turned).unwrap());
        assert_eq!(shown_colors(&saved), shown_colors(&turned), "{orientation}");
    }
    for path in [plain, turned, saved] {
        fs::remove_file(path).unwrap();
    }
}

fn keeps_location_and_orientation_in(kind: &str, extension: &str) {
    let output = output(&format!("geotagged.{extension}"));
    convert_image(&fixture("geotagged.jpg"), &output, kind).unwrap();
    let source = open(&output).unwrap();
    let properties = unsafe { source.properties_at_index(0, None) }.unwrap();
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let gps = properties
        .get(unsafe { kCGImagePropertyGPSDictionary })
        .unwrap();
    let gps = gps.downcast_ref::<CFDictionary>().unwrap();
    let gps = unsafe { gps.cast_unchecked::<CFString, CFType>() };
    let latitude = number(gps, unsafe { kCGImagePropertyGPSLatitude });
    let orientation = number(properties, unsafe { kCGImagePropertyOrientation });
    fs::remove_file(output).unwrap();
    assert!((latitude - 1.5).abs() < 0.001);
    let expected = if kind == AVIF_TYPE { 1.0 } else { 6.0 };
    assert_eq!(orientation, expected);
}

#[test]
fn transparent_areas_become_white_in_jpeg() {
    let (jpeg, bitmap) = (output("white.jpg"), output("white.bmp"));
    convert_image(&fixture("transparent.png"), &jpeg, "public.jpeg").unwrap();
    convert_image(&jpeg, &bitmap, "com.microsoft.bmp").unwrap();
    let bytes = fs::read(&bitmap).unwrap();
    fs::remove_file(jpeg).unwrap();
    fs::remove_file(bitmap).unwrap();
    let pixels = u32::from_le_bytes(bytes[10..14].try_into().unwrap()) as usize;
    assert!(
        bytes[pixels..pixels + 3]
            .iter()
            .all(|&channel| channel > 250)
    );
}

const QUADRANTS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];

fn bitmap(width: u32, height: u32) -> Vec<u8> {
    let stride = (width * 3).next_multiple_of(4);
    let mut bytes = b"BM".to_vec();
    for value in [54 + stride * height, 0, 54, 40, width, height] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend([1, 0, 24, 0]);
    bytes.extend([0; 24]);
    for y in (0..height).rev() {
        for x in 0..width {
            let quadrant = usize::from(x >= width / 2) + 2 * usize::from(y >= height / 2);
            bytes.extend(QUADRANTS[quadrant]);
        }
        bytes.extend(std::iter::repeat_n(0, (stride - width * 3) as usize));
    }
    bytes
}

fn oriented_copy(input: &Path, output: &Path, orientation: i32) {
    let source = open(input).unwrap();
    let value = CFNumber::new_i32(orientation);
    let options = CFDictionary::<CFString, CFType>::from_slices(
        &[unsafe { kCGImagePropertyOrientation }],
        &[value.as_ref()],
    );
    let image = unsafe { source.image_at_index(0, None) }.unwrap();
    let url = CFURL::from_file_path(output).unwrap();
    let kind = CFString::from_static_str(PNG_TYPE);
    let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
    encode_pixels(&image, destination, options.as_opaque()).unwrap();
}

fn whole(path: &Path) -> (PixelSize, Vec<u8>) {
    let size = shown_size(path).unwrap();
    let area = PixelRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    };
    let placement = CropEdit::plain(area, size).placement();
    let preview = Preview::load(path, 1000).unwrap();
    (size, preview.draw(placement, size).unwrap())
}

fn color_at(size: PixelSize, bytes: &[u8], x: u32, y: u32) -> [bool; 3] {
    let start = ((y * size.width + x) * 4) as usize;
    [0, 1, 2].map(|channel| bytes[start + channel] > 127)
}

fn middle_color(path: &Path) -> [bool; 3] {
    let (size, bytes) = whole(path);
    color_at(size, &bytes, size.width / 2, size.height / 2)
}

fn stored_colors() -> [[bool; 3]; 4] {
    QUADRANTS.map(|color| color.map(|channel| channel > 127))
}

#[test]
fn crops_what_is_shown_in_every_orientation() {
    let (plain, turned, cropped) = (
        output("crop.bmp"),
        output("crop-turned.png"),
        output("crop-done.png"),
    );
    fs::write(&plain, bitmap(40, 24)).unwrap();
    for orientation in 1..=8 {
        oriented_copy(&plain, &turned, orientation);
        let shown = shown_size(&turned).unwrap();
        let expected = if orientation > 4 { (24, 40) } else { (40, 24) };
        assert_eq!((shown.width, shown.height), expected);

        let whole = PixelRect {
            x: 0,
            y: 0,
            width: shown.width,
            height: shown.height,
        };
        let mut colors = Vec::new();
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let area = PixelRect {
                x: x * whole.width / 2,
                y: y * whole.height / 2,
                width: whole.width / 2,
                height: whole.height / 2,
            };
            let edit = CropEdit::plain(area, shown);
            crop_image(&turned, &cropped, PNG_TYPE, &edit).unwrap();
            let size = shown_size(&cropped).unwrap();
            assert_eq!((size.width, size.height), (area.width, area.height));
            colors.push(middle_color(&cropped));
        }
        let stored = stored_colors();
        let order = match orientation {
            1 => [0, 1, 2, 3],
            2 => [1, 0, 3, 2],
            3 => [3, 2, 1, 0],
            4 => [2, 3, 0, 1],
            5 => [0, 2, 1, 3],
            6 => [2, 0, 3, 1],
            7 => [3, 1, 2, 0],
            _ => [1, 3, 0, 2],
        };
        assert_eq!(
            colors,
            order.map(|index: usize| stored[index]),
            "{orientation}"
        );
    }
    for path in [plain, turned, cropped] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn cropping_keeps_location() {
    let output = output("cropped.jpg");
    let area = PixelRect {
        x: 1,
        y: 2,
        width: 5,
        height: 9,
    };
    let input = fixture("geotagged.jpg");
    let edit = CropEdit::plain(area, shown_size(&input).unwrap());
    crop_image(&input, &output, "public.jpeg", &edit).unwrap();
    let source = open(&output).unwrap();
    let properties = unsafe { source.properties_at_index(0, None) }.unwrap();
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let size = shown_size(&output).unwrap();
    fs::remove_file(output).unwrap();
    assert!(properties.contains_key(unsafe { kCGImagePropertyGPSDictionary }));
    assert_eq!((size.width, size.height), (5, 9));
}

#[test]
fn turning_is_exact_in_every_orientation() {
    let (plain, turned, done) = (
        output("turn.bmp"),
        output("turn-input.png"),
        output("turn-done.png"),
    );
    fs::write(&plain, bitmap(40, 24)).unwrap();
    for orientation in 1..=8 {
        oriented_copy(&plain, &turned, orientation);
        let (shown, before) = whole(&turned);
        let edit = CropEdit {
            degrees: -90.0,
            center: (shown.height as f32 / 2.0, shown.width as f32 / 2.0),
            size: PixelSize {
                width: shown.height,
                height: shown.width,
            },
        };
        crop_image(&turned, &done, PNG_TYPE, &edit).unwrap();
        let (size, after) = whole(&done);
        assert_eq!(size, edit.size);
        for y in 0..size.height {
            for x in 0..size.width {
                assert_eq!(
                    color_at(size, &after, x, y),
                    color_at(shown, &before, shown.width - 1 - y, x),
                    "{orientation}: {x} {y}"
                );
            }
        }
    }
    for path in [plain, turned, done] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn the_preview_matches_the_saved_straightening() {
    let (input, saved) = (output("tilt.bmp"), output("tilt.png"));
    fs::write(&input, bitmap(200, 120)).unwrap();
    let edit = CropEdit {
        degrees: 20.0,
        center: (52.0, 27.0),
        size: PixelSize {
            width: 90,
            height: 60,
        },
    };
    assert!(edit.fits(shown_size(&input).unwrap()));
    crop_image(&input, &saved, PNG_TYPE, &edit).unwrap();
    let (size, after) = whole(&saved);
    let preview = Preview::load(&input, 1000).unwrap();
    let drawn = preview.draw(edit.placement(), edit.size).unwrap();
    assert_eq!(size, edit.size);
    let differing = after
        .iter()
        .zip(&drawn)
        .filter(|(a, b)| a.abs_diff(**b) > 60)
        .count();
    assert!(differing * 50 < after.len(), "{differing}");
    assert!(after.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));

    let (across, down) = 20f32.to_radians().sin_cos();
    let below = (52.0 - across * 20.0, 27.0 + down * 20.0);
    let color = |x: f32| color_at(size, &after, (below.0 + x) as u32, below.1 as u32);
    let stored = stored_colors();
    assert_eq!((color(-8.0), color(8.0)), (stored[2], stored[3]));
    for path in [input, saved] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn rotated_photos_lose_their_old_orientation_and_keep_location() {
    let output = output("rotated.jpg");
    let edit = CropEdit {
        degrees: -90.0,
        center: (8.0, 4.0),
        size: PixelSize {
            width: 16,
            height: 8,
        },
    };
    crop_image(&fixture("geotagged.jpg"), &output, "public.jpeg", &edit).unwrap();
    let source = open(&output).unwrap();
    let properties = unsafe { source.properties_at_index(0, None) }.unwrap();
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let layout = stored_layout(&source).unwrap();
    let tiff = properties.get(unsafe { kCGImagePropertyTIFFDictionary });
    let nested = tiff.and_then(|tiff| {
        let tiff = tiff.downcast_ref::<CFDictionary>()?;
        let tiff = unsafe { tiff.cast_unchecked::<CFString, CFType>() };
        tiff.contains_key(unsafe { kCGImagePropertyTIFFOrientation })
            .then(|| number(tiff, unsafe { kCGImagePropertyTIFFOrientation }))
    });
    fs::remove_file(output).unwrap();
    assert_eq!((layout.orientation, layout.size), (1, edit.size));
    assert!(nested.is_none_or(|orientation| orientation == 1.0));
    assert!(properties.contains_key(unsafe { kCGImagePropertyGPSDictionary }));
}

#[test]
fn stored_images_shrink_and_keep_their_channels() {
    let size = PixelSize {
        width: 600,
        height: 300,
    };
    for channels in [1, 3] {
        let bytes: Vec<_> = (0..600 * 300 * channels)
            .map(|index| (index / channels % 600 / 3) as u8)
            .collect();
        let samples = StoredImage::Samples {
            bytes: &bytes,
            size,
            channels,
        };
        let shrunk = shrink_stored_image(&samples, 200, 0.75).unwrap();
        assert_eq!((shrunk.size.width, shrunk.size.height), (200, 100));
        assert_eq!(shrunk.channels, channels);
        let again = shrink_stored_image(&StoredImage::Jpeg(&shrunk.jpeg), 400, 0.75).unwrap();
        assert_eq!(again.size, shrunk.size);
        assert_eq!(again.channels, channels);
    }
    let short = StoredImage::Samples {
        bytes: &[0; 10],
        size,
        channels: 3,
    };
    assert!(shrink_stored_image(&short, 200, 0.75).is_err());
}

#[test]
fn turned_photos_are_not_upright() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    assert!(is_upright(&fixtures.join("ball.png")).unwrap());
    assert!(!is_upright(&fixtures.join("ball-turned.jpg")).unwrap());
}
