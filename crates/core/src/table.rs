use std::collections::HashSet;

const DELIMITERS: [u8; 4] = *b",;\t|";
const SAMPLED_LINES: usize = 20;
const EXACT_DIGITS: usize = 15;

pub fn delimiter_of(text: &str) -> u8 {
    let counts = |delimiter: u8| -> Vec<usize> {
        let mut counts = vec![0];
        let mut is_quoted = false;
        for byte in text.bytes() {
            match byte {
                b'"' => is_quoted = !is_quoted,
                b'\n' if !is_quoted => {
                    if counts.len() == SAMPLED_LINES {
                        break;
                    }
                    counts.push(0);
                }
                byte if byte == delimiter && !is_quoted => {
                    *counts.last_mut().expect("there is always a line") += 1;
                }
                _ => {}
            }
        }
        counts
    };
    let score = |delimiter: u8| {
        let counts = counts(delimiter);
        let first = counts[0];
        let alike = counts.iter().filter(|count| **count == first).count();
        if first == 0 { (0, 0) } else { (alike, first) }
    };
    DELIMITERS
        .into_iter()
        .rev()
        .max_by_key(|delimiter| score(*delimiter))
        .filter(|delimiter| score(*delimiter).0 > 0)
        .unwrap_or(b',')
}

pub fn is_exact_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    all_digits(whole)
        && fraction.is_none_or(all_digits)
        && (whole == "0" || !whole.starts_with('0'))
        && whole.len() + fraction.map_or(0, str::len) <= EXACT_DIGITS
        && text != "-0"
}

pub fn field_names(header: &[String], width: usize) -> Vec<String> {
    let mut taken = HashSet::new();
    (0..width.max(header.len()))
        .map(|index| {
            let wanted = match header.get(index).map(|name| name.trim()) {
                Some(name) if !name.is_empty() => name.to_owned(),
                _ => format!("column {}", index + 1),
            };
            let numbered = (2u64..).map(|number| format!("{wanted} {number}"));
            std::iter::once(wanted.clone())
                .chain(numbered)
                .find(|name| taken.insert(name.clone()))
                .expect("numbered names are unlimited")
        })
        .collect()
}

#[cfg(test)]
#[path = "table_test.rs"]
mod tests;
