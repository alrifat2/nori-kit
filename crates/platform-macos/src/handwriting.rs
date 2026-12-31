use std::ptr::NonNull;

use nori_core::signature::{InkBounds, InkCurve, InkStroke, InkStyle, Signature};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFRange, CFRetained, CFString, CGPoint, CGRect};
use objc2_core_graphics::{CGPath, CGPathElement, CGPathElementType};
use objc2_core_text::{CTFont, CTLine, CTRun, kCTFontAttributeName};

use crate::searchable::line_of;

const FONTS: [&str; 4] = [
    "SnellRoundhand",
    "SavoyeLetPlain",
    "SignPainter-HouseScript",
    "BradleyHandITCTT-Bold",
];
const PRINTED_FONT: &str = "Helvetica";
const SIZE: f64 = 100.0;
const MARGIN: f32 = 2.0;

type Spot = (f32, f32);

pub fn handwritten(name: &str) -> Vec<Signature> {
    let name = name.trim();
    if name.is_empty() {
        return Vec::new();
    }
    autoreleasepool(|_| {
        let fonts = FONTS.iter().filter_map(|font| installed(font));
        fonts
            .filter_map(|font| outline(&line_of(name, &font)))
            .collect()
    })
}

pub fn printed(text: &str) -> Option<Signature> {
    autoreleasepool(|_| {
        let font = installed(PRINTED_FONT)?;
        outline(&line_of(text, &font))
    })
}

fn installed(name: &str) -> Option<CFRetained<CTFont>> {
    let font = unsafe { CTFont::with_name(&CFString::from_str(name), SIZE, std::ptr::null()) };
    let found = unsafe { font.post_script_name() };
    (found.to_string() == name).then_some(font)
}

fn outline(line: &CTLine) -> Option<Signature> {
    let runs = unsafe { line.glyph_runs() };
    let runs = unsafe { runs.cast_unchecked::<CTRun>() };
    let mut strokes = Vec::new();
    let mut bounds: Option<InkBounds> = None;
    for run in runs.iter() {
        for (path, origin) in letters(&run) {
            let place = |x: f64, y: f64| ((origin.x + x) as f32, -(origin.y + y) as f32);
            let CGRect { origin: low, size } = CGPath::path_bounding_box(Some(&path));
            if !(size.width > 0.0 && size.height > 0.0) {
                continue;
            }
            let (left, bottom) = place(low.x, low.y);
            let (right, top) = place(low.x + size.width, low.y + size.height);
            let letter = InkBounds {
                left,
                top,
                right,
                bottom,
            };
            bounds = Some(bounds.map_or(letter, |bounds| bounds.around(letter)));
            strokes.extend(contours(&path, |spot| place(spot.x, spot.y)));
        }
    }
    Some(Signature::trimmed(
        strokes,
        InkStyle::Filled,
        bounds?,
        MARGIN,
    ))
}

fn letters(run: &CTRun) -> Vec<(CFRetained<CGPath>, CGPoint)> {
    let count = unsafe { run.glyph_count() }.max(0) as usize;
    let mut glyphs = vec![0; count];
    let mut places = vec![CGPoint::ZERO; count];
    let everything = CFRange {
        location: 0,
        length: 0,
    };
    let (Some(first_glyph), Some(first_place)) = (
        NonNull::new(glyphs.as_mut_ptr()),
        NonNull::new(places.as_mut_ptr()),
    ) else {
        return Vec::new();
    };
    unsafe {
        run.glyphs(everything, first_glyph);
        run.positions(everything, first_place);
    }
    let attributes = unsafe { run.attributes() };
    let attributes =
        unsafe { attributes.cast_unchecked::<CFString, objc2_core_foundation::CFType>() };
    let font = attributes.get(unsafe { kCTFontAttributeName });
    let Some(font) = font.and_then(|font| font.downcast::<CTFont>().ok()) else {
        return Vec::new();
    };
    let letters = glyphs.into_iter().zip(places);
    letters
        .filter_map(|(glyph, place)| {
            let path = unsafe { font.path_for_glyph(glyph, std::ptr::null()) }?;
            Some((path, place))
        })
        .collect()
}

fn contours(path: &CGPath, place: impl Fn(CGPoint) -> Spot) -> Vec<InkStroke> {
    let mut elements: Vec<(CGPathElementType, Vec<CGPoint>)> = Vec::new();
    unsafe {
        CGPath::apply(
            Some(path),
            (&raw mut elements).cast(),
            Some(collect_element),
        );
    }
    let mut strokes: Vec<InkStroke> = Vec::new();
    let mut from = Spot::default();
    for (kind, points) in elements {
        let spots: Vec<_> = points.into_iter().map(&place).collect();
        let curve = match (kind, &spots[..]) {
            (CGPathElementType::MoveToPoint, [start]) => {
                strokes.push(InkStroke {
                    start: *start,
                    curves: Vec::new(),
                });
                from = *start;
                continue;
            }
            (CGPathElementType::AddLineToPoint, [end]) => InkCurve::line(from, *end),
            (CGPathElementType::AddQuadCurveToPoint, [control, end]) => {
                InkCurve::bend(from, *control, *end)
            }
            (CGPathElementType::AddCurveToPoint, [first, second, end]) => InkCurve {
                first: *first,
                second: *second,
                end: *end,
            },
            _ => continue,
        };
        from = curve.end;
        if let Some(stroke) = strokes.last_mut() {
            stroke.curves.push(curve);
        }
    }
    strokes
}

unsafe extern "C-unwind" fn collect_element(
    elements: *mut std::ffi::c_void,
    element: NonNull<CGPathElement>,
) {
    let elements = unsafe { &mut *elements.cast::<Vec<(CGPathElementType, Vec<CGPoint>)>>() };
    let element = unsafe { element.as_ref() };
    let count = match element.r#type {
        CGPathElementType::MoveToPoint | CGPathElementType::AddLineToPoint => 1,
        CGPathElementType::AddQuadCurveToPoint => 2,
        CGPathElementType::AddCurveToPoint => 3,
        _ => 0,
    };
    let points = unsafe { std::slice::from_raw_parts(element.points.as_ptr(), count) };
    elements.push((element.r#type, points.to_vec()));
}

#[cfg(test)]
#[path = "handwriting_test.rs"]
mod tests;
