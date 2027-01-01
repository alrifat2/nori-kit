use std::{
    io,
    path::{Path, PathBuf},
};

use nori_core::{
    crop::{PixelRect, PixelSize, swaps_sides},
    crop_board::{CropEdit, Placement},
    join::JoinDirection,
};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFData, CFDictionary, CFMutableData, CFMutableDictionary, CFNumber, CFRetained, CFString,
    CFType, CFURL, CGAffineTransform, CGPoint, CGRect, CGSize, kCFBooleanTrue,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapInfo, CGColor,
    CGColorRenderingIntent, CGColorSpace, CGColorSpaceModel, CGContext, CGDataProvider, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGInterpolationQuality, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageDestination, CGImageSource, kCGImageDestinationBackgroundColor,
    kCGImageDestinationLossyCompressionQuality, kCGImageDestinationPreserveGainMap,
    kCGImagePropertyJFIFDictionary, kCGImagePropertyJFIFIsProgressive, kCGImagePropertyOrientation,
    kCGImagePropertyPixelHeight, kCGImagePropertyPixelWidth,
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceThumbnailMaxPixelSize,
};

pub(crate) const QUALITY: f64 = 0.9;
const HEIC_TYPE: &str = "public.heic";
pub(crate) const PNG_TYPE: &str = "public.png";
const AVIF_TYPE: &str = "public.avif";
const JPEG_TYPE: &str = "public.jpeg";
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

