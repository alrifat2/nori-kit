use super::*;
use crate::test_folder::TestFolder;

#[test]
fn common_encodings_are_read_and_binary_files_are_refused() {
    let folder = TestFolder::with(&[]);
    let path = folder.path("a.txt");
    for (bytes, text) in [
        (&b"caf\xc3\xa9"[..], "café"),
        (b"\xef\xbb\xbfcaf\xc3\xa9", "café"),
        (b"caf\xe9 \x80", "café €"),
        (b"\xff\xfec\0a\0f\0\xe9\0", "café"),
        (b"", ""),
    ] {
        fs::write(&path, bytes).unwrap();
        assert_eq!(read_text(&path).unwrap(), text, "{bytes:?}");
    }
    fs::write(&path, b"\x89PNG\0\0").unwrap();
    assert!(read_text(&path).is_err());
    assert!(matches!(
        read_text(&folder.path("missing.txt")),
        Err(ToolError::Io { .. })
    ));
}
