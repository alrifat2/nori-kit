use std::{io, path::Path};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect,
    CGSize, kCFBooleanTrue,
};
use objc2_core_graphics::{CGBitmapContextCreate, CGColor, CGContext, CGImage, CGImageAlphaInfo};
use objc2_image_io::{
    CGImageDestination, CGImageSource, kCGImageDestinationBackgroundColor,
    kCGImageDestinationLossyCompressionQuality, kCGImageDestinationPreserveGainMap,
};

const QUALITY: f64 = 0.9;
const HEIC_TYPE: &str = "public.heic";
const PNG_TYPE: &str = "public.png";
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
        let source = open_image(input)?;
        write(&source, output, type_identifier, QUALITY)
    })
}

pub fn compress_image(
    input: &Path,
    output: &Path,
    type_identifier: &str,
    quality: f64,
) -> io::Result<()> {
    autoreleasepool(|_| {
        let source = compression_source(input, type_identifier, quality)?;
        write(&source, output, type_identifier, quality)
    })
}

pub fn compressed_size(input: &Path, type_identifier: &str, quality: f64) -> io::Result<u64> {
    autoreleasepool(|_| {
        let source = compression_source(input, type_identifier, quality)?;
        Ok(encode_in_memory(&source, type_identifier, quality)?.length() as u64)
    })
}

pub fn has_transparency(path: &Path) -> io::Result<bool> {
    autoreleasepool(|_| {
        let source = open_image(path)?;
        let image = unsafe { source.image_at_index(source.primary_image_index(), None) }
            .ok_or_else(|| io::Error::other("the image cannot be read"))?;
        let (width, height) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
        let mut alpha = vec![0u8; width * height];
        let context = unsafe {
            CGBitmapContextCreate(
                alpha.as_mut_ptr().cast(),
                width,
                height,
                8,
                width,
                None,
                CGImageAlphaInfo::Only.0,
            )
        }
        .ok_or_else(|| io::Error::other("the image cannot be inspected"))?;
        let bounds = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(width as f64, height as f64),
        );
        CGContext::draw_image(Some(&context), bounds, Some(&image));
        drop(context);
        Ok(alpha.iter().any(|&value| value < u8::MAX))
    })
}

fn compression_source(
    input: &Path,
    type_identifier: &str,
    quality: f64,
) -> io::Result<CFRetained<CGImageSource>> {
    let source = open_image(input)?;
    if type_identifier != PNG_TYPE {
        return Ok(source);
    }
    let data = encode_in_memory(&source, HEIC_TYPE, quality)?;
    unsafe { CGImageSource::with_data(&data, None) }
        .ok_or_else(|| io::Error::other("the image cannot be read"))
}

fn write(
    source: &CGImageSource,
    output: &Path,
    type_identifier: &str,
    quality: f64,
) -> io::Result<()> {
    let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
    let kind = CFString::from_str(type_identifier);
    let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
    encode(source, destination, quality)
}

fn encode_in_memory(
    source: &CGImageSource,
    type_identifier: &str,
    quality: f64,
) -> io::Result<CFRetained<CFMutableData>> {
    let data = CFMutableData::new(None, 0).ok_or(io::ErrorKind::OutOfMemory)?;
    let kind = CFString::from_str(type_identifier);
    let destination = unsafe { CGImageDestination::with_data(&data, &kind, 1, None) };
    encode(source, destination, quality)?;
    Ok(data)
}

fn encode(
    source: &CGImageSource,
    destination: Option<CFRetained<CGImageDestination>>,
    quality: f64,
) -> io::Result<()> {
    let destination =
        destination.ok_or_else(|| io::Error::other("this image format cannot be written"))?;
    let options = encoding_options(quality);
    let written = unsafe {
        destination.add_image_from_source(
            source,
            source.primary_image_index(),
            Some(options.as_opaque()),
        );
        destination.finalize()
    };
    if written {
        Ok(())
    } else {
        Err(io::Error::other("the image cannot be encoded"))
    }
}

fn open_image(path: &Path) -> io::Result<CFRetained<CGImageSource>> {
    open(path).ok_or_else(|| io::Error::other("the image cannot be read"))
}

fn open(path: &Path) -> Option<CFRetained<CGImageSource>> {
    let url = CFURL::from_file_path(path)?;
    unsafe { CGImageSource::with_url(&url, None) }
}

fn encoding_options(quality: f64) -> CFRetained<CFDictionary<CFString, CFType>> {
    let quality = CFNumber::new_f64(quality);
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
