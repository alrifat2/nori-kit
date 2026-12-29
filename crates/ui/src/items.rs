use crate::ring::RingItem;

macro_rules! item {
    ($label:literal, $icon:literal) => {
        RingItem {
            label: $label.into(),
            icon: include_bytes!(concat!("../assets/lucide/", $icon, ".svg")),
        }
    };
}

pub fn default_items() -> Vec<RingItem> {
    vec![
        item!("Convert", "replace"),
        item!("Compress", "shrink"),
        item!("Resize", "scaling"),
        item!("Rename", "text-cursor-input"),
        item!("Copy Text", "scan-text"),
        item!("Erase", "eraser"),
        item!("Share", "share"),
        item!("Trash", "trash-2"),
    ]
}
