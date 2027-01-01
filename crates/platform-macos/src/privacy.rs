use std::{
    io,
    path::Path,
    sync::{Mutex, PoisonError},
};

use nori_core::{
    crop::{PixelRect, PixelSize},
    privacy::{
        FoundBox, Oval, PrivateArea, SMEAR_SIDE, Seen, hide_marked, private_text, surroundings,
        tiles,
    },
};
use objc2::{
    AnyThread, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreateImage, CGBlendMode, CGColorSpace, CGColorSpaceModel, CGContext, CGImage,
    CGInterpolationQuality, CGRectApplyAffineTransform, kCGColorSpaceDisplayP3, kCGColorSpaceSRGB,
};
use objc2_foundation::{
    NSArray, NSDataDetector, NSDictionary, NSError, NSMatchingOptions, NSRange, NSString,
    NSTextCheckingType,
};
use objc2_image_io::{CGImageDestination, kCGImageDestinationLossyCompressionQuality};
use objc2_pdf_kit::PDFDisplayBox;
use objc2_vision::{
    VNBarcodeObservation, VNDetectBarcodesRequest, VNDetectFaceRectanglesRequest,
    VNFaceObservation, VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText,
    VNRecognizedTextObservation, VNRectangleObservation, VNRequest,
};

use crate::{
    image::{
        QUALITY, colored_context, encode_pixels, gray_image, is_opaque, open_image, rect,
        screen_context, unpremultiply, upright_image,
    },
    pdf::PdfFile,
};

static READING: Mutex<()> = Mutex::new(());

const OVAL_SIDE: usize = 256;
const OVAL_SOLID: f64 = 0.85;

pub struct CleanImage {
    image: CFRetained<CGImage>,
    size: PixelSize,
    known: Vec<PrivateArea>,
}

impl CleanImage {
    pub fn open(path: &Path) -> io::Result<Self> {
        autoreleasepool(|_| {
            let source = open_image(path)?;
            let (image, size) = upright_image(&source)?;
            Ok(Self {
                image,
                size,
                known: Vec::new(),
            })
        })
    }

    pub fn page(file: &PdfFile, index: usize) -> io::Result<Self> {
        autoreleasepool(|_| {
            let (image, size) = file.render(index)?;
            let known = private_page_text(file, index, size)?;
            Ok(Self { image, size, known })
        })
    }

    pub fn size(&self) -> PixelSize {
        self.size
    }

    pub fn hide_marked(&self, marked: PixelRect) -> io::Result<Vec<PrivateArea>> {
        let around = surroundings(marked, self.size);
        let mut seen = Seen {
            faces: Vec::new(),
            lines: Vec::new(),
            codes: Vec::new(),
        };
        for part in tiles(PixelSize {
            width: around.width,
            height: around.height,
        }) {
            let tile = PixelRect {
                x: around.x + part.x,
                y: around.y + part.y,
                ..part
            };
            autoreleasepool(|_| {
                let observed = Observed::look(&*part_of(&self.image, tile)?)?;
                seen.lines.extend(observed.lines_of_words(tile));
                seen.faces.extend(observed.ovals(tile));
                seen.codes.extend(
                    observed
                        .found_codes()
                        .into_iter()
                        .filter_map(|code| code.pixels(tile)),
                );
                io::Result::Ok(())
            })?;
        }
        Ok(hide_marked(marked, &seen, self.size))
    }

    pub fn preview(&self, areas: &[PrivateArea], size: PixelSize) -> io::Result<Vec<u8>> {
        autoreleasepool(|_| {
            let (width, height) = (size.width as usize, size.height as usize);
            let mut bytes = vec![0; width * height * 4];
            let context = screen_context(&mut bytes, width, height)?;
            CGContext::scale_ctm(
                Some(&context),
                f64::from(size.width) / f64::from(self.size.width),
                f64::from(size.height) / f64::from(self.size.height),
            );
            self.draw_covered(&context, areas)?;
            drop(context);
            if !is_opaque(&self.image) {
                unpremultiply(&mut bytes);
            }
            Ok(bytes)
        })
    }

    pub fn private_areas(&self) -> io::Result<Vec<PrivateArea>> {
        let detector = contact_detector()?;
        let mut areas = self.known.clone();
        for tile in tiles(self.size) {
            autoreleasepool(|_| {
                let part = part_of(&self.image, tile)?;
                find_private(&part, tile, &detector, &mut areas)
            })?;
        }
        Ok(areas)
    }

