use crate::crop::CropFrame;

const SMALLEST_MARGIN: f32 = 18.0;
const GUTTER: f32 = 8.0;
const COLUMN_LINES: usize = 4;
const COLUMN_LETTERS: usize = 12;
const SAME_PLACE: f32 = 3.0;
const BULLETS: &str = "•‣◦▪▫●○■□–—-*·∙➢✓";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextStyle {
    pub font: String,
    pub size: f32,
    pub is_bold: bool,
    pub is_italic: bool,
    pub color: [u8; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextWord {
    pub text: String,
    pub style: TextStyle,
    pub left: f32,
    pub right: f32,
    pub is_apart: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub frame: CropFrame,
    pub words: Vec<TextWord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub style: TextStyle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justified,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub spans: Vec<TextSpan>,
    pub align: Align,
    pub indent: f32,
    pub first_indent: f32,
    pub above: f32,
    pub pitch: Option<f32>,
    pub tabs: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Paragraph),
    Picture {
        index: usize,
        indent: f32,
        above: f32,
        width: f32,
        height: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageFlow {
    pub width: f32,
    pub height: f32,
    pub margins: Margins,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone)]
enum Item {
    Line(TextLine),
    Picture(usize, CropFrame),
}

struct Column {
    items: Vec<Item>,
    left: f32,
    right: f32,
}

struct Draft {
    lines: Vec<TextLine>,
    left: f32,
    has_marker: bool,
}

pub fn flow((width, height): (f32, f32), lines: Vec<TextLine>, pictures: &[CropFrame]) -> PageFlow {
    let pictures = pictures.iter().enumerate();
    let items: Vec<_> = lines
        .into_iter()
        .flat_map(split_apart)
        .map(Item::Line)
        .chain(pictures.map(|(index, frame)| Item::Picture(index, *frame)))
        .collect();
    let margins = margins(width, height, &items);
    let mut columns = Vec::new();
    let whole = Column {
        items,
        left: margins.left,
        right: width - margins.right,
    };
    split_columns(whole, &mut columns);
    let mut blocks = Vec::new();
    let mut bottom = margins.top;
    for column in columns {
        add_blocks(column, &mut bottom, &mut blocks);
    }
    PageFlow {
        width,
        height,
        margins,
        blocks,
    }
}

impl Item {
    fn frame(&self) -> CropFrame {
        match self {
            Self::Line(line) => line.frame,
            Self::Picture(_, frame) => *frame,
        }
    }

    fn letters(&self) -> Option<usize> {
        match self {
            Self::Line(line) => Some(line.letters()),
            Self::Picture(..) => None,
        }
    }
}

impl TextLine {
    fn letters(&self) -> usize {
        self.words
            .iter()
            .map(|word| word.text.trim_end().chars().count())
            .sum()
    }

    fn right(&self) -> f32 {
        self.frame.x + self.frame.width
    }

    fn bottom(&self) -> f32 {
        self.frame.y + self.frame.height
    }

    fn style(&self) -> TextStyle {
        let widest = self.words.iter().max_by_key(|word| word.text.len());
        widest.map(|word| word.style.clone()).unwrap_or_default()
    }

    fn has_marker(&self) -> bool {
        let Some(first) = self.words.first().filter(|_| self.words.len() > 1) else {
            return false;
        };
        let text = first.text.trim();
        let mut letters = text.chars();
        let is_bullet = letters
            .next()
            .is_some_and(|letter| BULLETS.contains(letter) && letters.next().is_none());
        let inner = text
            .strip_suffix(['.', ')'])
            .map(|text| text.trim_start_matches('('));
        let is_number = inner.is_some_and(|inner| {
            let is_digits = inner
                .chars()
                .all(|letter| letter.is_ascii_digit() || letter == '.');
            !inner.is_empty() && (inner.chars().count() == 1 || (is_digits && inner.len() <= 6))
        });
        is_bullet || is_number
    }

    fn has_cells(&self) -> bool {
        let skipped = if self.has_marker() { 2 } else { 1 };
        self.words.iter().skip(skipped).any(|word| word.is_apart)
    }
}

fn split_apart(line: TextLine) -> Vec<TextLine> {
    let mut parts: Vec<Vec<TextWord>> = Vec::new();
    for word in line.words {
        match parts.last_mut() {
            Some(part) if !word.is_apart => part.push(word),
            _ => parts.push(vec![word]),
        }
    }
    parts
        .into_iter()
        .map(|words| {
            let left = words.first().map_or(line.frame.x, |word| word.left);
            let right = words.iter().map(|word| word.right).fold(left, f32::max);
            TextLine {
                frame: CropFrame {
                    x: left,
                    width: right - left,
                    ..line.frame
                },
                words,
            }
        })
        .collect()
}

fn margins(width: f32, height: f32, items: &[Item]) -> Margins {
    let edges = items.iter().map(Item::frame).map(|frame| {
        let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
        [frame.x, frame.y, width - right, height - bottom]
    });
    let [left, top, right, bottom] = edges
        .reduce(|a, b| std::array::from_fn(|side| a[side].min(b[side])))
        .unwrap_or([72.0; 4]);
    let left = left.clamp(0.0, width / 2.0);
    Margins {
        left,
        top: top.clamp(0.0, height / 2.0),
        right: right.min(left.max(SMALLEST_MARGIN)).max(0.0),
        bottom: (bottom / 2.0).clamp(SMALLEST_MARGIN.min(height / 4.0), height / 4.0),
    }
}

fn split_columns(column: Column, columns: &mut Vec<Column>) {
    let Some(middle) = gutter(&column.items) else {
        columns.push(column);
        return;
    };
    let Column {
        mut items,
        left,
        right,
    } = column;
    sort_down(&mut items);
    let is_across = |item: &Item| {
        let frame = item.frame();
        frame.x < middle && frame.x + frame.width > middle
    };
    for band in items.chunk_by(|a, b| is_across(a) == is_across(b)) {
        if is_across(&band[0]) {
            columns.push(Column {
                items: band.to_vec(),
                left,
                right,
            });
            continue;
        }
        let (before, after): (Vec<_>, Vec<_>) = band
            .iter()
            .cloned()
            .partition(|item| item.frame().x < middle);
        let end = |items: &[Item]| {
            let ends = items.iter().map(|item| item.frame().x + item.frame().width);
            ends.fold(left, f32::max)
        };
        let before_right = end(&before);
        for (items, left, right) in [(before, left, before_right), (after, middle, right)] {
            if !items.is_empty() {
                split_columns(Column { items, left, right }, columns);
            }
        }
    }
}

fn gutter(items: &[Item]) -> Option<f32> {
    let middles = items.iter().map(|item| item.frame().x);
    let found = middles.filter_map(|middle| {
        let ends_before = |item: &&Item| item.frame().x + item.frame().width <= middle - GUTTER;
        let before: Vec<_> = items.iter().filter(ends_before).collect();
        let after: Vec<_> = items
            .iter()
            .filter(|item| item.frame().x >= middle)
            .collect();
        let across = items.len() - before.len() - after.len();
        let is_split = across * 4 <= items.len()
            && is_prose(&before)
            && is_prose(&after)
            && are_beside(&before, &after);
        is_split.then_some((across, middle))
    });
    found
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, middle)| middle)
}

