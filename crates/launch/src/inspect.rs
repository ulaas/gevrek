//! What a text that programs write says: a token (JWT), JSON, an address,
//! Base64, a network (`10.0.0.0/24`), a cron line, a time in seconds. And
//! what is made up on the spot: `uuid`, `password`.

use crate::text::{address_decoded, from_base64, one_line};
use crate::Answer;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;

/// The longest text that is looked at.
pub const LONGEST: usize = 64 * 1024;

/// What the text says, a line for each thing; nothing where it is none of
/// these.
pub fn inspect(typed: &str, now: &ZonedDateTime) -> Vec<Answer> {
    let typed = typed.trim();
    made_up(typed)
        .or_else(|| token(typed, now))
        .or_else(|| json(typed))
        .or_else(|| network(typed))
        .or_else(|| cron(typed, now))
        .or_else(|| moment(typed, now))
        .or_else(|| address(typed))
        .or_else(|| coded(typed))
        .unwrap_or_default()
}

fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes)
}

/// Letters that are not taken for one another.
const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%&*-_=+?";

pub fn password(length: usize) -> Option<String> {
    // (Bytes past the last whole round of letters are thrown away: every
    // letter is as likely as the next.)
    let fair = 256 / LETTERS.len() * LETTERS.len();
    let mut out = String::new();
    while out.len() < length {
        for byte in random::<64>()? {
            if usize::from(byte) < fair && out.len() < length {
                out.push(LETTERS[usize::from(byte) % LETTERS.len()] as char);
            }
        }
    }
    Some(out)
}

pub fn uuid() -> Option<String> {
    let mut bytes = random::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn made_up(typed: &str) -> Option<Vec<Answer>> {
    let lower = typed.to_lowercase();
    if matches!(lower.as_str(), "uuid" | "guid") {
        return Some(vec![Answer::new(uuid()?, "A new UUID")]);
    }
    let rest = lower
        .strip_prefix("password")
        .or_else(|| lower.strip_prefix("genpass"))?;
    let length = match rest.trim() {
        "" => 20,
        number if rest.starts_with(' ') => number.parse().ok()?,
        _ => return None,
    };
    if !(8..=128).contains(&length) {
        return None;
    }
    Some(vec![Answer::new(
        password(length)?,
        format!("A new password of {length} letters"),
    )])
}

fn when(second: i64, now: &ZonedDateTime) -> Option<String> {
    let there = Timestamp::from_second(second)
        .ok()?
        .to_zoned_datetime(now.time_zone().clone());
    Some(there.strftime("%A, %-d %B %Y, %H:%M:%S").to_string())
}

fn token(typed: &str, now: &ZonedDateTime) -> Option<Vec<Answer>> {
    let mut parts = typed.split('.');
    let (head, body, _) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !head.starts_with("eyJ") {
        return None;
    }
    let read = |part| serde_json::from_slice::<Value>(&from_base64(part)?).ok();
    let (head, body) = (read(head)?, read(body)?);
    let mut lines = vec![
        Answer::new(
            serde_json::to_string_pretty(&body).ok()?,
            "The token's contents",
        ),
        Answer::new(
            head["alg"].as_str().unwrap_or("none").to_string(),
            "How the token is signed (not checked here)",
        ),
    ];
    for (key, says) in [("iat", "Issued"), ("exp", "Expires")] {
        let Some(second) = body[key].as_f64() else {
            continue;
        };
        let over = key == "exp" && (second as i64) < now.timestamp().as_second();
        let says = if over { "Expired" } else { says };
        lines.extend(when(second as i64, now).map(|text| Answer::new(text, says)));
    }
    Some(lines)
}

fn json(typed: &str) -> Option<Vec<Answer>> {
    if !typed.starts_with(['{', '[']) {
        return None;
    }
    let value: Value = serde_json::from_str(typed).ok()?;
    let says = match &value {
        Value::Object(all) => format!("JSON, an object of {}", all.len()),
        Value::Array(all) => format!("JSON, a list of {}", all.len()),
        _ => return None,
    };
    Some(vec![
        Answer::new(
            serde_json::to_string_pretty(&value).ok()?,
            format!("{says}, tidied"),
        ),
        Answer::new(value.to_string(), format!("{says}, as short as it goes")),
    ])
}

fn network(typed: &str) -> Option<Vec<Answer>> {
    let (address, bits) = typed.split_once('/')?;
    let address: std::net::Ipv4Addr = address.parse().ok()?;
    let bits: u32 = bits.parse().ok().filter(|bits| *bits <= 32)?;
    let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
    let first = u32::from(address) & mask;
    let last = first | !mask;
    let shown = |address: u32| std::net::Ipv4Addr::from(address).to_string();
    let (low, high, count) = if bits >= 31 {
        (first, last, u64::from(last - first) + 1)
    } else {
        (first + 1, last - 1, u64::from(last - first) - 1)
    };
    Some(vec![
        Answer::new(
            format!("{} - {}", shown(low), shown(high)),
            format!("{count} addresses for machines"),
        ),
        Answer::new(format!("{}/{bits}", shown(first)), "The network"),
        Answer::new(shown(mask), "Its mask"),
        Answer::new(shown(last), "Its broadcast address"),
    ])
}

/// One column of a cron line: which of the values it means.
fn column(text: &str, least: u32, most: u32, names: &[&str]) -> Option<u64> {
    let value = |said: &str| {
        let said = said.to_lowercase();
        let number = match names.iter().position(|name| *name == said) {
            Some(at) => at as u32 + least,
            None => said.parse().ok()?,
        };
        (least..=most).contains(&number).then_some(number)
    };
    let mut all = 0;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse::<usize>().ok().filter(|step| *step > 0)?),
            None => (part, 1),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (least, most),
            Some((from, to)) => (value(from)?, value(to)?),
            None if part.contains('/') => (value(range)?, most),
            None => (value(range)?, value(range)?),
        };
        if from > to {
            return None;
        }
        for value in (from..=to).step_by(step) {
            all |= 1u64 << value;
        }
    }
    Some(all)
}

