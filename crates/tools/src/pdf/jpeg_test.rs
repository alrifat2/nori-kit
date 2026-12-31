use super::*;

fn segment(kind: u8, content: &[u8]) -> Vec<u8> {
    let length = (content.len() as u16 + 2).to_be_bytes();
    [&[MARKER, kind], &length[..], content].concat()
}

#[test]
fn only_details_are_removed() {
    let scan = [
        &segment(START_OF_SCAN, b"scan")[..],
        b"pixels\xff\xe1",
        &[MARKER, 0xd9],
    ]
    .concat();
    let kept = [
        segment(0xe0, b"JFIF"),
        segment(0xe2, b"ICC"),
        segment(0xdb, b"table"),
    ]
    .concat();
    let details = [
        segment(0xe1, b"Exif GPS"),
        segment(0xfe, b"by Sam"),
        segment(0xed, b"IPTC"),
    ];
    let photo = [&[MARKER, 0xd8], &kept[..], &details.concat(), &scan].concat();
    let expected = [&[MARKER, 0xd8], &kept[..], &scan].concat();
    assert_eq!(without_details(&photo).unwrap(), expected);
    assert_eq!(without_details(&expected).unwrap(), expected);
}

#[test]
fn damaged_files_are_left_alone() {
    let photo = [&[MARKER, 0xd8], &segment(0xe1, b"Exif")[..]].concat();
    for end in 0..photo.len() {
        assert!(without_details(&photo[..end]).is_none());
    }
    assert!(without_details(b"\x89PNG").is_none());
}
