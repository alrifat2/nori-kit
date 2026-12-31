use std::{fmt::Write, path::Path};

const OFFICE_FONTS: [&str; 3] = [
    "/Applications/Microsoft Word.app/Contents/Resources/DFonts",
    "/Applications/Microsoft Excel.app/Contents/Resources/DFonts",
    "/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts",
];
const STYLES: [(&str, &str); 4] = [
    ("normal", "normal"),
    ("bold", "normal"),
    ("normal", "italic"),
    ("bold", "italic"),
];
const HELVETICA: [&str; 4] = [
    "HelveticaNeue",
    "HelveticaNeue-Bold",
    "HelveticaNeue-Italic",
    "HelveticaNeue-BoldItalic",
];
const TIMES: [&str; 4] = [
    "TimesNewRomanPSMT",
    "TimesNewRomanPS-BoldMT",
    "TimesNewRomanPS-ItalicMT",
    "TimesNewRomanPS-BoldItalicMT",
];
const MENLO: [&str; 4] = [
    "Menlo-Regular",
    "Menlo-Bold",
    "Menlo-Italic",
    "Menlo-BoldItalic",
];

struct OfficeFont {
    name: &'static str,
    files: [&'static str; 4],
    stand_ins: [&'static str; 4],
    size: u32,
}

const FONTS: [OfficeFont; 7] = [
    OfficeFont {
        name: "Calibri",
        files: [
            "Calibri.ttf",
            "Calibrib.ttf",
            "Calibrii.ttf",
            "Calibriz.ttf",
        ],
        stand_ins: HELVETICA,
        size: 90,
    },
    OfficeFont {
        name: "Calibri Light",
        files: [
            "calibril.ttf",
            "Calibrib.ttf",
            "calibrili.ttf",
            "Calibriz.ttf",
        ],
        stand_ins: HELVETICA,
        size: 90,
    },
    OfficeFont {
        name: "Aptos",
        files: [
            "Aptos.ttf",
            "Aptos-Bold.ttf",
            "Aptos-Italic.ttf",
            "Aptos-Bold-Italic.ttf",
        ],
        stand_ins: HELVETICA,
        size: 98,
    },
    OfficeFont {
        name: "Aptos Display",
        files: [
            "Aptos-Display.ttf",
            "Aptos-Display-Bold.ttf",
            "Aptos-Display-Italic.ttf",
            "Aptos-Display-Bold-Italic.ttf",
        ],
        stand_ins: HELVETICA,
        size: 96,
    },
    OfficeFont {
        name: "Candara",
        files: [
            "Candara.ttf",
            "Candarab.ttf",
            "Candarai.ttf",
            "Candaraz.ttf",
        ],
        stand_ins: HELVETICA,
        size: 94,
    },
    OfficeFont {
        name: "Cambria",
        files: [
            "Cambria.ttc",
            "Cambriab.ttf",
            "Cambriai.ttf",
            "Cambriaz.ttf",
        ],
        stand_ins: TIMES,
        size: 104,
    },
    OfficeFont {
        name: "Consolas",
        files: [
            "Consola.ttf",
            "Consolab.ttf",
            "Consolai.ttf",
            "Consolaz.ttf",
        ],
        stand_ins: MENLO,
        size: 91,
    },
];

pub fn office_fonts() -> String {
    let mut css = String::new();
    for font in &FONTS {
        for (index, (weight, slant)) in STYLES.iter().enumerate() {
            let file = OFFICE_FONTS
                .iter()
                .map(|folder| Path::new(folder).join(font.files[index]))
                .find(|file| file.is_file());
            let source = match file {
                Some(file) => format!("src:url(\"{}\")", file_link(&file)),
                None => format!(
                    "src:local(\"{}\");size-adjust:{}%",
                    font.stand_ins[index], font.size
                ),
            };
            let _ = write!(
                css,
                "@font-face{{font-family:\"{}\";font-weight:{weight};font-style:{slant};{source}}}",
                font.name
            );
        }
    }
    css
}

pub fn file_link(path: &Path) -> String {
    let mut link = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            link.push(char::from(byte));
        } else {
            let _ = write!(link, "%{byte:02X}");
        }
    }
    link
}
