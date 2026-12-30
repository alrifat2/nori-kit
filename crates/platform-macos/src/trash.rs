use std::{
    io,
    path::{Path, PathBuf},
};

use objc2::rc::autoreleasepool;
use objc2_foundation::{
    NSError, NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask, NSURL,
};

pub fn trash_folder(path: &Path) -> io::Result<PathBuf> {
    autoreleasepool(|_| {
        let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidFilename)?;
        NSFileManager::defaultManager()
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::TrashDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                Some(&url),
                false,
            )
            .map_err(|error| described(&error))?
            .to_file_path()
            .ok_or_else(|| io::ErrorKind::InvalidFilename.into())
    })
}

pub fn move_to_trash(path: &Path) -> io::Result<Option<PathBuf>> {
    autoreleasepool(|_| {
        let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidFilename)?;
        let mut trashed = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut trashed))
            .map_err(|error| described(&error))?;
        Ok(trashed.and_then(|url| url.to_file_path()))
    })
}

fn described(error: &NSError) -> io::Error {
    io::Error::other(error.localizedDescription().to_string())
}
