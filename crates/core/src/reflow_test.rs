use super::*;

const PAGE: (f32, f32) = (600.0, 800.0);

fn style(size: f32) -> TextStyle {
    TextStyle {
        font: "Arial".into(),
        size,
        ..TextStyle::default()
    }
}

fn line(text: &str, x: f32, y: f32) -> TextLine {
    line_of(text, x, y, style(10.0))
}

fn line_of(text: &str, x: f32, y: f32, style: TextStyle) -> TextLine {
    let mut left = x;
    let mut words: Vec<TextWord> = Vec::new();
    for word in text.split_inclusive(' ') {
        let right = left + word.trim_end().chars().count() as f32 * style.size * 0.5;
        words.push(TextWord {
            text: word.into(),
            style: style.clone(),
            left,
            right,
            is_apart: false,
        });
        left = right + style.size * 0.5;
    }
    let right = words.last().map_or(x, |word| word.right);
    TextLine {
        frame: CropFrame {
            x,
            y,
            width: right - x,
            height: style.size * 1.2,
        },
        words,
    }
}

fn paragraphs(lines: Vec<TextLine>) -> Vec<Paragraph> {
    let blocks = flow(PAGE, lines, &[]).blocks.into_iter();
    blocks
        .map(|block| match block {
            Block::Paragraph(paragraph) => paragraph,
            Block::Picture { .. } => panic!("no pictures here"),
        })
        .collect()
}

fn text(paragraph: &Paragraph) -> String {
    let spans = paragraph.spans.iter();
    spans.map(|span| span.text.as_str()).collect()
}

fn texts(lines: Vec<TextLine>) -> Vec<String> {
    paragraphs(lines).iter().map(text).collect()
}

const FULL: &str = "one hundred letters make a line that reaches from the left margin all the way over to the right end";

#[test]
fn wrapped_lines_become_one_paragraph() {
    let lines = vec![
        line_of("A heading", 50.0, 50.0, style(18.0)),
        line(FULL, 50.0, 90.0),
        line(FULL, 50.0, 104.0),
        line("and stops.", 50.0, 118.0),
        line("A new one after a short line.", 50.0, 132.0),
    ];
    let found = paragraphs(lines);
    assert_eq!(found.len(), 3);
    assert_eq!(text(&found[1]), format!("{FULL} {FULL} and stops."));
    assert_eq!(found[1].pitch, Some(14.0));
    assert_eq!(found[1].align, Align::Justified);
    assert!(found[1].above > 10.0);
    assert_eq!(found[2].align, Align::Left);
}

#[test]
fn words_split_over_two_lines_are_joined() {
    let start = "a long line of letters that reaches from the left margin over to the end of the page with docu-";
    let lines = vec![line(start, 50.0, 50.0), line("mentation", 50.0, 64.0)];
    assert!(texts(lines)[0].ends_with("with documentation"));
    let lines = vec![line(FULL, 50.0, 50.0), line("Next", 50.0, 64.0)];
    assert!(texts(lines)[0].ends_with("right end Next"));
}

#[test]
fn a_change_of_size_weight_or_spacing_starts_a_paragraph() {
    let bold = TextStyle {
        is_bold: true,
        ..style(10.0)
    };
    let lines = vec![
        line_of(FULL, 50.0, 50.0, bold),
        line(FULL, 50.0, 64.0),
        line(FULL, 50.0, 100.0),
        line_of(FULL, 50.0, 114.0, style(9.0)),
    ];
    assert_eq!(texts(lines).len(), 4);
}

#[test]
fn columns_are_read_one_after_the_other() {
    let mut lines = vec![line(FULL, 50.0, 40.0)];
    for row in 0..5 {
        let y = 80.0 + row as f32 * 14.0;
        lines.push(line(&format!("right column text {row}"), 320.0, y));
        lines.push(line(&format!("left column texts {row}"), 50.0, y));
    }
    lines.push(line(FULL, 50.0, 180.0));
    let read = texts(lines).join("|");
    let place = |part: &str| read.find(part).unwrap();
    assert!(place("left column texts 4") < place("right column text 0"));
    assert!(place("right column text 4") < read.rfind(FULL).unwrap());
    assert_eq!(place(FULL), 0);
}

