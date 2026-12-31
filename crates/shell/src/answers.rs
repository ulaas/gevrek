//! What the launcher answers by itself: a sum (`2*(3+4)`, `20% off 150`),
//! a measure in another unit (`72 f to c`), a time somewhere else (`3pm
//! pst in est`, `time in tokyo`). Everything is worked out here, on this
//! machine: nothing that is typed is sent anywhere. (What other machines
//! are asked, money and the weather among it, is `gevrek_launch::web`'s.)
//!
//! A text is only answered where all of it is understood. "7 zip" or
//! "code 2" is no question, and the name of a program stays one.

use jiff::{tz::TimeZone, ZonedDateTime};

/// An answer to what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The answer, as it is shown and as it is copied.
    pub text: String,
    /// What was understood, so that a misreading can be seen.
    pub question: String,
}

/// The longest text that is looked at.
const LONGEST: usize = 200;

/// The answer to `typed`, where it is a question this can answer. `now`
/// is the time here.
pub fn answer(typed: &str, now: &ZonedDateTime) -> Option<Answer> {
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > LONGEST {
        return None;
    }
    let text = typed.to_lowercase();
    percentage(&text)
        .or_else(|| conversion(&text))
        .or_else(|| time(&text, now))
        .or_else(|| sum(&text))
}

/// A number as it is shown: so many digits that count, no noughts after
/// them. (0.1 + 0.2 is 0.3 here.) None: no number a person can use.
fn shown(value: f64, digits: usize) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        return Some("0".to_string());
    }
    let size = value.abs().log10().floor() as i32;
    if !(-9..15).contains(&size) {
        return Some(format!("{value:.*e}", digits - 1)).map(|text| {
            // 1.500000e20: without the noughts.
            match text.split_once('e') {
                Some((number, power)) => format!("{}e{power}", trimmed(number)),
                None => text,
            }
        });
    }
    let places = (digits as i32 - 1 - size).max(0) as usize;
    let text = trimmed(&format!("{value:.places$}")).to_string();
    Some(if text == "-0" { "0".to_string() } else { text })
}

fn trimmed(number: &str) -> &str {
    if number.contains('.') {
        number.trim_end_matches('0').trim_end_matches('.')
    } else {
        number
    }
}

/// `20% off 150`, `20% of 150`.
fn percentage(text: &str) -> Option<Answer> {
    let (percent, rest) = text.split_once('%')?;
    let rest = rest.trim_start();
    let (off, whole) = match rest.strip_prefix("off ") {
        Some(whole) => (true, whole),
        None => (false, rest.strip_prefix("of ")?),
    };
    let (percent, whole) = (calculate(percent)?, calculate(whole)?);
    let part = whole * percent / 100.0;
    let value = if off { whole - part } else { part };
    Some(Answer {
        text: shown(value, 12)?,
        question: format!(
            "{}% {} {}",
            shown(percent, 12)?,
            if off { "off" } else { "of" },
            shown(whole, 12)?
        ),
    })
}

/// A sum. A number alone is none: it needs something to work out.
fn sum(text: &str) -> Option<Answer> {
    let mut reader = Reader::new(text)?;
    if reader.words.len() < 2 {
        return None;
    }
    let value = reader.whole()?;
    // (-5 is a number too.)
    if !reader.worked {
        return None;
    }
    Some(Answer {
        text: shown(value, 12)?,
        question: reader
            .words
            .iter()
            .map(|word| match word {
                Word::Number(number) => shown(*number, 15).unwrap_or_default(),
                Word::Sign(sign) => sign.to_string(),
                Word::Name(name) => name.clone(),
            })
            .collect::<Vec<_>>()
            .join(" "),
    })
}

fn calculate(text: &str) -> Option<f64> {
    Reader::new(text)?.whole()
}

#[derive(Debug, Clone, PartialEq)]
enum Word {
    Number(f64),
    Sign(char),
    Name(String),
}

