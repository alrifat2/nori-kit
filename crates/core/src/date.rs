const DAYS_IN_ERA: i64 = 146_097;
const DAYS_BEFORE_1970: i64 = 719_468;
const THURSDAY: i64 = 4;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    pub fn plus_days(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }

    pub fn plus_months(self, months: i32) -> Self {
        let month = self.year * 12 + i32::from(self.month) - 1 + months;
        let first = Self {
            year: month.div_euclid(12),
            month: month.rem_euclid(12) as u8 + 1,
            day: 1,
        };
        Self {
            day: self.day.min(first.month_length()),
            ..first
        }
    }

    pub fn weekday(self) -> u8 {
        (self.days() + THURSDAY).rem_euclid(7) as u8
    }

    pub fn written(self) -> String {
        format!("{:02}/{:02}/{:04}", self.month, self.day, self.year)
    }

    pub fn month_name(self) -> &'static str {
        MONTHS[usize::from(self.month - 1)]
    }

    pub fn month_sheet(self, first_weekday: u8) -> [Self; 42] {
        let first = Self { day: 1, ..self };
        let before = (first.weekday() + 7 - first_weekday % 7) % 7;
        std::array::from_fn(|index| first.plus_days(index as i64 - i64::from(before)))
    }

    fn month_length(self) -> u8 {
        let is_leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        match self.month {
            2 if is_leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    fn days(self) -> i64 {
        let month = i64::from(self.month);
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year = year.rem_euclid(400);
        let day = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        era * DAYS_IN_ERA + year * 365 + year / 4 - year / 100 + day - DAYS_BEFORE_1970
    }

    fn from_days(days: i64) -> Self {
        let days = days + DAYS_BEFORE_1970;
        let era = days.div_euclid(DAYS_IN_ERA);
        let day = days.rem_euclid(DAYS_IN_ERA);
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let day = day - (153 * month + 2) / 5 + 1;
        let month = (month + 2) % 12 + 1;
        Self {
            year: (era * 400 + year + i64::from(month <= 2)) as i32,
            month: month as u8,
            day: day as u8,
        }
    }
}

#[cfg(test)]
#[path = "date_test.rs"]
mod tests;
