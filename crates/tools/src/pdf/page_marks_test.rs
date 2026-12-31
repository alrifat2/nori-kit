use lopdf::dictionary;

use super::*;

fn read(content: &str) -> PageMarks {
    let mut document = Document::new();
    let bold = document.add_object(dictionary! { "BaseFont" => "ABCDEF+Calibri-Bold" });
    let image = document.add_object(Stream::new(
        dictionary! { "Subtype" => "Image" },
        Vec::new(),
    ));
    let form = Stream::new(
        dictionary! {
            "Subtype" => "Form",
            "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 50.into(), 0.into()],
        },
        b"q 10 0 0 10 0 0 cm /Photo Do Q".to_vec(),
    );
    let form = document.add_object(form);
    let looped = document.new_object_id();
    let content = document.add_object(Stream::new(dictionary! {}, content.into()));
    document.set_object(
        looped,
        Stream::new(dictionary! { "Subtype" => "Form" }, b"/Loop Do".to_vec()),
    );
    let page = document.add_object(dictionary! {
        "Contents" => content,
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => bold },
            "XObject" => dictionary! { "Photo" => image, "Form" => form, "Loop" => looped },
        },
    });
    PageMarks::read(&document, page)
}

fn area(left: f64, bottom: f64, right: f64, top: f64) -> Area {
    Area {
        left,
        bottom,
        right,
        top,
    }
}

#[test]
fn fonts_are_noted_where_their_text_starts() {
    let marks = read(
        "2 0 0 2 0 0 cm BT /F1 12 Tf 10 20 Td (a) Tj (b) Tj 5 0 Td (c) Tj \
         14 TL T* [(d)] TJ 1 0 0 1 7 8 Tm (e) Tj ET",
    );
    let places: Vec<_> = marks.fonts.iter().map(|mark| (mark.x, mark.y)).collect();
    assert_eq!(
        places,
        [(20.0, 40.0), (30.0, 40.0), (30.0, 12.0), (14.0, 16.0)]
    );
    assert!(marks.fonts.iter().all(|mark| mark.name == "Calibri-Bold"));
}

#[test]
fn pictures_are_found_even_inside_forms_and_clips() {
    let marks = read(
        "q 100 0 0 50 10 20 cm /Photo Do Q \
         q 0 0 40 40 re W n 100 0 0 100 20 20 cm /Photo Do Q \
         /Form Do",
    );
    assert_eq!(
        marks.pictures,
        [
            area(10.0, 20.0, 110.0, 70.0),
            area(20.0, 20.0, 40.0, 40.0),
            area(50.0, 0.0, 60.0, 10.0),
        ]
    );
    assert!(marks.drawings.is_empty());
}

#[test]
fn painted_shapes_are_drawings() {
    let marks = read("10 10 30 20 re f 0 0 m 50 60 l S 5 5 5 5 re n");
    assert_eq!(
        marks.drawings,
        [area(10.0, 10.0, 40.0, 30.0), area(0.0, 0.0, 50.0, 60.0)]
    );
}

#[test]
fn a_form_inside_itself_and_broken_content_end() {
    assert!(read("/Loop Do").pictures.is_empty());
    assert!(read("Q Q ( /Missing Do cm").pictures.is_empty());
}