fn is_prose(items: &[&Item]) -> bool {
    let mut letters: Vec<_> = items.iter().filter_map(|item| item.letters()).collect();
    letters.sort_unstable();
    letters.len() >= COLUMN_LINES && letters[letters.len() / 2] >= COLUMN_LETTERS
}

fn are_beside(before: &[&Item], after: &[&Item]) -> bool {
    let reach = |items: &[&Item]| {
        items
            .iter()
            .map(|item| item.frame())
            .map(|frame| (frame.y, frame.y + frame.height))
            .fold((f32::MAX, f32::MIN), |all, item| {
                (all.0.min(item.0), all.1.max(item.1))
            })
    };
    let (one, other) = (reach(before), reach(after));
    let shared = one.1.min(other.1) - one.0.max(other.0);
    shared * 2.0 >= (one.1 - one.0).min(other.1 - other.0)
}

fn sort_down(items: &mut [Item]) {
    items.sort_by(|a, b| {
        let (a, b) = (a.frame(), b.frame());
        a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
    });
}

fn add_blocks(column: Column, bottom: &mut f32, blocks: &mut Vec<Block>) {
    let Column { items, left, right } = column;
    let ends = items.iter().map(Item::frame);
    let edge = ends.map(|frame| frame.x + frame.width).fold(left, f32::max);
    let mut draft: Option<Draft> = None;
    for item in rows(items) {
        match item {
            Item::Line(line) => {
                if let Some(open) = &mut draft
                    && open.takes(&line, edge)
                {
                    open.lines.push(line);
                    continue;
                }
                if let Some(done) = draft.take() {
                    blocks.push(done.finish(left, right, edge, bottom));
                }
                draft = Some(Draft::new(line));
            }
            Item::Picture(index, frame) => {
                if let Some(done) = draft.take() {
                    blocks.push(done.finish(left, right, edge, bottom));
                }
                blocks.push(Block::Picture {
                    index,
                    indent: (frame.x - left).max(0.0),
                    above: (frame.y - *bottom).max(0.0),
                    width: frame.width,
                    height: frame.height,
                });
                *bottom = bottom.max(frame.y + frame.height);
            }
        }
    }
    if let Some(done) = draft {
        blocks.push(done.finish(left, right, edge, bottom));
    }
}

