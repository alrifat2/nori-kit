use super::*;

fn date(year: i32, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

#[test]
fn every_day_follows_the_one_before() {
    let mut day = date(1899, 12, 31);
    while day < date(2101, 1, 1) {
        let next = day.plus_days(1);
        let expected = if day.day < day.month_length() {
            date(day.year, day.month, day.day + 1)
        } else if day.month < 12 {
            date(day.year, day.month + 1, 1)
        } else {
            date(day.year + 1, 1, 1)
        };
        assert_eq!(next, expected);
        assert_eq!(next.plus_days(-1), day);
        assert_eq!(next.weekday(), (day.weekday() + 1) % 7);
        day = next;
    }
    assert_eq!(date(1970, 1, 1).weekday(), 4);
    assert_eq!(date(2024, 2, 29).weekday(), 4);
    assert_eq!(date(2000, 2, 1).month_length(), 29);
    assert_eq!(date(1900, 2, 1).month_length(), 28);
}

#[test]
fn months_change_across_years_and_keep_a_real_day() {
    assert_eq!(date(2026, 12, 31).plus_months(1), date(2027, 1, 31));
    assert_eq!(date(2026, 12, 31).plus_months(2), date(2027, 2, 28));
    assert_eq!(date(2027, 1, 5).plus_months(-1), date(2026, 12, 5));
    assert_eq!(date(2026, 12, 1).month_name(), "December");
}

#[test]
fn a_month_sheet_starts_on_the_chosen_weekday() {
    for first_weekday in [0, 1, 6] {
        for month in 1..=12 {
            let sheet = date(2026, month, 15).month_sheet(first_weekday);
            assert_eq!(sheet[0].weekday(), first_weekday);
            assert!(sheet[..7].contains(&date(2026, month, 1)));
            let shown = sheet.iter().filter(|day| day.month == month).count();
            assert_eq!(shown, usize::from(date(2026, month, 1).month_length()));
        }
    }
}

#[test]
fn dates_are_written_month_first() {
    assert_eq!(date(2026, 12, 31).written(), "12/31/2026");
    assert_eq!(date(2027, 3, 9).written(), "03/09/2027");
}