/// A number as people write it: `1,250.5` has its thousands set apart,
/// and in `1,5` the comma stands before the fraction. None where it is
/// neither.
fn number(text: &str) -> Option<f64> {
    if !text.contains(',') {
        return text.parse().ok();
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    let groups: Vec<&str> = whole.split(',').collect();
    let thousands =
        (1..=3).contains(&groups[0].len()) && groups[1..].iter().all(|group| group.len() == 3);
    if thousands {
        let whole = groups.concat();
        return match fraction {
            Some(fraction) => format!("{whole}.{fraction}").parse().ok(),
            None => whole.parse().ok(),
        };
    }
    (fraction.is_none() && groups.len() == 2)
        .then(|| text.replace(',', ".").parse().ok())
        .flatten()
}

/// Reads a sum, the usual rules of what goes before what.
struct Reader {
    words: Vec<Word>,
    at: usize,
    /// Something was worked out, not only read.
    worked: bool,
}

impl Reader {
    fn new(text: &str) -> Option<Self> {
        let letters: Vec<char> = text.chars().collect();
        let mut words = Vec::new();
        let mut at = 0;
        while let Some(&letter) = letters.get(at) {
            let run = |of: fn(char) -> bool| {
                letters[at..]
                    .iter()
                    .take_while(|letter| of(**letter))
                    .collect::<String>()
            };
            match letter {
                ' ' | '\t' => at += 1,
                '0'..='9' | '.' => {
                    let mut said =
                        run(|letter| letter.is_ascii_digit() || matches!(letter, '.' | ','));
                    at += said.len();
                    // 1e6, 2.5e-3 (not the `e` of `2e`, which is a name).
                    let mut power = at + 1;
                    if matches!(letters.get(power), Some('+' | '-')) {
                        power += 1;
                    }
                    if letters.get(at) == Some(&'e')
                        && letters.get(power).is_some_and(char::is_ascii_digit)
                    {
                        while letters.get(power).is_some_and(char::is_ascii_digit) {
                            power += 1;
                        }
                        said.extend(&letters[at..power]);
                        at = power;
                    }
                    words.push(Word::Number(number(&said)?));
                }
                '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' => {
                    at += 1;
                    // (`**` is a power, as `^` is.)
                    if letter == '*' && letters.get(at) == Some(&'*') {
                        at += 1;
                        words.push(Word::Sign('^'));
                    } else {
                        words.push(Word::Sign(letter));
                    }
                }
                '\u{d7}' | '\u{b7}' => {
                    at += 1;
                    words.push(Word::Sign('*'));
                }
                '\u{f7}' => {
                    at += 1;
                    words.push(Word::Sign('/'));
                }
                '\u{2212}' => {
                    at += 1;
                    words.push(Word::Sign('-'));
                }
                '\u{3c0}' => {
                    at += 1;
                    words.push(Word::Name("pi".to_string()));
                }
                'a'..='z' => {
                    let name = run(|letter| letter.is_ascii_lowercase());
                    at += name.len();
                    words.push(Word::Name(name));
                }
                _ => return None,
            }
        }
        Some(Self {
            words,
            at: 0,
            worked: false,
        })
    }

    fn whole(&mut self) -> Option<f64> {
        let value = self.terms()?;
        (self.at == self.words.len() && value.is_finite()).then_some(value)
    }

    fn sign(&self) -> Option<char> {
        match self.words.get(self.at) {
            Some(Word::Sign(sign)) => Some(*sign),
            _ => None,
        }
    }

    fn take(&mut self, sign: char) -> bool {
        let there = self.sign() == Some(sign);
        self.at += usize::from(there);
        there
    }

    /// `a + b - c`; `150 + 20%` adds a fifth of the 150.
    fn terms(&mut self) -> Option<f64> {
        let mut value = self.factors()?;
        while let Some(sign @ ('+' | '-')) = self.sign() {
            self.at += 1;
            self.worked = true;
            let begun = self.at;
            let mut next = self.factors()?;
            let percent_alone = self.at == begun + 2
                && matches!(self.words[begun], Word::Number(_))
                && self.words[begun + 1] == Word::Sign('%');
            if percent_alone {
                next *= value;
            }
            value = if sign == '+' {
                value + next
            } else {
                value - next
            };
        }
        Some(value)
    }

    fn factors(&mut self) -> Option<f64> {
        let mut value = self.signed()?;
        while let Some(sign @ ('*' | '/')) = self.sign() {
            self.at += 1;
            self.worked = true;
            let next = self.signed()?;
            value = if sign == '*' {
                value * next
            } else {
                value / next
            };
        }
        Some(value)
    }

    /// (`-2^2` is -4, as it is on paper.)
    fn signed(&mut self) -> Option<f64> {
        if self.take('-') {
            return Some(-self.signed()?);
        }
        if self.take('+') {
            return self.signed();
        }
        self.power()
    }

    fn power(&mut self) -> Option<f64> {
        let value = self.percent()?;
        if self.take('^') {
            self.worked = true;
            // (From the right: 2^3^2 is 2^9.)
            return Some(value.powf(self.signed()?));
        }
        Some(value)
    }

    fn percent(&mut self) -> Option<f64> {
        let mut value = self.one()?;
        while self.take('%') {
            self.worked = true;
            value /= 100.0;
        }
        Some(value)
    }

    fn one(&mut self) -> Option<f64> {
        let word = self.words.get(self.at)?.clone();
        self.at += 1;
        match word {
            Word::Number(value) => Some(value),
            Word::Sign('(') => {
                let value = self.terms()?;
                self.take(')').then_some(value)
            }
            Word::Sign(_) => None,
            Word::Name(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                _ => {
                    let of: fn(f64) -> f64 = match name.as_str() {
                        "sqrt" => f64::sqrt,
                        "abs" => f64::abs,
                        "round" => f64::round,
                        "floor" => f64::floor,
                        "ceil" => f64::ceil,
                        "ln" => f64::ln,
                        "log" => f64::log10,
                        "sin" => f64::sin,
                        "cos" => f64::cos,
                        "tan" => f64::tan,
                        _ => return None,
                    };
                    if !self.take('(') {
                        return None;
                    }
                    let value = self.terms()?;
                    self.worked = true;
                    self.take(')').then(|| of(value))
                }
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Length,
    Mass,
    Volume,
    Area,
    Speed,
    Data,
    Duration,
    Temperature,
}

/// A unit: how it is written in the answer, what it measures, how many
/// of the kind's first unit it is, and what people call it.
struct Unit(&'static str, Kind, f64, &'static [&'static str]);

/// (Temperatures are not a multiple of each other: see `kelvin`.)
const UNITS: &[Unit] = &[
    Unit("m", Kind::Length, 1.0, &["m", "metre", "meter"]),
    Unit("km", Kind::Length, 1e3, &["km", "kilometre", "kilometer"]),
    Unit(
        "cm",
        Kind::Length,
        1e-2,
        &["cm", "centimetre", "centimeter"],
    ),
    Unit(
        "mm",
        Kind::Length,
        1e-3,
        &["mm", "millimetre", "millimeter"],
    ),
    Unit("mi", Kind::Length, 1609.344, &["mi", "mile"]),
    Unit("yd", Kind::Length, 0.9144, &["yd", "yard"]),
    Unit("ft", Kind::Length, 0.3048, &["ft", "foot", "feet", "'"]),
    Unit("in", Kind::Length, 0.0254, &["in", "inch", "inches", "\""]),
    Unit("nmi", Kind::Length, 1852.0, &["nmi", "nautical mile"]),
    Unit("kg", Kind::Mass, 1.0, &["kg", "kilo", "kilogram"]),
    Unit("g", Kind::Mass, 1e-3, &["g", "gram"]),
    Unit("mg", Kind::Mass, 1e-6, &["mg", "milligram"]),
    Unit("t", Kind::Mass, 1e3, &["t", "tonne"]),
    Unit("lb", Kind::Mass, 0.45359237, &["lb", "pound"]),
    Unit("oz", Kind::Mass, 0.028349523125, &["oz", "ounce"]),
    Unit("st", Kind::Mass, 6.35029318, &["st", "stone"]),
    Unit("l", Kind::Volume, 1.0, &["l", "litre", "liter"]),
    Unit(
        "ml",
        Kind::Volume,
        1e-3,
        &["ml", "millilitre", "milliliter"],
    ),
    Unit(
        "cl",
        Kind::Volume,
        1e-2,
        &["cl", "centilitre", "centiliter"],
    ),
    Unit("US gal", Kind::Volume, 3.785411784, &["gal", "gallon"]),
    Unit("US pt", Kind::Volume, 0.473176473, &["pt", "pint"]),
    Unit("US cup", Kind::Volume, 0.2365882365, &["cup"]),
    Unit(
        "US fl oz",
        Kind::Volume,
        0.0295735295625,
        &["fl oz", "floz"],
    ),
    Unit(
        "tbsp",
        Kind::Volume,
        0.01478676478125,
        &["tbsp", "tablespoon"],
    ),
    Unit("tsp", Kind::Volume, 0.00492892159375, &["tsp", "teaspoon"]),
    Unit("m\u{b2}", Kind::Area, 1.0, &["m2", "m\u{b2}", "sqm"]),
    Unit("km\u{b2}", Kind::Area, 1e6, &["km2", "km\u{b2}"]),
    Unit(
        "ft\u{b2}",
        Kind::Area,
        0.09290304,
        &["ft2", "ft\u{b2}", "sqft"],
    ),
    Unit("ha", Kind::Area, 1e4, &["ha", "hectare"]),
    Unit("acres", Kind::Area, 4046.8564224, &["acre"]),
    Unit("m/s", Kind::Speed, 1.0, &["m/s", "mps"]),
    Unit("km/h", Kind::Speed, 1.0 / 3.6, &["km/h", "kmh", "kph"]),
    Unit("mph", Kind::Speed, 0.44704, &["mph"]),
    Unit("kn", Kind::Speed, 1852.0 / 3600.0, &["kn", "knot"]),
    Unit("B", Kind::Data, 1.0, &["b", "byte"]),
    Unit("kB", Kind::Data, 1e3, &["kb", "kilobyte"]),
    Unit("MB", Kind::Data, 1e6, &["mb", "megabyte"]),
    Unit("GB", Kind::Data, 1e9, &["gb", "gigabyte"]),
    Unit("TB", Kind::Data, 1e12, &["tb", "terabyte"]),
    Unit("KiB", Kind::Data, 1024.0, &["kib"]),
    Unit("MiB", Kind::Data, 1048576.0, &["mib"]),
    Unit("GiB", Kind::Data, 1073741824.0, &["gib"]),
    Unit("TiB", Kind::Data, 1099511627776.0, &["tib"]),
    Unit("s", Kind::Duration, 1.0, &["s", "sec", "second"]),
    Unit("ms", Kind::Duration, 1e-3, &["ms", "millisecond"]),
    Unit("min", Kind::Duration, 60.0, &["min", "minute"]),
    Unit("h", Kind::Duration, 3600.0, &["h", "hr", "hour"]),
    Unit("days", Kind::Duration, 86400.0, &["d", "day"]),
    Unit("weeks", Kind::Duration, 604800.0, &["wk", "week"]),
    Unit(
        "\u{b0}C",
        Kind::Temperature,
        1.0,
        &["c", "\u{b0}c", "celsius"],
    ),
    Unit(
        "\u{b0}F",
        Kind::Temperature,
        1.0,
        &["f", "\u{b0}f", "fahrenheit"],
    ),
    Unit("K", Kind::Temperature, 1.0, &["k", "kelvin"]),
];

fn unit(said: &str) -> Option<&'static Unit> {
    let said = said.trim();
    let named = |name: &str| UNITS.iter().find(|unit| unit.3.contains(&name));
    // (Several of them: `miles`, `lbs`.)
    named(said).or_else(|| named(said.strip_suffix('s').filter(|one| one.len() > 1)?))
}

/// `72 f to c`, `5 km in miles`.
fn conversion(text: &str) -> Option<Answer> {
    let (value, from, to) = [" to ", " in ", " as "].iter().find_map(|word| {
        let (what, to) = text.rsplit_once(word)?;
        let what = what.trim();
        // The amount ends where the unit's name begins: after the last
        // digit that is followed by something else. (The 2 of `m2` is
        // the unit's: the first place that can be read counts.)
        what.char_indices()
            .filter(|(at, letter)| *at > 0 && !letter.is_ascii_digit())
            .find_map(|(at, _)| {
                let from = unit(&what[at..])?;
                Some((calculate(&what[..at])?, from, unit(to)?))
            })
    })?;
    if from.1 != to.1 {
        return None;
    }
    let converted = if from.1 == Kind::Temperature {
        let kelvin = match from.0 {
            "\u{b0}C" => value + 273.15,
            "\u{b0}F" => (value + 459.67) * 5.0 / 9.0,
            _ => value,
        };
        match to.0 {
            "\u{b0}C" => kelvin - 273.15,
            "\u{b0}F" => kelvin * 9.0 / 5.0 - 459.67,
            _ => kelvin,
        }
    } else {
        value * from.2 / to.2
    };
    Some(Answer {
        text: format!("{} {}", shown(converted, 7)?, to.0),
        question: format!("{} {} in {}", shown(value, 12)?, from.0, to.0),
    })
}

/// What people call the zones they live in. (By the place, not by the
/// letters: who writes "pst" in July means the time in Los Angeles.)
const ZONES: &[(&str, &str)] = &[
    ("utc", "UTC"),
    ("gmt", "UTC"),
    ("pst", "America/Los_Angeles"),
    ("pdt", "America/Los_Angeles"),
    ("pt", "America/Los_Angeles"),
    ("mst", "America/Denver"),
    ("mdt", "America/Denver"),
    ("mt", "America/Denver"),
    ("cst", "America/Chicago"),
    ("cdt", "America/Chicago"),
    ("ct", "America/Chicago"),
    ("est", "America/New_York"),
    ("edt", "America/New_York"),
    ("et", "America/New_York"),
    ("bst", "Europe/London"),
    ("cet", "Europe/Paris"),
    ("cest", "Europe/Paris"),
    ("eet", "Europe/Athens"),
    ("eest", "Europe/Athens"),
    ("trt", "Europe/Istanbul"),
    ("msk", "Europe/Moscow"),
    ("ist", "Asia/Kolkata"),
    ("jst", "Asia/Tokyo"),
    ("kst", "Asia/Seoul"),
    ("aest", "Australia/Sydney"),
    ("aedt", "Australia/Sydney"),
    ("san francisco", "America/Los_Angeles"),
    ("seattle", "America/Los_Angeles"),
    ("boston", "America/New_York"),
    ("washington", "America/New_York"),
    ("beijing", "Asia/Shanghai"),
    ("delhi", "Asia/Kolkata"),
    ("mumbai", "Asia/Kolkata"),
    ("ankara", "Europe/Istanbul"),
    ("izmir", "Europe/Istanbul"),
    ("munich", "Europe/Berlin"),
    ("barcelona", "Europe/Madrid"),
    ("milan", "Europe/Rome"),
];

/// A zone by what it is called, or by its city ("tokyo", "new york").
fn zone(said: &str, here: &TimeZone) -> Option<TimeZone> {
    let said = said.trim();
    if matches!(said, "here" | "local" | "local time") {
        return Some(here.clone());
    }
    if let Some((_, name)) = ZONES.iter().find(|(known, _)| *known == said) {
        return TimeZone::get(name).ok();
    }
    if said.len() < 3 {
        return None;
    }
    let city = said.replace(' ', "_");
    let name = jiff::tz::db().available().find(|name| {
        name.as_str()
            .rsplit_once('/')
            .is_some_and(|(_, last)| last.eq_ignore_ascii_case(&city))
    })?;
    TimeZone::get(name.as_str()).ok()
}

/// `3pm`, `3:30 pm`, `15:30`, taken from the beginning of a text: the
/// hour, the minute, and what comes after. (A number alone is no time.)
fn clock(text: &str) -> Option<(i8, i8, &str)> {
    let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let end = digits(text);
    let mut hour: i8 = text[..end].parse().ok()?;
    let mut rest = &text[end..];
    let mut minute = None;
    if let Some(after) = rest.strip_prefix(':') {
        if digits(after) != 2 {
            return None;
        }
        minute = after[..2].parse::<i8>().ok();
        rest = &after[2..];
    }
    let spaced = rest.trim_start();
    let half = [("am", 0), ("pm", 12)].into_iter().find_map(|(name, add)| {
        let after = spaced.strip_prefix(name)?;
        (!after.starts_with(|letter: char| letter.is_alphanumeric())).then_some((add, after))
    });
    if let Some((add, after)) = half {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + add;
        rest = after;
    } else {
        minute?;
    }
    let minute = minute.unwrap_or(0);
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute, rest))
}

/// `3pm pst in est`, `15:00 in tokyo`, `time in tokyo`, `now in utc`.
fn time(text: &str, now: &ZonedDateTime) -> Option<Answer> {
    let (what, to) = text
        .rsplit_once(" in ")
        .or_else(|| text.rsplit_once(" to "))?;
    let what = what.trim();
    let here = now.time_zone();
    let asked = if matches!(what, "time" | "now" | "the time" | "what time is it") {
        now.clone()
    } else {
        let (hour, minute, from) = clock(what)?;
        let from = match from.trim() {
            "" => here.clone(),
            said => zone(said, here)?,
        };
        now.with_time_zone(from)
            .with()
            .hour(hour)
            .minute(minute)
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .ok()?
    };
    let there = asked.with_time_zone(zone(to, here)?);
    let day = match there.date().cmp(&asked.date()) {
        std::cmp::Ordering::Less => ", the day before",
        std::cmp::Ordering::Equal => "",
        std::cmp::Ordering::Greater => ", the next day",
    };
    let place = |time: &ZonedDateTime| {
        time.time_zone()
            .iana_name()
            .unwrap_or("here")
            .replace('_', " ")
    };
    Some(Answer {
        text: format!("{}{day}", there.strftime("%H:%M")),
        question: format!(
            "{} {} in {}",
            asked.strftime("%H:%M"),
            place(&asked),
            place(&there)
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A winter's noon in Istanbul.
    fn now() -> ZonedDateTime {
        "2026-12-30T12:00:00+03:00[Europe/Istanbul]"
            .parse()
            .expect("a time")
    }

    fn said(typed: &str) -> Option<String> {
        answer(typed, &now()).map(|answer| answer.text)
    }

    #[test]
    fn sums_are_worked_out_by_the_usual_rules() {
        for (typed, wanted) in [
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("0.1 + 0.2", "0.3"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("2**10", "1024"),
            ("7 / 2", "3.5"),
            ("6 \u{d7} 7", "42"),
            ("sqrt(16) + 1", "5"),
            ("2*pi", "6.28318530718"),
            ("1,250 * 2", "2500"),
            ("1,5 * 2", "3"),
            ("1e3 + 1", "1001"),
            ("5-5", "0"),
            ("2^100", "1.26765060023e30"),
        ] {
            assert_eq!(said(typed).as_deref(), Some(wanted), "{typed}");
        }
    }

    #[test]
    fn a_part_of_a_hundred_is_of_what_it_is_said_of() {
        for (typed, wanted) in [
            ("20% off 150", "120"),
            ("20% of 150", "30"),
            ("150 + 20%", "180"),
            ("150 - 20%", "120"),
            ("150 * 20%", "30"),
        ] {
            assert_eq!(said(typed).as_deref(), Some(wanted), "{typed}");
        }
    }

    #[test]
    fn measures_are_told_in_another_unit_of_the_same_kind() {
        for (typed, wanted) in [
            ("72 F to C", "22.22222 \u{b0}C"),
            ("-40c in f", "-40 \u{b0}F"),
            ("5 km in miles", "3.106856 mi"),
            ("10 in to cm", "25.4 cm"),
            ("10 lbs to kg", "4.535924 kg"),
            ("100 km/h in mph", "62.13712 mph"),
            ("20 m2 to ft2", "215.2782 ft\u{b2}"),
            ("1 gib in mb", "1073.742 MB"),
            ("90 min to h", "1.5 h"),
        ] {
            assert_eq!(said(typed).as_deref(), Some(wanted), "{typed}");
        }
        assert_eq!(said("5 km in kg"), None);
    }

    #[test]
    fn a_time_is_told_as_it_is_somewhere_else() {
        for (typed, wanted) in [
            ("3pm pst in est", "18:00"),
            ("15:30 in utc", "12:30"),
            ("11 pm in tokyo", "05:00, the next day"),
            ("1:00 to new york", "17:00, the day before"),
            ("time in tokyo", "18:00"),
            ("9am utc in here", "12:00"),
        ] {
            assert_eq!(said(typed).as_deref(), Some(wanted), "{typed}");
        }
        for typed in ["25:00 in utc", "13pm in utc", "3 in utc", "3pm in nowhere"] {
            assert_eq!(said(typed), None, "{typed}");
        }
    }

    /// Names of programs, halves of questions and nonsense: no answer,
    /// and nothing that ends the shell.
    #[test]
    fn what_is_no_question_is_not_answered() {
        for typed in [
            "",
            "firefox",
            "7 zip",
            "7-zip",
            "42",
            "-5",
            "pi",
            "e",
            "2+",
            "(2",
            "2 3",
            "1/0",
            "0/0",
            "sqrt",
            "sqrt(-1)",
            "%",
            "20% off",
            "1.2.3 + 1",
            "1,23,4 + 1",
            "in",
            " in ",
            "to c",
            "f to c",
            "\u{130} in c",
            "5 \u{20ac} in c",
            "\u{1f600}+1",
            "c++",
            "notepad++",
        ] {
            assert_eq!(said(typed), None, "{typed}");
        }
        assert_eq!(said(&"(".repeat(100_000)), None);
        assert_eq!(said(&"-".repeat(LONGEST)), None);
    }
}