pub fn can_write(type_identifier: &str) -> bool {
    autoreleasepool(|_| {
        let kinds = unsafe { CGImageDestination::type_identifiers() };
        let kinds = unsafe { kinds.cast_unchecked::<CFString>() };
        kinds.iter().any(|kind| kind.to_string() == type_identifier)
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

pub fn is_upright(path: &Path) -> io::Result<bool> {
    autoreleasepool(|_| Ok(stored_layout(&*open_image(path)?)?.orientation == 1))
}

pub fn shown_size(path: &Path) -> io::Result<PixelSize> {
    autoreleasepool(|_| {
        let source = open_image(path)?;
        Ok(stored_layout(&source)?.shown())
    })
}

pub fn file_tile(path: &Path, size: PixelSize) -> io::Result<Vec<u8>> {
    tile(&*open_image(path)?, size)
}

pub fn data_tile(bytes: &[u8], size: PixelSize) -> io::Result<Vec<u8>> {
    let data = CFData::from_bytes(bytes);
    let source = unsafe { CGImageSource::with_data(&data, None) };
    tile(&*source.ok_or(io::ErrorKind::InvalidData)?, size)
}

fn tile(source: &CGImageSource, size: PixelSize) -> io::Result<Vec<u8>> {
    let shown = stored_layout(source)?.shown();
    let (width, height) = (shown.width as f32, shown.height as f32);
    let scale = (size.width as f32 / width).max(size.height as f32 / height);
    let placement = Placement {
        degrees: 0.0,
        scale,
        center: (size.width as f32 / 2.0, size.height as f32 / 2.0),
    };
    Preview::read(source, (width.max(height) * scale).ceil() as u32)?.draw(placement, size)
}

pub struct Preview {
    pixels: CFRetained<CGImage>,
    reduction: f32,
    opaque: bool,
}

impl Preview {
    pub fn load(path: &Path, longest_side: u32) -> io::Result<Self> {
        Self::read(&*open_image(path)?, longest_side)
    }

    fn read(source: &CGImageSource, longest_side: u32) -> io::Result<Self> {
        autoreleasepool(|_| {
            let shown = stored_layout(source)?.shown();
            let side = CFNumber::new_i64(longest_side.into());
            let options = unsafe {
                let yes: &CFType = kCFBooleanTrue
                    .expect("CoreFoundation provides true")
                    .as_ref();
                CFDictionary::<CFString, CFType>::from_slices(
                    &[
                        kCGImageSourceCreateThumbnailFromImageAlways,
                        kCGImageSourceCreateThumbnailWithTransform,
                        kCGImageSourceThumbnailMaxPixelSize,
                    ],
                    &[yes, yes, side.as_ref()],
                )
            };
            let image = unsafe {
                source.thumbnail_at_index(source.primary_image_index(), Some(options.as_opaque()))
            }
            .ok_or_else(|| io::Error::other("the image cannot be read"))?;
            let opaque = is_opaque(&image);
            let (width, height) = pixel_sides(&image);
            let mut bytes = vec![0; width * height * 4];
            let context = screen_context(&mut bytes, width, height)?;
            CGContext::draw_image(Some(&context), rect(0.0, 0.0, width, height), Some(&image));
            Ok(Self {
                pixels: CGBitmapContextCreateImage(Some(&context))
                    .ok_or(io::ErrorKind::OutOfMemory)?,
                reduction: shown.width.max(shown.height) as f32 / width.max(height) as f32,
                opaque,
            })
        })
    }

    pub fn draw(&self, placement: Placement, size: PixelSize) -> io::Result<Vec<u8>> {
        autoreleasepool(|_| {
            let (width, height) = (size.width as usize, size.height as usize);
            let mut bytes = vec![0; width * height * 4];
            let context = screen_context(&mut bytes, width, height)?;
            CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::Low);
            let placement = Placement {
                scale: placement.scale * self.reduction,
                ..placement
            };
            draw_placed(&context, &self.pixels, placement, size, 1);
            drop(context);
            if self.opaque {
                return Ok(bytes);
            }
            unpremultiply(&mut bytes);
            Ok(bytes)
        })
    }
}

pub fn crop_image(
    input: &Path,
    output: &Path,
    type_identifier: &str,
    edit: &CropEdit,
) -> io::Result<()> {
    autoreleasepool(|_| {
        let source = open_image(input)?;
        let layout = stored_layout(&source)?;
        if !edit.fits(layout.shown()) {
            return Err(io::Error::other("the crop is outside the image"));
        }
        let index = unsafe { source.primary_image_index() };
        let image = unsafe { source.image_at_index(index, None) }
            .ok_or_else(|| io::Error::other("the image cannot be read"))?;
        let plain_area = edit
            .plain_area(layout.shown())
            .filter(|_| layout.orientation == 1 || type_identifier != AVIF_TYPE);
        let cropped = match plain_area {
            Some(area) => {
                let stored = area.as_stored(layout.shown(), layout.orientation);
                let bounds = CGRect::new(
                    CGPoint::new(stored.x.into(), stored.y.into()),
                    CGSize::new(stored.width.into(), stored.height.into()),
                );
                CGImage::with_image_in_rect(Some(&image), bounds)
                    .ok_or_else(|| io::Error::other("the image cannot be cropped"))?
            }
            None => redrawn(&image, edit, layout.orientation)?,
        };
        let properties = unsafe {
            let properties = source.properties_at_index(index, None);
            CFMutableDictionary::new_copy(None, 0, properties.as_deref())
        }
        .ok_or(io::ErrorKind::OutOfMemory)?;
        let editable = unsafe { properties.cast_unchecked::<CFString, CFType>() };
        editable.set(
            unsafe { kCGImageDestinationLossyCompressionQuality },
            CFNumber::new_f64(QUALITY).as_ref(),
        );
        if plain_area.is_none() {
            editable.set(
                unsafe { kCGImagePropertyOrientation },
                CFNumber::new_i32(1).as_ref(),
            );
        }
        let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
        let kind = CFString::from_str(type_identifier);
        let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
        encode_pixels(&cropped, destination, &properties)
    })
}

pub fn join_images(
    inputs: &[PathBuf],
    output: &Path,
    type_identifier: &str,
    direction: JoinDirection,
) -> io::Result<()> {
    let sizes = inputs
        .iter()
        .map(|input| shown_size(input))
        .collect::<io::Result<Vec<_>>>()?;
    let (size, places) = direction.place(&sizes);
    autoreleasepool(|_| {
        let mut context = None;
        for (input, place) in inputs.iter().zip(places) {
            autoreleasepool(|_| {
                let (image, _) = upright_image(&*open_image(input)?)?;
                let context = match &context {
                    Some(context) => context,
                    None => {
                        context.insert(matching_context(&image, size, type_identifier != PNG_TYPE)?)
                    }
                };
                CGContext::set_interpolation_quality(Some(context), CGInterpolationQuality::High);
                let from_bottom = size.height - place.y - place.height;
                let bounds = rect(
                    place.x.into(),
                    from_bottom.into(),
                    place.width as usize,
                    place.height as usize,
                );
                CGContext::draw_image(Some(context), bounds, Some(&image));
                io::Result::Ok(())
            })?;
        }
        let image = CGBitmapContextCreateImage(context.as_deref())
            .ok_or_else(|| io::Error::other("the images cannot be joined"))?;
        let url = CFURL::from_file_path(output).ok_or(io::ErrorKind::InvalidFilename)?;
        let kind = CFString::from_str(type_identifier);
        let destination = unsafe { CGImageDestination::with_url(&url, &kind, 1, None) };
        encode_pixels(&image, destination, encoding_options(QUALITY).as_opaque())
    })
}

pub enum StoredImage<'a> {
    Jpeg(&'a [u8]),
    Samples {
        bytes: &'a [u8],
        size: PixelSize,
        channels: usize,
    },
}

pub struct ShrunkImage {
    pub jpeg: Vec<u8>,
    pub size: PixelSize,
    pub channels: usize,
}

pub fn shrink_stored_image(
    stored: &StoredImage,
    longest_side: u32,
    quality: f64,
) -> io::Result<ShrunkImage> {
    autoreleasepool(|_| {
        let image = stored_pixels(stored)?;
        let space = CGImage::color_space(Some(&image));
        let channels = match CGColorSpace::model(space.as_deref()) {
            CGColorSpaceModel::Monochrome => 1,
            CGColorSpaceModel::RGB => 3,
            _ => return Err(io::Error::other("these colors cannot be shrunk")),
        };
        let (width, height) = pixel_sides(&image);
        let scale = (f64::from(longest_side) / width.max(height) as f64).min(1.0);
        let side = |length: usize| ((length as f64 * scale).round() as usize).max(1);
        let (width, height) = (side(width), side(height));
        let alpha = if channels == 1 {
            CGImageAlphaInfo::None
        } else {
            CGImageAlphaInfo::NoneSkipLast
        };
        let context = unsafe {
            CGBitmapContextCreate(
                std::ptr::null_mut(),
                width,
                height,
                8,
                0,
                space.as_deref(),
                alpha.0,
            )
        }
        .ok_or_else(|| io::Error::other("the image cannot be redrawn"))?;
        CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
        CGContext::draw_image(Some(&context), rect(0.0, 0.0, width, height), Some(&image));
        let small = CGBitmapContextCreateImage(Some(&context)).ok_or(io::ErrorKind::OutOfMemory)?;
        Ok(ShrunkImage {
            jpeg: progressive_jpeg(&small, quality)?.to_vec(),
            size: PixelSize {
                width: width as u32,
                height: height as u32,
            },
            channels,
        })
    })
}

fn stored_pixels(stored: &StoredImage) -> io::Result<CFRetained<CGImage>> {
    let unreadable = || io::Error::other("the image cannot be read");
    match *stored {
        StoredImage::Jpeg(bytes) => {
            let data = CFData::from_bytes(bytes);
            let source = unsafe { CGImageSource::with_data(&data, None) }.ok_or_else(unreadable)?;
            unsafe { source.image_at_index(0, None) }.ok_or_else(unreadable)
        }
        StoredImage::Samples {
            bytes,
            size,
            channels,
        } => {
            let (width, height) = (size.width as usize, size.height as usize);
            let space = match channels {
                1 => CGColorSpace::new_device_gray(),
                3 => CGColorSpace::new_device_rgb(),
                _ => return Err(unreadable()),
            };
            if bytes.len() < width * height * channels {
                return Err(unreadable());
            }
            let data = CFData::from_bytes(bytes);
            let provider = CGDataProvider::with_cf_data(Some(&data));
            unsafe {
                CGImage::new(
                    width,
                    height,
                    8,
                    8 * channels,
                    width * channels,
                    space.as_deref(),
                    CGBitmapInfo(CGImageAlphaInfo::None.0),
                    provider.as_deref(),
                    std::ptr::null(),
                    true,
                    CGColorRenderingIntent::RenderingIntentDefault,
                )
            }
            .ok_or_else(unreadable)
        }
    }
}

fn progressive_jpeg(image: &CGImage, quality: f64) -> io::Result<CFRetained<CFMutableData>> {
    let data = CFMutableData::new(None, 0).ok_or(io::ErrorKind::OutOfMemory)?;
    let kind = CFString::from_static_str(JPEG_TYPE);
    let destination = unsafe { CGImageDestination::with_data(&data, &kind, 1, None) };
    let quality = CFNumber::new_f64(quality);
    let options = unsafe {
        let yes: &CFType = kCFBooleanTrue
            .expect("CoreFoundation provides true")
            .as_ref();
        let layout = CFDictionary::<CFString, CFType>::from_slices(
            &[kCGImagePropertyJFIFIsProgressive],
            &[yes],
        );
        CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImageDestinationLossyCompressionQuality,
                kCGImagePropertyJFIFDictionary,
            ],
            &[quality.as_ref(), layout.as_ref()],
        )
    };
    encode_pixels(image, destination, options.as_opaque())?;
    Ok(data)
}

