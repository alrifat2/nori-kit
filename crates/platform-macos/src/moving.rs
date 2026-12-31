use std::{ffi::CString, fs, io, os::unix::ffi::OsStrExt, path::Path};

pub fn move_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    let (from_path, to_path) = (c_path(from)?, c_path(to)?);
    let result =
        unsafe { libc::renamex_np(from_path.as_ptr(), to_path.as_ptr(), libc::RENAME_EXCL) };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if !matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return Err(error);
    }
    match fs::symlink_metadata(to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(error) => Err(error),
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidFilename.into())
}

#[cfg(test)]
#[path = "moving_test.rs"]
mod tests;
