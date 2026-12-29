use super::*;

#[test]
fn labels_use_the_largest_fitting_unit() {
    for (bytes, label) in [
        (0, "0 KB"),
        (1, "1 KB"),
        (840_000, "840 KB"),
        (999_001, "1.0 MB"),
        (4_240_000, "4.2 MB"),
        (99_960_000, "100 MB"),
        (999_600_000, "1.0 GB"),
        (2_500_000_000, "2.5 GB"),
    ] {
        assert_eq!(size_label(bytes), label);
    }
}
