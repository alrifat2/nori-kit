use super::*;

fn sorted(mut names: Vec<&str>) -> Vec<&str> {
    names.sort_by(|a, b| natural_order(a, b));
    names
}

#[test]
fn numbers_are_ordered_by_value_and_case_is_ignored() {
    assert_eq!(
        sorted(vec!["img 10", "Zoo", "IMG 9", "apple", "2025", "img 1"]),
        ["2025", "apple", "img 1", "IMG 9", "img 10", "Zoo"]
    );
    assert_eq!(
        sorted(vec![
            "a99999999999999999999999",
            "a100000000000000000000000"
        ]),
        ["a99999999999999999999999", "a100000000000000000000000"]
    );
}

#[test]
fn only_the_same_name_is_equal() {
    assert_ne!(natural_order("a.txt", "A.txt"), Ordering::Equal);
    assert_ne!(natural_order("a01", "a1"), Ordering::Equal);
    assert_eq!(natural_order("a1", "a1"), Ordering::Equal);
}
