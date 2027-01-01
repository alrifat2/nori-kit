use std::{cell::Cell, ptr::NonNull};

use block2::RcBlock;
use nori_core::color::Color;
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};

pub fn pick_color(picked: impl FnOnce(Option<Color>) + 'static) {
    let picked = Cell::new(Some(picked));
    let chosen = RcBlock::new(move |color: *mut NSColor| {
        if let Some(picked) = picked.take() {
            let color = NonNull::new(color).and_then(|color| color_of(unsafe { color.as_ref() }));
            picked(color);
        }
    });
    unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&chosen) };
}

fn color_of(color: &NSColor) -> Option<Color> {
    let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(Color::from_shares(
        color.redComponent(),
        color.greenComponent(),
        color.blueComponent(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_as_srgb() {
        let orange = NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.5, 0.0, 1.0);
        assert_eq!(color_of(&orange).unwrap().hex(), "#FF8000");
        let white = NSColor::colorWithGenericGamma22White_alpha(1.0, 1.0);
        assert_eq!(color_of(&white).unwrap().hex(), "#FFFFFF");
    }
}
