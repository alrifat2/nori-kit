pub fn is_web_link(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let address = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    address.is_some_and(|address| {
        address.starts_with(|letter: char| letter.is_alphanumeric() || letter == '[')
            && !address.contains(|letter: char| letter.is_whitespace() || letter.is_control())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_can_be_opened() {
        for link in [
            "https://example.com/a?b=c",
            "HTTP://192.168.0.1",
            "http://[::1]/",
        ] {
            assert!(is_web_link(link), "{link}");
        }
        for text in [
            "hello",
            "https://",
            "file:///etc",
            "https://a b",
            "x-apple:y",
        ] {
            assert!(!is_web_link(text), "{text}");
        }
    }
}