fn rows(mut items: Vec<Item>) -> Vec<Item> {
    sort_down(&mut items);
    let mut rows: Vec<Item> = Vec::new();
    for item in items {
        if let Item::Line(line) = &item
            && let Some(Item::Line(row)) = rows.last_mut()
            && is_same_row(row, line)
        {
            let bottom = row.bottom().max(line.bottom());
            let right = row.right().max(line.right());
            row.frame.x = row.frame.x.min(line.frame.x);
            row.frame.width = right - row.frame.x;
            row.frame.height = bottom - row.frame.y;
            row.words.extend(line.words.iter().cloned());
            continue;
        }
        rows.push(item);
    }
    for row in &mut rows {
        if let Item::Line(row) = row {
            row.words.sort_by(|a, b| a.left.total_cmp(&b.left));
            for index in 1..row.words.len() {
                let gap = row.words[index].left - row.words[index - 1].right;
                let word = &mut row.words[index];
                word.is_apart = gap > word.style.size * 0.9;
            }
            row.words[0].is_apart = false;
        }
    }
    rows
}

fn is_same_row(row: &TextLine, line: &TextLine) -> bool {
    let shared = row.bottom().min(line.bottom()) - row.frame.y.max(line.frame.y);
    let is_clear = row.words.iter().all(|word| {
        word.right <= line.frame.x + SAME_PLACE || word.left + SAME_PLACE >= line.right()
    });
    shared * 2.0 > row.frame.height.min(line.frame.height) && is_clear
}

impl Draft {
    fn new(line: TextLine) -> Self {
        let has_marker = line.has_marker();
        let words = &line.words;
        let left = words.get(usize::from(has_marker)).map(|word| word.left);
        Self {
            left: left.unwrap_or(line.frame.x),
            has_marker,
            lines: vec![line],
        }
    }

    fn takes(&self, line: &TextLine, edge: f32) -> bool {
        let (Some(last), Some(next)) = (self.lines.last(), line.words.first()) else {
            return false;
        };
        let (old, new) = (last.style(), line.style());
        let step = line.bottom() - last.bottom();
        let is_near = step > new.size * 0.5
            && match self.pitch() {
                Some(pitch) => (step - pitch).abs() < new.size * 0.3,
                None => step < new.size * 1.9,
            };
        let is_below = if self.has_marker || self.lines.len() > 1 {
            let left = self.lines.get(1).map_or(self.left, |line| line.frame.x);
            (line.frame.x - left).abs() < SAME_PLACE
        } else {
            let shift = last.frame.x - line.frame.x;
            (-SAME_PLACE..new.size * 5.0).contains(&shift)
        };
        let room = edge - last.right();
        let is_full = next.right - next.left + new.size * 0.6 > room;
        (old.size - new.size).abs() < 0.6
            && old.is_bold == new.is_bold
            && is_near
            && is_below
            && is_full
            && !last.has_cells()
            && !line.has_cells()
            && !line.has_marker()
    }

