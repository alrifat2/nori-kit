use super::*;

const MESSY: &str = "\u{feff}{ \"b\":1.10, \"a\" : [1,2 ,{ }],\n\"say \\\"hi\\\", {ok}\": [ ],\"n\":12345678901234567890}";

#[test]
fn tidy_json_keeps_order_numbers_and_strings() {
    assert_eq!(
        restyled(MESSY, JsonStyle::Tidy),
        r#"{
  "b": 1.10,
  "a": [
    1,
    2,
    {}
  ],
  "say \"hi\", {ok}": [],
  "n": 12345678901234567890
}
"#
    );
}

#[test]
fn compact_json_drops_only_the_space_between_values() {
    let compact = restyled(MESSY, JsonStyle::Compact);
    assert_eq!(
        compact,
        r#"{"b":1.10,"a":[1,2,{}],"say \"hi\", {ok}":[],"n":12345678901234567890}"#
    );
    let tidy = restyled(MESSY, JsonStyle::Tidy);
    assert_eq!(restyled(&tidy, JsonStyle::Compact), compact);
    assert_eq!(restyled("true", JsonStyle::Compact), "true");
}
