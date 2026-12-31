use gpui::SharedString;
use nori_tools::images::convert::ImageFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingAction {
    Convert,
    Compress,
    Crop,
    Background,
    Privacy,
    AirDrop,
    More,
    Share,
    Trash,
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
            icon: Some(include_bytes!(concat!("../assets/", $icon, ".svg"))),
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
            ..item!("Convert", "lucide/arrow-left-right", Convert)
        },
        item!("Compress", "lucide/shrink", Compress),
        item!("Crop", "lucide/crop", Crop),
        item!("Background", "lucide/image-sparkles", Background),
        item!("Privacy", "lucide/hat-glasses", Privacy),
        item!("AirDrop", "airdrop", AirDrop),
        RingItem {
            options: vec![item!("Share", "lucide/share", Share)],
            ..item!("More", "lucide/circle-ellipsis", More)
        },
        item!("Trash", "lucide/trash-2", Trash),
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
