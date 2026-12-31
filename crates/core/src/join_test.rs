use super::*;

fn size(width: u32, height: u32) -> PixelSize {
    PixelSize { width, height }
}

fn corners(places: &[PixelRect]) -> Vec<(u32, u32, u32, u32)> {
    places
        .iter()
        .map(|place| (place.x, place.y, place.width, place.height))
        .collect()
}

#[test]
fn side_by_side_images_share_the_tallest_height() {
    let (whole, places) = JoinDirection::SideBySide.place(&[size(100, 50), size(300, 200)]);
    assert_eq!(whole, size(700, 200));
    assert_eq!(corners(&places), [(0, 0, 400, 200), (400, 0, 300, 200)]);
}

#[test]
fn stacked_images_share_the_widest_width() {
    let (whole, places) = JoinDirection::Stacked.place(&[size(100, 50), size(300, 200)]);
    assert_eq!(whole, size(300, 350));
    assert_eq!(corners(&places), [(0, 0, 300, 150), (0, 150, 300, 200)]);
}

#[test]
fn very_long_results_are_scaled_down_without_gaps() {
    let sizes = vec![size(3000, 4000); 40];
    let (whole, places) = JoinDirection::Stacked.place(&sizes);
    assert!(whole.height.abs_diff(16_000) <= 40);
    assert_eq!(whole.width, 300);
    for pair in places.windows(2) {
        assert_eq!(pair[0].y + pair[0].height, pair[1].y);
    }
}
