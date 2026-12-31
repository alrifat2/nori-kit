use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

const NAME: &std::ffi::CStr = c"com.apple.quarantine";

pub struct Quarantine(Vec<u8>);

impl Quarantine {
    pub fn of(path: &Path) -> io::Result<Option<Self>> {
        let path = c_path(path)?;
        let read = |buffer: *mut libc::c_void, size: usize| unsafe {
            libc::getxattr(path.as_ptr(), NAME.as_ptr(), buffer, size, 0, 0)
        };
        let missing_or = |error: io::Error| match error.raw_os_error() {
            Some(libc::ENOATTR | libc::ENOTSUP) => Ok(None),
            _ => Err(error),
        };
        let Ok(size) = usize::try_from(read(std::ptr::null_mut(), 0)) else {
            return missing_or(io::Error::last_os_error());
        };
        let mut value = vec![0; size];
        let Ok(size) = usize::try_from(read(value.as_mut_ptr().cast(), size)) else {
            return missing_or(io::Error::last_os_error());
        };
        value.truncate(size);
        Ok(Some(Self(value)))
    }

    pub fn put_on(&self, path: &Path) -> io::Result<()> {
        let path = c_path(path)?;
        let result = unsafe {
            libc::setxattr(
                path.as_ptr(),
                NAME.as_ptr(),
                self.0.as_ptr().cast(),
                self.0.len(),
                0,
                libc::XATTR_NOFOLLOW,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidFilename.into())
}

#[cfg(test)]
#[path = "quarantine_test.rs"]
mod tests;
