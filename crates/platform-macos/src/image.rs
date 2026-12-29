use std::{io, path::Path};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, kCFBooleanTrue,
};
use objc2_core_graphics::CGColor;
use objc2_image_io::{
    CGImageDestination, CGImageSource, kCGImageDestinationBackgroundColor,
    kCGImageDestinationLossyCompressionQuality, kCGImageDestinationPreserveGainMap,
};

const QUALITY: f64 = 0.9;
const PDF_TYPE: &str = "com.adobe.pdf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub type_identifier: String,
    pub frames: usize,
}

pub fn image_info(path: &Path) -> Option<ImageInfo> {
    autoreleasepool(|_| {
        let source = open(path)?;
        let type_identifier = unsafe { source.r#type() }?.to_string();
        let frames = unsafe { source.count() };
        (frames > 0 && type_identifier != PDF_TYPE).then_some(ImageInfo {
            type_identifier,
            frames,
        })
    })
}

pub fn convert_image(input: &Path, output: &Path, type_identifier: &str) -> io::Result<()> {
    autoreleasepool(|_| {
        let source = open(input).ok_or_else(|| io::Error::other("the image cannot be read"))?;
        let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
        let kind = CFString::from_str(type_identifier);
        let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) }
            .ok_or_else(|| io::Error::other("this image format cannot be written"))?;
        let options = encoding_options();
        let written = unsafe {
            destination.add_image_from_source(
                &source,
                source.primary_image_index(),
                Some(options.as_opaque()),
            );
            destination.finalize()
        };
        if written {
            Ok(())
        } else {
            Err(io::Error::other("the image cannot be converted"))
        }
    })
}

fn open(path: &Path) -> Option<CFRetained<CGImageSource>> {
    let url = CFURL::from_file_path(path)?;
    unsafe { CGImageSource::with_url(&url, None) }
}

fn encoding_options() -> CFRetained<CFDictionary<CFString, CFType>> {
    let quality = CFNumber::new_f64(QUALITY);
    let white = CGColor::new_srgb(1.0, 1.0, 1.0, 1.0);
    let (quality_key, background_key, gain_map_key, yes) = unsafe {
        (
            kCGImageDestinationLossyCompressionQuality,
            kCGImageDestinationBackgroundColor,
            kCGImageDestinationPreserveGainMap,
            kCFBooleanTrue.expect("CoreFoundation provides true"),
        )
    };
    CFDictionary::from_slices(
        &[quality_key, background_key, gain_map_key],
        &[quality.as_ref(), white.as_ref(), yes.as_ref()],
    )
}

#[cfg(test)]
#[path = "image_test.rs"]
mod tests;
