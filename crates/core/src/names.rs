use std::cmp::Ordering;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    Number { length: usize, digits: String },
    Letter(char),
}

pub fn natural_order(a: &str, b: &str) -> Ordering {
    pieces(a).cmp(&pieces(b)).then_with(|| a.cmp(b))
}

fn pieces(name: &str) -> Vec<Piece> {
    let mut letters = name.chars().flat_map(char::to_lowercase).peekable();
    let mut pieces = Vec::new();
    while let Some(letter) = letters.next() {
        if !letter.is_ascii_digit() {
            pieces.push(Piece::Letter(letter));
            continue;
        }
        let mut number = String::from(letter);
        while let Some(digit) = letters.next_if(char::is_ascii_digit) {
            number.push(digit);
        }
        let digits = number.trim_start_matches('0').to_owned();
        pieces.push(Piece::Number {
            length: digits.len(),
            digits,
        });
    }
    pieces
}

#[cfg(test)]
#[path = "names_test.rs"]
mod tests;