fn cron(typed: &str, now: &ZonedDateTime) -> Option<Vec<Answer>> {
    let columns: Vec<&str> = typed.split_whitespace().collect();
    let [minute, hour, day, month, weekday] = columns[..] else {
        return None;
    };
    // (Five numbers alone may be anything.)
    if !typed.contains('*') {
        return None;
    }
    let minutes = column(minute, 0, 59, &[])?;
    let hours = column(hour, 0, 23, &[])?;
    let days = column(day, 1, 31, &[])?;
    let months = column(
        month,
        1,
        12,
        &[
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ],
    )?;
    let mut weekdays = column(
        weekday,
        0,
        7,
        &["sun", "mon", "tue", "wed", "thu", "fri", "sat"],
    )?;
    // (Sunday is 0 and 7.)
    weekdays |= weekdays >> 7 & 1;
    let has = |all: u64, value: i8| all >> value & 1 == 1;
    let mut runs = Vec::new();
    let mut date = now.date();
    // (Four years and a day: the 29th of February comes in them.)
    for _ in 0..=1462 {
        let on_day = has(days, date.day());
        let on_weekday = has(weekdays, date.weekday().to_sunday_zero_offset());
        // Where both are said, either will do: so cron has it.
        let on = match (day.starts_with('*'), weekday.starts_with('*')) {
            (false, false) => on_day || on_weekday,
            _ => on_day && on_weekday,
        };
        if on && has(months, date.month()) {
            for hour in (0..24).filter(|hour| has(hours, *hour)) {
                for minute in (0..60).filter(|minute| has(minutes, *minute)) {
                    let at = date.at(hour, minute, 0, 0);
                    if at > now.datetime() && runs.len() < 4 {
                        runs.push(at);
                    }
                }
            }
        }
        if runs.len() >= 4 {
            break;
        }
        date = date.tomorrow().ok()?;
    }
    let lines: Vec<Answer> = runs
        .iter()
        .enumerate()
        .map(|(at, run)| {
            Answer::new(
                run.strftime("%A, %-d %B %Y, %H:%M").to_string(),
                if at == 0 { "Runs next" } else { "And then" },
            )
        })
        .collect();
    Some(if lines.is_empty() {
        vec![Answer::new("Never", "No day is like that")]
    } else {
        lines
    })
}

/// A time in seconds, or in thousandths of them, since 1970; and one
/// written as programs write it.
fn moment(typed: &str, now: &ZonedDateTime) -> Option<Vec<Answer>> {
    let digits = typed.bytes().all(|byte| byte.is_ascii_digit());
    let second = match typed.len() {
        10 if digits => typed.parse().ok()?,
        13 if digits => typed.parse::<i64>().ok()? / 1000,
        _ if typed.len() >= 20 && typed.as_bytes()[10] == b'T' => {
            typed.parse::<Timestamp>().ok()?.as_second()
        }
        _ => return None,
    };
    let there = Timestamp::from_second(second).ok()?;
    Some(vec![
        Answer::new(when(second, now)?, "Here"),
        Answer::new(there.to_string(), "In UTC"),
        Answer::new(second.to_string(), "Seconds since 1970"),
    ])
}

fn address(typed: &str) -> Option<Vec<Answer>> {
    if typed.contains(char::is_whitespace) || !typed.starts_with("http") {
        return None;
    }
    let (_, query) = typed.split_once('?')?;
    let query = query.split('#').next()?;
    let mut lines: Vec<Answer> = crate::text::without_tracking(typed)
        .map(|clean| Answer::new(clean, "Without what tracks"))
        .into_iter()
        .collect();
    for part in query.split('&') {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        if !value.is_empty() {
            let value = value.replace('+', " ");
            lines.push(Answer::new(address_decoded(&value).unwrap_or(value), key));
        }
    }
    Some(lines)
}

