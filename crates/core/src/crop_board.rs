use crate::crop::{CropFrame, CropGrip, PixelRect, PixelSize};

pub const STEEPEST: f32 = 45.0;
pub const CLOSEST: f32 = 8.0;
const SMALL_IMAGE: f32 = 320.0;
const SMALLEST_FRAME: f32 = 24.0;
const TOLERANCE: f32 = 0.01;

type Pair = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub degrees: f32,
    pub scale: f32,
    pub center: Pair,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropEdit {
    pub degrees: f32,
    pub center: Pair,
    pub size: PixelSize,
}

impl CropEdit {
    pub fn plain(area: PixelRect, image: PixelSize) -> Self {
        Self {
            degrees: 0.0,
            center: (
                image.width as f32 / 2.0 - area.x as f32,
                image.height as f32 / 2.0 - area.y as f32,
            ),
            size: PixelSize {
                width: area.width,
                height: area.height,
            },
        }
    }

    pub fn placement(&self) -> Placement {
        Placement {
            degrees: self.degrees,
            scale: 1.0,
            center: self.center,
        }
    }

    pub fn plain_area(&self, image: PixelSize) -> Option<PixelRect> {
        (self.degrees == 0.0 && self.fits(image)).then(|| PixelRect {
            x: (image.width as f32 / 2.0 - self.center.0).round() as u32,
            y: (image.height as f32 / 2.0 - self.center.1).round() as u32,
            width: self.size.width,
            height: self.size.height,
        })
    }