pub(crate) fn jpeg_data(image: &CGImage, quality: f64) -> io::Result<CFRetained<CFMutableData>> {
    let data = CFMutableData::new(None, 0).ok_or(io::ErrorKind::OutOfMemory)?;
    let kind = CFString::from_static_str(JPEG_TYPE);
    let destination = unsafe { CGImageDestination::with_data(&data, &kind, 1, None) };
    encode_pixels(image, destination, encoding_options(quality).as_opaque())?;
    Ok(data)
}

pub(crate) fn jpeg_image(image: &CGImage) -> io::Result<CFRetained<CGImage>> {
    let data = jpeg_data(image, QUALITY)?;
    let provider = CGDataProvider::with_cf_data(Some(&data));
    unsafe {
        CGImage::with_jpeg_data_provider(
            provider.as_deref(),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or_else(|| io::Error::other("the image cannot be read"))
}

pub(crate) fn upright_image(
    source: &CGImageSource,
) -> io::Result<(CFRetained<CGImage>, PixelSize)> {
    let layout = stored_layout(source)?;
    let size = layout.shown();
    let stored = unsafe { source.image_at_index(source.primary_image_index(), None) }
        .ok_or_else(|| io::Error::other("the image cannot be read"))?;
    let image = if layout.orientation == 1 {
        stored
    } else {
        redrawn(&stored, &everything(size), layout.orientation)?
    };
    Ok((image, size))
}

pub(crate) fn everything(size: PixelSize) -> CropEdit {
    let area = PixelRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    };
    CropEdit::plain(area, size)
}

pub(crate) fn redrawn(
    image: &CGImage,
    edit: &CropEdit,
    orientation: u32,
) -> io::Result<CFRetained<CGImage>> {
    let context = matching_context(image, edit.size, is_opaque(image))?;
    let quality = if edit.degrees % 90.0 == 0.0 {
        CGInterpolationQuality::None
    } else {
        CGInterpolationQuality::High
    };
    CGContext::set_interpolation_quality(Some(&context), quality);
    draw_placed(&context, image, edit.placement(), edit.size, orientation);
    CGBitmapContextCreateImage(Some(&context)).ok_or_else(|| io::ErrorKind::OutOfMemory.into())
}

pub(crate) fn matching_context(
    image: &CGImage,
    size: PixelSize,
    opaque: bool,
) -> io::Result<CFRetained<CGContext>> {
    let colors = CGImage::color_space(Some(image))
        .filter(|space| {
            CGColorSpace::model(Some(space)) == CGColorSpaceModel::RGB && space.supports_output()
        })
        .or_else(|| CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })))
        .ok_or(io::ErrorKind::OutOfMemory)?;
    colored_context(image, size, opaque, &colors)
}

