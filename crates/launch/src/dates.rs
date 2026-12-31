//! Days worked out: `today + 3 weeks`, `days until 25 dec`, `10 business
//! days from today`, `2027-01-01 to 2027-03-15`, `next friday`, `week
//! number`.

use crate::Answer;
use jiff::civil::{Date, Weekday};
use jiff::{Span, Unit};

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const DAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

/// A name, or its beginning of three letters and more.
fn begins(whole: &str, said: &str) -> bool {
    said.len() >= 3 && whole.starts_with(said)
}

fn month(said: &str) -> Option<i8> {
    let said = said.trim_end_matches('.');
    // (`sept` is a beginning too; `mar` is March and `may` is May.)
    MONTHS
        .iter()
        .position(|name| begins(name, said))
        .map(|at| at as i8 + 1)
}

fn weekday(said: &str) -> Option<Weekday> {
    DAYS.iter()
        .find(|(name, _)| begins(name, said))
        .map(|(_, day)| *day)
}

/// `3`, `3rd`, `21st`.
fn day_number(said: &str) -> Option<i8> {
    let digits = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| said.strip_suffix(end))
        .unwrap_or(said);
    digits.parse().ok().filter(|day| (1..=31).contains(day))
}

/// A day as people say it. One without its year is the next there is.
pub fn day(said: &str, today: Date) -> Option<Date> {
    let said = said.trim().to_lowercase().replace(',', " ");
    let words: Vec<&str> = said
        .split_whitespace()
        .filter(|word| *word != "of")
        .collect();
    match words[..] {
        ["today" | "now"] => return Some(today),
        ["tomorrow"] => return today.tomorrow().ok(),
        ["yesterday"] => return today.yesterday().ok(),
        ["christmas" | "xmas"] => return coming(today, 12, 25),
        ["new", "year"] | ["new", "years"] => return coming(today, 1, 1),
        ["halloween"] => return coming(today, 10, 31),
        ["end", "month"] => return Some(today.last_of_month()),
        ["end", "year"] => return Some(today.last_of_year()),
        ["next", name] => {
            if let Some(day) = weekday(name) {
                return today.nth_weekday(1, day).ok();
            }
            return match name {
                "week" => today.checked_add(Span::new().weeks(1)).ok(),
                "month" => today.checked_add(Span::new().months(1)).ok(),
                "year" => today.checked_add(Span::new().years(1)).ok(),
                _ => None,
            };
        }
        ["last", name] => return today.nth_weekday(-1, weekday(name)?).ok(),
        [name] => {
            if let Some(day) = weekday(name) {
                return today.nth_weekday(1, day).ok();
            }
            // (Only a whole date: jiff reads other forms as well.)
            let whole = name.len() == 10 && name.bytes().filter(|byte| *byte == b'-').count() == 2;
            return whole.then(|| name.parse().ok()).flatten();
        }
        _ => {}
    }
    let (first, second, year) = match words[..] {
        [first, second] => (first, second, None),
        [first, second, year] if year.len() == 4 => (first, second, Some(year.parse().ok()?)),
        _ => return None,
    };
    let (month, day) = match (month(first), month(second)) {
        (Some(month), _) => (month, day_number(second)?),
        (_, Some(month)) => (month, day_number(first)?),
        _ => return None,
    };
    match year {
        Some(year) => Date::new(year, month, day).ok(),
        None => coming(today, month, day),
    }
}

/// The next such day, today among them. (The 29th of February is not in
/// every year.)
fn coming(today: Date, month: i8, day: i8) -> Option<Date> {
    (0..=8)
        .filter_map(|years| Date::new(today.year().checked_add(years)?, month, day).ok())
        .find(|date| *date >= today)
}

/// So many days, weeks and so on; `true`: of the days people work on.
fn stretch(text: &str) -> Option<(i64, &str, bool)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (count, unit, working) = match words[..] {
        [count, "business" | "working" | "work", unit] => (count, unit, true),
        [count, "weekdays" | "workdays"] => (count, "days", true),
        [count, unit] => (count, unit, false),
        _ => return None,
    };
    let count: i64 = match count {
        "a" | "an" | "one" => 1,
        _ => count
            .parse()
            .ok()
            .filter(|count| (0..=100_000).contains(count))?,
    };
    let unit = match unit {
        "day" | "days" => "days",
        "week" | "weeks" => "weeks",
        "month" | "months" => "months",
        "year" | "years" => "years",
        _ => return None,
    };
    (!working || unit == "days").then_some((count, unit, working))
}

