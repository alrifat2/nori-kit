use gpui::SharedString;
use nori_tools::images::convert::ImageFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingAction {
    Convert,
    Compress,
    Crop,
    Background,
    Privacy,
    Trash,
    ComingSoon,
    ConvertTo(ImageFormat),
}

#[derive(Debug, Clone)]
pub struct RingItem {
    pub label: SharedString,
    pub icon: Option<&'static [u8]>,
    pub action: RingAction,
    pub options: Vec<RingItem>,
}

macro_rules! item {
    ($label:literal, $icon:literal, $action:ident) => {
        RingItem {
            label: $label.into(),
            icon: Some(include_bytes!(concat!("../assets/lucide/", $icon, ".svg"))),
            action: RingAction::$action,
            options: Vec::new(),
        }
    };
}

pub fn default_items() -> Vec<RingItem> {
    vec![
        RingItem {
            options: ImageFormat::available()
                .into_iter()
                .map(format_item)
                .collect(),
            ..item!("Convert", "arrow-left-right", Convert)
        },
        item!("Compress", "shrink", Compress),
        item!("Crop", "crop", Crop),
        item!("Background", "image-sparkles", Background),
        item!("Privacy", "hat-glasses", Privacy),
        item!("Erase", "eraser", ComingSoon),
        item!("Share", "share", ComingSoon),
        item!("Trash", "trash-2", Trash),
    ]
}

fn format_item(format: ImageFormat) -> RingItem {
    text_item(format.name(), RingAction::ConvertTo(format))
}

fn text_item(label: &'static str, action: RingAction) -> RingItem {
    RingItem {
        label: label.into(),
        icon: None,
        action,
        options: Vec::new(),
    }
}
