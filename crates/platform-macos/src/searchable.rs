use std::io;

use nori_core::privacy::FoundBox;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFMutableData, CFRetained, CFString, CFType,
    CGAffineTransform,
};
use objc2_core_graphics::{CGContext, CGTextDrawingMode};
use objc2_core_text::{CTFont, CTLine, kCTFontAttributeName};

use crate::{
    pdf::PdfFile,
    pdf_writer::PdfWriter,
    privacy::{ReadWord, read_words},
};

const FONT_SIZE: f64 = 12.0;
const BASELINE: f64 = 0.2;

impl PdfFile {
    pub fn make_searchable(&self, index: usize) -> io::Result<bool> {
        autoreleasepool(|_| {
            let (image, _) = self.render(index)?;
            let words = read_words(&image)?;
            if words.is_empty() {
                return Ok(false);
            }
            let points = self.page_points(index)?;
            let data = CFMutableData::new(None, 0).ok_or(io::ErrorKind::OutOfMemory)?;
            let writer = PdfWriter::in_memory(&data)?;
            writer.draw(points, |context| {
                self.draw(index, context)?;
                CGContext::set_text_drawing_mode(Some(context), CGTextDrawingMode::Invisible);
                let font = unsafe {
                    CTFont::with_name(
                        &CFString::from_static_str("Helvetica"),
                        FONT_SIZE,
                        std::ptr::null(),
                    )
                };
                for word in &words {
                    write_word(word, points, &font, context);
                }
                Ok(())
            })?;
            writer.finish();
            self.replace_page(index, &Self::from_data(&data.to_vec())?)?;
            Ok(true)
        })
    }
}

fn write_word(word: &ReadWord, (width, height): (f64, f64), font: &CTFont, context: &CGContext) {
    let FoundBox {
        left,
        bottom,
        width: share,
        height: rise,
    } = word.place;
    let line = line_of(&word.text, font);
    let natural = unsafe {
        line.typographic_bounds(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if natural <= 0.0 {
        return;
    }
    let tall = rise * height;
    CGContext::set_text_matrix(
        Some(context),
        CGAffineTransform {
            a: share * width / natural,
            b: 0.0,
            c: 0.0,
            d: tall / FONT_SIZE,
            tx: left * width,
            ty: bottom * height + tall * BASELINE,
        },
    );
    unsafe { line.draw(context) };
}

pub(crate) fn line_of(text: &str, font: &CTFont) -> CFRetained<CTLine> {
    let attributes = CFDictionary::<CFString, CFType>::from_slices(
        &[unsafe { kCTFontAttributeName }],
        &[font.as_ref()],
    );
    let text = CFString::from_str(text);
    let text = unsafe { CFAttributedString::new(None, Some(&text), Some(attributes.as_opaque())) }
        .expect("text always fits an attributed string");
    unsafe { CTLine::with_attributed_string(&text) }
}

#[cfg(test)]
#[path = "searchable_test.rs"]
mod tests;
