//! What is to come: the calendars of a folder (`*.ics`) and of addresses a
//! person named, with the link of a meeting; and the people of a folder
//! (`*.vcf`), with their birthdays.
//!
//! The rules by which something comes again are read as far as people's
//! calendars use them: every so many days, weeks (on named days), months
//! and years, until a day or a number of times. What is ruled otherwise
//! (`BYSETPOS`, the third Tuesday) is shown at its first time only.

use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    pub begins: ZonedDateTime,
    pub all_day: bool,
    pub place: String,
    /// The address of its meeting.
    pub joins: Option<String>,
}

/// The lines of such a file, those that were broken put together again.
fn lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

/// `DTSTART;TZID=Europe/Oslo:20270104T090000` in its three parts.
fn parted(line: &str) -> Option<(String, &str, &str)> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(at, letter)| {
        quoted ^= letter == '"';
        (letter == ':' && !quoted).then_some(at)
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let (name, parameters) = head.split_once(';').unwrap_or((head, ""));
    // (`item1.EMAIL`: a group before the name says nothing here.)
    let name = name.rsplit('.').next().unwrap_or(name);
    Some((name.to_ascii_uppercase(), parameters, value))
}

fn plain(value: &str) -> String {
    let mut out = String::new();
    let mut letters = value.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            other => out.push(other),
        }
    }
    out
}

fn day_of(text: &str) -> Option<Date> {
    let digits = text.get(..8)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Date::new(
        digits[..4].parse().ok()?,
        digits[4..6].parse().ok()?,
        digits[6..].parse().ok()?,
    )
    .ok()
}

/// A time as a calendar writes it, and whether it is a whole day.
fn time_of(parameters: &str, value: &str, here: &TimeZone) -> Option<(ZonedDateTime, bool)> {
    let day = day_of(value)?;
    let Some(clock) = value.get(8..).and_then(|rest| rest.strip_prefix('T')) else {
        return Some((day.to_zoned_datetime(here.clone()).ok()?, true));
    };
    let part = |from: usize| clock.get(from..from + 2)?.parse::<i8>().ok();
    let time = Time::new(part(0)?, part(2)?, part(4).unwrap_or(0).min(59), 0).ok()?;
    let zone = if clock.ends_with('Z') {
        TimeZone::UTC
    } else {
        // (A zone that is not known by that name: the one here.)
        parameters
            .split(';')
            .find_map(|one| one.strip_prefix("TZID="))
            .and_then(|name| TimeZone::get(name.trim_matches('"')).ok())
            .unwrap_or_else(|| here.clone())
    };
    let at = DateTime::from_parts(day, time)
        .to_zoned_datetime(zone)
        .ok()?;
    Some((at, false))
}

/// The address of a meeting in what an event says.
fn meeting(texts: &[&str]) -> Option<String> {
    const AT: &[&str] = &[
        "zoom.us/j/",
        "zoom.us/my/",
        "meet.google.com/",
        "teams.microsoft.com/l/meetup-join",
        "teams.microsoft.com/meet/",
        "teams.live.com/meet/",
        "webex.com/",
        "whereby.com/",
        "meet.jit.si/",
        "facetime.apple.com/join",
    ];
    texts
        .iter()
        .flat_map(|text| text.split(|c: char| c.is_whitespace() || "<>\"()".contains(c)))
        .find(|word| {
            word.strip_prefix("https://").is_some_and(|rest| {
                AT.iter().any(|at| {
                    // (The page's own name, or one under it.)
                    rest.starts_with(at)
                        || rest
                            .split_once('.')
                            .is_some_and(|(_, under)| under.starts_with(at))
                })
            })
        })
        .map(str::to_string)
}

#[derive(Default)]
struct Written {
    id: String,
    title: String,
    place: String,
    says: String,
    link: String,
    begins: Option<(ZonedDateTime, bool)>,
    ends: Option<ZonedDateTime>,
    rule: String,
    /// Times at which it does not come, or comes otherwise.
    not: Vec<Timestamp>,
    /// It stands in the place of one time of a row.
    instead: Option<Timestamp>,
    off: bool,
}

/// How often something that comes again is looked for at most.
const TIMES: usize = 20_000;