pub(crate) fn colored_context(
    image: &CGImage,
    size: PixelSize,
    opaque: bool,
    colors: &CGColorSpace,
) -> io::Result<CFRetained<CGContext>> {
    let alpha = if opaque {
        CGImageAlphaInfo::NoneSkipLast
    } else {
        CGImageAlphaInfo::PremultipliedLast
    };
    let (bits, order) = if CGImage::bits_per_component(Some(image)) > 8 {
        (16, CGImageByteOrderInfo::Order16Little)
    } else {
        (8, CGImageByteOrderInfo::OrderDefault)
    };
    unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            size.width as usize,
            size.height as usize,
            bits,
            0,
            Some(colors),
            alpha.0 | order.0,
        )
    }
    .ok_or_else(|| io::Error::other("the image cannot be redrawn"))
}

fn draw_placed(
    context: &CGContext,
    image: &CGImage,
    placement: Placement,
    size: PixelSize,
    orientation: u32,
) {
    let (x, y) = placement.center;
    let (sin, cos) = match placement.degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        degrees => f64::from(degrees).to_radians().sin_cos(),
    };
    let scale = f64::from(placement.scale);
    let context = Some(context);
    CGContext::concat_ctm(
        context,
        CGAffineTransform {
            a: cos * scale,
            b: -sin * scale,
            c: sin * scale,
            d: cos * scale,
            tx: x.into(),
            ty: f64::from(size.height) - f64::from(y),
        },
    );
    CGContext::concat_ctm(context, upright(orientation));
    let (width, height) = pixel_sides(image);
    let bounds = rect(-(width as f64) / 2.0, -(height as f64) / 2.0, width, height);
    CGContext::draw_image(context, bounds, Some(image));
}

