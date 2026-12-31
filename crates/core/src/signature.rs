use crate::crop::CropFrame;

const LEAST_STEP: f32 = 2.0;
const START_SHARE: f32 = 0.3;
const DATE_SHARE: f32 = 0.2;
const START_MARGIN: f32 = 0.08;
const SMALLEST: f32 = 24.0;
const GRAB_SLACK: f32 = 4.0;
const GAP: f32 = 12.0;

type Spot = (f32, f32);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    strokes: Vec<Vec<Spot>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    pub start: Spot,
    pub curves: Vec<InkCurve>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkCurve {
    pub first: Spot,
    pub second: Spot,
    pub end: Spot,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InkStyle {
    Pen(f32),
    Filled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
    pub strokes: Vec<InkStroke>,
    pub style: InkStyle,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkBounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl InkBounds {
    pub fn around(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

impl InkCurve {
    pub fn line(from: Spot, end: Spot) -> Self {
        Self {
            first: from,
            second: end,
            end,
        }
    }

    pub fn bend(from: Spot, control: Spot, end: Spot) -> Self {
        let toward = |spot: Spot| {
            (
                spot.0 + (control.0 - spot.0) * 2.0 / 3.0,
                spot.1 + (control.1 - spot.1) * 2.0 / 3.0,
            )
        };
        Self {
            first: toward(from),
            second: toward(end),
            end,
        }
    }
}

impl Signature {
    pub fn trimmed(
        strokes: Vec<InkStroke>,
        style: InkStyle,
        bounds: InkBounds,
        margin: f32,
    ) -> Self {
        let shift = |(x, y): Spot| (x - bounds.left + margin, y - bounds.top + margin);
        let strokes = strokes.into_iter().map(|stroke| InkStroke {
            start: shift(stroke.start),
            curves: stroke
                .curves
                .into_iter()
                .map(|curve| InkCurve {
                    first: shift(curve.first),
                    second: shift(curve.second),
                    end: shift(curve.end),
                })
                .collect(),
        });
        Self {
            strokes: strokes.collect(),
            style,
            width: bounds.right - bounds.left + margin * 2.0,
            height: bounds.bottom - bounds.top + margin * 2.0,
        }
    }
}

impl Drawing {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    pub fn start(&mut self, spot: Spot) {
        self.strokes.push(vec![spot]);
    }

    pub fn extend(&mut self, spot: Spot) {
        if let Some(stroke) = self.strokes.last_mut()
            && let Some(last) = stroke.last()
            && (spot.0 - last.0).hypot(spot.1 - last.1) >= LEAST_STEP
        {
            stroke.push(spot);
        }
    }

    pub fn undo(&mut self) {
        self.strokes.pop();
    }

    pub fn ink(&self) -> Vec<InkStroke> {
        self.strokes.iter().map(|spots| smooth(spots)).collect()
    }

    pub fn signature(&self, pen: f32) -> Option<Signature> {
        let spots = self.strokes.iter().flatten().map(|(x, y)| InkBounds {
            left: *x,
            top: *y,
            right: *x,
            bottom: *y,
        });
        let bounds = spots.reduce(InkBounds::around)?;
        let style = InkStyle::Pen(pen);
        Some(Signature::trimmed(self.ink(), style, bounds, pen))
    }
}

fn smooth(spots: &[Spot]) -> InkStroke {
    let start = spots.first().copied().unwrap_or_default();
    let middle = |a: Spot, b: Spot| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let last = spots.last().copied().unwrap_or_default();
    let mut from = start;
    let mut curves = Vec::new();
    for pair in spots.windows(2).skip(1) {
        let end = middle(pair[0], pair[1]);
        curves.push(InkCurve::bend(from, pair[0], end));
        from = end;
    }
    let end = if spots.len() == 1 {
        (last.0 + 0.1, last.1)
    } else {
        last
    };
    curves.push(InkCurve::bend(from, last, end));
    InkStroke { start, curves }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignatureGrip {
    Inside,
    Corner,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignatureSpot {
    page: CropFrame,
    frame: CropFrame,
}

impl SignatureSpot {
    pub fn new(page: CropFrame, signature: &Signature) -> Self {
        let ratio = signature.width / signature.height;
        let width = (page.width * START_SHARE).min(page.height * START_SHARE * ratio);
        let margin = page.width * START_MARGIN;
        let frame = CropFrame {
            x: page.x + page.width - margin - width,
            y: page.y + page.height - margin - width / ratio,
            width,
            height: width / ratio,
        };
        Self { page, frame }
    }

    pub fn for_date(page: CropFrame, date: &Signature) -> Self {
        let ratio = date.width / date.height;
        let width = (page.width * DATE_SHARE).min(page.height * DATE_SHARE * ratio);
        let margin = page.width * START_MARGIN;
        let frame = CropFrame {
            x: page.x + margin,
            y: page.y + page.height - margin - width / ratio,
            width,
            height: width / ratio,
        };
        Self { page, frame }
    }

    pub fn clear_of(self, others: &[Self]) -> Self {
        let (page, frame) = (self.page, self.frame);
        let across = (page.width / (frame.width + GAP)) as i32 + 1;
        let down = (page.height / (frame.height + GAP)) as i32 + 1;
        let columns = (0..=across).chain((1..=across).map(|column| -column));
        let places = columns.flat_map(|column| {
            let rows = (0..=down).chain((1..=down).map(|row| -row));
            rows.map(move |row| (column as f32, row as f32))
        });
        places
            .map(|(column, row)| {
                self.moved(-column * (frame.width + GAP), -row * (frame.height + GAP))
            })
            .find(|place| !others.iter().any(|other| place.touches(other)))
            .unwrap_or_else(|| self.moved(-GAP, -GAP))
    }

    fn touches(&self, other: &Self) -> bool {
        let (a, b) = (self.frame, other.frame);
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    }

    pub fn frame(&self) -> CropFrame {
        self.frame
    }

    pub fn share(&self) -> CropFrame {
        CropFrame {
            x: (self.frame.x - self.page.x) / self.page.width,
            y: (self.frame.y - self.page.y) / self.page.height,
            width: self.frame.width / self.page.width,
            height: self.frame.height / self.page.height,
        }
    }

    pub fn on_page(self, page: CropFrame) -> Self {
        let ratio = self.frame.width / self.frame.height;
        let share = self.share();
        let width = (share.width * page.width)
            .min(page.width)
            .min(page.height * ratio);
        let placed = Self {
            page,
            frame: CropFrame {
                x: page.x + share.x * page.width,
                y: page.y + share.y * page.height,
                width,
                height: width / ratio,
            },
        };
        placed.moved(0.0, 0.0)
    }

    pub fn reshaped(self, signature: &Signature) -> Self {
        let (page, frame) = (self.page, self.frame);
        let ratio = signature.width / signature.height;
        let width = frame.width.min(page.height * ratio);
        let height = width / ratio;
        let changed = Self {
            page,
            frame: CropFrame {
                x: frame.x + (frame.width - width) / 2.0,
                y: frame.y + (frame.height - height) / 2.0,
                width,
                height,
            },
        };
        changed.moved(0.0, 0.0)
    }

    pub fn rewritten(self, old: &Signature, new: &Signature) -> Self {
        let (page, frame) = (self.page, self.frame);
        let ratio = new.width / new.height;
        let width = (frame.width * new.width / old.width)
            .min(page.width)
            .min(page.height * ratio);
        let height = width / ratio;
        let changed = Self {
            page,
            frame: CropFrame {
                x: frame.x,
                y: frame.y + (frame.height - height) / 2.0,
                width,
                height,
            },
        };
        changed.moved(0.0, 0.0)
    }

    pub fn grip_at(&self, (x, y): Spot, reach: f32) -> Option<SignatureGrip> {
        let frame = self.frame;
        let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
        if (x - right).hypot(y - bottom) <= reach {
            return Some(SignatureGrip::Corner);
        }
        let inside = (frame.x - GRAB_SLACK..=right + GRAB_SLACK).contains(&x)
            && (frame.y - GRAB_SLACK..=bottom + GRAB_SLACK).contains(&y);
        inside.then_some(SignatureGrip::Inside)
    }

    pub fn moved(self, dx: f32, dy: f32) -> Self {
        let (page, frame) = (self.page, self.frame);
        let slide = |start: f32, first: f32, room: f32| start.clamp(first, first + room.max(0.0));
        Self {
            page,
            frame: CropFrame {
                x: slide(frame.x + dx, page.x, page.width - frame.width),
                y: slide(frame.y + dy, page.y, page.height - frame.height),
                ..frame
            },
        }
    }

    pub fn resized(self, dx: f32, dy: f32) -> Self {
        let (page, frame) = (self.page, self.frame);
        let ratio = frame.width / frame.height;
        let wanted = frame.width + (dx + dy * ratio) / 2.0;
        let most = (page.x + page.width - frame.x)
            .min((page.y + page.height - frame.y) * ratio)
            .min(page.width)
            .min(page.height * ratio);
        let width = wanted.max(SMALLEST).min(most.max(1.0));
        Self {
            page,
            frame: CropFrame {
                width,
                height: width / ratio,
                ..frame
            },
        }
    }
}

#[cfg(test)]
#[path = "signature_test.rs"]
mod tests;
