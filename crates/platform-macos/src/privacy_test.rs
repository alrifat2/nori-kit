use std::{fs, path::PathBuf};

use objc2_image_io::{
    kCGImagePropertyExifDictionary, kCGImagePropertyExifUserComment, kCGImagePropertyGPSDictionary,
    kCGImagePropertyGPSLatitude, kCGImagePropertyGPSLatitudeRef, kCGImagePropertyOrientation,
    kCGImagePropertyTIFFDictionary, kCGImagePropertyTIFFMake, kCGImagePropertyTIFFModel,
};

use super::*;
use crate::image::{Preview, everything, shown_size};

const JPEG: &str = "public.jpeg";
const PNG: &str = "public.png";
const PRIVATE_LINES: [usize; 7] = [1, 2, 3, 4, 5, 6, 7];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn output(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("nori-privacy-{}-{name}", std::process::id()))
}

fn pixels(path: &Path) -> (PixelSize, Vec<u8>) {
    let size = shown_size(path).unwrap();
    let preview = Preview::load(path, 1000).unwrap();
    let bytes = preview.draw(everything(size).placement(), size).unwrap();
    (size, bytes)
}

fn read_text(path: &Path) -> String {
    let image = CleanImage::open(path).unwrap().image;
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &NSDictionary::new(),
        )
    };
    let text = VNRecognizeTextRequest::new();
    let request: &VNRequest = &text;
    handler
        .performRequests_error(&NSArray::from_slice(&[request]))
        .unwrap();
    text.results()
        .iter()
        .flatten()
        .filter_map(|line| Some(line.topCandidates(1).firstObject()?.string().to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn unchanged(before: &[u8], after: &[u8]) -> bool {
    before.iter().zip(after).all(|(a, b)| a.abs_diff(*b) <= 2)
}

#[test]
fn covers_private_details_and_nothing_else() {
    let input = fixture("private-details.png");
    let image = CleanImage::open(&input).unwrap();
    let areas = image.private_areas().unwrap();
    let boxes: Vec<_> = areas
        .iter()
        .map(|area| match area {
            PrivateArea::Details(rect) => *rect,
            PrivateArea::Face(oval) => panic!("{oval:?}"),
        })
        .collect();
    let (size, before) = pixels(&input);
    for line in PRIVATE_LINES {
        let on_line = |rect: &PixelRect| (rect.y + rect.height / 2) as usize / 38 == line;
        assert!(boxes.iter().any(on_line), "{line}");
    }
    assert!(boxes.iter().any(|rect| rect.height > 100), "the code");

    let output = output("covered.png");
    image.save(&output, PNG, &areas).unwrap();
    let (_, after) = pixels(&output);
    let text = read_text(&output);
    fs::remove_file(&output).unwrap();
    for secret in [
        "example.com",
        "0199",
        "1111",
        "tulip",
        "192.0",
        "4821",
        "Infinite",
    ] {
        assert!(!text.contains(secret), "left {secret}: {text}");
    }
    for ordinary in ["Weekly planning notes", "Version 2.14"] {
        assert!(text.contains(ordinary), "hid {ordinary}: {text}");
    }
    for y in 0..size.height {
        for x in 0..size.width {
            let start = ((y * size.width + x) * 4) as usize;
            let pixel = &after[start..start + 4];
            let inside = boxes.iter().any(|rect| {
                (rect.x..rect.x + rect.width).contains(&x)
                    && (rect.y..rect.y + rect.height).contains(&y)
            });
            if inside {
                assert_eq!(pixel, [0, 0, 0, 255], "{x} {y}");
            } else {
                assert!(unchanged(&before[start..start + 4], pixel), "{x} {y}");
            }
        }
    }
}

#[test]
fn faces_are_blurred_in_a_leaning_oval() {
    let (striped, output) = (output("stripes.png"), output("oval.png"));
    let size = PixelSize {
        width: 200,
        height: 200,
    };
    let mut bytes: Vec<u8> = (0..200 * 200)
        .flat_map(|index| [if index % 200 / 2 % 2 == 0 { 0 } else { 255 }; 4])
        .collect();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    let context = screen_context(&mut bytes, 200, 200).unwrap();
    let image = CGBitmapContextCreateImage(Some(&context)).unwrap();
    let image = CleanImage {
        image,
        size,
        known: Vec::new(),
    };
    image.save(&striped, PNG, &[]).unwrap();
    let oval = Oval {
        center: (100.0, 100.0),
        radii: (40.0, 80.0),
        tilt: std::f64::consts::FRAC_PI_4,
    };
    image
        .save(&output, PNG, &[PrivateArea::Face(oval)])
        .unwrap();
    let ((_, before), (_, after)) = (pixels(&striped), pixels(&output));
    fs::remove_file(striped).unwrap();
    fs::remove_file(output).unwrap();
    let row = |bytes: &[u8], x: usize, y: usize| {
        let start = (y * 200 + x) * 4;
        bytes[start..start + 32].to_vec()
    };
    for (x, y) in [(96, 100), (60, 60), (132, 140)] {
        let blurred = row(&after, x, y);
        let shades = blurred.as_chunks::<4>().0.iter().map(|pixel| pixel[0]);
        assert!(
            shades.clone().max().unwrap() - shades.min().unwrap() < 40,
            "{x} {y}"
        );
    }
    for (x, y) in [(136, 60), (56, 140), (2, 2)] {
        assert!(
            unchanged(&row(&before, x, y), &row(&after, x, y)),
            "{x} {y}"
        );
    }
}

#[test]
fn text_reading_can_be_prepared() {
    prepare_text_reading().unwrap();
}

#[test]
fn ordinary_pictures_have_nothing_private() {
    for name in ["ball.png", "transparent.png"] {
        let image = CleanImage::open(&fixture(name)).unwrap();
        assert!(image.private_areas().unwrap().is_empty(), "{name}");
    }
    assert!(CleanImage::open(&fixture("missing.png")).is_err());
}

#[test]
fn saved_copies_carry_no_location_or_hardware_details() {
    let (tagged, clean) = (output("tagged.jpg"), output("clean.jpg"));
    let image = CleanImage::open(&fixture("ball.png")).unwrap().image;
    let secret = CFString::from_static_str("NORISECRET");
    let turned = CFNumber::new_i32(6);
    let north = CFString::from_static_str("N");
    let latitude = CFNumber::new_f64(1.5);
    let (tiff, exif, gps, properties) = unsafe {
        let tiff = CFDictionary::<CFString, CFType>::from_slices(
            &[kCGImagePropertyTIFFMake, kCGImagePropertyTIFFModel],
            &[secret.as_ref(), secret.as_ref()],
        );
        let exif = CFDictionary::<CFString, CFType>::from_slices(
            &[kCGImagePropertyExifUserComment],
            &[secret.as_ref()],
        );
        let gps = CFDictionary::<CFString, CFType>::from_slices(
            &[kCGImagePropertyGPSLatitude, kCGImagePropertyGPSLatitudeRef],
            &[latitude.as_ref(), north.as_ref()],
        );
        let properties = CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImagePropertyTIFFDictionary,
                kCGImagePropertyExifDictionary,
                kCGImagePropertyGPSDictionary,
                kCGImagePropertyOrientation,
            ],
            &[tiff.as_ref(), exif.as_ref(), gps.as_ref(), turned.as_ref()],
        );
        (tiff, exif, gps, properties)
    };
    let url = CFURL::from_file_path(&tagged).unwrap();
    let kind = CFString::from_static_str(JPEG);
    let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
    encode_pixels(&image, destination, properties.as_opaque()).unwrap();
    drop((tiff, exif, gps));

    let holds_secret = |path: &Path| {
        let bytes = fs::read(path).unwrap();
        bytes.windows(10).any(|part| part == b"NORISECRET")
    };
    let has_location = |path: &Path| {
        let source = open_image(path).unwrap();
        let properties = unsafe { source.properties_at_index(0, None) }.unwrap();
        let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
        properties.contains_key(unsafe { kCGImagePropertyGPSDictionary })
    };
    assert!(holds_secret(&tagged));
    assert!(has_location(&tagged));
    let opened = CleanImage::open(&tagged).unwrap();
    opened.save(&clean, JPEG, &[]).unwrap();
    let results = (holds_secret(&clean), has_location(&clean));
    let sizes = (shown_size(&tagged).unwrap(), shown_size(&clean).unwrap());
    fs::remove_file(tagged).unwrap();
    fs::remove_file(clean).unwrap();
    assert_eq!(results, (false, false));
    assert_eq!(sizes.0, sizes.1);
}