    pub fn save(
        &self,
        output: &Path,
        type_identifier: &str,
        areas: &[PrivateArea],
    ) -> io::Result<()> {
        autoreleasepool(|_| {
            let image = self.covered(areas)?;
            let quality = CFNumber::new_f64(QUALITY);
            let options = CFDictionary::<CFString, CFType>::from_slices(
                &[unsafe { kCGImageDestinationLossyCompressionQuality }],
                &[quality.as_ref()],
            );
            let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
            let kind = CFString::from_str(type_identifier);
            let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
            encode_pixels(&image, destination, options.as_opaque())
        })
    }

    pub(crate) fn covered(&self, areas: &[PrivateArea]) -> io::Result<CFRetained<CGImage>> {
        let colors = anonymous_colors(&self.image)?;
        let opaque = is_opaque(&self.image);
        let context = colored_context(&self.image, self.size, opaque, &colors)?;
        self.draw_covered(&context, areas)?;
        CGBitmapContextCreateImage(Some(&context)).ok_or_else(|| io::ErrorKind::OutOfMemory.into())
    }

    fn draw_covered(&self, context: &CGContext, areas: &[PrivateArea]) -> io::Result<()> {
        CGContext::set_blend_mode(Some(context), CGBlendMode::Copy);
        let everything = CGRect::new(CGPoint::ZERO, sides(self.size));
        CGContext::draw_image(Some(context), everything, Some(&self.image));
        let oval_mask = soft_oval()?;
        for area in areas {
            if let PrivateArea::Face(oval) = area {
                self.blur_face(context, *oval, &oval_mask)?;
            }
        }
        CGContext::set_rgb_fill_color(Some(context), 0.0, 0.0, 0.0, 1.0);
        for area in areas {
            if let PrivateArea::Details(rect) = area {
                CGContext::fill_rect(Some(context), self.drawn_bounds(*rect));
            }
        }
        Ok(())
    }

    fn drawn_bounds(&self, rect: PixelRect) -> CGRect {
        CGRect::new(
            CGPoint::new(
                rect.x.into(),
                (self.size.height - rect.y - rect.height).into(),
            ),
            CGSize::new(rect.width.into(), rect.height.into()),
        )
    }

    fn blur_face(&self, context: &CGContext, oval: Oval, mask: &CGImage) -> io::Result<()> {
        let Some(area) = oval.bounds(self.size) else {
            return Ok(());
        };
        let smeared = self.smeared(oval, area)?;
        let context = Some(context);
        let (x, y) = (oval.center.0, f64::from(self.size.height) - oval.center.1);
        let (across, down) = oval.radii;
        let frame = CGRect::new(
            CGPoint::new(-across, -down),
            CGSize::new(across * 2.0, down * 2.0),
        );
        CGContext::save_g_state(context);
        CGContext::translate_ctm(context, x, y);
        CGContext::rotate_ctm(context, oval.tilt);
        CGContext::clip_to_mask(context, frame, Some(mask));
        CGContext::rotate_ctm(context, -oval.tilt);
        CGContext::translate_ctm(context, -x, -y);
        CGContext::set_interpolation_quality(context, CGInterpolationQuality::High);
        CGContext::draw_image(context, self.drawn_bounds(area), Some(&smeared));
        CGContext::restore_g_state(context);
        Ok(())
    }

    fn smeared(&self, oval: Oval, area: PixelRect) -> io::Result<CFRetained<CGImage>> {
        let part = part_of(&self.image, area)?;
        let mut pixels = vec![0; SMEAR_SIDE * SMEAR_SIDE * 4];
        let context = screen_context(&mut pixels, SMEAR_SIDE, SMEAR_SIDE)?;
        CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
        let bounds = rect(0.0, 0.0, SMEAR_SIDE, SMEAR_SIDE);
        CGContext::draw_image(Some(&context), bounds, Some(&part));
        drop(context);
        let mut smeared = oval.smear(area, &pixels);
        let context = screen_context(&mut smeared, SMEAR_SIDE, SMEAR_SIDE)?;
        CGBitmapContextCreateImage(Some(&context)).ok_or_else(|| io::ErrorKind::OutOfMemory.into())
    }
}

pub fn prepare_text_reading() -> io::Result<()> {
    autoreleasepool(|_| {
        let side = PixelSize {
            width: 64,
            height: 64,
        };
        let mut bytes = vec![u8::MAX; 64 * 64 * 4];
        let context = screen_context(&mut bytes, 64, 64)?;
        let blank = CGBitmapContextCreateImage(Some(&context)).ok_or(io::ErrorKind::OutOfMemory)?;
        let tile = tiles(side)[0];
        find_private(&blank, tile, &*contact_detector()?, &mut Vec::new())
    })
}

