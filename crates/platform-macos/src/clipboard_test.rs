use std::path::PathBuf;

use objc2::msg_send;

use super::*;

struct Board(Retained<NSPasteboard>);

impl Board {
    fn new() -> Self {
        Self(NSPasteboard::pasteboardWithUniqueName())
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        let _: () = unsafe { msg_send![&self.0, releaseGlobally] };
    }
}

#[test]
fn every_kind_of_copy_survives_the_pasteboard() {
    let board = Board::new();
    for clip in [
        Clip::Text("Héllo\nworld".into()),
        Clip::Files([PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/b.png")].into()),
        Clip::Picture {
            format: PictureFormat::Png,
            bytes: [1, 2, 3].into(),
        },
        Clip::Picture {
            format: PictureFormat::Tiff,
            bytes: [4, 5].into(),
        },
    ] {
        assert!(write(&board.0, &clip));
        assert_eq!(read(&board.0), Some(clip));
    }
}

#[test]
fn private_copies_are_never_read() {
    let board = Board::new();
    assert!(write_private(&board.0, "secret"));
    assert_eq!(read(&board.0), None);
}

#[test]
fn only_new_copies_are_noticed() {
    let board = Board::new();
    write(&board.0, &Clip::Text("before".into()));
    let mut watcher = ClipboardWatcher::on(board.0.clone());
    assert_eq!(watcher.new_clip(), None);
    write(&board.0, &Clip::Text("after".into()));
    watcher.new_clip();
    assert_eq!(watcher.new_clip(), None);
}
