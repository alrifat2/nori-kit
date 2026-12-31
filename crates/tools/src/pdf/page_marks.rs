use lopdf::{Dictionary, Document, Object, ObjectId, Stream, content::Content};

const DEEPEST_FORM: usize = 8;
const MOST_STEPS: usize = 2_000_000;
const UNCHANGED: Place = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

type Place = [f64; 6];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FontMark {
    pub x: f64,
    pub y: f64,
    pub name: String,
}

#[derive(Debug, Default)]
pub struct PageMarks {
    pub fonts: Vec<FontMark>,
    pub pictures: Vec<Area>,
    pub drawings: Vec<Area>,
}

#[derive(Clone)]
struct State {
    place: Place,
    visible: Option<Area>,
    font: Option<String>,
    leading: f64,
}

struct Reader<'a> {
    document: &'a Document,
    marks: PageMarks,
    steps: usize,
}

struct TextPlace {
    line: Place,
    is_known: bool,
}

impl PageMarks {
    pub fn read(document: &Document, page: ObjectId) -> Self {
        let mut reader = Reader {
            document,
            marks: Self::default(),
            steps: 0,
        };
        let state = State {
            place: UNCHANGED,
            visible: None,
            font: None,
            leading: 0.0,
        };
        reader.read(
            &document.get_page_content(page),
            resources_of(document, page),
            state,
            0,
        );
        reader.marks
    }
}

impl Area {
    pub fn around(points: impl IntoIterator<Item = (f64, f64)>) -> Option<Self> {
        let areas = points.into_iter().map(|(x, y)| Self {
            left: x,
            bottom: y,
            right: x,
            top: y,
        });
        areas.reduce(Self::with)
    }

    pub fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            bottom: self.bottom.min(other.bottom),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
        }
    }

    pub fn within(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            bottom: self.bottom.max(other.bottom),
            right: self.right.min(other.right),
            top: self.top.min(other.top),
        }
    }
}

