use std::{io, path::Path};

use objc2::{msg_send, rc::autoreleasepool};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
};
use objc2_core_image::{CIContext, CIFilter};
use objc2_foundation::{NSArray, NSData, NSString, ns_string};
use objc2_vision::{VNBarcodeSymbologyQR, VNDetectBarcodesRequest};

use crate::{
    image::{open_image, rect, upright_image},
    privacy::perform,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    pub side: usize,
    pub dark: Vec<bool>,
}

impl QrCode {
    pub fn new(text: &str) -> Option<Self> {
        autoreleasepool(|_| {
            let filter = unsafe { CIFilter::filterWithName(ns_string!("CIQRCodeGenerator")) }?;
            let message = NSData::with_bytes(text.as_bytes());
            let level = NSString::from_str("M");
            let (message_key, level_key) = (
                ns_string!("inputMessage"),
                ns_string!("inputCorrectionLevel"),
            );
            unsafe {
                let _: () = msg_send![&filter, setValue: &*message, forKey: message_key];
                let _: () = msg_send![&filter, setValue: &*level, forKey: level_key];
            }
            let drawn = unsafe { filter.outputImage() }?;
            let image =
                unsafe { CIContext::context().createCGImage_fromRect(&drawn, drawn.extent()) }?;
            let side = CGImage::width(Some(&image));
            let shades = shades(&image, side)?;
            Some(Self {
                side,
                dark: shades.into_iter().map(|shade| shade < 128).collect(),
            })
        })
    }
}

fn shades(image: &CGImage, side: usize) -> Option<Vec<u8>> {
    let mut shades = vec![0; side * side];
    let gray = CGColorSpace::new_device_gray();
    let context = unsafe {
        CGBitmapContextCreate(
            shades.as_mut_ptr().cast(),
            side,
            side,
            8,
            side,
            gray.as_deref(),
            CGImageAlphaInfo::None.0,
        )
    }?;
    CGContext::draw_image(Some(&context), rect(0.0, 0.0, side, side), Some(image));
    drop(context);
    Some(shades)
}

pub fn read_codes(path: &Path) -> io::Result<Vec<String>> {
    autoreleasepool(|_| codes_in(&upright_image(&*open_image(path)?)?.0))
}

pub(crate) fn codes_in(image: &CGImage) -> io::Result<Vec<String>> {
    let request = unsafe { VNDetectBarcodesRequest::new() };
    if let Some(kind) = unsafe { VNBarcodeSymbologyQR } {
        unsafe { request.setSymbologies(&NSArray::from_slice(&[kind])) };
    }
    perform(image, &[&request])?;
    let mut found = Vec::new();
    for code in unsafe { request.results() }.iter().flatten() {
        let text = unsafe { code.payloadStringValue() }.map(|text| text.to_string());
        found.extend(text.filter(|text| !text.is_empty() && !found.contains(text)));
    }
    Ok(found)
}

#[cfg(test)]
#[path = "codes_test.rs"]
mod tests;