#[test]
fn highlighted_text_gets_a_bar_and_other_things_a_blur() {
    let image = CleanImage::open(&fixture("private-details.png")).unwrap();
    let rect = |x, y, width, height| PixelRect {
        x,
        y,
        width,
        height,
    };
    let bar = |marked| match image.hide_marked(marked).unwrap()[..] {
        [PrivateArea::Details(bar)] => bar,
        ref areas => panic!("{areas:?}"),
    };
    let line = bar(rect(2, 0, 500, 37));
    assert!((10..26).contains(&line.x), "{line:?}");
    assert!((190..230).contains(&line.width), "{line:?}");
    assert!((16..38).contains(&line.height), "{line:?}");
    let thin = bar(rect(60, 14, 160, 8));
    assert!(thin.height.abs_diff(line.height) <= 2, "{thin:?}");
    let word = bar(rect(30, 10, 40, 14));
    assert!((10..=24).contains(&word.x), "{word:?}");
    assert!((87..=100).contains(&(word.x + word.width)), "{word:?}");

    let image = CleanImage::open(&fixture("ball.png")).unwrap();
    let marked = PixelRect {
        x: image.size.width / 4,
        y: image.size.height / 4,
        width: image.size.width / 2,
        height: image.size.width / 2,
    };
    let hidden = image.hide_marked(marked).unwrap();
    assert_eq!(hidden, [PrivateArea::Face(Oval::inside(marked))]);
}

#[test]
fn the_preview_shows_the_marks_where_the_copy_has_them() {
    let image = CleanImage::open(&fixture("private-details.png")).unwrap();
    let half = PixelSize {
        width: image.size.width / 2,
        height: image.size.height / 2,
    };
    let bar = PixelRect {
        x: 20,
        y: 40,
        width: 100,
        height: 60,
    };
    let plain = image.preview(&[], half).unwrap();
    let covered = image.preview(&[PrivateArea::Details(bar)], half).unwrap();
    for (index, pixel) in covered.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (index as u32 % half.width, index as u32 / half.width);
        if (11..59).contains(&x) && (21..49).contains(&y) {
            assert_eq!(pixel, &[0, 0, 0, 255], "{x} {y}");
        } else if !(9..61).contains(&x) || !(19..51).contains(&y) {
            assert_eq!(pixel, &plain.as_chunks::<4>().0[index], "{x} {y}");
        }
    }
}

#[test]
fn words_are_counted_the_way_macos_counts_them() {
    let found = word_ranges("a  \u{1f600}b c");
    let ranges: Vec<_> = found
        .iter()
        .map(|range| (range.location, range.length))
        .collect();
    assert_eq!(ranges, [(0, 1), (3, 3), (7, 1)]);
}
