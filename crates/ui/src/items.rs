use gpui::SharedString;
use nori_core::{
    capture::CaptureKind, context::DropContext, join::JoinDirection, json_text::JsonStyle,
};
use nori_tools::{data::convert::TableFormat, images::convert::ImageFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UtilityAction {
    Screenshot(CaptureKind),
    Record(CaptureKind),
    Clipboard,
    Color,
    CleanKeyboard,
    CleanScreen,
    Wifi,
    ScanCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingAction {
    Convert,
    Compress,
    Crop,
    Background,
    Combine,
    Merge,
    Split,
    Edit,
    Sign,
    Privacy,
    AirDrop,
    More,
    Share,
    Searchable,
    Password,
    Trash,
    ConvertTo(ImageFormat),
    ConvertToPdf,
    ConvertToWord,
    ConvertToText,
    ConvertToHtml,
    ConvertToTable(TableFormat),
    Format,
    FormatJson(JsonStyle),
    Zip,
    ZipPlain,
    ZipLocked,
    Unzip,
    LookInside,
    Rename,
    Duplicates,
    CombineToPdf,
    Join(JoinDirection),
    Utility(UtilityAction),
}

#[derive(Debug, Clone)]
pub struct RingItem {
    pub label: SharedString,
    pub icon: Option<&'static [u8]>,
    pub action: RingAction,
    pub options: Vec<RingItem>,
}

macro_rules! item {
    ($label:literal, $icon:literal, $action:expr) => {
        RingItem {
            label: $label.into(),
            icon: Some(include_bytes!(concat!("../assets/", $icon, ".svg"))),
            action: $action,
            options: Vec::new(),
        }
    };
}

pub fn items_for(context: DropContext) -> Vec<RingItem> {
    let convert = RingItem {
        options: ImageFormat::available()
            .into_iter()
            .map(format_item)
            .collect(),
        ..item!("Convert", "lucide/arrow-left-right", RingAction::Convert)
    };
    let convert_to = |options| RingItem {
        options,
        ..convert.clone()
    };
    let to_pdf = text_item("PDF", RingAction::ConvertToPdf);
    let to_word = text_item("Word", RingAction::ConvertToWord);
    let to_text = text_item("Text", RingAction::ConvertToText);
    let to_png = format_item(ImageFormat::Png);
    let to_csv = table_item(TableFormat::Csv);
    let to_json = table_item(TableFormat::Json);
    let to_excel = table_item(TableFormat::Excel);
    let compress = item!("Compress", "lucide/shrink", RingAction::Compress);
    let privacy = item!("Privacy", "lucide/hat-glasses", RingAction::Privacy);
    let airdrop = item!("AirDrop", "airdrop", RingAction::AirDrop);
    let share = item!("Share", "lucide/share", RingAction::Share);
    let trash = item!("Trash", "lucide/trash-2", RingAction::Trash);
    let more = |options| RingItem {
        options,
        ..item!("More", "lucide/circle-ellipsis", RingAction::More)
    };
    let split = item!("Split", "lucide/scissors", RingAction::Split);
    let password = item!("Password", "lucide/lock", RingAction::Password);
    let searchable = item!("Searchable", "lucide/scan-text", RingAction::Searchable);
    let zip = item!("Zip", "lucide/file-archive", RingAction::ZipPlain);
    let zip_group = RingItem {
        action: RingAction::Zip,
        options: vec![
            zip.clone(),
            item!("Password", "lucide/lock", RingAction::ZipLocked),
        ],
        ..zip.clone()
    };
    let rename = item!("Rename", "lucide/text-cursor-input", RingAction::Rename);
    let duplicates = item!("Duplicates", "lucide/copy", RingAction::Duplicates);
    let with_file_tools = |mut items: Vec<RingItem>| {
        items.extend([
            zip_group,
            rename.clone(),
            airdrop.clone(),
            share.clone(),
            trash.clone(),
        ]);
        items
    };
    match context {
        DropContext::Image | DropContext::Images => vec![
            convert,
            compress,
            if context == DropContext::Image {
                item!("Crop", "lucide/crop", RingAction::Crop)
            } else {
                combine_item()
            },
            item!(
                "Background",
                "lucide/image-sparkles",
                RingAction::Background
            ),
            privacy,
            airdrop,
            more(vec![share, zip, rename]),
            trash,
        ],
        DropContext::Pdf => vec![
            convert_to(vec![to_png, to_word]),
            compress,
            item!("Edit", "lucide/file-pen", RingAction::Edit),
            split,
            password,
            airdrop,
            more(vec![
                share,
                searchable,
                item!("Sign", "lucide/signature", RingAction::Sign),
                privacy,
                zip,
                rename,
            ]),
            trash,
        ],
        DropContext::Pdfs => vec![
            convert_to(vec![to_png, to_word]),
            compress,
            item!("Merge", "lucide/file-stack", RingAction::Merge),
            split,
            password,
            airdrop,
            more(vec![share, searchable, privacy, zip, rename]),
            trash,
        ],
        DropContext::Word => with_file_tools(vec![convert_to(vec![to_pdf, to_text]), compress]),
        DropContext::Writing => with_file_tools(vec![convert_to(vec![to_pdf, to_word, to_text])]),
        DropContext::Slides => with_file_tools(vec![convert_to(vec![to_pdf, to_png]), compress]),
        DropContext::Spreadsheets => {
            with_file_tools(vec![convert_to(vec![to_pdf, to_csv, to_json])])
        }
        DropContext::Tables => with_file_tools(vec![convert_to(vec![to_json, to_excel, to_pdf])]),
        DropContext::Json => with_file_tools(vec![
            convert_to(vec![to_csv, to_excel]),
            RingItem {
                options: vec![
                    text_item("Tidy", RingAction::FormatJson(JsonStyle::Tidy)),
                    text_item("Compact", RingAction::FormatJson(JsonStyle::Compact)),
                ],
                ..item!("Format", "lucide/braces", RingAction::Format)
            },
        ]),
        DropContext::Markdown => with_file_tools(vec![convert_to(vec![
            to_pdf,
            to_word,
            text_item("HTML", RingAction::ConvertToHtml),
        ])]),
        DropContext::Text => with_file_tools(vec![convert_to(vec![to_pdf, to_word])]),
        DropContext::WebPages => with_file_tools(vec![convert_to(vec![to_pdf, to_word, to_text])]),
        DropContext::Documents => with_file_tools(vec![convert_to(vec![to_pdf])]),
        DropContext::Zips => vec![
            item!("Unzip", "lucide/package-open", RingAction::Unzip),
            item!(
                "Look Inside",
                "lucide/folder-search",
                RingAction::LookInside
            ),
            rename,
            airdrop,
            share,
            trash,
        ],
        DropContext::File => with_file_tools(Vec::new()),
        DropContext::Folders | DropContext::Files => with_file_tools(vec![duplicates]),
    }
}

pub fn utility_items() -> Vec<RingItem> {
    let captures = |action: fn(CaptureKind) -> UtilityAction| {
        vec![
            item!(
                "Area",
                "lucide/square-dashed",
                RingAction::Utility(action(CaptureKind::Area))
            ),
            item!(
                "Window",
                "lucide/app-window",
                RingAction::Utility(action(CaptureKind::Window))
            ),
            item!(
                "Screen",
                "lucide/monitor",
                RingAction::Utility(action(CaptureKind::Screen))
            ),
        ]
    };
    vec![
        RingItem {
            options: captures(UtilityAction::Screenshot),
            ..item!(
                "Screenshot",
                "lucide/camera",
                RingAction::Utility(UtilityAction::Screenshot(CaptureKind::Area))
            )
        },
        RingItem {
            options: captures(UtilityAction::Record),
            ..item!(
                "Screen Record",
                "lucide/video",
                RingAction::Utility(UtilityAction::Record(CaptureKind::Area))
            )
        },
        item!(
            "Clipboard History",
            "lucide/clipboard-list",
            RingAction::Utility(UtilityAction::Clipboard)
        ),
        item!(
            "Color Picker",
            "lucide/pipette",
            RingAction::Utility(UtilityAction::Color)
        ),
        item!(
            "Clean Keyboard",
            "lucide/keyboard",
            RingAction::Utility(UtilityAction::CleanKeyboard)
        ),
        item!(
            "Clean Screen",
            "lucide/monitor",
            RingAction::Utility(UtilityAction::CleanScreen)
        ),
        item!(
            "Wi-Fi",
            "lucide/wifi",
            RingAction::Utility(UtilityAction::Wifi)
        ),
        item!(
            "Scan QR",
            "lucide/scan-qr-code",
            RingAction::Utility(UtilityAction::ScanCode)
        ),
    ]
}

pub fn unlock_item() -> RingItem {
    item!("Password", "lucide/lock-open", RingAction::Password)
}

fn combine_item() -> RingItem {
    RingItem {
        options: vec![
            text_item("PDF", RingAction::CombineToPdf),
            item!(
                "Side by side",
                "lucide/columns-2",
                RingAction::Join(JoinDirection::SideBySide)
            ),
            item!(
                "Stacked",
                "lucide/rows-2",
                RingAction::Join(JoinDirection::Stacked)
            ),
        ],
        ..item!("Combine", "lucide/combine", RingAction::Combine)
    }
}

fn format_item(format: ImageFormat) -> RingItem {
    text_item(format.name(), RingAction::ConvertTo(format))
}

fn table_item(format: TableFormat) -> RingItem {
    text_item(format.name(), RingAction::ConvertToTable(format))
}

fn text_item(label: &'static str, action: RingAction) -> RingItem {
    RingItem {
        label: label.into(),
        icon: None,
        action,
        options: Vec::new(),
    }
}
