//! Timers, alarms and reminders: `timer 12m pasta`, `alarm 7:30`, `remind
//! me to call at 15:00`. Kept in a file, so that one is still due after the
//! shell was started again.

use jiff::civil::Time;
use jiff::{ToSpan, ZonedDateTime};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    pub id: u64,
    pub label: String,
    /// When it is due, in seconds since 1970.
    pub due: i64,
    /// Stopped with this many seconds left.
    #[serde(default)]
    pub paused: Option<i64>,
}

impl Timer {
    pub fn left(&self, now: i64) -> i64 {
        self.paused.unwrap_or(self.due - now).max(0)
    }
}

/// So many seconds: `90s`, `1h 20m`, `1:30` (minutes and seconds), `25`
/// (minutes); and what comes after it.
pub fn duration(text: &str) -> Option<(i64, &str)> {
    let mut rest = text.trim_start();
    let mut total = 0.0;
    let mut read = false;
    let mut hours_before = false;
    loop {
        let end = rest
            .find(|letter: char| !(letter.is_ascii_digit() || letter == '.' || letter == ':'))
            .unwrap_or(rest.len());
        let number = &rest[..end];
        if number.is_empty() || number.len() > 9 {
            break;
        }
        let after = rest[end..].trim_start();
        let word_end = after
            .find(|letter: char| !letter.is_alphabetic())
            .unwrap_or(after.len());
        let word = after[..word_end].to_lowercase();
        if number.contains(':') {
            let parts: Option<Vec<i64>> = number.split(':').map(|part| part.parse().ok()).collect();
            total += match parts?[..] {
                [minutes, seconds] if seconds < 60 => minutes * 60 + seconds,
                [hours, minutes, seconds] if minutes < 60 && seconds < 60 => {
                    hours * 3600 + minutes * 60 + seconds
                }
                _ => return None,
            } as f64;
            read = true;
            rest = after;
            break;
        }
        let Ok(value) = number.parse::<f64>() else {
            break;
        };
        let unit = match word.as_str() {
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "d" | "day" | "days" | "w" | "week" | "weeks" => return None,
            // A number alone: minutes, first or after hours (`1h 30`).
            // After anything else it is part of the name (`10m 2 eggs`).
            _ if !read || hours_before => {
                total += value * 60.0;
                read = true;
                rest = after;
                break;
            }
            _ => break,
        };
        total += value * unit;
        read = true;
        hours_before = unit == 3600.0;
        rest = after[word_end..].trim_start_matches([' ', ',']);
    }
    let seconds = total.round() as i64;
    (read && (1..=86_400).contains(&seconds)).then_some((seconds, rest.trim()))
}

