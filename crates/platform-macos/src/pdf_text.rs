use std::io;

use nori_core::{
    crop::CropFrame,
    reflow::{TextLine, TextStyle, TextWord},
};
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSColor, NSColorSpace, NSFont, NSFontAttributeName, NSFontDescriptorSymbolicTraits,
    NSForegroundColorAttributeName,
};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect};
use objc2_core_graphics::CGRectApplyAffineTransform;
use objc2_foundation::{NSAttributedString, NSRange};
use objc2_pdf_kit::{PDFAnnotation, PDFPage, PDFSelection};

use crate::{
    pdf::{PdfFile, SHOWN},
    privacy::{ReadWord, read_words},
};

const FALLBACK_FONT: &str = "Helvetica";
const SCANNED_FONT: &str = "Arial";
const SCANNED_SIZE: f32 = 0.8;
const WIDE_GAP: f32 = 1.5;
const WIDEST_LETTER: f32 = 1.5;
const NEWLINE: u16 = b'\n' as u16;
const SPACE: u16 = b' ' as u16;

struct PageText {
    page: Retained<PDFPage>,
    text: Retained<NSAttributedString>,
    units: Vec<u16>,
    to_shown: CGAffineTransform,
    height: f64,
}

impl PdfFile {
    pub fn lines(&self, index: usize) -> io::Result<Vec<TextLine>> {
        autoreleasepool(|_| {
            let page = self.page(index)?;
            let (_, height) = self.page_points(index)?;
            let to_shown = unsafe { page.transformForBox(SHOWN) };
            let mut lines = filled_fields(&page, to_shown, height);
            let (selection, text) = unsafe {
                let everything = page.selectionForRect(page.boundsForBox(SHOWN));
                (everything, page.attributedString())
            };
            let (Some(selection), Some(text)) = (selection, text) else {
                return Ok(lines);
            };
            let units: Vec<_> = text.string().to_string().encode_utf16().collect();
            let text = PageText {
                page,
                text,
                units,
                to_shown,
                height,
            };
            let found = unsafe { selection.selectionsByLine() };
            lines.extend(found.iter().filter_map(|line| text.line(&line)));
            Ok(lines)
        })
    }

    pub fn read_lines(&self, index: usize) -> io::Result<Vec<TextLine>> {
        autoreleasepool(|_| {
            let (image, _) = self.render(index)?;
            let (width, height) = self.page_points(index)?;
            let words = read_words(&image)?;
            let lines = words.chunk_by(|word, _| !word.text.ends_with('\n'));
            Ok(lines
                .filter_map(|words| scanned_line(words, width as f32, height as f32))
                .collect())
        })
    }
}

impl PageText {
    fn line(&self, line: &PDFSelection) -> Option<TextLine> {
        let bounds = unsafe { line.boundsForPage(&self.page) };
        let frame = shown(bounds, self.to_shown, self.height);
        let mut words = Vec::new();
        for index in 0..unsafe { line.numberOfTextRangesOnPage(&self.page) } {
            let range = unsafe { line.rangeAtIndex_onPage(index, &self.page) };
            let end = (range.location + range.length).min(self.units.len());
            let mut start = range.location;
            while start < end {
                let next = self.word_end(start, end);
                self.add_word(start, next, frame, &mut words);
                start = next;
            }
        }
        (!words.is_empty()).then_some(TextLine { frame, words })
    }

    fn word_end(&self, start: usize, end: usize) -> usize {
        let style_end = start + self.styled(start).1;
        let space = self.units[start..end]
            .iter()
            .position(|unit| *unit == SPACE || *unit == NEWLINE);
        let spaces = space.map_or(end, |space| {
            let after = self.units[start + space..end]
                .iter()
                .position(|unit| *unit != SPACE && *unit != NEWLINE);
            after.map_or(end, |after| start + space + after)
        });
        spaces.min(style_end).min(end).max(start + 1)
    }

    fn add_word(&self, start: usize, end: usize, frame: CropFrame, words: &mut Vec<TextWord>) {
        let units = &self.units[start..end];
        let text: String = String::from_utf16_lossy(units)
            .chars()
            .filter(|letter| *letter == ' ' || !letter.is_control())
            .collect();
        let kept = units
            .iter()
            .rposition(|unit| *unit != SPACE && *unit != NEWLINE);
        let Some(kept) = kept else {
            if let Some(last) = words.last_mut()
                && !last.text.ends_with(' ')
                && !text.is_empty()
            {
                last.text.push(' ');
            }
            return;
        };
        let style = self.styled(start).0;
        let before = words.last().map(|word| word.right);
        let place = self.place_of(start, kept + 1, frame);
        let widest = (kept + 1) as f32 * style.size * WIDEST_LETTER;
        let start = place.map_or(before.unwrap_or(frame.x), |place| place.x);
        let right = place.map_or(start, |place| place.x + place.width);
        let left = start.max(right - widest);
        let is_apart = before.is_some_and(|before| left - before > style.size * WIDE_GAP);
        words.push(TextWord {
            text,
            style,
            left,
            right,
            is_apart,
        });
    }

