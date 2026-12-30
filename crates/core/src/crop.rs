#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    pub fn fits(&self, size: PixelSize) -> bool {
        let ends_inside = |start: u32, length: u32, limit: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= limit)
        };
        ends_inside(self.x, self.width, size.width) && ends_inside(self.y, self.height, size.height)
    }

    pub fn overlap(&self, other: &Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    pub fn joined(&self, other: &Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }

    pub fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    pub fn as_stored(&self, shown: PixelSize, orientation: u32) -> Self {
        let from_right = shown.width - self.x - self.width;
        let from_bottom = shown.height - self.y - self.height;
        let (x, y) = match orientation {
            2 => (from_right, self.y),
            3 => (from_right, from_bottom),
            4 => (self.x, from_bottom),
            5 => (self.y, self.x),
            6 => (self.y, from_right),
            7 => (from_bottom, from_right),
            8 => (from_bottom, self.x),
            _ => (self.x, self.y),
        };
        let (width, height) = if swaps_sides(orientation) {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

pub fn swaps_sides(orientation: u32) -> bool {
    (5..=8).contains(&orientation)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropShape {
    Free,
    Square,
    FourThree,
    SixteenNine,
}

impl CropShape {
    pub const ALL: [Self; 4] = [Self::Free, Self::Square, Self::FourThree, Self::SixteenNine];

    pub fn name(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Square => "1:1",
            Self::FourThree => "4:3",
            Self::SixteenNine => "16:9",
        }
    }

    pub fn ratio(self, size: PixelSize) -> Option<f32> {
        let landscape = match self {
            Self::Free => return None,
            Self::Square => 1.0,
            Self::FourThree => 4.0 / 3.0,
            Self::SixteenNine => 16.0 / 9.0,
        };
        Some(if size.height > size.width {
            1.0 / landscape
        } else {
            landscape
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropGrip {
    Inside,
    Edges { x: i8, y: i8 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CropFrame {
    pub fn largest((full_width, full_height): (f32, f32), ratio: Option<f32>) -> Self {
        let ratio = ratio.unwrap_or(full_width / full_height);
        let width = full_width.min(full_height * ratio);
        let height = full_height.min(full_width / ratio);
        Self {
            x: (full_width - width) / 2.0,
            y: (full_height - height) / 2.0,
            width,
            height,
        }
    }

    pub fn grip_at(&self, x: f32, y: f32, reach: f32) -> Option<CropGrip> {
        let side = |position: f32, start: f32, length: f32| {
            let (before, after) = (position - start, start + length - position);
            if before < -reach || after < -reach {
                None
            } else if before.min(after) > reach.min(length / 3.0) {
                Some(0)
            } else if before < after {
                Some(-1)
            } else {
                Some(1)
            }
        };
        let x = side(x, self.x, self.width)?;
        let y = side(y, self.y, self.height)?;
        Some(if (x, y) == (0, 0) {
            CropGrip::Inside
        } else {
            CropGrip::Edges { x, y }
        })
    }

    pub fn dragged(
        &self,
        grip: CropGrip,
        dx: f32,
        dy: f32,
        (full_width, full_height): (f32, f32),
        ratio: Option<f32>,
        smallest: f32,
    ) -> Self {
        let CropGrip::Edges { x, y } = grip else {
            return Self {
                x: (self.x + dx).min(full_width - self.width).max(0.0),
                y: (self.y + dy).min(full_height - self.height).max(0.0),
                ..*self
            };
        };
        let wanted_width = self.width + dx * f32::from(x);
        let wanted_height = self.height + dy * f32::from(y);
        let room_x = room(x, self.x, self.width, full_width);
        let room_y = room(y, self.y, self.height, full_height);
        let (width, height) = match ratio {
            None => (
                wanted_width.max(smallest).min(room_x),
                wanted_height.max(smallest).min(room_y),
            ),
            Some(ratio) => {
                let wanted = match (x, y) {
                    (0, _) => wanted_height * ratio,
                    (_, 0) => wanted_width,
                    _ => wanted_width.max(wanted_height * ratio),
                };
                let width = wanted
                    .max(smallest * ratio.max(1.0))
                    .min(room_x)
                    .min(room_y * ratio);
                (width, width / ratio)
            }
        };
        Self {
            x: placed(x, self.x, self.width, width),
            y: placed(y, self.y, self.height, height),
            width,
            height,
        }
    }

    pub fn to_pixels(&self, size: PixelSize) -> PixelRect {
        let span = |start: f32, length: f32, limit: u32| {
            let first = (start.round() as u32).min(limit - 1);
            let last = ((start + length).round() as u32).clamp(first + 1, limit);
            (first, last - first)
        };
        let (x, width) = span(self.x, self.width, size.width);
        let (y, height) = span(self.y, self.height, size.height);
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }
}

fn room(side: i8, start: f32, length: f32, limit: f32) -> f32 {
    match side {
        -1 => start + length,
        1 => limit - start,
        _ => {
            let middle = start + length / 2.0;
            2.0 * middle.min(limit - middle)
        }
    }
}

fn placed(side: i8, start: f32, old_length: f32, length: f32) -> f32 {
    match side {
        -1 => start + old_length - length,
        1 => start,
        _ => start + (old_length - length) / 2.0,
    }
}

#[cfg(test)]
#[path = "crop_test.rs"]
mod tests;