impl Written {
    /// The times it begins at, from its first on, up to `until`.
    fn times(&self, until: &ZonedDateTime) -> Vec<ZonedDateTime> {
        let Some((first, _)) = &self.begins else {
            return Vec::new();
        };
        let part = |name: &str| {
            self.rule
                .split(';')
                .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
        };
        let every: i64 = part("INTERVAL")
            .and_then(|text| text.parse().ok())
            .unwrap_or(1)
            .clamp(1, 1000);
        let most: usize = part("COUNT")
            .and_then(|text| text.parse().ok())
            .unwrap_or(TIMES)
            .min(TIMES);
        let last = part("UNTIL").and_then(|text| {
            let (at, whole) = time_of("", text, first.time_zone())?;
            // (A day: to its end.)
            if whole {
                at.checked_add(Span::new().hours(24)).ok()
            } else {
                Some(at)
            }
        });
        let days: Vec<Weekday> = part("BYDAY")
            .unwrap_or("")
            .split(',')
            .filter_map(|day| {
                Some(match day {
                    "MO" => Weekday::Monday,
                    "TU" => Weekday::Tuesday,
                    "WE" => Weekday::Wednesday,
                    "TH" => Weekday::Thursday,
                    "FR" => Weekday::Friday,
                    "SA" => Weekday::Saturday,
                    "SU" => Weekday::Sunday,
                    _ => return None,
                })
            })
            .collect();
        let often = part("FREQ").unwrap_or("");
        let weekly = often == "WEEKLY" && !days.is_empty();
        let by_days = !days.is_empty() && !matches!(often, "WEEKLY" | "DAILY");
        if by_days || part("BYSETPOS").is_some() || part("BYDAY").is_some() && days.is_empty() {
            return vec![first.clone()];
        }
        let monday = first.date().weekday().to_monday_zero_offset() as i64;
        let mut found = Vec::new();
        for step in 0..TIMES as i64 {
            let span = match often {
                // (Day by day, and those of the weeks that are its own.)
                "WEEKLY" if weekly => {
                    if (monday + step) / 7 % every != 0 {
                        continue;
                    }
                    Span::new().try_days(step)
                }
                "DAILY" => Span::new().try_days(step * every),
                "WEEKLY" => Span::new().try_weeks(step * every),
                "MONTHLY" => Span::new().try_months(step * every),
                "YEARLY" => Span::new().try_years(step * every),
                _ if step == 0 => Ok(Span::new()),
                _ => break,
            };
            let Some(at) = span.ok().and_then(|span| first.checked_add(span).ok()) else {
                break;
            };
            if &at > until || last.as_ref().is_some_and(|last| &at > last) || found.len() >= most {
                break;
            }
            // (The 31st of a month without one is no time of it.)
            let its_day = !matches!(often, "MONTHLY" | "YEARLY") || at.day() == first.day();
            if its_day && (days.is_empty() || days.contains(&at.date().weekday())) {
                found.push(at);
            }
        }
        found
    }
}