/// Whether a person can read this.
fn readable(text: &str) -> bool {
    !text.trim().is_empty()
        && !text
            .chars()
            .any(|letter| letter.is_control() && !letter.is_whitespace())
}

fn coded(typed: &str) -> Option<Vec<Answer>> {
    if typed.contains(char::is_whitespace) {
        return None;
    }
    if let Some(text) = address_decoded(typed).filter(|text| readable(text)) {
        return Some(vec![Answer::new(text, "Decoded from an address")]);
    }
    // A word may happen to be Base64: only what is long and has more than
    // small letters in it.
    let looks = typed.len() >= 12
        && typed.len().is_multiple_of(4)
        && typed.bytes().any(|byte| byte.is_ascii_uppercase())
        && typed
            .bytes()
            .any(|byte| byte.is_ascii_digit() || byte == b'=');
    let text = String::from_utf8(looks.then(|| from_base64(typed)).flatten()?).ok()?;
    readable(&text).then(|| {
        let says = format!(
            "Decoded from Base64: {}",
            one_line(&text).chars().take(60).collect::<String>()
        );
        vec![Answer::new(text, says)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::base64;

    fn now() -> ZonedDateTime {
        jiff::civil::date(2027, 1, 1)
            .at(12, 30, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
    }

    fn texts(typed: &str) -> Vec<String> {
        inspect(typed, &now())
            .into_iter()
            .map(|answer| answer.text)
            .collect()
    }

    #[test]
    fn a_network_is_measured() {
        assert_eq!(
            texts("192.168.1.77/24"),
            [
                "192.168.1.1 - 192.168.1.254",
                "192.168.1.0/24",
                "255.255.255.0",
                "192.168.1.255"
            ]
        );
        assert_eq!(texts("10.0.0.5/32")[0], "10.0.0.5 - 10.0.0.5");
        assert_eq!(texts("10.0.0.5/31")[0], "10.0.0.4 - 10.0.0.5");
        assert_eq!(texts("1.2.3.4/0")[2], "0.0.0.0");
        assert!(texts("1.2.3.4/33").is_empty());
    }

    #[test]
    fn a_cron_line_says_when_it_runs() {
        assert_eq!(texts("0 9 * * mon-fri")[0], "Monday, 4 January 2027, 09:00");
        assert_eq!(
            texts("*/20 * * * *")[..2],
            [
                "Friday, 1 January 2027, 12:40",
                "Friday, 1 January 2027, 13:00",
            ]
        );
        // Either the day of the month or that of the week.
        assert_eq!(
            texts("0 0 13 * 7")[..2],
            [
                "Sunday, 3 January 2027, 00:00",
                "Sunday, 10 January 2027, 00:00",
            ]
        );
        assert_eq!(texts("0 0 30 2 *"), ["Never"]);
        assert!(texts("61 * * * *").is_empty());
        assert!(texts("*/0 * * * *").is_empty());
    }

    #[test]
    fn a_token_says_what_it_holds_and_that_it_is_over() {
        let part = |text: &str| base64(text.as_bytes()).trim_end_matches('=').to_string();
        let typed = format!(
            "{}.{}.x",
            part(r#"{"alg":"HS256"}"#),
            part(r#"{"sub":"7","exp":1700000000}"#)
        );
        let lines = inspect(&typed, &now());
        assert!(lines[0].text.contains("\"sub\": \"7\""));
        assert_eq!(lines[1].text, "HS256");
        assert_eq!(lines[2].question, "Expired");
    }

    #[test]
    fn seconds_since_1970_are_a_day() {
        assert_eq!(
            texts("1700000000")[0],
            "Tuesday, 14 November 2023, 22:13:20"
        );
        assert_eq!(texts("1700000000000"), texts("1700000000"));
        assert_eq!(texts("2023-11-14T22:13:20Z"), texts("1700000000"));
    }

    #[test]
    fn what_is_encoded_is_read_and_words_are_left() {
        assert_eq!(texts("SGVsbG8gd29ybGQh"), ["Hello world!"]);
        assert_eq!(texts("SGVsbG8sIHdvcmxkIQ=="), ["Hello, world!"]);
        assert_eq!(texts("hello%20there"), ["hello there"]);
        for word in [
            "firefox",
            "visualstudio",
            "VisualStudio",
            "1password",
            "passwords",
            "password 3",
        ] {
            assert!(texts(word).is_empty(), "{word}");
        }
    }

    #[test]
    fn what_is_made_up_is_another_each_time() {
        let (one, other) = (texts("uuid"), texts("uuid"));
        assert_ne!(one, other);
        assert_eq!(one[0].len(), 36);
        assert_eq!(one[0].as_bytes()[14], b'4');
        assert_eq!(texts("password 32")[0].len(), 32);
        assert_ne!(texts("password"), texts("password"));
    }
}