#[test]
fn a_second_column_is_not_pushed_to_the_right() {
    let mut lines = Vec::new();
    for row in 0..5 {
        let y = 80.0 + row as f32 * 14.0;
        lines.push(line("left column texts", 50.0, y));
        lines.push(line("right column texts", 320.0, y));
    }
    for paragraph in paragraphs(lines) {
        assert_eq!(paragraph.indent, 0.0);
    }
}

#[test]
fn table_rows_keep_their_cells_apart() {
    let mut lines = Vec::new();
    for (row, item) in ["Rent", "Power", "Water", "Phone", "Food"]
        .iter()
        .enumerate()
    {
        let y = 80.0 + row as f32 * 14.0;
        lines.push(line("1,200", 300.0, y));
        lines.push(line(item, 50.0, y));
        lines.push(line("May", 450.0, y));
    }
    let found = paragraphs(lines);
    assert_eq!(found.len(), 5);
    assert_eq!(text(&found[0]), "Rent\t1,200\tMay");
    assert_eq!(found[0].tabs, [250.0, 400.0]);
}

#[test]
fn a_line_with_a_wide_gap_is_a_row_too() {
    let mut row = line("Name Amount", 50.0, 80.0);
    row.words[1].left = 300.0;
    row.words[1].right = 330.0;
    row.words[1].is_apart = true;
    row.frame.width = 280.0;
    assert_eq!(texts(vec![row]), ["Name\tAmount"]);
}

#[test]
fn list_items_hang_from_their_marker() {
    let item = &format!("\u{2022} {FULL}");
    let mut second = line("of the item", 60.0, 64.0);
    second.frame.x = 60.0;
    let lines = vec![
        line(item, 50.0, 50.0),
        second,
        line("2. short", 50.0, 78.0),
        line("3. short", 50.0, 92.0),
    ];
    let found = paragraphs(lines);
    assert_eq!(found.len(), 3);
    assert!(text(&found[0]).starts_with("\u{2022}\tone hundred"));
    assert!(text(&found[0]).ends_with("right end of the item"));
    assert!(found[0].first_indent < 0.0);
    assert_eq!(found[0].indent + found[0].first_indent, 0.0);
    assert!(found[0].tabs.is_empty());
    assert_eq!(text(&found[1]), "2.\tshort");
}

#[test]
fn centered_and_right_lines_keep_their_side() {
    let lines = vec![
        line(FULL, 50.0, 40.0),
        line("middle", 285.0, 80.0),
        line("page 7", 517.0, 120.0),
    ];
    let found = paragraphs(lines);
    assert_eq!(found[1].align, Align::Center);
    assert_eq!(found[2].align, Align::Right);
    assert_eq!((found[1].indent, found[2].indent), (0.0, 0.0));
}

#[test]
fn pictures_stay_between_the_lines_around_them() {
    let picture = CropFrame {
        x: 80.0,
        y: 70.0,
        width: 200.0,
        height: 100.0,
    };
    let lines = vec![line("below", 50.0, 190.0), line("above", 50.0, 50.0)];
    let blocks = flow(PAGE, lines, &[picture]).blocks;
    assert!(matches!(
        blocks[..],
        [
            Block::Paragraph(_),
            Block::Picture {
                index: 0,
                indent: 30.0,
                ..
            },
            Block::Paragraph(_)
        ]
    ));
}

#[test]
fn margins_come_from_the_page_and_empty_pages_are_fine() {
    let page = flow(PAGE, vec![line(FULL, 50.0, 60.0)], &[]);
    assert_eq!((page.margins.left, page.margins.top), (50.0, 60.0));
    assert!(page.margins.bottom <= 200.0);
    assert!(flow(PAGE, Vec::new(), &[]).blocks.is_empty());
}

#[test]
fn narrow_text_wraps_at_its_own_edge() {
    let lines = vec![
        line("a narrow block of", 50.0, 50.0),
        line("text wraps early", 50.0, 64.0),
        line("too", 50.0, 78.0),
    ];
    assert_eq!(texts(lines), ["a narrow block of text wraps early too"]);
}