fn upright(orientation: u32) -> CGAffineTransform {
    let (a, b, c, d) = match orientation {
        2 => (-1.0, 0.0, 0.0, 1.0),
        3 => (-1.0, 0.0, 0.0, -1.0),
        4 => (1.0, 0.0, 0.0, -1.0),
        5 => (0.0, -1.0, -1.0, 0.0),
        6 => (0.0, -1.0, 1.0, 0.0),
        7 => (0.0, 1.0, 1.0, 0.0),
        8 => (0.0, 1.0, -1.0, 0.0),
        _ => (1.0, 0.0, 0.0, 1.0),
    };
    CGAffineTransform {
        a,
        b,
        c,
        d,
        tx: 0.0,
        ty: 0.0,
    }
}

pub(crate) fn screen_context(
    bytes: &mut [u8],
    width: usize,
    height: usize,
) -> io::Result<CFRetained<CGContext>> {
    assert_eq!(bytes.len(), width * height * 4);
    let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    unsafe {
        CGBitmapContextCreate(
            bytes.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            colors.as_deref(),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
    }
    .ok_or_else(|| io::Error::other("the image cannot be drawn"))
}

pub(crate) fn unpremultiply(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
}

pub(crate) fn gray_image(
    shades: &mut [u8],
    width: usize,
    height: usize,
) -> io::Result<CFRetained<CGImage>> {
    assert_eq!(shades.len(), width * height);
    let gray = CGColorSpace::new_device_gray();
    let context = unsafe {
        CGBitmapContextCreate(
            shades.as_mut_ptr().cast(),
            width,
            height,
            8,
            width,
            gray.as_deref(),
            CGImageAlphaInfo::None.0,
        )
    }
    .ok_or(io::ErrorKind::OutOfMemory)?;
    CGBitmapContextCreateImage(Some(&context)).ok_or_else(|| io::ErrorKind::OutOfMemory.into())
}

pub(crate) fn is_opaque(image: &CGImage) -> bool {
    [
        CGImageAlphaInfo::None,
        CGImageAlphaInfo::NoneSkipFirst,
        CGImageAlphaInfo::NoneSkipLast,
    ]
    .contains(&CGImage::alpha_info(Some(image)))
}

fn pixel_sides(image: &CGImage) -> (usize, usize) {
    (CGImage::width(Some(image)), CGImage::height(Some(image)))
}

pub(crate) fn rect(x: f64, y: f64, width: usize, height: usize) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(width as f64, height as f64))
}

