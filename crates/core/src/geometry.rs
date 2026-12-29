use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub slices: usize,
}

impl Ring {
    pub fn slice_at(&self, dx: f32, dy: f32) -> Option<usize> {
        let distance = dx.hypot(dy);
        if self.slices == 0 || distance < self.inner_radius || distance > self.outer_radius {
            return None;
        }
        let step = TAU / self.slices as f32;
        let angle = dx.atan2(-dy).rem_euclid(TAU);
        Some((angle / step) as usize % self.slices)
    }

    pub fn slice_angles(&self, slice: usize) -> (f32, f32) {
        let step = TAU / self.slices as f32;
        let start = step * slice as f32;
        (start, start + step)
    }

    pub fn slice_center(&self, slice: usize) -> (f32, f32) {
        let (start, end) = self.slice_angles(slice);
        offset_at(
            (start + end) / 2.0,
            (self.inner_radius + self.outer_radius) / 2.0,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fan {
    pub middle: f32,
    pub orbit: f32,
    pub radius: f32,
    pub gap: f32,
    pub reach: f32,
    pub count: usize,
}

impl Fan {
    pub fn step(&self) -> f32 {
        2.0 * ((self.radius + self.gap / 2.0) / self.orbit).asin()
    }

    pub fn angle(&self, option: usize) -> f32 {
        self.middle + self.step() * (option as f32 - self.last() / 2.0)
    }

    pub fn option_at(&self, dx: f32, dy: f32) -> Option<usize> {
        if (dx.hypot(dy) - self.orbit).abs() > self.reach {
            return None;
        }
        let turn = (dx.atan2(-dy) - self.middle + PI).rem_euclid(TAU) - PI;
        let option = (turn / self.step() + self.last() / 2.0).round();
        (option >= 0.0 && option < self.count as f32).then_some(option as usize)
    }

    fn last(&self) -> f32 {
        self.count as f32 - 1.0
    }
}

pub fn keep_inside(center: f64, radius: f64, length: f64) -> f64 {
    if length < radius * 2.0 {
        length / 2.0
    } else {
        center.clamp(radius, length - radius)
    }
}

pub fn offset_at(angle: f32, radius: f32) -> (f32, f32) {
    (radius * angle.sin(), -radius * angle.cos())
}

#[cfg(test)]
#[path = "geometry_test.rs"]
mod tests;
