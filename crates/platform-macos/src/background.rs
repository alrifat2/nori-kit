use std::{io, path::Path};

use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
    runtime::AnyClass,
};
use objc2_core_foundation::{CFMutableDictionary, CFNumber, CFRetained, CFString, CFType, CFURL};
use objc2_core_graphics::{CGBitmapContextCreateImage, CGContext, CGImage};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_OneComponent32Float, kCVReturnSuccess,
};
use objc2_foundation::{NSArray, NSDictionary, NSError};
use objc2_image_io::{CGImageDestination, kCGImagePropertyOrientation};
use objc2_vision::{VNGenerateForegroundInstanceMaskRequest, VNImageRequestHandler, VNRequest};

use crate::image::{
    PNG_TYPE, encode_pixels, gray_image, matching_context, open_image, rect, upright_image,
};

pub fn can_remove_background() -> bool {
    AnyClass::get(c"VNGenerateForegroundInstanceMaskRequest").is_some()
}

pub struct Cutout {
    image: CFRetained<CGImage>,
    properties: CFRetained<CFMutableDictionary>,
}

impl Cutout {
    pub fn find(path: &Path) -> io::Result<Option<Self>> {
        autoreleasepool(|_| {
            let source = open_image(path)?;
            let (image, size) = upright_image(&source)?;
            let index = unsafe { source.primary_image_index() };
            let Some(mask) = subject_mask(&image)? else {
                return Ok(None);
            };
            let context = matching_context(&image, size, false)?;
            let bounds = rect(0.0, 0.0, size.width as usize, size.height as usize);
            CGContext::clip_to_mask(Some(&context), bounds, Some(&mask));
            CGContext::draw_image(Some(&context), bounds, Some(&image));
            let image =
                CGBitmapContextCreateImage(Some(&context)).ok_or(io::ErrorKind::OutOfMemory)?;
            let properties = unsafe {
                let properties = source.properties_at_index(index, None);
                CFMutableDictionary::new_copy(None, 0, properties.as_deref())
            }
            .ok_or(io::ErrorKind::OutOfMemory)?;
            let editable = unsafe { properties.cast_unchecked::<CFString, CFType>() };
            editable.set(
                unsafe { kCGImagePropertyOrientation },
                CFNumber::new_i32(1).as_ref(),
            );
            Ok(Some(Self { image, properties }))
        })
    }

    pub fn save_png(&self, output: &Path) -> io::Result<()> {
        autoreleasepool(|_| {
            let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
            let kind = CFString::from_static_str(PNG_TYPE);
            let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
            encode_pixels(&self.image, destination, &self.properties)
        })
    }
}

fn subject_mask(image: &CGImage) -> io::Result<Option<CFRetained<CGImage>>> {
    let failed =
        |error: Retained<NSError>| io::Error::other(error.localizedDescription().to_string());
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let request = unsafe { VNGenerateForegroundInstanceMaskRequest::new() };
    let general: &VNRequest = &request;
    handler
        .performRequests_error(&NSArray::from_slice(&[general]))
        .map_err(failed)?;
    let Some(found) = unsafe { request.results() }.and_then(|results| results.firstObject()) else {
        return Ok(None);
    };
    let instances = unsafe { found.allInstances() };
    if instances.count() == 0 {
        return Ok(None);
    }
    let mask = unsafe {
        found.generateScaledMaskForImageForInstances_fromRequestHandler_error(&instances, &handler)
    }
    .map_err(failed)?;
    mask_image(&mask).map(Some)
}

fn mask_image(buffer: &CVPixelBuffer) -> io::Result<CFRetained<CGImage>> {
    let unreadable = || io::Error::other("the mask cannot be read");
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_OneComponent32Float {
        return Err(unreadable());
    }
    let flags = CVPixelBufferLockFlags::ReadOnly;
    if unsafe { CVPixelBufferLockBaseAddress(buffer, flags) } != kCVReturnSuccess {
        return Err(unreadable());
    }
    let (width, height) = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
    );
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let start = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
    let mut shades = Vec::with_capacity(width * height);
    if !start.is_null() {
        for row in 0..height {
            let row =
                unsafe { std::slice::from_raw_parts(start.add(row * stride).cast::<f32>(), width) };
            shades.extend(row.iter().map(|share| (share * 255.0).round() as u8));
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    if shades.is_empty() {
        return Err(unreadable());
    }
    gray_image(&mut shades, width, height)
}

#[cfg(test)]
#[path = "background_test.rs"]
mod tests;