pub(crate) struct StoredLayout {
    pub(crate) size: PixelSize,
    pub(crate) orientation: u32,
}

impl StoredLayout {
    pub(crate) fn shown(&self) -> PixelSize {
        if swaps_sides(self.orientation) {
            PixelSize {
                width: self.size.height,
                height: self.size.width,
            }
        } else {
            self.size
        }
    }
}

pub(crate) fn stored_layout(source: &CGImageSource) -> io::Result<StoredLayout> {
    let properties = unsafe { source.properties_at_index(source.primary_image_index(), None) }
        .ok_or_else(|| io::Error::other("the image cannot be read"))?;
    let properties = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let number = |key: &CFString| {
        let value = properties.get(key)?;
        u32::try_from(value.downcast_ref::<CFNumber>()?.as_i64()?).ok()
    };
    let (width, height, orientation) = unsafe {
        (
            number(kCGImagePropertyPixelWidth),
            number(kCGImagePropertyPixelHeight),
            number(kCGImagePropertyOrientation),
        )
    };
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => Ok(StoredLayout {
            size: PixelSize { width, height },
            orientation: orientation.unwrap_or(1),
        }),
        _ => Err(io::Error::other("the image size is unknown")),
    }
}

pub(crate) fn encode_pixels(
    image: &CGImage,
    destination: Option<CFRetained<CGImageDestination>>,
    properties: &CFDictionary,
) -> io::Result<()> {
    let destination =
        destination.ok_or_else(|| io::Error::other("this image format cannot be written"))?;
    let written = unsafe {
        destination.add_image(image, Some(properties));
        destination.finalize()
    };
    if written {
        Ok(())
    } else {
        Err(io::Error::other("the image cannot be encoded"))
    }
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
    encode(source, destination, type_identifier, quality)
}

fn encode_in_memory(
    source: &CGImageSource,
    type_identifier: &str,
    quality: f64,
) -> io::Result<CFRetained<CFMutableData>> {
    let data = CFMutableData::new(None, 0).ok_or(io::ErrorKind::OutOfMemory)?;
    let kind = CFString::from_str(type_identifier);
    let destination = unsafe { CGImageDestination::with_data(&data, &kind, 1, None) };
    encode(source, destination, type_identifier, quality)?;
    Ok(data)
}

fn encode(
    source: &CGImageSource,
    destination: Option<CFRetained<CGImageDestination>>,
    type_identifier: &str,
    quality: f64,
) -> io::Result<()> {
    if type_identifier == AVIF_TYPE && stored_layout(source)?.orientation != 1 {
        let (image, _) = upright_image(source)?;
        let properties = upright_properties(source, quality)?;
        return encode_pixels(&image, destination, &properties);
    }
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

fn upright_properties(
    source: &CGImageSource,
    quality: f64,
) -> io::Result<CFRetained<CFMutableDictionary>> {
    let properties = unsafe {
        let properties = source.properties_at_index(source.primary_image_index(), None);
        CFMutableDictionary::new_copy(None, 0, properties.as_deref())
    }
    .ok_or(io::ErrorKind::OutOfMemory)?;
    let editable = unsafe { properties.cast_unchecked::<CFString, CFType>() };
    let (quality_key, orientation_key) = unsafe {
        (
            kCGImageDestinationLossyCompressionQuality,
            kCGImagePropertyOrientation,
        )
    };
    editable.set(quality_key, CFNumber::new_f64(quality).as_ref());
    editable.set(orientation_key, CFNumber::new_i32(1).as_ref());
    Ok(properties)
}

pub(crate) fn open_image(path: &Path) -> io::Result<CFRetained<CGImageSource>> {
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
