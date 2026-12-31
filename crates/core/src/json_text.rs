const INDENT: &str = "  ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonStyle {
    Tidy,
    Compact,
}

pub fn restyled(json: &str, style: JsonStyle) -> String {
    let mut text = String::with_capacity(json.len());
    let mut depth = 0;
    let mut rest = json.trim_start_matches('\u{feff}').chars().peekable();
    let new_line = |text: &mut String, depth: usize| {
        if style == JsonStyle::Tidy {
            text.push('\n');
            text.push_str(&INDENT.repeat(depth));
        }
    };
    while let Some(letter) = rest.next() {
        match letter {
            '"' => {
                text.push(letter);
                while let Some(letter) = rest.next() {
                    text.push(letter);
                    match letter {
                        '\\' => text.extend(rest.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '[' => {
                text.push(letter);
                while rest.next_if(|letter| letter.is_whitespace()).is_some() {}
                if let Some(end) = rest.next_if(|letter| matches!(letter, '}' | ']')) {
                    text.push(end);
                } else {
                    depth += 1;
                    new_line(&mut text, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                new_line(&mut text, depth);
                text.push(letter);
            }
            ',' => {
                text.push(letter);
                new_line(&mut text, depth);
            }
            ':' if style == JsonStyle::Tidy => text.push_str(": "),
            letter if letter.is_whitespace() => {}
            letter => text.push(letter),
        }
    }
    if style == JsonStyle::Tidy {
        text.push('\n');
    }
    text
}

#[cfg(test)]
#[path = "json_text_test.rs"]
mod tests;
