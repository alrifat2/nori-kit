use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nori_core::date::Date;
use objc2::rc::Retained;
use objc2_foundation::{
    NSCalendar, NSCalendarIdentifierGregorian, NSCalendarUnit, NSDate, NSDateComponents,
};

pub fn today() -> Date {
    let (calendar, now) = (gregorian(), NSDate::now());
    let part = |unit| calendar.component_fromDate(unit, &now);
    Date {
        year: part(NSCalendarUnit::Year) as i32,
        month: part(NSCalendarUnit::Month) as u8,
        day: part(NSCalendarUnit::Day) as u8,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

pub fn local_time(time: SystemTime) -> LocalTime {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    let (calendar, moment) = (gregorian(), NSDate::dateWithTimeIntervalSince1970(seconds));
    let part = |unit| calendar.component_fromDate(unit, &moment);
    LocalTime {
        date: Date {
            year: part(NSCalendarUnit::Year) as i32,
            month: part(NSCalendarUnit::Month) as u8,
            day: part(NSCalendarUnit::Day) as u8,
        },
        hour: part(NSCalendarUnit::Hour) as u8,
        minute: part(NSCalendarUnit::Minute) as u8,
        second: part(NSCalendarUnit::Second) as u8,
    }
}

pub fn system_time(local: LocalTime) -> Option<SystemTime> {
    let parts = NSDateComponents::new();
    parts.setYear(local.date.year as isize);
    parts.setMonth(local.date.month.into());
    parts.setDay(local.date.day.into());
    parts.setHour(local.hour.into());
    parts.setMinute(local.minute.into());
    parts.setSecond(local.second.into());
    let seconds = gregorian()
        .dateFromComponents(&parts)?
        .timeIntervalSince1970();
    Duration::try_from_secs_f64(seconds)
        .ok()
        .map(|after| UNIX_EPOCH + after)
}

pub fn first_weekday() -> u8 {
    (NSCalendar::currentCalendar().firstWeekday() as u8).saturating_sub(1) % 7
}

fn gregorian() -> Retained<NSCalendar> {
    NSCalendar::calendarWithIdentifier(unsafe { NSCalendarIdentifierGregorian })
        .unwrap_or_else(NSCalendar::currentCalendar)
}

#[cfg(test)]
#[path = "date_test.rs"]
mod tests;
