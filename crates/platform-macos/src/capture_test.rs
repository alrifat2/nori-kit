use std::{env, process};

use super::*;
use crate::image::{gray_image, image_info, shown_size};

#[test]
fn shots_are_saved_as_png() {
    let output = env::temp_dir().join(format!("nori-shot-{}.png", process::id()));
    let shot = Shot {
        image: gray_image(&mut [0, 80, 160, 240, 255, 0], 3, 2).unwrap(),
        scale: 2.0,
    };
    shot.save_png(&output).unwrap();
    let (info, size) = (image_info(&output), shown_size(&output));
    fs::remove_file(&output).unwrap();
    assert_eq!(info.unwrap().type_identifier, PNG_TYPE);
    assert_eq!((size.as_ref().unwrap().width, size.unwrap().height), (3, 2));
}

#[test]
fn captures_go_to_a_folder_that_exists() {
    assert!(captures_folder().unwrap().is_dir());
}

#[test]
fn an_unknown_display_has_no_windows() {
    assert!(windows_on(u32::MAX - 1).is_empty());
}
