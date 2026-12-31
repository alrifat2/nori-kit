use super::*;

#[test]
fn today_and_the_week_come_from_the_mac() {
    assert!(today().year >= 2025);
    assert!((1..=12).contains(&today().month));
    assert!(first_weekday() < 7);
}

#[test]
fn a_moment_survives_the_trip_through_local_time() {
    let moment = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
    let local = local_time(moment);
    assert!([2025, 2026].contains(&local.date.year));
    assert_eq!(system_time(local), Some(moment));
}
