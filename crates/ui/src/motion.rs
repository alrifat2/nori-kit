use std::time::Duration;

pub const OPENING_TIME: Duration = Duration::from_millis(240);
pub const CLOSING_TIME: Duration = Duration::from_millis(180);
pub const CELEBRATION_TIME: Duration = Duration::from_millis(1100);
const GLYPH_TIME: Duration = Duration::from_millis(260);
const GLYPH_DELAY: Duration = Duration::from_millis(22);
const SPIN_TIME: Duration = Duration::from_millis(900);
const LOWEST_OPACITY: f32 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub scale: f32,
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Celebration {
    pub sweep: f32,
    pub check: f32,
    pub ripple: f32,
}

pub fn opening(elapsed: Duration) -> Pose {
    let time = fraction(elapsed, OPENING_TIME);
    Pose {
        scale: 0.6 + 0.4 * ease_out(time),
        opacity: (time * 2.0).clamp(LOWEST_OPACITY, 1.0),
    }
}

pub fn closing(elapsed: Duration) -> Pose {
    let time = fraction(elapsed, CLOSING_TIME);
    Pose {
        scale: 1.0 - 0.25 * time * time,
        opacity: 1.0 - time,
    }
}

pub fn glyph_scale(elapsed: Duration, slice: usize) -> f32 {
    let started = GLYPH_DELAY * slice as u32;
    overshoot(fraction(elapsed.saturating_sub(started), GLYPH_TIME))
}

pub fn glyphs_settled(elapsed: Duration, slices: usize) -> bool {
    elapsed >= GLYPH_TIME + GLYPH_DELAY * slices as u32
}

pub fn spin(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / SPIN_TIME.as_secs_f32()).fract()
}

pub fn celebration(elapsed: Duration) -> Celebration {
    let time = elapsed.as_secs_f32();
    let part = |start: f32, length: f32| ((time - start) / length).clamp(0.0, 1.0);
    Celebration {
        sweep: ease_out(part(0.0, 0.3)),
        check: ease_out(part(0.15, 0.3)),
        ripple: ease_out(part(0.25, 0.6)),
    }
}

fn fraction(elapsed: Duration, length: Duration) -> f32 {
    (elapsed.as_secs_f32() / length.as_secs_f32()).clamp(0.0, 1.0)
}

fn ease_out(time: f32) -> f32 {
    1.0 - (1.0 - time).powi(3)
}

fn overshoot(time: f32) -> f32 {
    const AMOUNT: f32 = 1.7;
    let left = time - 1.0;
    1.0 + (AMOUNT + 1.0) * left.powi(3) + AMOUNT * left.powi(2)
}

#[cfg(test)]
#[path = "motion_test.rs"]
mod tests;
