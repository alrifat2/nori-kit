use super::*;

#[test]
fn delimiters_are_found_from_the_lines_they_split_evenly() {
    for (text, delimiter) in [
        ("a,b,c\n1,2,3\n", b','),
        ("name;price\nTea;1,50\nMilk;2,25\n", b';'),
        ("a\tb\n1\t2", b'\t'),
        ("a|b|c\n1|2|3", b'|'),
        ("\"a;b;c\",d\n\"1;2\n3\",4\n", b','),
        ("only one column\nof text", b','),
        ("", b','),
    ] {
        assert_eq!(delimiter_of(text), delimiter, "{text:?}");
    }
}

#[test]
fn only_text_that_survives_as_a_number_is_one() {
    for number in ["0", "12", "-3.50", "0.5", "123456789012345"] {
        assert!(is_exact_number(number), "{number}");
    }
    for text in [
        "",
        "-",
        "007",
        "+1",
        "1e5",
        "1,000",
        ".5",
        "5.",
        "1.2.3",
        " 1",
        "NaN",
        "-0",
        "1234567890123456",
        "4%",
    ] {
        assert!(!is_exact_number(text), "{text}");
    }
}

#[test]
fn field_names_are_filled_in_and_never_repeat() {
    let header = ["name", " ", "name", "name 2"].map(String::from);
    assert_eq!(
        field_names(&header, 5),
        ["name", "column 2", "name 2", "name 2 2", "column 5"]
    );
}