fn soft_oval() -> io::Result<CFRetained<CGImage>> {
    let offset = |index: usize| (index as f64 + 0.5) / OVAL_SIDE as f64 * 2.0 - 1.0;
    let mut shades: Vec<_> = (0..OVAL_SIDE * OVAL_SIDE)
        .map(|index| {
            let distance = offset(index % OVAL_SIDE).hypot(offset(index / OVAL_SIDE));
            let share = ((1.0 - distance) / (1.0 - OVAL_SOLID)).clamp(0.0, 1.0);
            (share * share * (3.0 - 2.0 * share) * 255.0).round() as u8
        })
        .collect();
    gray_image(&mut shades, OVAL_SIDE, OVAL_SIDE)
}

fn sides(size: PixelSize) -> CGSize {
    CGSize::new(size.width.into(), size.height.into())
}

fn part_of(image: &CGImage, rect: PixelRect) -> io::Result<CFRetained<CGImage>> {
    let bounds = CGRect::new(
        CGPoint::new(rect.x.into(), rect.y.into()),
        CGSize::new(rect.width.into(), rect.height.into()),
    );
    CGImage::with_image_in_rect(Some(image), bounds)
        .ok_or_else(|| io::Error::other("the image cannot be read"))
}

fn anonymous_colors(image: &CGImage) -> io::Result<CFRetained<CGColorSpace>> {
    let space = CGImage::color_space(Some(image))
        .filter(|space| CGColorSpace::model(Some(space)) == CGColorSpaceModel::RGB);
    let standard = match &space {
        Some(space) => CGColorSpace::name(Some(space))
            .and_then(|name| CGColorSpace::with_name(Some(&name)))
            .filter(|space| space.supports_output())
            .or_else(|| CGColorSpace::with_name(Some(unsafe { kCGColorSpaceDisplayP3 }))),
        None => CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })),
    };
    standard.ok_or_else(|| io::ErrorKind::OutOfMemory.into())
}

pub(crate) fn failed(error: Retained<NSError>) -> io::Error {
    io::Error::other(error.localizedDescription().to_string())
}

fn contact_detector() -> io::Result<Retained<NSDataDetector>> {
    let kinds = NSTextCheckingType::PhoneNumber | NSTextCheckingType::Address;
    NSDataDetector::dataDetectorWithTypes_error(kinds.0).map_err(failed)
}

pub(crate) fn perform(image: &CGImage, requests: &[&VNRequest]) -> io::Result<()> {
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            image,
            &NSDictionary::new(),
        )
    };
    let requests = NSArray::from_slice(requests);
    let _reading = READING.lock().unwrap_or_else(PoisonError::into_inner);
    handler
        .performRequests_error(&requests)
        .or_else(|_| handler.performRequests_error(&requests))
        .map_err(failed)
}

struct Observed {
    text: Option<Retained<NSArray<VNRecognizedTextObservation>>>,
    faces: Option<Retained<NSArray<VNFaceObservation>>>,
    codes: Option<Retained<NSArray<VNBarcodeObservation>>>,
}

impl Observed {
    fn look(image: &CGImage) -> io::Result<Self> {
        let text = VNRecognizeTextRequest::new();
        text.setUsesLanguageCorrection(false);
        let faces = unsafe { VNDetectFaceRectanglesRequest::new() };
        let codes = unsafe { VNDetectBarcodesRequest::new() };
        perform(image, &[&text, &faces, &codes])?;
        Ok(Self {
            text: text.results(),
            faces: unsafe { faces.results() },
            codes: unsafe { codes.results() },
        })
    }

    fn lines_of_words(&self, tile: PixelRect) -> Vec<Vec<PixelRect>> {
        let read = self.text.iter().flatten().filter_map(|line| {
            let read = line.topCandidates(1).firstObject()?;
            let text = read.string().to_string();
            let letters = text.chars().filter(|letter| letter.is_alphanumeric());
            (letters.count() > 1).then(|| {
                let words = word_ranges(&text)
                    .into_iter()
                    .filter_map(|range| box_of(&read, range)?.pixels(tile))
                    .collect::<Vec<_>>();
                if words.is_empty() {
                    let whole = found_box(unsafe { line.boundingBox() }).pixels(tile);
                    whole.into_iter().collect()
                } else {
                    words
                }
            })
        });
        read.collect()
    }

    fn ovals(&self, tile: PixelRect) -> Vec<Oval> {
        let faces = self.faces.iter().flatten().map(|face| {
            let found = found_box(unsafe { face.boundingBox() });
            let tilt = unsafe { face.roll() }.map_or(0.0, |roll| roll.doubleValue());
            Oval::face(found, tilt, tile)
        });
        faces.collect()
    }

    fn found_codes(&self) -> Vec<FoundBox> {
        let codes = self.codes.iter().flatten();
        codes
            .map(|code| found_box(unsafe { code.boundingBox() }))
            .collect()
    }
}