impl<'a> Reader<'a> {
    fn read(
        &mut self,
        content: &[u8],
        resources: Option<&'a Dictionary>,
        mut state: State,
        depth: usize,
    ) {
        let Ok(content) = Content::decode(content) else {
            return;
        };
        let mut saved = Vec::new();
        let mut path: Vec<(f64, f64)> = Vec::new();
        let mut clips = false;
        let mut text = TextPlace {
            line: UNCHANGED,
            is_known: false,
        };
        for operation in &content.operations {
            self.steps += 1;
            if self.steps > MOST_STEPS {
                return;
            }
            let numbers: Vec<f64> = operation
                .operands
                .iter()
                .filter_map(|operand| operand.as_float_f64().ok())
                .collect();
            let name = || operation.operands.first()?.as_name().ok();
            match (operation.operator.as_str(), &numbers[..]) {
                ("q", _) => saved.push(state.clone()),
                ("Q", _) => state = saved.pop().unwrap_or(state),
                ("cm", &[a, b, c, d, x, y]) => {
                    state.place = combined([a, b, c, d, x, y], state.place);
                }
                ("m" | "l", &[x, y]) => path.push(moved((x, y), state.place)),
                ("c", &[ax, ay, bx, by, x, y]) => {
                    path.extend([(ax, ay), (bx, by), (x, y)].map(|spot| moved(spot, state.place)));
                }
                ("v" | "y", &[ax, ay, x, y]) => {
                    path.extend([(ax, ay), (x, y)].map(|spot| moved(spot, state.place)));
                }
                ("re", &[x, y, width, height]) => {
                    path.extend(corners(x, y, width, height).map(|spot| moved(spot, state.place)));
                }
                ("W" | "W*", _) => clips = true,
                (ending @ ("n" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"), _) => {
                    if let Some(shape) = Area::around(path.drain(..)) {
                        let shown = state.visible.map_or(shape, |old| old.within(shape));
                        let is_seen = shown.left <= shown.right && shown.bottom <= shown.top;
                        if ending != "n" && is_seen {
                            self.marks.drawings.push(shown);
                        }
                        if clips {
                            state.visible = Some(shown);
                        }
                    }
                    clips = false;
                }
                ("BT", _) => {
                    text = TextPlace {
                        line: UNCHANGED,
                        is_known: true,
                    };
                }
                ("Tf", _) => {
                    state.font = name().and_then(|name| self.font_name(resources, name));
                }
                ("TL", &[leading]) => state.leading = leading,
                ("Td", &[x, y]) => text.step(x, y),
                ("TD", &[x, y]) => {
                    state.leading = -y;
                    text.step(x, y);
                }
                ("Tm", &[a, b, c, d, x, y]) => {
                    text = TextPlace {
                        line: [a, b, c, d, x, y],
                        is_known: true,
                    };
                }
                ("T*", _) => text.step(0.0, -state.leading),
                ("Tj" | "TJ", _) => self.show(&state, &mut text),
                ("'" | "\"", _) => {
                    text.step(0.0, -state.leading);
                    self.show(&state, &mut text);
                }
                ("BI", _) => self.add_picture(&state),
                ("Do", _) => {
                    if let Some(object) =
                        name().and_then(|name| self.resource(resources, b"XObject", name))
                    {
                        self.place(object, resources, &state, depth);
                    }
                }
                _ => {}
            }
        }
    }

    fn show(&mut self, state: &State, text: &mut TextPlace) {
        if text.is_known
            && let Some(name) = &state.font
        {
            let (x, y) = moved((text.line[4], text.line[5]), state.place);
            self.marks.fonts.push(FontMark {
                x,
                y,
                name: name.clone(),
            });
        }
        text.is_known = false;
    }

    fn place(
        &mut self,
        object: &'a Object,
        resources: Option<&'a Dictionary>,
        state: &State,
        depth: usize,
    ) {
        let Ok(stream) = object.as_stream() else {
            return;
        };
        match stream.dict.get(b"Subtype").and_then(Object::as_name) {
            Ok(b"Image") => self.add_picture(state),
            Ok(b"Form") if depth < DEEPEST_FORM => {
                let own = stream.dict.get_deref(b"Resources", self.document);
                let own = own.and_then(Object::as_dict).ok();
                let state = State {
                    place: combined(self.form_place(stream), state.place),
                    ..state.clone()
                };
                let content = stream
                    .decompressed_content()
                    .unwrap_or_else(|_| stream.content.clone());
                self.read(&content, own.or(resources), state, depth + 1);
            }
            _ => {}
        }
    }

    fn form_place(&self, stream: &Stream) -> Place {
        let matrix = stream.dict.get_deref(b"Matrix", self.document);
        let numbers = matrix.and_then(Object::as_array).map(|parts| {
            let numbers = parts.iter().filter_map(|part| part.as_float_f64().ok());
            numbers.collect::<Vec<_>>()
        });
        numbers
            .ok()
            .and_then(|numbers| numbers.try_into().ok())
            .unwrap_or(UNCHANGED)
    }

    fn add_picture(&mut self, state: &State) {
        let shape = corners(0.0, 0.0, 1.0, 1.0).map(|spot| moved(spot, state.place));
        if let Some(shape) = Area::around(shape) {
            let shown = state.visible.map_or(shape, |visible| shape.within(visible));
            if shown.left < shown.right && shown.bottom < shown.top {
                self.marks.pictures.push(shown);
            }
        }
    }

    fn resource(
        &self,
        resources: Option<&'a Dictionary>,
        group: &[u8],
        name: &[u8],
    ) -> Option<&'a Object> {
        let group = resources?.get_deref(group, self.document).ok()?;
        group.as_dict().ok()?.get_deref(name, self.document).ok()
    }

    fn font_name(&self, resources: Option<&'a Dictionary>, name: &[u8]) -> Option<String> {
        let font = self.resource(resources, b"Font", name)?.as_dict().ok()?;
        let name = font.get_deref(b"BaseFont", self.document).ok()?;
        let name = String::from_utf8_lossy(name.as_name().ok()?).into_owned();
        Some(match name.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 => rest.to_owned(),
            _ => name,
        })
    }
}

impl TextPlace {
    fn step(&mut self, x: f64, y: f64) {
        self.line = combined([1.0, 0.0, 0.0, 1.0, x, y], self.line);
        self.is_known = true;
    }
}

fn resources_of(document: &Document, page: ObjectId) -> Option<&Dictionary> {
    let (own, shared) = document.get_page_resources(page).ok()?;
    own.or_else(|| {
        let mut shared = shared.into_iter();
        shared.find_map(|id| document.get_dictionary(id).ok())
    })
}

fn corners(x: f64, y: f64, width: f64, height: f64) -> [(f64, f64); 4] {
    [
        (x, y),
        (x + width, y),
        (x, y + height),
        (x + width, y + height),
    ]
}

pub fn moved((x, y): (f64, f64), [a, b, c, d, right, up]: Place) -> (f64, f64) {
    (a * x + c * y + right, b * x + d * y + up)
}

fn combined(first: Place, then: Place) -> Place {
    let [a, b, c, d, x, y] = first;
    let [ta, tb, tc, td, ..] = then;
    let (x, y) = moved((x, y), then);
    [
        a * ta + b * tc,
        a * tb + b * td,
        c * ta + d * tc,
        c * tb + d * td,
        x,
        y,
    ]
}

#[cfg(test)]
#[path = "page_marks_test.rs"]
mod tests;