/// `7`, `7:30`, `7:30pm`, `15:00`, and what comes after it.
fn clock(text: &str) -> Option<(Time, &str)> {
    let text = text.trim_start();
    let end = text
        .find(|letter: char| !(letter.is_ascii_digit() || letter == ':'))
        .unwrap_or(text.len());
    let (hour, minute) = text[..end].split_once(':').unwrap_or((&text[..end], "0"));
    let (mut hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
    let after = text[end..].trim_start();
    let lower = after.to_ascii_lowercase();
    let mut rest = after;
    for (word, afternoon) in [("am", false), ("pm", true)] {
        if let Some(more) = lower.strip_prefix(word) {
            if !more.starts_with(char::is_alphanumeric) {
                if !(1..=12).contains(&hour) {
                    return None;
                }
                hour = hour % 12 + if afternoon { 12 } else { 0 };
                rest = &after[2..];
            }
        }
    }
    Some((Time::new(hour, minute, 0, 0).ok()?, rest.trim()))
}

/// The next time it is so late.
fn next(at: Time, tomorrow: bool, now: &ZonedDateTime) -> Option<i64> {
    let mut day = now.date();
    if tomorrow || at <= now.time() {
        day = day.checked_add(1.day()).ok()?;
    }
    let there = day
        .to_datetime(at)
        .to_zoned_datetime(now.time_zone().clone())
        .ok()?;
    Some(there.timestamp().as_second())
}

/// The timer that is typed. Its number is given when it is started.
pub fn read(typed: &str, now: &ZonedDateTime) -> Option<Timer> {
    let typed = typed.trim();
    let lower = typed.to_ascii_lowercase();
    let made = |due, label: &str, usual: &str| {
        let label = if label.is_empty() { usual } else { label };
        Some(Timer {
            id: 0,
            label: label.chars().take(80).collect(),
            due,
            paused: None,
        })
    };
    let second = now.timestamp().as_second();
    if lower.starts_with("timer ") {
        let (seconds, label) = duration(&typed[6..])?;
        return made(second + seconds, label, "Timer");
    }
    if lower.starts_with("alarm ") {
        let rest = typed[6..].trim_start();
        let rest = if rest.to_ascii_lowercase().starts_with("at ") {
            &rest[3..]
        } else {
            rest
        };
        let (at, label) = clock(rest)?;
        return made(next(at, false, now)?, label, "Alarm");
    }
    let start = ["remind me to ", "remind me ", "remind ", "reminder "]
        .iter()
        .find(|start| lower.starts_with(**start))?
        .len();
    let (rest, small) = (&typed[start..], &lower[start..]);
    // The last "in" or "at": "look in the oven in 5m".
    if let Some(at) = small.rfind(" in ") {
        if let Some((seconds, "")) = duration(&rest[at + 4..]) {
            return made(second + seconds, rest[..at].trim(), "Reminder");
        }
    }
    let at = small.rfind(" at ")?;
    let (time, after) = clock(&rest[at + 4..])?;
    let mut label = rest[..at].trim();
    let mut tomorrow = after.eq_ignore_ascii_case("tomorrow");
    if !tomorrow && !after.is_empty() {
        return None;
    }
    if label.to_ascii_lowercase().ends_with(" tomorrow") {
        label = label[..label.len() - 9].trim();
        tomorrow = true;
    }
    made(next(time, tomorrow, now)?, label, "Reminder")
}

/// `4:59`, `1:02:03`.
pub fn shown(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The timers that run, and the file they are kept in.
#[derive(Debug, Default)]
pub struct Timers {
    file: PathBuf,
    pub all: Vec<Timer>,
}

impl Timers {
    pub fn load(file: &Path) -> Self {
        let all = std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            file: file.to_path_buf(),
            all,
        }
    }

    fn save(&self) {
        let written = serde_json::to_string(&self.all)
            .map_err(std::io::Error::other)
            .and_then(|text| {
                if let Some(folder) = self.file.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::write(&self.file, text)
            });
        if let Err(error) = written {
            log::warn!("the timers are not kept: {error}");
        }
    }

    pub fn start(&mut self, mut timer: Timer) {
        timer.id = self.all.iter().map(|known| known.id).max().unwrap_or(0) + 1;
        self.all.push(timer);
        self.all.sort_by_key(|timer| timer.due);
        self.save();
    }

    pub fn remove(&mut self, id: u64) {
        self.all.retain(|timer| timer.id != id);
        self.save();
    }

    /// Stop it, or let it go on.
    pub fn pause(&mut self, id: u64, now: i64) {
        if let Some(timer) = self.all.iter_mut().find(|timer| timer.id == id) {
            match timer.paused.take() {
                Some(left) => timer.due = now + left,
                None => timer.paused = Some(timer.left(now)),
            }
        }
        self.save();
    }

    /// Those that are due, taken out: each is told once.
    pub fn due(&mut self, now: i64) -> Vec<Timer> {
        let (due, rest): (Vec<_>, Vec<_>) = self
            .all
            .drain(..)
            .partition(|timer| timer.paused.is_none() && timer.due <= now);
        self.all = rest;
        if !due.is_empty() {
            self.save();
        }
        due
    }

    /// How many seconds until the next is due; none: nothing runs.
    pub fn next(&self, now: i64) -> Option<i64> {
        self.all
            .iter()
            .filter(|timer| timer.paused.is_none())
            .map(|timer| timer.left(now))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> ZonedDateTime {
        jiff::civil::date(2027, 1, 1)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
    }

    fn after(typed: &str) -> Option<(i64, String)> {
        let now = now();
        read(typed, &now).map(|timer| (timer.due - now.timestamp().as_second(), timer.label))
    }

    #[test]
    fn a_timer_is_read_with_its_name() {
        for (typed, seconds, label) in [
            ("timer 12m pasta", 720, "pasta"),
            ("timer 1h 20m", 4800, "Timer"),
            ("timer 1h30", 5400, "Timer"),
            ("timer 1:30 tea", 90, "tea"),
            ("timer 25", 1500, "Timer"),
            ("timer 10m 2 eggs", 600, "2 eggs"),
            ("timer 1.5 hours", 5400, "Timer"),
            ("timer 1 hour, 30 minutes nap", 5400, "nap"),
            ("alarm 7:30", 70_200, "Alarm"),
            ("alarm at 1pm lunch", 3600, "lunch"),
            ("alarm 12am", 43_200, "Alarm"),
            (
                "remind me to look in the oven in 5m",
                300,
                "look in the oven",
            ),
            ("remind me to call Ada at 15:00", 10_800, "call Ada"),
            ("remind me to call at 3pm tomorrow", 97_200, "call"),
        ] {
            assert_eq!(after(typed), Some((seconds, label.to_string())), "{typed}");
        }
        for typed in [
            "timer",
            "timer x",
            "timer 3 days",
            "timer 0",
            "alarm 25",
            "alarm 13pm",
            "remind me",
            "timers",
            "timer 1:75",
        ] {
            assert_eq!(after(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_timer_is_told_once_and_a_stopped_one_not_at_all() {
        let file = std::env::temp_dir().join(format!("gevrek-timers-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut timers = Timers::load(&file);
        let timer = |due| Timer {
            id: 0,
            label: "x".into(),
            due,
            paused: None,
        };
        timers.start(timer(100));
        timers.start(timer(50));
        assert_eq!(timers.next(40), Some(10));
        let first = timers.all[0].id;
        timers.pause(first, 40);
        assert_eq!(timers.next(40), Some(60));
        assert!(timers.due(60).is_empty());
        timers.pause(first, 60);
        // Kept for the next run.
        let mut again = Timers::load(&file);
        assert_eq!(again.all.len(), 2);
        assert_eq!(again.due(70).len(), 1);
        assert!(again.due(70).is_empty());
        assert_eq!(again.all.len(), 1);
        let _ = std::fs::remove_file(file);
    }
}
