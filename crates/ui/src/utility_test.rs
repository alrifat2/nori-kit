use std::{env, process};

use super::*;

#[test]
fn screenshots_say_where_they_went_and_can_be_shown() {
    let path = PathBuf::from("/Users/me/Desktop/Shot.png");
    let copied = screenshot_notice(path.clone(), true);
    assert_eq!(copied.message, "Screenshot copied");
    assert_eq!(copied.detail.as_deref(), Some("Saved to Desktop"));
    assert_eq!(copied.action, Some(NoticeAction::ShowFile(path.clone())));

    let saved = screenshot_notice(path.clone(), false);
    assert_eq!(saved.message, "Screenshot saved");
    assert_eq!(saved.detail.as_deref(), Some("Couldn't copy it"));
    assert_eq!(saved.action, Some(NoticeAction::ShowFile(path)));
}

#[test]
fn thumbnails_fill_their_tile_from_the_middle_of_any_shape() {
    for (width, height) in [(900, 60), (60, 900), (20, 10)] {
        let path = env::temp_dir().join(format!("nori-thumb-{}-{width}.png", process::id()));
        image::RgbaImage::from_fn(width, height, |x, y| {
            let is_middle =
                x.abs_diff(width / 2) <= width / 4 && y.abs_diff(height / 2) <= height / 4;
            image::Rgba(if is_middle {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            })
        })
        .save(&path)
        .unwrap();
        let thumbnail = thumbnail(&path);
        fs::remove_file(&path).unwrap();
        let thumbnail = thumbnail.unwrap();
        let size = thumbnail.size(0);
        assert_eq!((size.width.0, size.height.0), (128, 88));
        let bytes = thumbnail.as_bytes(0).unwrap();
        assert!(bytes.chunks(4).all(|pixel| pixel[3] == 255));
        let middle = &bytes[(44 * 128 + 64) * 4..][..3];
        assert!(middle[2] > 200 && middle[0] < 60, "{middle:?}");
    }
}
