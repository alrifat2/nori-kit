use std::{fs::File, path::PathBuf};

use lopdf::{Document, ObjectId};
use nori_core::{
    crop::{CropFrame, PixelSize},
    output::{OutputNames, StagedOutputs},
    reflow::{TextLine, TextStyle, flow},
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::pdf::PdfFile;

use super::{
    counted, load, open_unlocked,
    page_marks::{Area, FontMark, PageMarks, moved},
};
use crate::docx::WordFile;

const SMALLEST_PICTURE: f32 = 12.0;
const BACKDROP: f32 = 0.6;
const COVERED: f32 = 0.1;
const MOST_DRAWINGS: usize = 5000;
const LONGEST_LOOK: f32 = 1000.0;
const FEW_WORDS: f32 = 0.03;
const SUBSTITUTE: &str = "Helvetica";

pub struct PdfToWord;

struct PageContent {
    lines: Vec<TextLine>,
    pictures: Vec<CropFrame>,
}

struct PageLook {
    pixels: Vec<u8>,
    size: PixelSize,
    scale: f32,
}

impl Tool for PdfToWord {
    fn id(&self) -> &str {
        "pdf-to-word"
    }

    fn name(&self) -> &str {
        "Convert"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        let mut names = OutputNames::default();
        let mut files: Vec<PlannedFile> = Vec::new();
        for input in inputs {
            if files.iter().any(|file| file.input == *input) {
                continue;
            }
            open_unlocked(input)?;
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(input, "docx"),
                estimated_bytes: None,
            });
        }
        Ok(Plan {
            summary: counted(files.len(), "PDF"),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        for (done, file) in plan.files.iter().enumerate() {
            let pdf = open_unlocked(&file.input)?;
            let document = load(&file.input).ok();
            let ids: Vec<_> = document.iter().flat_map(Document::page_iter).collect();
            let count = pdf.page_count();
            let mut word = WordFile::default();
            for page in 0..count {
                cancel.check()?;
                let source = document.as_ref().zip(ids.get(page).copied());
                add_page(&mut word, &pdf, page, source)
                    .map_err(|error| ToolError::io(&file.input, error))?;
                let share = (page + 1) as f32 / count as f32;
                progress((done as f32 + share) / plan.files.len() as f32);
            }
            let temporary = outputs.stage(&file.output)?;
            File::create(&temporary)
                .and_then(|output| word.save(output))
                .map_err(|error| ToolError::io(&file.output, error))?;
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

fn add_page(
    word: &mut WordFile,
    pdf: &PdfFile,
    page: usize,
    source: Option<(&Document, ObjectId)>,
) -> std::io::Result<()> {
    let (width, height) = pdf.page_points(page)?;
    let size = (width as f32, height as f32);
    let content = read_page(pdf, page, source, size)?;
    let pictures = pdf.pictures(page, &content.pictures)?;
    word.add_page(&flow(size, content.lines, &content.pictures), pictures);
    Ok(())
}

fn read_page(
    pdf: &PdfFile,
    page: usize,
    source: Option<(&Document, ObjectId)>,
    size: (f32, f32),
) -> std::io::Result<PageContent> {
    let marks = source.map(|(document, id)| PageMarks::read(document, id));
    let marks = marks.unwrap_or_default();
    let to_shown = pdf.page_to_shown(page)?;
    let whole = CropFrame {
        x: 0.0,
        y: 0.0,
        width: size.0,
        height: size.1,
    };
    let mut lines = pdf.lines(page)?;
    if lines.is_empty() {
        if PageLook::new(pdf, page, size)?.is_plain(whole) {
            return Ok(PageContent {
                lines,
                pictures: Vec::new(),
            });
        }
        lines = pdf.read_lines(page).unwrap_or_default();
        let is_picture = covered(whole, &lines) < FEW_WORDS;
        return Ok(PageContent {
            lines,
            pictures: is_picture.then_some(whole).into_iter().collect(),
        });
    }
    let fonts: Vec<_> = marks
        .fonts
        .into_iter()
        .map(|mark| {
            let (x, y) = moved((mark.x, mark.y), to_shown);
            FontMark {
                x,
                y: f64::from(size.1) - y,
                ..mark
            }
        })
        .collect();
    for line in &mut lines {
        name_fonts(line, &fonts);
    }
    let framed = |area: Area| {
        let corners = [
            (area.left, area.bottom),
            (area.right, area.bottom),
            (area.left, area.top),
            (area.right, area.top),
        ];
        let shown = Area::around(corners.map(|corner| moved(corner, to_shown)))?;
        let (left, right) = (shown.left.max(0.0), shown.right.min(size.0.into()));
        let (top, bottom) = (
            f64::from(size.1) - shown.top.min(size.1.into()),
            f64::from(size.1) - shown.bottom.max(0.0),
        );
        Some(CropFrame {
            x: left as f32,
            y: top as f32,
            width: (right - left) as f32,
            height: (bottom - top) as f32,
        })
    };
    let mut pictures = joined(marks.pictures.into_iter().filter_map(framed).collect());
    pictures.retain(|picture| {
        let covered = covered(*picture, &lines);
        let is_backdrop = covered > 0.0 && surface(*picture) > surface(whole) * BACKDROP;
        picture.width >= SMALLEST_PICTURE
            && picture.height >= SMALLEST_PICTURE
            && covered < COVERED
            && !is_backdrop
    });
    let mut drawings = marks.drawings;
    if drawings.len() > MOST_DRAWINGS {
        drawings = drawings
            .into_iter()
            .reduce(Area::with)
            .into_iter()
            .collect();
    }
    let is_clear = |drawing: &CropFrame| covered(*drawing, &lines) == 0.0;
    let drawings = drawings.into_iter().filter_map(framed).filter(is_clear);
    let mut drawings = joined(drawings.collect());
    drawings.retain(|drawing| {
        drawing.width >= SMALLEST_PICTURE && drawing.height >= SMALLEST_PICTURE && is_clear(drawing)
    });
    if !drawings.is_empty() {
        let look = PageLook::new(pdf, page, size)?;
        drawings.retain(|drawing| !look.is_plain(*drawing));
        pictures = joined(pictures.into_iter().chain(drawings).collect());
    }
    Ok(PageContent { lines, pictures })
}

impl PageLook {
    fn new(pdf: &PdfFile, page: usize, (width, height): (f32, f32)) -> std::io::Result<Self> {
        let scale = (LONGEST_LOOK / width.max(height)).min(1.0);
        let size = PixelSize {
            width: (width * scale).ceil().max(1.0) as u32,
            height: (height * scale).ceil().max(1.0) as u32,
        };
        Ok(Self {
            pixels: pdf.preview(page, size)?,
            size,
            scale,
        })
    }

    fn is_plain(&self, frame: CropFrame) -> bool {
        let edge = |place: f32, most: u32| ((place * self.scale).max(0.0) as u32).min(most);
        let PixelSize { width, height } = self.size;
        let (left, right) = (edge(frame.x, width), edge(frame.x + frame.width, width));
        let (top, bottom) = (edge(frame.y, height), edge(frame.y + frame.height, height));
        let mut colors = (top..bottom).flat_map(|row| {
            let start = (row * width + left) as usize * 4;
            let end = (row * width + right) as usize * 4;
            self.pixels[start..end].as_chunks::<4>().0
        });
        let first = colors.next();
        colors.all(|color| Some(color) == first)
    }
}

fn surface(frame: CropFrame) -> f32 {
    frame.width * frame.height
}

fn covered(picture: CropFrame, lines: &[TextLine]) -> f32 {
    let shared = lines.iter().map(|line| {
        let frame = line.frame;
        let across = (frame.x + frame.width).min(picture.x + picture.width);
        let down = (frame.y + frame.height).min(picture.y + picture.height);
        (across - frame.x.max(picture.x)).max(0.0) * (down - frame.y.max(picture.y)).max(0.0)
    });
    shared.sum::<f32>() / surface(picture).max(1.0)
}

fn joined(mut pictures: Vec<CropFrame>) -> Vec<CropFrame> {
    let touches = |a: CropFrame, b: CropFrame| {
        a.x <= b.x + b.width + 1.0
            && b.x <= a.x + a.width + 1.0
            && a.y <= b.y + b.height + 1.0
            && b.y <= a.y + a.height + 1.0
    };
    let mut joined: Vec<CropFrame> = Vec::new();
    while let Some(mut picture) = pictures.pop() {
        while let Some(index) = joined.iter().position(|other| touches(picture, *other)) {
            let other = joined.swap_remove(index);
            let (x, y) = (picture.x.min(other.x), picture.y.min(other.y));
            picture = CropFrame {
                x,
                y,
                width: (picture.x + picture.width).max(other.x + other.width) - x,
                height: (picture.y + picture.height).max(other.y + other.height) - y,
            };
        }
        joined.push(picture);
    }
    joined
}

fn name_fonts(line: &mut TextLine, marks: &[FontMark]) {
    let (top, bottom) = (line.frame.y, line.frame.y + line.frame.height);
    let marks: Vec<_> = marks
        .iter()
        .filter(|mark| (top..=bottom + 1.0).contains(&(mark.y as f32)))
        .collect();
    for word in &mut line.words {
        if word.style.font != SUBSTITUTE {
            continue;
        }
        let reach = f64::from(word.left + word.style.size * 0.15);
        let before = marks.iter().filter(|mark| mark.x <= reach);
        if let Some(mark) = before.max_by(|a, b| a.x.total_cmp(&b.x))
            && !mark.name.starts_with(SUBSTITUTE)
        {
            rename(&mut word.style, &mark.name);
        }
    }
}

fn rename(style: &mut TextStyle, name: &str) {
    let (family, look) = name.split_once(['-', ',']).unwrap_or((name, ""));
    let look = look.to_lowercase();
    let is_tex = name.starts_with("CM") && !family.chars().any(char::is_lowercase);
    let has = |looks: &[&str]| looks.iter().any(|wanted| look.contains(wanted));
    let is_kind = |kinds: &[&str]| is_tex && kinds.iter().any(|kind| name.starts_with(kind));
    style.is_bold = has(&["bold", "black", "heavy", "demi"]) || is_kind(&["CMB", "CMSSB"]);
    style.is_italic = has(&["italic", "oblique"]) || is_kind(&["CMTI", "CMSL", "CMMI"]);
    style.font = if is_kind(&["CMTT"]) {
        "Courier New".into()
    } else if is_kind(&["CMSS"]) {
        "Arial".into()
    } else if is_tex {
        "Times New Roman".into()
    } else {
        spaced(family.trim_end_matches("MT").trim_end_matches("PS"))
    };
}

fn spaced(family: &str) -> String {
    let mut name = String::new();
    let mut before = ' ';
    for letter in family.chars() {
        if before.is_lowercase() && letter.is_uppercase() {
            name.push(' ');
        }
        name.push(letter);
        before = letter;
    }
    name
}

#[cfg(test)]
#[path = "word_test.rs"]
mod tests;