/// What a calendar has from `now` on for `days` days, the next first; what
/// runs now is there too.
pub fn events(text: &str, now: &ZonedDateTime, days: i64) -> Vec<Event> {
    let here = now.time_zone();
    let Ok(until) = now.checked_add(Span::new().days(days.clamp(0, 3650))) else {
        return Vec::new();
    };
    let mut all: Vec<Written> = Vec::new();
    let mut one: Option<Written> = None;
    // (An alarm inside an event has a description of its own.)
    let mut inside = 0;
    for line in lines(text) {
        let Some((name, parameters, value)) = parted(&line) else {
            continue;
        };
        match (name.as_str(), value) {
            ("BEGIN", "VEVENT") => {
                one = Some(Written::default());
                inside = 0;
                continue;
            }
            ("END", "VEVENT") => {
                all.extend(one.take());
                continue;
            }
            ("BEGIN", _) => inside += 1,
            ("END", _) => inside -= 1,
            _ => {}
        }
        let Some(event) = one.as_mut().filter(|_| inside == 0) else {
            continue;
        };
        match name.as_str() {
            "UID" => event.id = value.to_string(),
            "SUMMARY" => event.title = crate::text::one_line(&plain(value)),
            "LOCATION" => event.place = crate::text::one_line(&plain(value)),
            "DESCRIPTION" => event.says = plain(value),
            "URL" | "X-GOOGLE-CONFERENCE" | "CONFERENCE" => {
                event.link.push(' ');
                event.link.push_str(value);
            }
            "DTSTART" => event.begins = time_of(parameters, value, here),
            "DTEND" => event.ends = time_of(parameters, value, here).map(|(at, _)| at),
            "RRULE" => event.rule = value.to_ascii_uppercase(),
            "STATUS" => event.off = value.eq_ignore_ascii_case("CANCELLED"),
            "EXDATE" => event.not.extend(
                value
                    .split(',')
                    .filter_map(|one| time_of(parameters, one, here))
                    .map(|(at, _)| at.timestamp()),
            ),
            "RECURRENCE-ID" => {
                event.instead = time_of(parameters, value, here).map(|(at, _)| at.timestamp())
            }
            _ => {}
        }
    }
    let moved: Vec<(String, Timestamp)> = all
        .iter()
        .filter_map(|event| Some((event.id.clone(), event.instead?)))
        .collect();
    let mut found = Vec::new();
    for event in all.iter().filter(|event| !event.off) {
        let Some((first, all_day)) = &event.begins else {
            continue;
        };
        let long = event.ends.as_ref().map_or(0, |ends| {
            ends.timestamp().as_second() - first.timestamp().as_second()
        });
        let long = if *all_day {
            long.max(86_400)
        } else {
            long.max(0)
        };
        for at in event.times(&until) {
            let stamp = at.timestamp();
            let other = event.instead.is_none()
                && moved
                    .iter()
                    .any(|(id, instead)| *id == event.id && *instead == stamp);
            if other
                || event.not.contains(&stamp)
                || at > until
                || stamp.as_second() + long <= now.timestamp().as_second()
            {
                continue;
            }
            found.push(Event {
                title: event.title.clone(),
                begins: if *all_day {
                    at
                } else {
                    stamp.to_zoned_datetime(here.clone())
                },
                all_day: *all_day,
                place: event.place.clone(),
                joins: meeting(&[&event.link, &event.place, &event.says]),
            });
        }
    }
    found.sort_by_key(|event| event.begins.timestamp());
    found
}

/// `Today 14:30`, `Tomorrow`, `Mon 4 Jan 09:00`.
pub fn when(event: &Event, now: &ZonedDateTime) -> String {
    let day = event.begins.date();
    let today = now.date();
    let named = match () {
        _ if day <= today => "Today".to_string(),
        _ if today.tomorrow().is_ok_and(|next| next == day) => "Tomorrow".to_string(),
        _ => day.strftime("%a %-d %b").to_string(),
    };
    if event.all_day {
        named
    } else {
        format!("{named} {}", event.begins.strftime("%H:%M"))
    }
}

/// Someone a person knows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub mail: Vec<String>,
    pub phone: Vec<String>,
    /// The month and the day.
    pub birthday: Option<(i8, i8)>,
}

/// The people of a file of cards.
pub fn people(text: &str) -> Vec<Person> {
    let mut found = Vec::new();
    let mut one: Option<Person> = None;
    for line in lines(text) {
        let Some((name, _, value)) = parted(&line) else {
            continue;
        };
        match (name.as_str(), &mut one) {
            ("BEGIN", _) => one = Some(Person::default()),
            ("END", known) => found.extend(known.take().filter(|one| !one.name.is_empty())),
            ("FN", Some(one)) => one.name = crate::text::one_line(&plain(value)),
            ("EMAIL", Some(one)) => one.mail.push(plain(value)),
            ("TEL", Some(one)) => one
                .phone
                .push(plain(value.strip_prefix("tel:").unwrap_or(value))),
            ("BDAY", Some(one)) => {
                // (`1990-04-17`, `19900417`, `--0417`.)
                let digits: String = value
                    .split('T')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect();
                let of = digits.len().checked_sub(4).and_then(|at| digits.get(at..));
                one.birthday = of
                    .and_then(|of| Some((of[..2].parse().ok()?, of[2..].parse().ok()?)))
                    .filter(|(month, day)| (1..=12).contains(month) && (1..=31).contains(day));
            }
            _ => {}
        }
    }
    found
}

/// The next time a birthday comes. (The 29th of February comes on the 28th
/// where there is none.)
pub fn next_birthday(person: &Person, today: Date) -> Option<Date> {
    let (month, day) = person.birthday?;
    (0..2).find_map(|years| {
        let year = today.year().checked_add(years)?;
        let date = Date::new(year, month, day)
            .or_else(|_| Date::new(year, month, day - 1))
            .ok()?;
        (date >= today).then_some(date)
    })
}

