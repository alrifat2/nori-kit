use crate::crop::PixelSize;

const SMALLEST_SIDE: f64 = 4.0;
const LONGEST_VIDEO_SIDE: f64 = 4096.0;
const MOST_VIDEO_PIXELS: f64 = 4096.0 * 2304.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    pub fn between(from: (f64, f64), to: (f64, f64)) -> Self {
        Self {
            x: from.0.min(to.0),
            y: from.1.min(to.1),
            width: (from.0 - to.0).abs(),
            height: (from.1 - to.1).abs(),
        }
    }

    pub fn holds(&self, (x, y): (f64, f64)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    pub fn is_big_enough(&self) -> bool {
        self.width >= SMALLEST_SIDE && self.height >= SMALLEST_SIDE
    }

    pub fn inside(&self, width: f64, height: f64) -> Option<Self> {
        let (left, top) = (self.x.max(0.0), self.y.max(0.0));
        let right = (self.x + self.width).min(width);
        let bottom = (self.y + self.height).min(height);
        (right > left && bottom > top).then(|| Self::between((left, top), (right, bottom)))
    }

    pub fn moved(&self, x: f64, y: f64) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..*self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenWindow {
    pub id: u32,
    pub frame: Frame,
}

pub fn window_at(front_to_back: &[ScreenWindow], point: (f64, f64)) -> Option<ScreenWindow> {
    front_to_back
        .iter()
        .copied()
        .find(|window| window.frame.holds(point))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureKind {
    Area,
    Window,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CaptureTarget {
    Area { display: u32, frame: Frame },
    Window { id: u32 },
    Screen { display: u32 },
}

pub fn picture_size(width: f64, height: f64, scale: f64) -> PixelSize {
    let side = |length: f64| (length * scale).round().max(1.0) as u32;
    PixelSize {
        width: side(width),
        height: side(height),
    }
}

pub fn video_size(width: f64, height: f64, scale: f64) -> PixelSize {
    let (width, height) = (width * scale, height * scale);
    let shrink = (LONGEST_VIDEO_SIDE / width.max(height))
        .min((MOST_VIDEO_PIXELS / (width * height)).sqrt())
        .min(1.0);
    let side = |length: f64| ((length * shrink / 2.0).floor().max(1.0) * 2.0) as u32;
    PixelSize {
        width: side(width),
        height: side(height),
    }
}

pub fn clock(seconds: u64) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes < 60 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
#[path = "capture_test.rs"]
mod tests;
