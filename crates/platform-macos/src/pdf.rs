use std::{cell::RefCell, io, path::Path};

use nori_core::{
    crop::{CropFrame, PixelSize},
    pages::PlacedPage,
};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGAffineTransformInvert, CGBitmapContextCreateImage, CGContext, CGImage,
};
use objc2_foundation::{NSCopying, NSData, NSString, NSURL};
use objc2_image_io::{CGImageDestination, kCGImageDestinationLossyCompressionQuality};
use objc2_pdf_kit::{
    PDFActionGoTo, PDFAnnotation, PDFDestination, PDFDisplayBox, PDFDocument,
    PDFDocumentPermissions, PDFOutline, PDFPage,
};

use crate::image::{QUALITY, encode_pixels, jpeg_data, screen_context};

const PAGE_DPI: f64 = 200.0;
const LONGEST_PAGE: f64 = 6000.0;
const POINTS_PER_INCH: f64 = 72.0;
pub(crate) const SHOWN: PDFDisplayBox = PDFDisplayBox::CropBox;

pub struct PdfFile {
    document: Retained<PDFDocument>,
    sources: RefCell<Vec<Retained<PDFDocument>>>,
}

enum Holder {
    Bookmark(Retained<PDFOutline>),
    Link(Retained<PDFAnnotation>),
}

struct Target {
    holder: Holder,
    from: Option<usize>,
    to: usize,
    point: CGPoint,
}

fn same_box(one: CGRect, other: CGRect) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    near(one.origin.x, other.origin.x)
        && near(one.origin.y, other.origin.y)
        && near(one.size.width, other.size.width)
        && near(one.size.height, other.size.height)
}