/// The texts of a folder's files of one kind.
pub fn texts(folder: &Path, kind: &str) -> Vec<String> {
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|of| of.eq_ignore_ascii_case(kind))
        })
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> ZonedDateTime {
        // A Monday, nine in the morning.
        DateTime::new(2027, 1, 4, 9, 0, 0, 0)
            .unwrap()
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
    }

    fn shown(body: &str, days: i64) -> Vec<String> {
        let text = format!("BEGIN:VCALENDAR\r\n{body}\r\nEND:VCALENDAR\r\n");
        events(&text, &now(), days)
            .iter()
            .map(|event| format!("{} {}", when(event, &now()), event.title))
            .collect()
    }

    #[test]
    fn what_is_to_come_is_listed_the_next_first() {
        let body = "BEGIN:VEVENT\nSUMMARY:Later\\, there\nDTSTART:20270105T100000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nSUMMARY:Runs\nDTSTART:20270104T083000Z\nDTEND:20270104T093000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nSUMMARY:Over\nDTSTART:20270104T080000Z\nDTEND:20270104T083000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nSUMMARY:Whole\n  day\nDTSTART;VALUE=DATE:20270104\nEND:VEVENT\n\
            BEGIN:VEVENT\nSUMMARY:Off\nSTATUS:CANCELLED\nDTSTART:20270105T100000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nSUMMARY:Oslo\nDTSTART;TZID=Europe/Oslo:20270106T100000\nEND:VEVENT";
        assert_eq!(
            shown(body, 7),
            [
                "Today Whole day",
                "Today 08:30 Runs",
                "Tomorrow 10:00 Later, there",
                "Wed 6 Jan 09:00 Oslo",
            ]
        );
    }

    #[test]
    fn what_comes_again_comes_on_its_days_and_not_on_those_taken_out() {
        let body = "BEGIN:VEVENT\nUID:a\nSUMMARY:Stand-up\nDTSTART:20261228T100000Z\n\
            RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\nEXDATE:20270106T100000Z\nEND:VEVENT\n\
            BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20270108T100000Z\nSUMMARY:Moved\nDTSTART:20270108T150000Z\nEND:VEVENT";
        assert_eq!(
            shown(body, 7),
            ["Today 10:00 Stand-up", "Fri 8 Jan 15:00 Moved"]
        );
        let other = |rule: &str, begins: &str| {
            shown(
                &format!("BEGIN:VEVENT\nSUMMARY:x\nDTSTART:{begins}\nRRULE:{rule}\nEND:VEVENT"),
                40,
            )
            .len()
        };
        // Every other week, from the week before this one.
        assert_eq!(
            other("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU", "20261229T100000Z"),
            3
        );
        assert_eq!(other("FREQ=DAILY;COUNT=3", "20270103T100000Z"), 2);
        assert_eq!(other("FREQ=DAILY;UNTIL=20270106", "20270103T100000Z"), 3);
        assert_eq!(other("FREQ=MONTHLY", "20261031T100000Z"), 1);
        assert_eq!(other("FREQ=YEARLY", "20000110T100000Z"), 1);
        // A rule that is not read: its first time, which is over.
        assert_eq!(other("FREQ=MONTHLY;BYDAY=3TU", "20261215T100000Z"), 0);
    }

    #[test]
    fn a_meetings_address_is_found_and_another_page_is_none() {
        let of = |says: &str| meeting(&["", "Room 4", says]);
        assert_eq!(
            of("Join: <https://us02web.zoom.us/j/123?pwd=x>\nsee you").as_deref(),
            Some("https://us02web.zoom.us/j/123?pwd=x")
        );
        assert!(of("https://meet.google.com/abc-defg-hij").is_some());
        assert!(of("https://example.org/zoom.us/j/1").is_none());
        assert!(of("http://zoom.us/j/1").is_none());
    }

    #[test]
    fn people_are_read_with_their_birthdays() {
        let found = people(
            "BEGIN:VCARD\r\nFN:Ada Example\r\nitem1.EMAIL;TYPE=home:ada@example.org\r\nTEL:+1 555 0100\r\nBDAY:1990-01-03\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:Bo\r\nBDAY:--0229\r\nEND:VCARD\r\n",
        );
        assert_eq!(found[0].mail, ["ada@example.org"]);
        assert_eq!(found[0].phone, ["+1 555 0100"]);
        let today = now().date();
        let next = |person: &Person| next_birthday(person, today).unwrap().to_string();
        assert_eq!(next(&found[0]), "2028-01-03");
        assert_eq!(next(&found[1]), "2027-02-28");
    }
}