    fn pitch(&self) -> Option<f32> {
        let steps = self.lines.len().checked_sub(1).filter(|steps| *steps > 0)?;
        let (first, last) = (&self.lines[0], &self.lines[steps]);
        Some((last.bottom() - first.bottom()) / steps as f32)
    }

    fn align(&self, left: f32, right: f32, edge: f32) -> Align {
        let first = &self.lines[0];
        let room = right - left;
        let (before, after) = (first.frame.x - left, right - first.right());
        if self.lines.len() == 1 && !self.has_marker && !first.has_cells() {
            if before > room * 0.05 && (before - after).abs() < (room * 0.02).max(SAME_PLACE) {
                return Align::Center;
            }
            if edge - first.right() < SAME_PLACE && before > room * 0.3 {
                return Align::Right;
            }
        }
        let wrapped = &self.lines[..self.lines.len() - 1];
        let is_even = |line: &TextLine| edge - line.right() < SAME_PLACE;
        if wrapped.len() > 1 && wrapped.iter().all(is_even) {
            Align::Justified
        } else {
            Align::Left
        }
    }

    fn finish(self, left: f32, right: f32, edge: f32, bottom: &mut f32) -> Block {
        let align = self.align(left, right, edge);
        let pitch = self.pitch();
        let first = &self.lines[0];
        let extra = pitch.map_or(0.0, |pitch| (pitch - first.frame.height).max(0.0));
        let above = (first.frame.y - *bottom - extra).max(0.0);
        let (start, rest) = (first.frame.x, self.lines.get(1).map(|line| line.frame.x));
        let indent = if self.has_marker {
            self.left
        } else {
            rest.unwrap_or(start)
        };
        let is_placed = matches!(align, Align::Left | Align::Justified);
        *bottom = bottom.max(self.lines[self.lines.len() - 1].bottom());
        let (spans, tabs) = self.spans(left);
        Block::Paragraph(Paragraph {
            spans,
            align,
            indent: if is_placed {
                (indent - left).max(0.0)
            } else {
                0.0
            },
            first_indent: if is_placed { start - indent } else { 0.0 },
            above,
            pitch,
            tabs,
        })
    }

    fn spans(self, left: f32) -> (Vec<TextSpan>, Vec<f32>) {
        let mut spans: Vec<TextSpan> = Vec::new();
        let mut tabs = Vec::new();
        for (row, line) in self.lines.into_iter().enumerate() {
            if row > 0 {
                join_lines(&mut spans, &line);
            }
            for (index, word) in line.words.into_iter().enumerate() {
                let follows_marker = self.has_marker && row == 0 && index == 1;
                if word.is_apart || follows_marker {
                    if let Some(last) = spans.last_mut() {
                        last.text.truncate(last.text.trim_end().len());
                        last.text.push('\t');
                    }
                    if !follows_marker {
                        tabs.push(word.left - left);
                    }
                }
                add_text(&mut spans, &word.text, word.style);
            }
        }
        if let Some(last) = spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        (spans, tabs)
    }
}

fn add_text(spans: &mut Vec<TextSpan>, text: &str, style: TextStyle) {
    match spans.last_mut() {
        Some(last) if last.style == style => last.text.push_str(text),
        _ => spans.push(TextSpan {
            text: text.to_owned(),
            style,
        }),
    }
}

fn join_lines(spans: &mut [TextSpan], next: &TextLine) {
    let Some(last) = spans.last_mut() else {
        return;
    };
    last.text.truncate(last.text.trim_end().len());
    let next = next.words.first().and_then(|word| word.text.chars().next());
    let mut ending = last.text.chars().rev();
    let (end, before) = (ending.next(), ending.next());
    let is_wide = |letter: Option<char>| letter.is_some_and(|letter| letter >= '\u{2e80}');
    let is_small = |letter: Option<char>| letter.is_some_and(char::is_lowercase);
    if matches!(end, Some('-' | '\u{ad}' | '\u{2010}')) && is_small(before) && is_small(next) {
        last.text.pop();
    } else if !(is_wide(end) && is_wide(next)) {
        last.text.push(' ');
    }
}

#[cfg(test)]
#[path = "reflow_test.rs"]
mod tests;
