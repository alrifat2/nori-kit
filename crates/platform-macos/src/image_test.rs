use std::{fs, path::PathBuf};

use objc2_core_foundation::CFString;
use objc2_image_io::{kCGImagePropertyGPSDictionary, kCGImagePropertyGPSLatitude};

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
fn keeps_location_and_orientation() {
    let output = output("geotagged.heic");
    convert_image(&fixture("geotagged.jpg"), &output, "public.heic").unwrap();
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
    assert_eq!(orientation, 6.0);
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

fn middle_color(png: &[u8], name: &str) -> [bool; 3] {
    let (image, plain) = (
        output(&format!("{name}.png")),
        output(&format!("{name}.bmp")),
    );
    fs::write(&image, png).unwrap();
    convert_image(&image, &plain, "com.microsoft.bmp").unwrap();
    let bytes = fs::read(&plain).unwrap();
    fs::remove_file(image).unwrap();
    fs::remove_file(plain).unwrap();
    let field = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let depth = u16::from_le_bytes(bytes[28..30].try_into().unwrap()) as usize / 8;
    let (start, width, height) = (field(10) as usize, field(18) as usize, field(22));
    let stride = (width * depth).next_multiple_of(4);
    let middle = start + stride * (height.unsigned_abs() as usize / 2) + depth * (width / 2);
    [0, 1, 2].map(|channel| bytes[middle + channel] > 127)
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
            crop_image(&turned, &cropped, PNG_TYPE, area).unwrap();
            let size = shown_size(&cropped).unwrap();
            assert_eq!((size.width, size.height), (area.width, area.height));
            let name = format!("crop-{orientation}-{x}{y}");
            colors.push(middle_color(&preview_png(&cropped, 100).unwrap(), &name));
        }
        let stored = QUADRANTS.map(|color| color.map(|channel| channel > 127));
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
    crop_image(&fixture("geotagged.jpg"), &output, "public.jpeg", area).unwrap();
    let source = open(&output).unwrap();
    let properties = unsafe { source.properties_at_index(0, None) }.unwrap();
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let size = shown_size(&output).unwrap();
    fs::remove_file(output).unwrap();
    assert!(properties.contains_key(unsafe { kCGImagePropertyGPSDictionary }));
    assert_eq!((size.width, size.height), (5, 9));
}
