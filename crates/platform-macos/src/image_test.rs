use std::{fs, path::PathBuf};

use objc2_core_foundation::CFString;
use objc2_image_io::{
    kCGImagePropertyGPSDictionary, kCGImagePropertyGPSLatitude, kCGImagePropertyOrientation,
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