    fn place_of(&self, start: usize, length: usize, line: CropFrame) -> Option<CropFrame> {
        let word = unsafe { self.page.selectionForRange(NSRange::new(start, length)) }?;
        let place = shown(
            unsafe { word.boundsForPage(&self.page) },
            self.to_shown,
            self.height,
        );
        let is_on_line = place.y < line.y + line.height && place.y + place.height > line.y;
        (place.width > 0.0 && is_on_line).then_some(place)
    }

    fn styled(&self, index: usize) -> (TextStyle, usize) {
        let mut range = NSRange::new(index, 1);
        let attributes = unsafe {
            self.text
                .attributesAtIndex_effectiveRange(index, &raw mut range)
        };
        let font = attributes
            .objectForKey(unsafe { NSFontAttributeName })
            .and_then(|font| font.downcast::<NSFont>().ok());
        let color = attributes
            .objectForKey(unsafe { NSForegroundColorAttributeName })
            .and_then(|color| color.downcast::<NSColor>().ok());
        let style = style_of(font.as_deref(), color.as_deref());
        (style, (range.location + range.length).saturating_sub(index))
    }
}

fn style_of(font: Option<&NSFont>, color: Option<&NSColor>) -> TextStyle {
    let traits = font.map(|font| font.fontDescriptor().symbolicTraits());
    let has = |wanted| traits.is_some_and(|traits| traits.contains(wanted));
    let color = color.and_then(|color| color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
    let part = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    TextStyle {
        font: font
            .and_then(NSFont::familyName)
            .map_or_else(|| FALLBACK_FONT.into(), |name| name.to_string()),
        size: font.map_or(12.0, |font| font.pointSize() as f32),
        is_bold: has(NSFontDescriptorSymbolicTraits::TraitBold),
        is_italic: has(NSFontDescriptorSymbolicTraits::TraitItalic),
        color: color.map_or([0; 3], |color| {
            [
                part(color.redComponent()),
                part(color.greenComponent()),
                part(color.blueComponent()),
            ]
        }),
    }
}

fn filled_fields(page: &PDFPage, to_shown: CGAffineTransform, height: f64) -> Vec<TextLine> {
    let annotations = unsafe { page.annotations() };
    annotations
        .iter()
        .filter_map(|field| filled_field(&field, to_shown, height))
        .collect()
}

fn filled_field(
    field: &PDFAnnotation,
    to_shown: CGAffineTransform,
    height: f64,
) -> Option<TextLine> {
    let kind = unsafe { field.r#type() }?.to_string();
    let is_written = matches!(kind.as_str(), "Widget" | "FreeText");
    if !is_written || unsafe { field.isPasswordField() } {
        return None;
    }
    let value = if kind == "Widget" {
        let field_type = unsafe { field.widgetFieldType() }.to_string();
        let is_text = field_type.ends_with("Tx") || field_type.ends_with("Ch");
        unsafe { field.widgetStringValue() }.filter(|_| is_text)
    } else {
        unsafe { field.contents() }
    }?
    .to_string();
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let frame = shown(unsafe { field.bounds() }, to_shown, height);
    let mut style = style_of(unsafe { field.font() }.as_deref(), None);
    if style.size < 1.0 {
        style.size = (frame.height * SCANNED_SIZE).clamp(6.0, 12.0);
    }
    (!text.is_empty()).then(|| TextLine {
        frame,
        words: vec![TextWord {
            text,
            style,
            left: frame.x,
            right: frame.x + frame.width,
            is_apart: false,
        }],
    })
}

fn scanned_line(words: &[ReadWord], width: f32, height: f32) -> Option<TextLine> {
    let places = words.iter().map(|word| CropFrame {
        x: word.place.left as f32 * width,
        y: (1.0 - word.place.bottom - word.place.height) as f32 * height,
        width: word.place.width as f32 * width,
        height: word.place.height as f32 * height,
    });
    let places: Vec<_> = places.collect();
    let frame = places.iter().copied().reduce(|all, place| {
        let (x, y) = (all.x.min(place.x), all.y.min(place.y));
        CropFrame {
            x,
            y,
            width: (all.x + all.width).max(place.x + place.width) - x,
            height: (all.y + all.height).max(place.y + place.height) - y,
        }
    })?;
    let style = TextStyle {
        font: SCANNED_FONT.into(),
        size: (frame.height * SCANNED_SIZE).round().max(6.0),
        ..TextStyle::default()
    };
    let mut before: Option<f32> = None;
    let words = words.iter().zip(places).map(|(word, place)| {
        let is_apart = before.is_some_and(|before| place.x - before > style.size * WIDE_GAP);
        before = Some(place.x + place.width);
        TextWord {
            text: word.text.replace('\n', " "),
            style: style.clone(),
            left: place.x,
            right: place.x + place.width,
            is_apart,
        }
    });
    Some(TextLine {
        frame,
        words: words.collect(),
    })
}

fn shown(bounds: CGRect, to_shown: CGAffineTransform, height: f64) -> CropFrame {
    let CGRect {
        origin: CGPoint { x, y },
        size,
    } = CGRectApplyAffineTransform(bounds, to_shown);
    CropFrame {
        x: x as f32,
        y: (height - y - size.height) as f32,
        width: size.width as f32,
        height: size.height as f32,
    }
}

#[cfg(test)]
#[path = "pdf_text_test.rs"]
mod tests;
