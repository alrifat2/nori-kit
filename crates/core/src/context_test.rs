use super::{FileKind::*, *};

#[test]
fn a_drop_is_named_after_what_every_file_has_in_common() {
    for (kinds, context) in [
        (vec![Image], DropContext::Image),
        (vec![Image, Image], DropContext::Images),
        (vec![Pdf], DropContext::Pdf),
        (vec![Pdf, Pdf, Pdf], DropContext::Pdfs),
        (vec![Word], DropContext::Word),
        (vec![Word, Word], DropContext::Word),
        (vec![Writing], DropContext::Writing),
        (vec![Spreadsheet], DropContext::Spreadsheets),
        (vec![Slides], DropContext::Slides),
        (vec![Table, Table], DropContext::Tables),
        (vec![Json], DropContext::Json),
        (vec![Markdown], DropContext::Markdown),
        (vec![Text], DropContext::Text),
        (vec![WebPage], DropContext::WebPages),
        (vec![Zip], DropContext::Zips),
        (vec![Folder], DropContext::Folders),
        (vec![Word, Slides, Table], DropContext::Documents),
        (vec![Word, Json], DropContext::Files),
        (vec![Other], DropContext::File),
        (vec![Other, Other], DropContext::Files),
        (vec![Image, Pdf], DropContext::Files),
        (vec![Pdf, Word], DropContext::Files),
        (vec![Folder, Word], DropContext::Files),
        (vec![], DropContext::Files),
    ] {
        assert_eq!(DropContext::of(&kinds), context, "{kinds:?}");
    }
}

#[test]
fn only_pdf_drops_are_pdfs() {
    assert!(DropContext::Pdf.is_pdf() && DropContext::Pdfs.is_pdf());
    assert!(!DropContext::Images.is_pdf() && !DropContext::Documents.is_pdf());
}

#[test]
fn extensions_name_the_kind_whatever_their_case() {
    for (extension, kind) in [
        ("DOCX", Some(Word)),
        ("rtf", Some(Writing)),
        ("xls", Some(Spreadsheet)),
        ("pptx", Some(Slides)),
        ("Tsv", Some(Table)),
        ("json", Some(Json)),
        ("md", Some(Markdown)),
        ("log", Some(Text)),
        ("htm", Some(WebPage)),
        ("zip", Some(Zip)),
        ("pages", None),
        ("", None),
    ] {
        assert_eq!(FileKind::of_extension(extension), kind, "{extension}");
    }
}