impl PdfFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidFilename)?;
        unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &url) }
            .map(Self::holding)
            .ok_or_else(|| io::Error::other("the PDF cannot be read"))
    }

    pub fn from_data(data: &[u8]) -> io::Result<Self> {
        let data = NSData::with_bytes(data);
        unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &data) }
            .map(Self::holding)
            .ok_or_else(|| io::Error::other("the PDF cannot be read"))
    }

    pub fn empty() -> Self {
        Self::holding(unsafe { PDFDocument::init(PDFDocument::alloc()) })
    }

    fn holding(document: Retained<PDFDocument>) -> Self {
        Self {
            document,
            sources: RefCell::default(),
        }
    }

    pub fn has_password(&self) -> bool {
        unsafe { self.document.isEncrypted() }
    }

    pub fn is_locked(&self) -> bool {
        unsafe { self.document.isLocked() }
    }

    pub fn accepts_password(&self, password: &str) -> bool {
        let was_locked = self.is_locked();
        let accepted = unsafe {
            self.document
                .unlockWithPassword(&NSString::from_str(password))
        };
        let is_owner =
            unsafe { self.document.permissionsStatus() } == PDFDocumentPermissions::Owner;
        accepted && (was_locked || is_owner)
    }

    pub fn page_count(&self) -> usize {
        unsafe { self.document.pageCount() }
    }

    pub(crate) fn page(&self, index: usize) -> io::Result<Retained<PDFPage>> {
        if index >= self.page_count() {
            return Err(io::Error::other("the page is missing"));
        }
        unsafe { self.document.pageAtIndex(index) }
            .ok_or_else(|| io::Error::other("the page cannot be read"))
    }

    pub fn page_points(&self, index: usize) -> io::Result<(f64, f64)> {
        let page = self.page(index)?;
        let (bounds, rotation) = unsafe { (page.boundsForBox(SHOWN), page.rotation()) };
        let (width, height) = (bounds.size.width, bounds.size.height);
        if !(width > 0.0 && height > 0.0) {
            return Err(io::Error::other("the page is empty"));
        }
        Ok(if rotation % 180 == 0 {
            (width, height)
        } else {
            (height, width)
        })
    }

    pub fn page_pixels(&self, index: usize) -> io::Result<PixelSize> {
        let (width, height) = self.page_points(index)?;
        let scale = (PAGE_DPI / POINTS_PER_INCH).min(LONGEST_PAGE / width.max(height));
        let pixels = |points: f64| (points * scale).round().max(1.0) as u32;
        Ok(PixelSize {
            width: pixels(width),
            height: pixels(height),
        })
    }

    pub fn text(&self, index: usize) -> io::Result<String> {
        let text = unsafe { self.page(index)?.string() };
        Ok(text.map_or_else(String::new, |text| text.to_string()))
    }

    pub fn has_text(&self, index: usize) -> io::Result<bool> {
        Ok(self.text(index)?.chars().any(char::is_alphanumeric))
    }

    pub fn is_trimmed(&self, index: usize) -> io::Result<bool> {
        let page = self.page(index)?;
        let (sheet, shown) = unsafe {
            (
                page.boundsForBox(PDFDisplayBox::MediaBox),
                page.boundsForBox(SHOWN),
            )
        };
        Ok(!same_box(sheet, shown))
    }

    pub fn preview(&self, index: usize, size: PixelSize) -> io::Result<Vec<u8>> {
        autoreleasepool(|_| {
            let mut bytes = vec![0; size.width as usize * size.height as usize * 4];
            self.draw_pixels(index, size, &mut bytes)?;
            Ok(bytes)
        })
    }

    pub(crate) fn render(&self, index: usize) -> io::Result<(CFRetained<CGImage>, PixelSize)> {
        let size = self.page_pixels(index)?;
        let mut bytes = vec![0; size.width as usize * size.height as usize * 4];
        let context = self.draw_pixels(index, size, &mut bytes)?;
        let image = CGBitmapContextCreateImage(Some(&context)).ok_or(io::ErrorKind::OutOfMemory)?;
        Ok((image, size))
    }

    fn draw_pixels(
        &self,
        index: usize,
        size: PixelSize,
        bytes: &mut [u8],
    ) -> io::Result<CFRetained<CGContext>> {
        let (width, height) = self.page_points(index)?;
        let context = screen_context(bytes, size.width as usize, size.height as usize)?;
        let whole = CGRect::new(
            CGPoint::ZERO,
            CGSize::new(size.width.into(), size.height.into()),
        );
        CGContext::set_rgb_fill_color(Some(&context), 1.0, 1.0, 1.0, 1.0);
        CGContext::fill_rect(Some(&context), whole);
        CGContext::scale_ctm(
            Some(&context),
            f64::from(size.width) / width,
            f64::from(size.height) / height,
        );
        self.draw(index, &context)?;
        Ok(context)
    }

    pub(crate) fn draw(&self, index: usize, context: &CGContext) -> io::Result<()> {
        let page = self.page(index)?;
        CGContext::save_g_state(Some(context));
        unsafe { page.drawWithBox_toContext(SHOWN, context) };
        CGContext::restore_g_state(Some(context));
        Ok(())
    }

    pub fn save_page_image(
        &self,
        index: usize,
        output: &Path,
        type_identifier: &str,
    ) -> io::Result<()> {
        autoreleasepool(|_| {
            let (image, _) = self.render(index)?;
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

    pub fn append(&self, other: &Self) -> io::Result<()> {
        autoreleasepool(|_| {
            let start = self.page_count();
            let targets = other.targets()?;
            let bookmarks = unsafe { other.document.outlineRoot() };
            for index in 0..other.page_count() {
                let page = other.page(index)?;
                unsafe { self.document.insertPage_atIndex(&page, start + index) };
            }
            for target in &targets {
                if let Holder::Link(_) = target.holder {
                    self.aim(target, Some(start + target.to))?;
                }
            }
            if let Some(bookmarks) = bookmarks {
                let root = unsafe { self.document.outlineRoot() }.unwrap_or_else(|| {
                    let root = unsafe { PDFOutline::init(PDFOutline::alloc()) };
                    unsafe { self.document.setOutlineRoot(Some(&root)) };
                    root
                });
                self.copy_bookmarks(&bookmarks, &root, &targets, start)?;
            }
            self.sources.borrow_mut().push(other.document.clone());
            Ok(())
        })
    }

    fn copy_bookmarks(
        &self,
        from: &PDFOutline,
        into: &PDFOutline,
        targets: &[Target],
        start: usize,
    ) -> io::Result<()> {
        for child in children(from) {
            let copy = unsafe { PDFOutline::init(PDFOutline::alloc()) };
            unsafe {
                copy.setLabel(child.label().as_deref());
                into.insertChild_atIndex(&copy, into.numberOfChildren());
            }
            let target = targets.iter().find(|target| match &target.holder {
                Holder::Bookmark(bookmark) => *bookmark == child,
                Holder::Link(_) => false,
            });
            if let Some(target) = target {
                let destination = self.destination(start + target.to, target.point)?;
                unsafe { copy.setDestination(Some(&destination)) };
            }
            self.copy_bookmarks(&child, &copy, targets, start)?;
        }
        Ok(())
    }

    pub fn arrange(&self, wanted: &[PlacedPage]) -> io::Result<()> {
        autoreleasepool(|_| {
            let count = self.page_count();
            let is_valid = !wanted.is_empty() && wanted.iter().all(|placed| placed.page < count);
            if !is_valid {
                return Err(io::Error::other("the page is missing"));
            }
            let targets = self.targets()?;
            let mut order: Vec<_> = (0..count).collect();
            for (place, placed) in wanted.iter().enumerate() {
                let current = order[place..]
                    .iter()
                    .position(|page| *page == placed.page)
                    .map(|found| found + place)
                    .ok_or_else(|| io::Error::other("a page is used twice"))?;
                if current != place {
                    order.swap(place, current);
                    unsafe {
                        self.document
                            .exchangePageAtIndex_withPageAtIndex(place, current)
                    };
                }
                if placed.turns > 0 {
                    let page = self.page(place)?;
                    let turned = unsafe { page.rotation() } + isize::from(placed.turns) * 90;
                    unsafe { page.setRotation(turned % 360) };
                }
            }
            let kept = &order[..wanted.len()];
            for target in &targets {
                if !kept.contains(&target.to) {
                    self.aim(target, None)?;
                }
            }
            for index in (wanted.len()..count).rev() {
                unsafe { self.document.removePageAtIndex(index) };
            }
            Ok(())
        })
    }

    pub fn single_page(&self, placed: PlacedPage) -> io::Result<Self> {
        autoreleasepool(|_| {
            let page = self.page(placed.page)?.copy();
            let turned = unsafe { page.rotation() } + isize::from(placed.turns) * 90;
            unsafe { page.setRotation(turned % 360) };
            let single = Self::empty();
            unsafe { single.document.insertPage_atIndex(&page, 0) };
            for annotation in unsafe { page.annotations() } {
                if link_destination(&annotation).is_some() {
                    unsafe { page.removeAnnotation(&annotation) };
                }
            }
            Ok(single)
        })
    }

    pub(crate) fn replace_page(&self, index: usize, other: &Self) -> io::Result<()> {
        let targets = self.targets()?;
        let page = other.page(0)?;
        unsafe {
            self.document.removePageAtIndex(index);
            self.document.insertPage_atIndex(&page, index);
        }
        for target in &targets {
            if target.to == index && target.from != Some(index) {
                self.aim(target, Some(index))?;
            }
        }
        self.sources.borrow_mut().push(other.document.clone());
        Ok(())
    }

    pub fn shown_to_page(&self, index: usize) -> io::Result<[f64; 6]> {
        let page = self.page(index)?;
        let place = CGAffineTransformInvert(unsafe { page.transformForBox(SHOWN) });
        Ok([place.a, place.b, place.c, place.d, place.tx, place.ty])
    }

    pub fn page_to_shown(&self, index: usize) -> io::Result<[f64; 6]> {
        let place = unsafe { self.page(index)?.transformForBox(SHOWN) };
        Ok([place.a, place.b, place.c, place.d, place.tx, place.ty])
    }

    pub fn pictures(&self, index: usize, frames: &[CropFrame]) -> io::Result<Vec<Vec<u8>>> {
        if frames.is_empty() {
            return Ok(Vec::new());
        }
        autoreleasepool(|_| {
            let (image, size) = self.render(index)?;
            let (width, height) = self.page_points(index)?;
            let across = f64::from(size.width) / width;
            let down = f64::from(size.height) / height;
            let cut = |frame: &CropFrame| {
                let part = CGRect::new(
                    CGPoint::new(f64::from(frame.x) * across, f64::from(frame.y) * down),
                    CGSize::new(
                        f64::from(frame.width) * across,
                        f64::from(frame.height) * down,
                    ),
                );
                let picture = CGImage::with_image_in_rect(Some(&image), part)
                    .ok_or_else(|| io::Error::other("the picture is outside the page"))?;
                Ok(jpeg_data(&picture, QUALITY)?.to_vec())
            };
            frames.iter().map(cut).collect()
        })
    }

    pub fn save(&self, output: &Path) -> io::Result<()> {
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
            if unsafe { self.document.writeToURL(&url) } {
                Ok(())
            } else {
                Err(io::Error::other("the PDF cannot be written"))
            }
        })
    }

    pub fn data(&self) -> io::Result<Vec<u8>> {
        autoreleasepool(|_| {
            unsafe { self.document.dataRepresentation() }
                .map(|data| data.to_vec())
                .ok_or_else(|| io::Error::other("the PDF cannot be written"))
        })
    }

    pub fn bookmarks(&self) -> io::Result<Vec<(String, usize)>> {
        let targets = self.targets()?;
        let bookmarks = targets.iter().filter_map(|target| match &target.holder {
            Holder::Bookmark(bookmark) => {
                let label = unsafe { bookmark.label() }?;
                Some((label.to_string(), target.to))
            }
            Holder::Link(_) => None,
        });
        Ok(bookmarks.collect())
    }

    pub fn links(&self) -> io::Result<Vec<(usize, usize)>> {
        let targets = self.targets()?;
        let links = targets.iter().filter_map(|target| match target.holder {
            Holder::Link(_) => Some((target.from?, target.to)),
            Holder::Bookmark(_) => None,
        });
        Ok(links.collect())
    }

    fn targets(&self) -> io::Result<Vec<Target>> {
        let mut targets = Vec::new();
        let mut waiting = unsafe { self.document.outlineRoot() }
            .map(|root| children(&root))
            .unwrap_or_default();
        waiting.reverse();
        while let Some(bookmark) = waiting.pop() {
            waiting.extend(children(&bookmark).into_iter().rev());
            if let Some(destination) = unsafe { bookmark.destination() } {
                let holder = Holder::Bookmark(bookmark);
                targets.extend(self.target(holder, None, &destination));
            }
        }
        for index in 0..self.page_count() {
            for annotation in unsafe { self.page(index)?.annotations() } {
                if let Some(destination) = link_destination(&annotation) {
                    let holder = Holder::Link(annotation);
                    targets.extend(self.target(holder, Some(index), &destination));
                }
            }
        }
        Ok(targets)
    }

    fn target(
        &self,
        holder: Holder,
        from: Option<usize>,
        destination: &PDFDestination,
    ) -> Option<Target> {
        let page = unsafe { destination.page() }?;
        let to = unsafe { self.document.indexForPage(&page) };
        (to < self.page_count()).then(|| Target {
            holder,
            from,
            to,
            point: unsafe { destination.point() },
        })
    }

    fn destination(&self, page: usize, point: CGPoint) -> io::Result<Retained<PDFDestination>> {
        let page = self.page(page)?;
        Ok(unsafe { PDFDestination::initWithPage_atPoint(PDFDestination::alloc(), &page, point) })
    }

    fn aim(&self, target: &Target, page: Option<usize>) -> io::Result<()> {
        let destination = page
            .map(|page| self.destination(page, target.point))
            .transpose()?;
        match (&target.holder, destination) {
            (Holder::Bookmark(bookmark), Some(destination)) => unsafe {
                bookmark.setDestination(Some(&destination));
            },
            (Holder::Bookmark(bookmark), None) => unsafe {
                if bookmark.numberOfChildren() == 0 {
                    bookmark.removeFromParent();
                } else {
                    bookmark.setDestination(None);
                }
            },
            (Holder::Link(link), Some(destination)) => unsafe {
                let action =
                    PDFActionGoTo::initWithDestination(PDFActionGoTo::alloc(), &destination);
                link.setAction(Some(&action));
            },
            (Holder::Link(link), None) => unsafe {
                if let Some(page) = link.page() {
                    page.removeAnnotation(link);
                }
            },
        }
        Ok(())
    }
}

fn children(outline: &PDFOutline) -> Vec<Retained<PDFOutline>> {
    let count = unsafe { outline.numberOfChildren() };
    (0..count)
        .filter_map(|index| unsafe { outline.childAtIndex(index) })
        .collect()
}

fn link_destination(annotation: &PDFAnnotation) -> Option<Retained<PDFDestination>> {
    let is_link = unsafe { annotation.r#type() }.is_some_and(|kind| kind.to_string() == "Link");
    if !is_link {
        return None;
    }
    let action = unsafe { annotation.action() }.and_then(|action| {
        let action = action.downcast::<PDFActionGoTo>().ok()?;
        Some(unsafe { action.destination() })
    });
    action.or_else(|| unsafe { annotation.destination() })
}

#[cfg(test)]
#[path = "pdf_test.rs"]
mod tests;
