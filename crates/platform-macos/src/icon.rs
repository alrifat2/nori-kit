use std::{io, path::Path, ptr};

use nori_core::crop::PixelSize;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::CGContext;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::image::{rect, screen_context, unpremultiply};

pub fn file_icon(path: &Path, size: PixelSize) -> io::Result<Vec<u8>> {
    autoreleasepool(|_| {
        let path = NSString::from_str(&path.to_string_lossy());
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
        let (width, height) = (size.width as usize, size.height as usize);
        let side = NSSize::new(width as f64, height as f64);
        let mut wanted = NSRect::new(NSPoint::ZERO, side);
        let image = unsafe {
            icon.CGImageForProposedRect_context_hints(ptr::from_mut(&mut wanted), None, None)
        }
        .ok_or_else(|| io::Error::other("the icon cannot be read"))?;
        let mut bytes = vec![0; width * height * 4];
        let context = screen_context(&mut bytes, width, height)?;
        CGContext::draw_image(Some(&context), rect(0.0, 0.0, width, height), Some(&image));
        drop(context);
        unpremultiply(&mut bytes);
        Ok(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_and_files_have_icons() {
        let size = PixelSize {
            width: 72,
            height: 72,
        };
        let finder = Path::new("/System/Library/CoreServices/Finder.app");
        let icons =
            [finder, Path::new("/missing/a.pdf")].map(|path| file_icon(path, size).unwrap());
        for icon in &icons {
            assert_eq!(icon.len(), 72 * 72 * 4);
            assert!(icon.iter().any(|&byte| byte > 0));
        }
        assert_ne!(icons[0], icons[1]);
    }
}
