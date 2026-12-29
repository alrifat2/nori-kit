use gpui::SharedString;
use nori_tools_images::convert::ImageFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingAction {
    Convert,
    ComingSoon,
    ConvertTo(ImageFormat),
    Undo,
    Done,
}

#[derive(Debug, Clone)]
pub struct RingItem {
    pub label: SharedString,
    pub icon: Option<&'static [u8]>,
    pub action: RingAction,
}

macro_rules! item {
    ($label:literal, $icon:literal, $action:ident) => {
        RingItem {
            label: $label.into(),
            icon: Some(include_bytes!(concat!("../assets/lucide/", $icon, ".svg"))),
            action: RingAction::$action,
        }
    };
}

pub fn default_items() -> Vec<RingItem> {
    vec![
        item!("Convert", "replace", Convert),
        item!("Compress", "shrink", ComingSoon),
        item!("Resize", "scaling", ComingSoon),
        item!("Rename", "text-cursor-input", ComingSoon),
        item!("Copy Text", "scan-text", ComingSoon),
        item!("Erase", "eraser", ComingSoon),
        item!("Share", "share", ComingSoon),
        item!("Trash", "trash-2", ComingSoon),
    ]
}

pub fn format_items(formats: impl IntoIterator<Item = ImageFormat>) -> Vec<RingItem> {
    formats
        .into_iter()
        .map(|format| RingItem {
            label: format.name().into(),
            icon: None,
            action: RingAction::ConvertTo(format),
        })
        .collect()
}

pub fn finished_items() -> Vec<RingItem> {
    vec![item!("Done", "check", Done), item!("Undo", "undo-2", Undo)]
}
