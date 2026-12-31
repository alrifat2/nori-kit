use std::{io, path::Path};

use nori_core::privacy::PrivateArea;
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFMutableData, CFRetained, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGContext, CGDataConsumer, CGImage, CGPDFContextClose, CGPDFContextCreate,
    CGPDFContextCreateWithURL,
};

use crate::{
    image::{jpeg_image, open_image, upright_image},
    pdf::PdfFile,
    privacy::CleanImage,
};

const LONGEST_PHOTO_PAGE: f64 = 842.0;

pub struct PdfWriter(CFRetained<CGContext>);

impl PdfWriter {
    pub fn create(path: &Path) -> io::Result<Self> {
        let url = CFURL::from_file_path(path).ok_or(io::ErrorKind::InvalidFilename)?;
        unsafe { CGPDFContextCreateWithURL(Some(&url), std::ptr::null(), None) }
            .map(Self)
            .ok_or_else(|| io::Error::other("the PDF cannot be written"))
    }

    pub(crate) fn in_memory(data: &CFMutableData) -> io::Result<Self> {
        let consumer =
            CGDataConsumer::with_cf_data(Some(data)).ok_or(io::ErrorKind::OutOfMemory)?;
        unsafe { CGPDFContextCreate(Some(&consumer), std::ptr::null(), None) }
            .map(Self)
            .ok_or_else(|| io::Error::other("the PDF cannot be written"))
    }

    pub fn photo(&self, path: &Path) -> io::Result<()> {
        autoreleasepool(|_| {
            let (image, size) = upright_image(&*open_image(path)?)?;
            let (width, height) = (f64::from(size.width), f64::from(size.height));
            let scale = LONGEST_PHOTO_PAGE / width.max(height);
            self.picture(&image, (width * scale, height * scale))
        })
    }

    pub fn page(&self, file: &PdfFile, index: usize) -> io::Result<()> {
        autoreleasepool(|_| {
            self.draw(file.page_points(index)?, |context| {
                file.draw(index, context)
            })
        })
    }

    pub fn covered_page(
        &self,
        image: &CleanImage,
        areas: &[PrivateArea],
        points: (f64, f64),
    ) -> io::Result<()> {
        autoreleasepool(|_| self.picture(&*image.covered(areas)?, points))
    }

    fn picture(&self, image: &CGImage, points: (f64, f64)) -> io::Result<()> {
        let image = jpeg_image(image)?;
        self.draw(points, |context| {
            let whole = CGRect::new(CGPoint::ZERO, CGSize::new(points.0, points.1));
            CGContext::draw_image(Some(context), whole, Some(&image));
            Ok(())
        })
    }

    pub(crate) fn draw(
        &self,
        (width, height): (f64, f64),
        draw: impl FnOnce(&CGContext) -> io::Result<()>,
    ) -> io::Result<()> {
        let sheet = CGRect::new(CGPoint::ZERO, CGSize::new(width, height));
        unsafe { CGContext::begin_page(Some(&self.0), &sheet) };
        let drawn = draw(&self.0);
        CGContext::end_page(Some(&self.0));
        drawn
    }

    pub fn finish(self) {
        CGPDFContextClose(Some(&self.0));
    }
}

#[cfg(test)]
#[path = "pdf_writer_test.rs"]
mod tests;
