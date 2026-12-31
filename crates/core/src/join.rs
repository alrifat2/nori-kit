use crate::crop::{PixelRect, PixelSize};

const LONGEST: f64 = 16_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinDirection {
    SideBySide,
    Stacked,
}

impl JoinDirection {
    pub fn place(self, sizes: &[PixelSize]) -> (PixelSize, Vec<PixelRect>) {
        let split = |size: &PixelSize| match self {
            Self::SideBySide => (f64::from(size.width), f64::from(size.height)),
            Self::Stacked => (f64::from(size.height), f64::from(size.width)),
        };
        let shared = sizes.iter().map(|size| split(size).1).fold(1.0, f64::max);
        let total: f64 = sizes
            .iter()
            .map(|size| split(size).0 * shared / split(size).1)
            .sum();
        let scale = (LONGEST / total.max(shared)).min(1.0);
        let across = (shared * scale).round().max(1.0) as u32;
        let mut start = 0;
        let mut places = Vec::new();
        for size in sizes {
            let (along, side) = split(size);
            let along = (along * shared / side * scale).round().max(1.0) as u32;
            places.push(match self {
                Self::SideBySide => PixelRect {
                    x: start,
                    y: 0,
                    width: along,
                    height: across,
                },
                Self::Stacked => PixelRect {
                    x: 0,
                    y: start,
                    width: across,
                    height: along,
                },
            });
            start += along;
        }
        let whole = match self {
            Self::SideBySide => PixelSize {
                width: start,
                height: across,
            },
            Self::Stacked => PixelSize {
                width: across,
                height: start,
            },
        };
        (whole, places)
    }
}

#[cfg(test)]
#[path = "join_test.rs"]
mod tests;
