use std::path::Path;

use nori_core::context::{DropContext, FileKind};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;
use objc2_uniform_type_identifiers::{UTType, UTTypeImage, UTTypePDF};

pub fn file_kind(path: &Path) -> FileKind {
    let extension = path.extension().and_then(|extension| extension.to_str());
    autoreleasepool(|_| {
        let kind = extension.and_then(|extension| {
            UTType::typeWithFilenameExtension(&NSString::from_str(extension))
        });
        match kind {
            Some(kind) if kind.conformsToType(unsafe { UTTypePDF }) => FileKind::Pdf,
            Some(kind) if kind.conformsToType(unsafe { UTTypeImage }) => FileKind::Image,
            _ if path.is_dir() && is_package(path) => FileKind::Other,
            _ if path.is_dir() => FileKind::Folder,
            _ => extension
                .and_then(FileKind::of_extension)
                .unwrap_or(FileKind::Other),
        }
    })
}

pub fn is_package(path: &Path) -> bool {
    path.to_str().is_some_and(|path| {
        NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(path))
    })
}

pub fn drop_context<P: AsRef<Path>>(paths: &[P]) -> DropContext {
    let kinds: Vec<_> = paths.iter().map(|path| file_kind(path.as_ref())).collect();
    DropContext::of(&kinds)
}

#[cfg(test)]
#[path = "kind_test.rs"]
mod tests;