    pub fn fits(&self, image: PixelSize) -> bool {
        let (width, height) = (self.size.width as f32, self.size.height as f32);
        let limits = (image.width as f32 / 2.0, image.height as f32 / 2.0);
        let tolerance = if self.degrees % 90.0 == 0.0 {
            0.25
        } else {
            0.75
        };
        let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)];
        self.size.width > 0
            && self.size.height > 0
            && corners.into_iter().all(|corner| {
                let (x, y) = rotated(minus(corner, self.center), -self.degrees);
                x.abs() <= limits.0 + tolerance && y.abs() <= limits.1 + tolerance
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub image: Placement,
    pub frame: CropFrame,
}

impl Pose {
    pub fn toward(&self, other: &Self, done: f32) -> Self {
        let between = |from: f32, to: f32| from + (to - from) * done;
        Self {
            image: Placement {
                degrees: between(self.image.degrees, other.image.degrees),
                scale: between(self.image.scale, other.image.scale),
                center: (
                    between(self.image.center.0, other.image.center.0),
                    between(self.image.center.1, other.image.center.1),
                ),
            },
            frame: CropFrame {
                x: between(self.frame.x, other.frame.x),
                y: between(self.frame.y, other.frame.y),
                width: between(self.frame.width, other.frame.width),
                height: between(self.frame.height, other.frame.height),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropBoard {
    image: PixelSize,
    room: Pair,
    quarter_turns: i32,
    degrees: f32,
    ratio: Option<f32>,
    scale: f32,
    focus: Pair,
    frame: CropFrame,
}

impl CropBoard {
    pub fn new(image: PixelSize, room: Pair) -> Self {
        let mut board = Self {
            image,
            room,
            quarter_turns: 0,
            degrees: 0.0,
            ratio: None,
            scale: 0.0,
            focus: (0.0, 0.0),
            frame: CropFrame::largest(room, None),
        };
        board.scale = board.fitting_scale();
        board.frame = board.largest_frame(None);
        board
    }

    pub fn degrees(&self) -> f32 {
        self.degrees
    }

    pub fn zoom(&self) -> f32 {
        self.pose().image.scale / self.fitting_scale()
    }

    pub fn shown_size(&self) -> PixelSize {
        if self.quarter_turns % 2 == 0 {
            self.image
        } else {
            PixelSize {
                width: self.image.height,
                height: self.image.width,
            }
        }
    }

    pub fn pose(&self) -> Pose {
        let (width, height) = self.sides();
        let reach = extent((self.frame.width, self.frame.height), self.degrees);
        let scale = self.scale.max(reach.0 / width).max(reach.1 / height);
        let within = |value: f32, side: f32, reach: f32| {
            let limit = (side / 2.0 - reach / 2.0 / scale).max(0.0);
            value.clamp(-limit, limit)
        };
        let focus = (
            within(self.focus.0, width, reach.0),
            within(self.focus.1, height, reach.1),
        );
        let away = rotated((focus.0 * scale, focus.1 * scale), self.degrees);
        let center = minus(middle(&self.frame), away);
        let settled = self.settled(center, scale);
        let shift = minus(settled, center);
        Pose {
            image: Placement {
                degrees: self.degrees - 90.0 * self.quarter_turns as f32,
                scale,
                center: settled,
            },
            frame: CropFrame {
                x: self.frame.x + shift.0,
                y: self.frame.y + shift.1,
                ..self.frame
            },
        }
    }

    pub fn with_ratio(&self, ratio: Option<f32>) -> Self {
        let Some(shape) = ratio else {
            return Self {
                ratio: None,
                ..*self
            };
        };
        let image = self.pose().image;
        let from_center = minus((self.room.0 / 2.0, self.room.1 / 2.0), image.center);
        let focus = rotated(from_center, -self.degrees);
        Self {
            ratio,
            focus: (focus.0 / image.scale, focus.1 / image.scale),
            frame: self.largest_frame(Some(shape)),
            ..*self
        }
    }

    pub fn straightened(&self, degrees: f32) -> Self {
        Self {
            degrees: degrees.clamp(-STEEPEST, STEEPEST),
            ..*self
        }
    }

    pub fn is_rotated(&self) -> bool {
        self.placed_degrees() != 0.0
    }

    pub fn as_saved(&self) -> Self {
        let turns = self.quarter_turns;
        let missing = (-turns).rem_euclid(4);
        let level = (0..missing).fold(self.straightened(0.0), |board, _| board.turned());
        Self {
            quarter_turns: (turns + 1).div_euclid(4) * 4,
            ..level
        }
    }

    pub fn turned(&self) -> Self {
        let from = self.adopted(self.pose());
        let old_fit = from.fitting_scale();
        let mut board = Self {
            quarter_turns: from.quarter_turns + 1,
            ratio: from.ratio.map(|ratio| 1.0 / ratio),
            focus: (from.focus.1, -from.focus.0),
            ..from
        };
        let growth = board.fitting_scale() / old_fit;
        let (width, height) = (from.frame.height * growth, from.frame.width * growth);
        let shrink = (self.room.0 / width).min(self.room.1 / height).min(1.0);
        let (width, height) = (width * shrink, height * shrink);
        let growth = growth * shrink;
        let (x, y) = minus(middle(&from.frame), (self.room.0 / 2.0, self.room.1 / 2.0));
        board.scale = from.scale * growth;
        board.frame = CropFrame {
            x: (self.room.0 / 2.0 + y * growth - width / 2.0)
                .min(self.room.0 - width)
                .max(0.0),
            y: (self.room.1 / 2.0 - x * growth - height / 2.0)
                .min(self.room.1 - height)
                .max(0.0),
            width,
            height,
        };
        board
    }

    pub fn zoomed(&self, zoom: f32, anchor: Option<Pair>) -> Self {
        let pose = self.pose();
        let scale = self.fitting_scale() * zoom.clamp(1.0, CLOSEST);
        let anchor = anchor.unwrap_or(middle(&pose.frame));
        let growth = scale / pose.image.scale;
        let from_anchor = minus(pose.image.center, anchor);
        self.adopted(Pose {
            image: Placement {
                scale,
                center: (
                    anchor.0 + from_anchor.0 * growth,
                    anchor.1 + from_anchor.1 * growth,
                ),
                ..pose.image
            },
            ..pose
        })
    }

    pub fn panned(&self, dx: f32, dy: f32) -> Self {
        let mut pose = self.pose();
        let center = (pose.image.center.0 + dx, pose.image.center.1 + dy);
        pose.image.center = self.settled(center, pose.image.scale);
        self.adopted(pose)
    }

    pub fn grip_at(&self, x: f32, y: f32, reach: f32) -> Option<CropGrip> {
        self.pose().frame.grip_at(x, y, reach)
    }

    pub fn dragged(&self, grip: CropGrip, dx: f32, dy: f32) -> Self {
        let mut pose = self.pose();
        let smallest = SMALLEST_FRAME
            .max(pose.image.scale)
            .min(pose.frame.width)
            .min(pose.frame.height);
        let steps = if self.ratio.is_some() && grip != CropGrip::Inside {
            [(dx, dy), (0.0, 0.0)]
        } else {
            [(dx, 0.0), (0.0, dy)]
        };
        for (dx, dy) in steps.into_iter().filter(|step| *step != (0.0, 0.0)) {
            let wanted = pose
                .frame
                .dragged(grip, dx, dy, self.room, self.ratio, smallest);
            let done = self.share_inside(&pose, &wanted);
            let target = Pose {
                frame: wanted,
                ..pose
            };
            pose = pose.toward(&target, done);
        }
        self.adopted(pose)
    }

    pub fn edit(&self) -> CropEdit {
        let Pose { image, frame } = self.pose();
        if self.degrees == 0.0 {
            let shown = self.shown_size();
            let start = (
                (frame.x - image.center.0) / image.scale + shown.width as f32 / 2.0,
                (frame.y - image.center.1) / image.scale + shown.height as f32 / 2.0,
            );
            let area = CropFrame {
                x: start.0.max(0.0),
                y: start.1.max(0.0),
                width: frame.width / image.scale,
                height: frame.height / image.scale,
            }
            .to_pixels(shown);
            return CropEdit {
                degrees: self.placed_degrees(),
                ..CropEdit::plain(area, shown)
            };
        }
        let whole = |length: f32| (length / image.scale - 1.0).floor().max(1.0);
        let (width, height) = (whole(frame.width), whole(frame.height));
        let away = minus(image.center, middle(&frame));
        CropEdit {
            degrees: self.placed_degrees(),
            center: (
                width / 2.0 + away.0 / image.scale,
                height / 2.0 + away.1 / image.scale,
            ),
            size: PixelSize {
                width: width as u32,
                height: height as u32,
            },
        }
    }

    pub fn is_changed(&self) -> bool {
        let edit = self.edit();
        edit.degrees != 0.0 || edit.size != self.image
    }

    fn placed_degrees(&self) -> f32 {
        self.degrees - 90.0 * self.quarter_turns.rem_euclid(4) as f32
    }

    fn sides(&self) -> Pair {
        let size = self.shown_size();
        (size.width as f32, size.height as f32)
    }

    fn fitting_scale(&self) -> f32 {
        let (width, height) = self.sides();
        (self.room.0 / width)
            .min(self.room.1 / height)
            .min((SMALL_IMAGE / width.max(height)).max(1.0))
    }

    fn largest_frame(&self, ratio: Option<f32>) -> CropFrame {
        let (width, height) = self.sides();
        let scale = self.fitting_scale();
        let (width, height) = (width * scale, height * scale);
        let frame = CropFrame::largest((width, height), ratio);
        CropFrame {
            x: frame.x + (self.room.0 - width) / 2.0,
            y: frame.y + (self.room.1 - height) / 2.0,
            ..frame
        }
    }

    fn settled(&self, center: Pair, scale: f32) -> Pair {
        let (width, height) = self.sides();
        let covered = extent((width * scale, height * scale), self.degrees);
        let settle = |center: f32, covered: f32, room: f32| {
            let slack = ((covered - room) / 2.0).max(0.0);
            room / 2.0 + (center - room / 2.0).clamp(-slack, slack)
        };
        (
            settle(center.0, covered.0, self.room.0),
            settle(center.1, covered.1, self.room.1),
        )
    }

    fn adopted(&self, pose: Pose) -> Self {
        let away = minus(middle(&pose.frame), pose.image.center);
        let focus = rotated(away, -self.degrees);
        Self {
            scale: pose.image.scale,
            focus: (focus.0 / pose.image.scale, focus.1 / pose.image.scale),
            frame: pose.frame,
            ..*self
        }
    }

    fn share_inside(&self, pose: &Pose, wanted: &CropFrame) -> f32 {
        let (width, height) = self.sides();
        let limits = (
            width * pose.image.scale / 2.0 + TOLERANCE,
            height * pose.image.scale / 2.0 + TOLERANCE,
        );
        let seen = |corner: Pair| rotated(minus(corner, pose.image.center), -self.degrees);
        let mut share = 1.0_f32;
        for (from, to) in corners(&pose.frame).into_iter().zip(corners(wanted)) {
            let (from, to) = (seen(from), seen(to));
            for (from, to, limit) in [(from.0, to.0, limits.0), (from.1, to.1, limits.1)] {
                let (from, to) = if to < 0.0 { (-from, -to) } else { (from, to) };
                if to > limit && to > from {
                    share = share.min(((limit - from) / (to - from)).clamp(0.0, 1.0));
                }
            }
        }
        share
    }
}

fn rotated((x, y): Pair, degrees: f32) -> Pair {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

fn extent((width, height): Pair, degrees: f32) -> Pair {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    (width * cos + height * sin, width * sin + height * cos)
}

fn minus(from: Pair, other: Pair) -> Pair {
    (from.0 - other.0, from.1 - other.1)
}

fn middle(frame: &CropFrame) -> Pair {
    (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
}

fn corners(frame: &CropFrame) -> [Pair; 4] {
    let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
    [
        (frame.x, frame.y),
        (right, frame.y),
        (frame.x, bottom),
        (right, bottom),
    ]
}

#[cfg(test)]
#[path = "crop_board_test.rs"]
mod tests;