fn works(day: Date) -> bool {
    !matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn moved(from: Date, (count, unit, working): (i64, &str, bool), back: bool) -> Option<Date> {
    if working {
        let mut day = from;
        for _ in 0..count {
            loop {
                day = if back {
                    day.yesterday()
                } else {
                    day.tomorrow()
                }
                .ok()?;
                if works(day) {
                    break;
                }
            }
        }
        return Some(day);
    }
    let count = if back { -count } else { count };
    let span = match unit {
        "days" => Span::new().try_days(count),
        "weeks" => Span::new().try_weeks(count),
        "months" => Span::new().try_months(count),
        _ => Span::new().try_years(count),
    };
    from.checked_add(span.ok()?).ok()
}

fn shown(date: Date) -> String {
    date.strftime("%A, %-d %B %Y").to_string()
}

fn counted(count: i64, unit: &str) -> String {
    let unit = if count == 1 {
        unit.trim_end_matches('s')
    } else {
        unit
    };
    format!("{count} {unit}")
}

fn days_between(from: Date, to: Date) -> Option<i64> {
    Some(i64::from(from.until((Unit::Day, to)).ok()?.get_days()))
}

/// The days people work on after `from` up to and with `to`.
fn working_between(from: Date, to: Date) -> Option<i64> {
    let days = days_between(from, to)?;
    let (whole, mut left) = (days / 7 * 5, days % 7);
    let mut day = to;
    let mut more = 0;
    while left > 0 {
        more += i64::from(works(day));
        day = day.yesterday().ok()?;
        left -= 1;
    }
    Some(whole + more)
}

fn distance(from: Date, to: Date, unit: &str, working: bool) -> Option<Answer> {
    let (early, late) = if from <= to { (from, to) } else { (to, from) };
    let question = format!("{} to {}", shown(from), shown(to));
    if working {
        let count = working_between(early, late)?;
        return Some(Answer::new(counted(count, "working days"), question));
    }
    let days = days_between(early, late)?;
    let text = match unit {
        "weeks" => match (days / 7, days % 7) {
            (weeks, 0) => counted(weeks, "weeks"),
            (weeks, days) => format!("{}, {}", counted(weeks, "weeks"), counted(days, "days")),
        },
        _ => counted(days, "days"),
    };
    let span = early.until((Unit::Year, late)).ok()?;
    let parts: Vec<String> = [
        (i64::from(span.get_years()), "years"),
        (i64::from(span.get_months()), "months"),
        (i64::from(span.get_days()), "days"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, unit)| counted(count, unit))
    .collect();
    let question = if parts.len() > 1 {
        format!("{question}: {}", parts.join(", "))
    } else {
        question
    };
    Some(Answer::new(text, question))
}

/// Where a text is split at the first of these words that is in it.
fn split<'a>(text: &'a str, words: &[&str]) -> Option<(&'a str, &'a str)> {
    words.iter().find_map(|word| text.split_once(word))
}

pub fn answer(typed: &str, now: &jiff::ZonedDateTime) -> Option<Answer> {
    let today = now.date();
    let text = typed.trim().trim_end_matches('?').to_lowercase();
    let on = |date: Date, question: String| Some(Answer::new(shown(date), question));

    if matches!(
        text.as_str(),
        "week number" | "week of the year" | "what week is it" | "current week"
    ) {
        return Some(Answer::new(
            format!("Week {}", today.iso_week_date().week()),
            shown(today),
        ));
    }
    if matches!(text.as_str(), "day of the year" | "day of year") {
        return Some(Answer::new(
            format!("Day {}", today.day_of_year()),
            shown(today),
        ));
    }
    // How long until, how long since, how long between.
    for (word, working, unit) in [
        ("business days ", true, "days"),
        ("working days ", true, "days"),
        ("days ", false, "days"),
        ("weeks ", false, "weeks"),
    ] {
        let rest = text
            .strip_prefix("how many ")
            .unwrap_or(&text)
            .strip_prefix(word);
        let Some(rest) = rest else { continue };
        if let Some(to) = rest
            .strip_prefix("until ")
            .or_else(|| rest.strip_prefix("till "))
        {
            return distance(today, day(to, today)?, unit, working);
        }
        if let Some(since) = rest.strip_prefix("since ") {
            return distance(past(since, today)?, today, unit, working);
        }
        let between = rest
            .strip_prefix("between ")
            .or_else(|| rest.strip_prefix("from "))?;
        let (from, to) = split(between, &[" and ", " to ", " until "])?;
        return distance(day(from, today)?, day(to, today)?, unit, working);
    }
    if let Some(to) = text
        .strip_prefix("time until ")
        .or_else(|| text.strip_prefix("until "))
    {
        return distance(today, day(to, today)?, "days", false);
    }
    // So long from a day, or before it.
    if let Some(length) = text.strip_prefix("in ") {
        let length = stretch(length)?;
        return on(moved(today, length, false)?, format!("{typed}, from today"));
    }
    if let Some(length) = text.strip_suffix(" ago") {
        return on(
            moved(today, stretch(length)?, true)?,
            format!("{typed}, from today"),
        );
    }
    for (word, back) in [(" from ", false), (" after ", false), (" before ", true)] {
        if let Some((length, from)) = text.split_once(word) {
            if let (Some(length), Some(from)) = (stretch(length), day(from, today)) {
                return on(moved(from, length, back)?, typed.trim().to_string());
            }
        }
    }
    for (word, back) in [
        (" + ", false),
        (" plus ", false),
        (" - ", true),
        (" minus ", true),
    ] {
        if let Some((from, rest)) = text.split_once(word) {
            let Some(from) = day(from, today) else {
                continue;
            };
            if let Some(length) = stretch(rest) {
                return on(
                    moved(from, length, back)?,
                    format!("{} {} {}", shown(from), word.trim(), rest),
                );
            }
            if back {
                return distance(day(rest, today)?, from, "days", false);
            }
        }
    }
    if let Some((from, to)) = split(&text, &[" to ", " until "]) {
        if let (Some(from), Some(to)) = (day(from, today), day(to, today)) {
            return distance(from, to, "days", false);
        }
    }
    // A day alone: only where it takes working out which it is. (The name
    // of a program may be a day's or a month's.)
    let words = text.split_whitespace().count();
    let asked = text
        .strip_prefix("when is ")
        .or_else(|| text.strip_prefix("what day is "));
    match asked {
        Some(asked) => {
            let date = day(asked, today)?;
            on(date, away(today, date)?)
        }
        None if words > 1 || text.len() == 10 && text.contains('-') => {
            let date = day(&text, today)?;
            on(date, away(today, date)?)
        }
        None => None,
    }
}

