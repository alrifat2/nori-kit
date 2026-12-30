use crate::{
    crop::{CropFrame, PixelRect, PixelSize},
    privacy::PrivateArea,
};

const SAME_SHARE: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    area: PrivateArea,
    other: Option<PrivateArea>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrivacyBoard {
    size: PixelSize,
    frame: CropFrame,
    marks: Vec<Mark>,
}

impl PrivacyBoard {
    pub fn new(size: PixelSize, room: (f32, f32)) -> Self {
        Self {
            size,
            frame: CropFrame::largest(room, Some(size.width as f32 / size.height as f32)),
            marks: Vec::new(),
        }
    }

    pub fn image_frame(&self) -> CropFrame {
        self.frame
    }

    pub fn areas(&self) -> Vec<PrivateArea> {
        self.marks.iter().map(|mark| mark.area).collect()
    }

    pub fn holds(&self, (x, y): (f32, f32)) -> bool {
        let frame = &self.frame;
        (frame.x..=frame.x + frame.width).contains(&x)
            && (frame.y..=frame.y + frame.height).contains(&y)
    }

    pub fn highlight(&self, from: (f32, f32), to: (f32, f32)) -> CropFrame {
        let span = |from: f32, to: f32, start: f32, length: f32| {
            let first = from.min(to).clamp(start, start + length);
            (first, from.max(to).clamp(start, start + length) - first)
        };
        let (x, width) = span(from.0, to.0, self.frame.x, self.frame.width);
        let (y, height) = span(from.1, to.1, self.frame.y, self.frame.height);
        CropFrame {
            x,
            y,
            width,
            height,
        }
    }

    pub fn pixels(&self, shown: CropFrame) -> PixelRect {
        let scale = self.scale();
        CropFrame {
            x: (shown.x - self.frame.x) / scale,
            y: (shown.y - self.frame.y) / scale,
            width: shown.width / scale,
            height: shown.height / scale,
        }
        .to_pixels(self.size)
    }

    pub fn shown(&self, rect: PixelRect) -> CropFrame {
        let scale = self.scale();
        CropFrame {
            x: self.frame.x + rect.x as f32 * scale,
            y: self.frame.y + rect.y as f32 * scale,
            width: rect.width as f32 * scale,
            height: rect.height as f32 * scale,
        }
    }

    pub fn shown_mark(&self, index: usize) -> Option<CropFrame> {
        let bounds = self.marks.get(index)?.area.bounds(self.size)?;
        Some(self.shown(bounds))
    }

    pub fn mark_at(&self, (x, y): (f32, f32), reach: f32) -> Option<usize> {
        let touches = |index: &usize| {
            self.shown_mark(*index)
                .is_some_and(|mark| mark.grip_at(x, y, reach).is_some())
        };
        let smallness = |index: &usize| {
            let bounds = self.marks[*index].area.bounds(self.size);
            bounds.map_or(0, |bounds| bounds.area())
        };
        (0..self.marks.len()).filter(touches).min_by_key(smallness)
    }

    pub fn add(&mut self, areas: impl IntoIterator<Item = PrivateArea>) {
        for area in areas {
            self.add_one(area);
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.marks.len() {
            self.marks.remove(index);
        }
    }

    pub fn switch(&mut self, index: usize) {
        let size = self.size;
        if let Some(mark) = self.marks.get_mut(index)
            && let Some(other) = mark.other.or_else(|| mark.area.switched(size))
        {
            *mark = Mark {
                area: other,
                other: Some(mark.area),
            };
        }
    }

    fn add_one(&mut self, mut area: PrivateArea) {
        while let Some(index) = self
            .marks
            .iter()
            .position(|mark| self.is_same(&mark.area, &area))
        {
            match (self.marks[index].area, area) {
                (PrivateArea::Details(old), PrivateArea::Details(new)) => {
                    area = PrivateArea::Details(old.joined(&new));
                    self.marks.remove(index);
                }
                _ => return,
            }
        }
        self.marks.push(Mark { area, other: None });
    }

    fn is_same(&self, old: &PrivateArea, new: &PrivateArea) -> bool {
        if std::mem::discriminant(old) != std::mem::discriminant(new) {
            return false;
        }
        let (Some(old), Some(new)) = (old.bounds(self.size), new.bounds(self.size)) else {
            return false;
        };
        let shared = old.overlap(&new).map_or(0, |part| part.area());
        shared as f64 >= SAME_SHARE * old.area().min(new.area()) as f64
    }

    fn scale(&self) -> f32 {
        self.frame.width / self.size.width as f32
    }
}

#[cfg(test)]
#[path = "privacy_board_test.rs"]
mod tests;