pub(crate) struct ReadWord {
    pub text: String,
    pub place: FoundBox,
}

pub(crate) fn read_words(image: &CGImage) -> io::Result<Vec<ReadWord>> {
    let request = VNRecognizeTextRequest::new();
    request.setUsesLanguageCorrection(true);
    request.setAutomaticallyDetectsLanguage(true);
    perform(image, &[&request])?;
    let mut words = Vec::new();
    for line in request.results().iter().flatten() {
        let Some(read) = line.topCandidates(1).firstObject() else {
            continue;
        };
        let string = read.string();
        let ranges = word_ranges(&string.to_string());
        let last = ranges.len().saturating_sub(1);
        for (index, range) in ranges.into_iter().enumerate() {
            let space = if index == last { "\n" } else { " " };
            words.extend(box_of(&read, range).map(|place| ReadWord {
                text: format!("{}{space}", string.substringWithRange(range)),
                place,
            }));
        }
    }
    Ok(words)
}

fn private_page_text(
    file: &PdfFile,
    index: usize,
    size: PixelSize,
) -> io::Result<Vec<PrivateArea>> {
    let detector = contact_detector()?;
    let page = file.page(index)?;
    let (width, height) = file.page_points(index)?;
    let whole = PixelRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    };
    let to_shown = unsafe { page.transformForBox(PDFDisplayBox::CropBox) };
    let mut areas = Vec::new();
    let mut start = 0;
    for line in file.text(index)?.split('\n') {
        for range in private_ranges(&NSString::from_str(line), &detector) {
            let range = NSRange::new(start + range.location, range.length);
            let Some(found) = (unsafe { page.selectionForRange(range) }) else {
                continue;
            };
            for part in unsafe { found.selectionsByLine() } {
                let bounds = unsafe { part.boundsForPage(&page) };
                let shown = CGRectApplyAffineTransform(bounds, to_shown);
                let place = FoundBox {
                    left: shown.origin.x / width,
                    bottom: shown.origin.y / height,
                    width: shown.size.width / width,
                    height: shown.size.height / height,
                };
                areas.extend(PrivateArea::text(place, whole));
            }
        }
        start += line.encode_utf16().count() + 1;
    }
    Ok(areas)
}

fn word_ranges(text: &str) -> Vec<NSRange> {
    let mut start = 0;
    let mut ranges = Vec::new();
    for word in text.split(char::is_whitespace) {
        let length = word.encode_utf16().count();
        if length > 0 {
            ranges.push(NSRange::new(start, length));
        }
        start += length + 1;
    }
    ranges
}

fn find_private(
    image: &CGImage,
    tile: PixelRect,
    detector: &NSDataDetector,
    areas: &mut Vec<PrivateArea>,
) -> io::Result<()> {
    let observed = Observed::look(image)?;
    for line in observed.text.iter().flatten() {
        let Some(read) = line.topCandidates(1).firstObject() else {
            continue;
        };
        for range in private_ranges(&read.string(), detector) {
            let found =
                box_of(&read, range).unwrap_or_else(|| found_box(unsafe { line.boundingBox() }));
            areas.extend(PrivateArea::text(found, tile));
        }
    }
    areas.extend(observed.ovals(tile).into_iter().map(PrivateArea::Face));
    let codes = observed.found_codes().into_iter();
    areas.extend(codes.filter_map(|code| PrivateArea::code(code, tile)));
    Ok(())
}

fn private_ranges(line: &NSString, detector: &NSDataDetector) -> Vec<NSRange> {
    let text = line.to_string();
    let units = |part: &str| part.encode_utf16().count();
    let mut ranges: Vec<_> = private_text(&text)
        .into_iter()
        .map(|range| NSRange::new(units(&text[..range.start]), units(&text[range])))
        .collect();
    let contacts = detector.matchesInString_options_range(
        line,
        NSMatchingOptions::empty(),
        NSRange::new(0, line.length()),
    );
    ranges.extend(contacts.iter().map(|contact| contact.range()));
    ranges
}

fn box_of(text: &VNRecognizedText, range: NSRange) -> Option<FoundBox> {
    let found: Result<Retained<VNRectangleObservation>, Retained<NSError>> =
        unsafe { msg_send![text, boundingBoxForRange: range, error: _] };
    Some(found_box(unsafe { found.ok()?.boundingBox() }))
}

fn found_box(bounds: CGRect) -> FoundBox {
    FoundBox {
        left: bounds.origin.x,
        bottom: bounds.origin.y,
        width: bounds.size.width,
        height: bounds.size.height,
    }
}

#[cfg(test)]
#[path = "privacy_test.rs"]
mod tests;
