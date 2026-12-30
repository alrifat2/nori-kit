use std::{ops::Range, sync::LazyLock};

use cloakrs_core::{EntityType, RecognizerRegistry};
use regex::Regex;

use crate::crop::{PixelRect, PixelSize};

const TILE_SIDE: u32 = 3000;
const TILE_OVERLAP: u32 = 500;
const TEXT_MARGIN: f64 = 0.2;
const CODE_MARGIN: f64 = 0.2;
const FACE_RADII: (f64, f64) = (0.7, 0.82);
const FACE_RAISE: f64 = 0.15;
pub const SMEAR_SIDE: usize = 48;
const SMEAR_CELLS: usize = 6;
const SMEAR_SPREAD: f64 = 0.9;
const FACE_SHARE: f64 = 0.25;
const LINE_SHARE: f64 = 0.5;
const WORD_SHARE: f64 = 0.4;
const LEAST_CONFIDENCE: f64 = 0.5;
const WIDE: f64 = 2.0;

static DETECTORS: LazyLock<RecognizerRegistry> = LazyLock::new(cloakrs_locales::default_registry);

static SECRETS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\b(?:sk-[\w\-]{20,}|gh[pousr]_[A-Za-z0-9]{36,}|AKIA[0-9A-Z]{16}|eyJ[\w\-]+\.[\w\-]+\.[\w\-]+)",
        concat!(
            r"(?im)(?:\b|_)(?:password|passcode|passwd|pwd|passphrase|pin|cvv|card[ _\-]?number|cvc|ssn|social security",
            r"|passport|licen[cs]e|dob|date[ _\-]of[ _\-]birth|born|iban|swift|sort[ _\-]?code|routing|account|acct",
            r"|api[ _\-]?key|secret|token|address|phone|mobile|tel|serial|imei|member[ _\-]?id|patient[ _\-]?id)",
            r#"(?:[ _\-]?(?:number|no\.?|code|key|id))?["']?[ \t]*(?:[:=#][ \t]*)+(?P<value>\S.*)$"#
        ),
    ]
    .into_iter()
    .map(|pattern| Regex::new(pattern).expect("the pattern is valid"))
    .collect()
});

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrivateArea {
    Details(PixelRect),
    Face(Oval),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oval {
    pub center: (f64, f64),
    pub radii: (f64, f64),
    pub tilt: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoundBox {
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

pub fn private_text(line: &str) -> Vec<Range<usize>> {
    let secrets = SECRETS.iter().flat_map(|pattern| {
        pattern.captures_iter(line).filter_map(|captures| {
            captures
                .name("value")
                .or_else(|| captures.get(0))
                .map(|found| found.range())
        })
    });
    DETECTORS
        .scan_all(line)
        .into_iter()
        .filter(|found| {
            found.confidence.value() >= LEAST_CONFIDENCE
                && !matches!(found.entity_type, EntityType::Url | EntityType::Hostname)
        })
        .map(|found| {
            let end = found.span.start + line[found.span.start..found.span.end].trim_end().len();
            found.span.start..end
        })
        .chain(secrets)
        .collect()
}

pub fn surroundings(marked: PixelRect, size: PixelSize) -> PixelRect {
    let longest = f64::from(marked.width.max(marked.height));
    let shortest = f64::from(marked.width.min(marked.height));
    padded(marked, longest / shortest / 2.0, size)
}

pub struct Seen {
    pub faces: Vec<Oval>,
    pub lines: Vec<Vec<PixelRect>>,
    pub codes: Vec<PixelRect>,
}

pub fn hide_marked(marked: PixelRect, seen: &Seen, size: PixelSize) -> Vec<PrivateArea> {
    let faces: Vec<_> = seen
        .faces
        .iter()
        .filter(|face| {
            let enough = face
                .bounds(size)
                .is_some_and(|face| marked.area() as f64 >= FACE_SHARE * face.area() as f64);
            enough && holds(marked, face.center)
        })
        .collect();
    let codes = seen.codes.iter().filter(|code| {
        let shared = code.overlap(&marked).map_or(0, |part| part.area());
        shared as f64 >= LINE_SHARE * code.area().min(marked.area()) as f64
    });
    let details = seen
        .lines
        .iter()
        .filter_map(|words| marked_words(marked, words))
        .map(|words| padded(words, TEXT_MARGIN, size))
        .chain(codes.map(|code| padded(*code, CODE_MARGIN, size)))
        .filter(|details| {
            let middle = (
                f64::from(details.x) + f64::from(details.width) / 2.0,
                f64::from(details.y) + f64::from(details.height) / 2.0,
            );
            !faces
                .iter()
                .any(|face| face.distance(middle.0, middle.1) < 1.0)
        })
        .map(PrivateArea::Details);
    let hidden: Vec<_> = faces
        .iter()
        .map(|face| PrivateArea::Face(**face))
        .chain(details)
        .collect();
    if !hidden.is_empty() {
        return hidden;
    }
    let is_wide = f64::from(marked.width) >= WIDE * f64::from(marked.height);
    vec![if is_wide {
        PrivateArea::Details(marked)
    } else {
        PrivateArea::Face(Oval::inside(marked))
    }]
}

fn marked_words(marked: PixelRect, words: &[PixelRect]) -> Option<PixelRect> {
    let touched: Vec<_> = words
        .iter()
        .filter_map(|word| {
            let part = word.overlap(&marked)?;
            let lowest = LINE_SHARE * f64::from(word.height.min(marked.height));
            let share = f64::from(part.width) / f64::from(word.width);
            (f64::from(part.height) >= lowest).then_some((word, share))
        })
        .collect();
    let mostly = touched.iter().any(|(_, share)| *share >= WORD_SHARE);
    touched
        .into_iter()
        .filter(|(_, share)| !mostly || *share >= WORD_SHARE)
        .map(|(word, _)| *word)
        .reduce(|joined, word| joined.joined(&word))
}

fn padded(rect: PixelRect, margin: f64, size: PixelSize) -> PixelRect {
    let margin = (margin * f64::from(rect.width.min(rect.height))).ceil() as u32;
    let span = |start: u32, length: u32, limit: u32| {
        let first = start.saturating_sub(margin);
        (first, (start + length + margin).min(limit) - first)
    };
    let (x, width) = span(rect.x, rect.width, size.width);
    let (y, height) = span(rect.y, rect.height, size.height);
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

fn holds(area: PixelRect, (x, y): (f64, f64)) -> bool {
    let within = |position: f64, start: u32, length: u32| {
        (f64::from(start)..=f64::from(start + length)).contains(&position)
    };
    within(x, area.x, area.width) && within(y, area.y, area.height)
}

pub fn tiles(size: PixelSize) -> Vec<PixelRect> {
    let whole = PixelRect {
        x: 0,
        y: 0,
        width: size.width,
        height: size.height,
    };
    let mut tiles = vec![whole];
    if size.width.max(size.height) > TILE_SIDE {
        for (y, height) in spans(size.height) {
            for (x, width) in spans(size.width) {
                tiles.push(PixelRect {
                    x,
                    y,
                    width,
                    height,
                });
            }
        }
    }
    tiles
}

fn spans(length: u32) -> Vec<(u32, u32)> {
    let mut spans = Vec::new();
    let mut start = 0;
    while start + TILE_SIDE < length {
        spans.push((start, TILE_SIDE));
        start += TILE_SIDE - TILE_OVERLAP;
    }
    spans.push((start, length - start));
    spans
}

impl PrivateArea {
    pub fn bounds(&self, size: PixelSize) -> Option<PixelRect> {
        match self {
            Self::Details(rect) => Some(*rect),
            Self::Face(oval) => oval.bounds(size),
        }
    }

    pub fn switched(&self, size: PixelSize) -> Option<Self> {
        Some(match self {
            Self::Details(rect) => Self::Face(Oval::inside(*rect)),
            Self::Face(oval) => Self::Details(oval.bounds(size)?),
        })
    }

    pub fn text(found: FoundBox, tile: PixelRect) -> Option<Self> {
        covering(found, tile, TEXT_MARGIN).map(Self::Details)
    }

    pub fn code(found: FoundBox, tile: PixelRect) -> Option<Self> {
        covering(found, tile, CODE_MARGIN).map(Self::Details)
    }
}

impl FoundBox {
    pub fn pixels(self, tile: PixelRect) -> Option<PixelRect> {
        covering(self, tile, 0.0)
    }
}

impl Oval {
    pub fn face(found: FoundBox, tilt: f64, tile: PixelRect) -> Self {
        let width = found.width * f64::from(tile.width);
        let height = found.height * f64::from(tile.height);
        let x = (found.left + found.width / 2.0) * f64::from(tile.width);
        let y = (1.0 - found.bottom - found.height / 2.0) * f64::from(tile.height);
        let raise = FACE_RAISE * height;
        Self {
            center: (
                f64::from(tile.x) + x - raise * tilt.sin(),
                f64::from(tile.y) + y - raise * tilt.cos(),
            ),
            radii: (FACE_RADII.0 * width, FACE_RADII.1 * height),
            tilt,
        }
    }

    pub fn inside(rect: PixelRect) -> Self {
        let radii = (f64::from(rect.width) / 2.0, f64::from(rect.height) / 2.0);
        Self {
            center: (f64::from(rect.x) + radii.0, f64::from(rect.y) + radii.1),
            radii,
            tilt: 0.0,
        }
    }

    pub fn bounds(&self, size: PixelSize) -> Option<PixelRect> {
        let (sin, cos) = self.tilt.sin_cos();
        let across = (self.radii.0 * cos).hypot(self.radii.1 * sin);
        let down = (self.radii.0 * sin).hypot(self.radii.1 * cos);
        between(
            (self.center.0 - across, self.center.0 + across),
            (self.center.1 - down, self.center.1 + down),
            size,
        )
    }
}

impl Oval {
    fn distance(&self, x: f64, y: f64) -> f64 {
        let (sin, cos) = self.tilt.sin_cos();
        let (x, y) = (x - self.center.0, y - self.center.1);
        ((x * cos - y * sin) / self.radii.0).hypot((x * sin + y * cos) / self.radii.1)
    }

    pub fn smear(&self, area: PixelRect, pixels: &[u8]) -> Vec<u8> {
        assert_eq!(pixels.len(), SMEAR_SIDE * SMEAR_SIDE * 4);
        let place = |index: usize| (index as f64 + 0.5) / SMEAR_SIDE as f64;
        let mut cells = [[0.0; 5]; SMEAR_CELLS * SMEAR_CELLS];
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (column, row) = (index % SMEAR_SIDE, index / SMEAR_SIDE);
            let x = f64::from(area.x) + place(column) * f64::from(area.width);
            let y = f64::from(area.y) + place(row) * f64::from(area.height);
            let weight = (1.0 - self.distance(x, y).powi(2)).max(0.0);
            let cell = |index: usize| index * SMEAR_CELLS / SMEAR_SIDE;
            let sums = &mut cells[cell(row) * SMEAR_CELLS + cell(column)];
            for (sum, &channel) in sums.iter_mut().zip(pixel) {
                *sum += weight * f64::from(channel);
            }
            sums[4] += weight;
        }
        let mut smeared = Vec::with_capacity(pixels.len());
        for index in 0..SMEAR_SIDE * SMEAR_SIDE {
            let at = |index: usize| place(index) * SMEAR_CELLS as f64 - 0.5;
            let (x, y) = (at(index % SMEAR_SIDE), at(index / SMEAR_SIDE));
            let mut total = [0.0; 5];
            for (index, sums) in cells.iter().enumerate() {
                let across = (index % SMEAR_CELLS) as f64 - x;
                let down = (index / SMEAR_CELLS) as f64 - y;
                let reach = across.powi(2) + down.powi(2);
                let share = (-reach / (2.0 * SMEAR_SPREAD.powi(2))).exp();
                for (total, sum) in total.iter_mut().zip(sums) {
                    *total += share * sum;
                }
            }
            let weight = total[4].max(f64::MIN_POSITIVE);
            smeared.extend(total[..4].iter().map(|sum| (sum / weight).round() as u8));
        }
        smeared
    }
}

fn between(x: (f64, f64), y: (f64, f64), size: PixelSize) -> Option<PixelRect> {
    let inside = |(start, end): (f64, f64), length: u32| {
        let start = start.floor().max(0.0);
        let end = end.ceil().min(length.into());
        (end > start).then_some((start as u32, (end - start) as u32))
    };
    let (x, width) = inside(x, size.width)?;
    let (y, height) = inside(y, size.height)?;
    Some(PixelRect {
        x,
        y,
        width,
        height,
    })
}

fn covering(found: FoundBox, tile: PixelRect, margin: f64) -> Option<PixelRect> {
    let (width, height) = (f64::from(tile.width), f64::from(tile.height));
    let margin = margin * (found.width * width).min(found.height * height);
    let (left, top) = (
        found.left * width,
        (1.0 - found.bottom - found.height) * height,
    );
    let found = between(
        (left - margin, left + found.width * width + margin),
        (top - margin, top + found.height * height + margin),
        PixelSize {
            width: tile.width,
            height: tile.height,
        },
    )?;
    Some(PixelRect {
        x: tile.x + found.x,
        y: tile.y + found.y,
        ..found
    })
}

#[cfg(test)]
#[path = "privacy_test.rs"]
mod tests;
