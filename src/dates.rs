// SPDX-License-Identifier: GPL-3.0-or-later
//! Calendar arithmetic, and reading what is typed into the reminder form.
//! Plain std on purpose, so it is tested without the UI.
//!
//! A moment is kept as local time in the text form "YYYY-MM-DD HH:MM", which
//! sorts and compares correctly as plain text.

pub type Date = (i32, u32, u32);
pub type Time = (u32, u32);

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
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

pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        _ => 28,
    }
}

fn is_valid(year: i32, month: u32, day: u32) -> bool {
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

// 0 is Sunday and 6 is Saturday
pub fn weekday(year: i32, month: u32, day: u32) -> u32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let month = month.clamp(1, 12);
    let year = if month < 3 { year - 1 } else { year };
    let total =
        year + year / 4 - year / 100 + year / 400 + OFFSETS[(month - 1) as usize] + day as i32;
    total.rem_euclid(7) as u32
}

// days since 1970-01-01, which makes adding days a matter of adding
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    // March is 0, so the leap day comes last
    let month_index = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> Date {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = (if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    }) as u32;
    let year = (year_of_era + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

fn add_days((year, month, day): Date, days: i64) -> Date {
    civil_from_days(days_from_civil(year, month, day) + days)
}

fn stamp((year, month, day): Date, (hour, minute): Time) -> String {
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

// "2026-12-25", with the month and day as one or two digits
fn parse_iso(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 {
        return None;
    }
    let date: Date = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    is_valid(date.0, date.1, date.2).then_some(date)
}

// "12/25/2026", or "12/25/26" for this century
fn parse_us(text: &str) -> Option<Date> {
    let mut parts = text.split('/');
    let (month, day, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let year: i32 = match year.len() {
        2 => 2000 + year.parse::<i32>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    let date: Date = (year, month.parse().ok()?, day.parse().ok()?);
    is_valid(date.0, date.1, date.2).then_some(date)
}

fn parse_date_input(input: &str, today: Date) -> Option<Date> {
    let text = input.trim().to_lowercase();
    match text.as_str() {
        "today" => Some(today),
        "tomorrow" => Some(add_days(today, 1)),
        _ if text.contains('/') => parse_us(&text),
        _ => parse_iso(&text),
    }
}

// "14:30", "2:30pm", "2:30 PM", "2pm" or a bare hour like "14"
fn parse_time_input(input: &str) -> Option<Time> {
    let text = input.trim().to_lowercase();
    let (body, meridiem) = if let Some(body) = text.strip_suffix("am") {
        (body, Some(false))
    } else if let Some(body) = text.strip_suffix("pm") {
        (body, Some(true))
    } else {
        (text.as_str(), None)
    };
    let body = body.trim();
    let (hour, minute) = match body.split_once(':') {
        Some((hour, minute)) => (hour.trim(), minute.trim()),
        None => (body, "0"),
    };
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    let hour = match meridiem {
        Some(afternoon) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour % 12 + if afternoon { 12 } else { 0 }
        }
        None => hour,
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

// "2026-12-25 14:30"
pub fn parse_stamp(text: &str) -> Option<(Date, Time)> {
    let (date, time) = text.split_once(' ')?;
    let (hour, minute) = time.split_once(':')?;
    if time.len() != 5 {
        return None;
    }
    let time: Time = (hour.parse().ok()?, minute.parse().ok()?);
    (time.0 < 24 && time.1 < 60).then_some(())?;
    Some((parse_iso(date)?, time))
}

// the date part of "2026-12-25 14:30", or nothing if that is not what it is
pub fn date_part(stamp: &str) -> &str {
    stamp.get(..10).unwrap_or_default()
}

// the next full hour, which is a fair guess for when a reminder is wanted
pub fn default_time(now: &str) -> String {
    match parse_stamp(now) {
        // past 23:00 the next hour is tomorrow, so the day's last minute stands in
        Some((_, (23, _))) => String::from("23:59"),
        Some((_, (hour, _))) => format!("{:02}:00", hour + 1),
        None => String::from("09:00"),
    }
}

// Turns what was typed into the moment to go off, or says what is wrong. The
// moment has to lie after now, which is in the same text form.
pub fn plan(date_input: &str, time_input: &str, now: &str) -> Result<String, &'static str> {
    let (today, _) = parse_stamp(now).ok_or("The clock could not be read")?;
    let date = parse_date_input(date_input, today).ok_or("Date: YYYY-MM-DD or tomorrow")?;
    let time = parse_time_input(time_input).ok_or("Time: 14:30 or 2:30 pm")?;
    let moment = stamp(date, time);
    if moment.as_str() < now {
        return Err("That time has already passed");
    }
    Ok(moment)
}

// "11:16 PM"
pub fn clock((hour, minute): Time) -> String {
    let (hour, meridiem) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!("{hour}:{minute:02} {meridiem}")
}

fn short_weekday((year, month, day): Date) -> &'static str {
    WEEKDAYS[weekday(year, month, day) as usize]
}

// "Fri, December 25"
pub fn day_title(date: Date) -> String {
    let (_, month, day) = date;
    format!("{}, {} {day}", short_weekday(date), month_name(month))
}

// "Tue, Dec 1 at 11:16 PM"
pub fn describe(moment: &str) -> String {
    let Some((date, time)) = parse_stamp(moment) else {
        return moment.to_owned();
    };
    let (_, month, day) = date;
    format!(
        "{}, {} {day} at {}",
        short_weekday(date),
        &month_name(month)[..3],
        clock(time),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_match_the_calendar() {
        assert_eq!(weekday(2026, 12, 1), 2); // Tuesday
        assert_eq!(weekday(2000, 1, 1), 6); // Saturday
        assert_eq!(weekday(2024, 2, 29), 4); // Thursday
        assert_eq!(weekday(1970, 1, 1), 4); // Thursday
    }

    #[test]
    fn months_have_their_lengths() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn adding_days_crosses_months_and_years() {
        assert_eq!(add_days((2026, 12, 31), 1), (2027, 1, 1));
        assert_eq!(add_days((2024, 2, 28), 2), (2024, 3, 1));
        assert_eq!(add_days((2026, 3, 1), -1), (2026, 2, 28));
        assert_eq!(add_days((2026, 12, 1), 0), (2026, 12, 1));
        assert_eq!(add_days((1970, 1, 1), -1), (1969, 12, 31));
    }

    #[test]
    fn civil_days_round_trip() {
        for days in (-800_000..800_000).step_by(37) {
            let (year, month, day) = civil_from_days(days);
            assert!(is_valid(year, month, day), "{days}");
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn dates_are_read_in_a_few_forms() {
        let today = (2026, 12, 1);
        assert_eq!(parse_date_input("2026-12-25", today), Some((2026, 12, 25)));
        assert_eq!(parse_date_input("2026-1-5", today), Some((2026, 1, 5)));
        assert_eq!(parse_date_input("12/25/2026", today), Some((2026, 12, 25)));
        assert_eq!(parse_date_input("1/5/27", today), Some((2027, 1, 5)));
        assert_eq!(parse_date_input(" Tomorrow ", today), Some((2026, 12, 2)));
        assert_eq!(parse_date_input("TODAY", today), Some(today));
        assert_eq!(parse_date_input("2026-02-29", today), None);
        assert_eq!(parse_date_input("2026-13-01", today), None);
        assert_eq!(parse_date_input("26-12-25", today), None);
        assert_eq!(parse_date_input("2026-12-25-1", today), None);
        assert_eq!(parse_date_input("12/25", today), None);
        assert_eq!(parse_date_input("", today), None);
        assert_eq!(parse_date_input("soon", today), None);
    }

    #[test]
    fn times_are_read_in_a_few_forms() {
        assert_eq!(parse_time_input("14:30"), Some((14, 30)));
        assert_eq!(parse_time_input("9:05"), Some((9, 5)));
        assert_eq!(parse_time_input("2:30pm"), Some((14, 30)));
        assert_eq!(parse_time_input("2:30 PM"), Some((14, 30)));
        assert_eq!(parse_time_input("2pm"), Some((14, 0)));
        assert_eq!(parse_time_input("12am"), Some((0, 0)));
        assert_eq!(parse_time_input("12:15 am"), Some((0, 15)));
        assert_eq!(parse_time_input("12pm"), Some((12, 0)));
        assert_eq!(parse_time_input("14"), Some((14, 0)));
        assert_eq!(parse_time_input("24:00"), None);
        assert_eq!(parse_time_input("13pm"), None);
        assert_eq!(parse_time_input("0am"), None);
        assert_eq!(parse_time_input("10:60"), None);
        assert_eq!(parse_time_input("noon"), None);
        assert_eq!(parse_time_input(""), None);
    }

    #[test]
    fn stamps_are_read_strictly() {
        assert_eq!(
            parse_stamp("2026-12-01 23:16"),
            Some(((2026, 12, 1), (23, 16)))
        );
        assert_eq!(parse_stamp("2026-12-01 3:16"), None);
        assert_eq!(parse_stamp("2026-12-01 24:00"), None);
        assert_eq!(parse_stamp("2026-12-01"), None);
        assert_eq!(parse_stamp(""), None);
        assert_eq!(date_part("2026-12-01 23:16"), "2026-12-01");
        assert_eq!(date_part(""), "");
    }

    #[test]
    fn a_reminder_has_to_lie_ahead() {
        let now = "2026-12-01 23:16";
        assert_eq!(
            plan("2026-12-25", "2:30 pm", now),
            Ok(String::from("2026-12-25 14:30"))
        );
        assert_eq!(
            plan("tomorrow", "09:00", now),
            Ok(String::from("2026-12-02 09:00"))
        );
        assert_eq!(
            plan("today", "23:16", now),
            Ok(String::from("2026-12-01 23:16"))
        );
        assert_eq!(
            plan("today", "23:15", now),
            Err("That time has already passed")
        );
        assert_eq!(
            plan("2026-11-30", "23:59", now),
            Err("That time has already passed")
        );
        assert_eq!(
            plan("someday", "09:00", now),
            Err("Date: YYYY-MM-DD or tomorrow")
        );
        assert_eq!(plan("today", "later", now), Err("Time: 14:30 or 2:30 pm"));
        assert_eq!(
            plan("today", "23:59", ""),
            Err("The clock could not be read")
        );
    }

    #[test]
    fn the_default_time_is_the_next_hour() {
        assert_eq!(default_time("2026-12-01 09:16"), "10:00");
        assert_eq!(default_time("2026-12-01 00:00"), "01:00");
        assert_eq!(default_time("2026-12-01 22:59"), "23:00");
        assert_eq!(default_time("2026-12-01 23:16"), "23:59");
        assert_eq!(default_time(""), "09:00");
    }

    #[test]
    fn moments_are_described_for_people() {
        assert_eq!(describe("2026-12-01 23:16"), "Tue, Dec 1 at 11:16 PM");
        assert_eq!(describe("2026-12-25 00:05"), "Fri, Dec 25 at 12:05 AM");
        assert_eq!(describe("2027-01-02 12:00"), "Sat, Jan 2 at 12:00 PM");
        assert_eq!(describe("garbled"), "garbled");
        assert_eq!(clock((0, 0)), "12:00 AM");
        assert_eq!(clock((14, 5)), "2:05 PM");
        assert_eq!(day_title((2026, 12, 25)), "Fri, December 25");
    }
}
