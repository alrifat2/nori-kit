#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Pdf,
    Word,
    Writing,
    Spreadsheet,
    Slides,
    Table,
    Json,
    Markdown,
    Text,
    WebPage,
    Zip,
    Folder,
    Other,
}

impl FileKind {
    pub fn of_extension(extension: &str) -> Option<Self> {
        Some(match extension.to_ascii_lowercase().as_str() {
            "docx" | "docm" => Self::Word,
            "doc" | "rtf" | "odt" => Self::Writing,
            "xlsx" | "xlsm" | "xls" | "ods" => Self::Spreadsheet,
            "pptx" | "pptm" | "ppsx" | "ppt" | "pps" => Self::Slides,
            "csv" | "tsv" | "tab" => Self::Table,
            "json" | "geojson" => Self::Json,
            "md" | "markdown" => Self::Markdown,
            "txt" | "text" | "log" => Self::Text,
            "html" | "htm" => Self::WebPage,
            "zip" => Self::Zip,
            _ => return None,
        })
    }

    pub fn becomes_pdf(self) -> bool {
        matches!(
            self,
            Self::Word
                | Self::Writing
                | Self::Spreadsheet
                | Self::Slides
                | Self::Table
                | Self::Markdown
                | Self::Text
                | Self::WebPage
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropContext {
    Image,
    Images,
    Pdf,
    Pdfs,
    Word,
    Writing,
    Spreadsheets,
    Slides,
    Tables,
    Json,
    Markdown,
    Text,
    WebPages,
    Documents,
    Zips,
    Folders,
    File,
    Files,
}

impl DropContext {
    pub fn of(kinds: &[FileKind]) -> Self {
        let Some((first, others)) = kinds.split_first() else {
            return Self::Files;
        };
        let is_single = others.is_empty();
        if others.iter().any(|other| other != first) {
            return if kinds.iter().all(|kind| kind.becomes_pdf()) {
                Self::Documents
            } else {
                Self::Files
            };
        }
        match first {
            FileKind::Image if is_single => Self::Image,
            FileKind::Image => Self::Images,
            FileKind::Pdf if is_single => Self::Pdf,
            FileKind::Pdf => Self::Pdfs,
            FileKind::Word => Self::Word,
            FileKind::Writing => Self::Writing,
            FileKind::Spreadsheet => Self::Spreadsheets,
            FileKind::Slides => Self::Slides,
            FileKind::Table => Self::Tables,
            FileKind::Json => Self::Json,
            FileKind::Markdown => Self::Markdown,
            FileKind::Text => Self::Text,
            FileKind::WebPage => Self::WebPages,
            FileKind::Zip => Self::Zips,
            FileKind::Folder => Self::Folders,
            FileKind::Other if is_single => Self::File,
            FileKind::Other => Self::Files,
        }
    }

    pub fn is_pdf(self) -> bool {
        matches!(self, Self::Pdf | Self::Pdfs)
    }
}

#[cfg(test)]
#[path = "context_test.rs"]
mod tests;