/// A day that has been, where its year is not said.
fn past(said: &str, today: Date) -> Option<Date> {
    let date = day(said, today)?;
    if date <= today {
        return Some(date);
    }
    let has_year = said
        .split(|letter: char| !letter.is_ascii_digit())
        .any(|part| part.len() == 4);
    if has_year {
        return None;
    }
    (1..=8)
        .filter_map(|years| Date::new(today.year() - years, date.month(), date.day()).ok())
        .find(|date| *date <= today)
}

fn away(today: Date, date: Date) -> Option<String> {
    Some(match days_between(today, date)? {
        0 => "today".to_string(),
        days if days > 0 => format!("in {}", counted(days, "days")),
        days => format!("{} ago", counted(-days, "days")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(typed: &str) -> Option<String> {
        // A Friday.
        let now = jiff::civil::date(2027, 1, 1)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap();
        answer(typed, &now).map(|answer| answer.text)
    }

    #[test]
    fn a_day_is_found_from_another() {
        for (typed, wanted) in [
            ("today + 3 weeks", "Friday, 22 January 2027"),
            ("in 45 days", "Monday, 15 February 2027"),
            ("2 weeks ago", "Friday, 18 December 2026"),
            ("3 days before 1 mar", "Friday, 26 February 2027"),
            ("31 jan 2027 + 1 month", "Sunday, 28 February 2027"),
            ("5 business days from today", "Friday, 8 January 2027"),
            ("next friday", "Friday, 8 January 2027"),
            ("feb 29", "Tuesday, 29 February 2028"),
        ] {
            assert_eq!(asked(typed).as_deref(), Some(wanted), "{typed}");
        }
    }

    #[test]
    fn the_days_between_two_are_counted() {
        for (typed, wanted) in [
            ("days until 25 dec", "358 days"),
            ("days until tomorrow", "1 day"),
            ("days since 25 december", "7 days"),
            ("2027-01-01 to 2027-03-15", "73 days"),
            ("2027-03-15 - 2027-01-01", "73 days"),
            ("weeks until 2027-01-17", "2 weeks, 2 days"),
            (
                "business days between 2027-01-01 and 2027-01-11",
                "6 working days",
            ),
        ] {
            assert_eq!(asked(typed).as_deref(), Some(wanted), "{typed}");
        }
    }

    #[test]
    fn the_week_is_the_one_calendars_print() {
        // (The first of January 2027 is still in the last week of 2026.)
        assert_eq!(asked("week number").as_deref(), Some("Week 53"));
    }

    #[test]
    fn a_programs_name_is_no_day() {
        for typed in [
            "calendar",
            "march",
            "friday",
            "in design",
            "today",
            "monday.com",
            "days gone",
            "last",
            "+ 3 days",
        ] {
            assert_eq!(asked(typed), None, "{typed}");
        }
    }
}
