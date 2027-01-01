use nori_core::clipboard::{Clip, PictureFormat, is_private};
use objc2::{
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardType, NSPasteboardTypeFileURL, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardTypeTIFF, NSPasteboardWriting,
};
use objc2_foundation::{NSArray, NSData, NSString, NSURL, ns_string};

use crate::permission::Permission;

pub struct ClipboardWatcher {
    board: Retained<NSPasteboard>,
    change_count: isize,
}

impl Default for ClipboardWatcher {
    fn default() -> Self {
        Self::on(NSPasteboard::generalPasteboard())
    }
}

impl ClipboardWatcher {
    fn on(board: Retained<NSPasteboard>) -> Self {
        Self {
            change_count: board.changeCount(),
            board,
        }
    }

    pub fn new_clip(&mut self) -> Option<Clip> {
        let change_count = self.board.changeCount();
        if change_count == self.change_count {
            return None;
        }
        self.change_count = change_count;
        if !Permission::Pasteboard.is_granted() {
            return None;
        }
        autoreleasepool(|_| read(&self.board))
    }
}

fn read(board: &NSPasteboard) -> Option<Clip> {
    let types = board.types()?;
    let names: Vec<_> = types.iter().map(|kind| kind.to_string()).collect();
    if is_private(names.iter().map(String::as_str)) {
        return None;
    }
    read_files(board)
        .or_else(|| read_text(board))
        .or_else(|| read_picture(board, unsafe { NSPasteboardTypePNG }, PictureFormat::Png))
        .or_else(|| read_picture(board, unsafe { NSPasteboardTypeTIFF }, PictureFormat::Tiff))
}

fn read_files(board: &NSPasteboard) -> Option<Clip> {
    let items = board.pasteboardItems()?;
    let files: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let location = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
            NSURL::URLWithString(&location)?.to_file_path()
        })
        .collect();
    (!files.is_empty()).then(|| Clip::Files(files.into()))
}

fn read_text(board: &NSPasteboard) -> Option<Clip> {
    let text = board.stringForType(unsafe { NSPasteboardTypeString })?;
    Some(Clip::Text(text.to_string().into()))
}

fn read_picture(
    board: &NSPasteboard,
    kind: &NSPasteboardType,
    format: PictureFormat,
) -> Option<Clip> {
    let bytes = board.dataForType(kind)?.to_vec();
    Some(Clip::Picture {
        format,
        bytes: bytes.into(),
    })
}

pub(crate) fn ask_to_read() {
    let _ = NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString });
}

pub fn copy(clip: &Clip) -> bool {
    autoreleasepool(|_| write(&NSPasteboard::generalPasteboard(), clip))
}

pub fn copy_private(text: &str) -> bool {
    autoreleasepool(|_| write_private(&NSPasteboard::generalPasteboard(), text))
}

fn write_private(board: &NSPasteboard, text: &str) -> bool {
    let copied = write(board, &Clip::Text(text.into()));
    board.setString_forType(ns_string!(""), ns_string!("org.nspasteboard.ConcealedType")) && copied
}

fn write(board: &NSPasteboard, clip: &Clip) -> bool {
    board.clearContents();
    match clip {
        Clip::Text(text) => {
            board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
        }
        Clip::Picture { format, bytes } => {
            let kind = match format {
                PictureFormat::Png => unsafe { NSPasteboardTypePNG },
                PictureFormat::Tiff => unsafe { NSPasteboardTypeTIFF },
            };
            board.setData_forType(Some(&NSData::with_bytes(bytes)), kind)
        }
        Clip::Files(paths) => {
            let urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = paths
                .iter()
                .filter_map(NSURL::from_file_path)
                .map(ProtocolObject::from_retained)
                .collect();
            board.writeObjects(&NSArray::from_retained_slice(&urls))
        }
    }
}

#[cfg(test)]
#[path = "clipboard_test.rs"]
mod tests;
