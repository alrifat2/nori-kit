use std::f32::consts::TAU;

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

pub fn offset_at(angle: f32, radius: f32) -> (f32, f32) {
    (radius * angle.sin(), -radius * angle.cos())
}

#[cfg(test)]
#[path = "geometry_test.rs"]
mod tests;
