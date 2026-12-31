//! Texts kept to be put in again, by a word or a name, with places in them
//! that are filled in: `{date}`, `{time}`, `{day}`, `{clipboard}`,
//! `{selection}`, `{cursor}` and `{argument name="Who"}`.

use jiff::{Span, ZonedDateTime};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    /// The word it is found by (`;sig`); may be empty.
    pub keyword: String,
    pub name: String,
    pub text: String,
}

/// What the places in a text are filled with.
pub struct Fill<'a> {
    pub now: &'a ZonedDateTime,
    pub clipboard: &'a str,
    pub selection: &'a str,
    /// The arguments, by their names.
    pub arguments: &'a [(String, String)],
}

/// A place that asks for something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub default: Option<String>,
}

/// The snippets of a file. An error: there is a file and it cannot be
/// read, and is not to be written over.
pub fn load(file: &Path) -> std::io::Result<Vec<Snippet>> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(std::io::Error::other),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Written beside it and put in its place: whole, or as it was.
pub fn save(file: &Path, snippets: &[Snippet]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, serde_json::to_string_pretty(snippets)?)?;
    std::fs::rename(&new, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Those that are found, the best first; every one for nothing typed.
pub fn find<'a>(snippets: &'a [Snippet], typed: &str) -> Vec<&'a Snippet> {
    let typed = typed.trim().to_lowercase();
    let mut found: Vec<(u32, usize)> = snippets
        .iter()
        .enumerate()
        .filter_map(|(at, snippet)| {
            let (keyword, name) = (snippet.keyword.to_lowercase(), snippet.name.to_lowercase());
            let all_in = |text: &str| typed.split_whitespace().all(|word| text.contains(word));
            let rank = match () {
                _ if typed.is_empty() => 0,
                _ if keyword == typed => 0,
                _ if !keyword.is_empty() && keyword.starts_with(&typed) => 1,
                _ if name.starts_with(&typed) => 2,
                _ if all_in(&name) => 3,
                _ if all_in(&snippet.text.to_lowercase()) => 4,
                _ => return None,
            };
            Some((rank, at))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, at)| &snippets[at]).collect()
}

enum Token {
    When {
        pattern: Option<String>,
        offset: Option<Span>,
        kind: &'static str,
    },
    Clipboard {
        trim: bool,
    },
    Selection,
    Cursor,
    Argument(Argument),
}

/// `key="a value"`, `key=value` and lone words, up to the closing brace.
/// Gives what was read and how long it was with its braces.
fn attributes(text: &str) -> Option<(Vec<(String, String)>, usize)> {
    let mut out = Vec::new();
    let mut letters = text.char_indices().skip(1).peekable();
    loop {
        while letters
            .next_if(|(_, letter)| *letter == ' ' || *letter == '\t')
            .is_some()
        {}
        let (at, letter) = letters.next()?;
        match letter {
            '}' => return Some((out, at + 1)),
            '{' | '\n' | '"' | '=' => return None,
            _ => {}
        }
        let mut key = String::from(letter);
        while let Some((_, letter)) = letters.next_if(|(_, letter)| !" \t}=\"{\n".contains(*letter))
        {
            key.push(letter);
        }
        let mut value = String::new();
        if letters.next_if(|(_, letter)| *letter == '=').is_some() {
            if letters.next_if(|(_, letter)| *letter == '"').is_some() {
                loop {
                    match letters.next()?.1 {
                        '"' => break,
                        '\n' => return None,
                        '\\' => value.push(letters.next()?.1),
                        letter => value.push(letter),
                    }
                }
            } else {
                while let Some((_, letter)) =
                    letters.next_if(|(_, letter)| !" \t}\"{\n".contains(*letter))
                {
                    value.push(letter);
                }
            }
        }
        out.push((key, value));
    }
}

/// `+3d`, `-2M`: minutes, hours, days, weeks, Months and years.
fn offset(text: &str) -> Option<Span> {
    let back = match text.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let unit = text.chars().last()?;
    let digits = text.get(1..text.len() - unit.len_utf8())?;
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count = digits.parse::<i64>().ok()? * back;
    let span = Span::new();
    match unit {
        'm' => span.try_minutes(count),
        'h' => span.try_hours(count),
        'd' => span.try_days(count),
        'w' => span.try_weeks(count),
        'M' => span.try_months(count),
        'y' => span.try_years(count),
        _ => return None,
    }
    .ok()
}

/// The place that begins here, and how long it is; none: only a brace.
fn token(text: &str) -> Option<(Token, usize)> {
    let (parts, length) = attributes(text)?;
    let (name, rest) = parts.split_first()?;
    if !name.1.is_empty() {
        return None;
    }
    let get = |key: &str| {
        rest.iter()
            .find(|(known, _)| known == key)
            .map(|(_, value)| value.clone())
    };
    let token = match name.0.as_str() {
        kind @ ("date" | "time" | "day") => {
            if rest
                .iter()
                .any(|(key, _)| key != "format" && key != "offset")
            {
                return None;
            }
            Token::When {
                kind: match kind {
                    "date" => "date",
                    "time" => "time",
                    _ => "day",
                },
                pattern: get("format"),
                offset: match get("offset") {
                    Some(text) => Some(offset(&text)?),
                    None => None,
                },
            }
        }
        "clipboard" => match rest {
            [] => Token::Clipboard { trim: false },
            [(bar, _), (trim, _)] if bar == "|" && trim == "trim" => {
                Token::Clipboard { trim: true }
            }
            _ => return None,
        },
        "selection" if rest.is_empty() => Token::Selection,
        "cursor" if rest.is_empty() => Token::Cursor,
        "argument" => Token::Argument(Argument {
            name: get("name").filter(|name| !name.trim().is_empty())?,
            default: get("default"),
        }),
        _ => return None,
    };
    Some((token, length))
}

/// A time by a pattern of Unicode's (`yyyy-MM-dd`, `EEEE`, `HH:mm`, and
/// words between single quotes).
fn formatted(when: &ZonedDateTime, pattern: &str) -> String {
    let letters: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < letters.len() {
        let letter = letters[at];
        if letter == '\'' {
            at += 1;
            if letters.get(at) == Some(&'\'') {
                out.push('\'');
                at += 1;
                continue;
            }
            while at < letters.len() && letters[at] != '\'' {
                out.push(letters[at]);
                at += 1;
            }
            at += 1;
            continue;
        }
        let count = letters[at..]
            .iter()
            .take_while(|next| **next == letter)
            .count();
        let form = match (letter, count) {
            ('y', 4) => "%Y",
            ('y', 2) => "%y",
            ('M', 1) => "%-m",
            ('M', 2) => "%m",
            ('M', 3) => "%b",
            ('M', 4) => "%B",
            ('d', 1) => "%-d",
            ('d', 2) => "%d",
            ('E', 1..=3) => "%a",
            ('E', 4) => "%A",
            ('H', 1) => "%-H",
            ('H', 2) => "%H",
            ('h', 1) => "%-I",
            ('h', 2) => "%I",
            ('m', 1) => "%-M",
            ('m', 2) => "%M",
            ('s', 1) => "%-S",
            ('s', 2) => "%S",
            ('a', 1) => "%p",
            _ => "",
        };
        if form.is_empty() {
            out.extend(&letters[at..at + count]);
        } else {
            out.push_str(&when.strftime(form).to_string());
        }
        at += count;
    }
    out
}

/// What a text asks for before it can be put in, each once.
pub fn arguments(text: &str) -> Vec<Argument> {
    let mut found: Vec<Argument> = Vec::new();
    each(text, |part| {
        if let Part::Token(Token::Argument(argument)) = part {
            match found.iter_mut().find(|known| known.name == argument.name) {
                Some(known) => known.default = known.default.take().or(argument.default),
                None => found.push(argument),
            }
        }
    });
    found
}

enum Part<'a> {
    Text(&'a str),
    Token(Token),
}

fn each(text: &str, mut tell: impl FnMut(Part)) {
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        tell(Part::Text(&rest[..at]));
        rest = &rest[at..];
        match token(rest) {
            Some((token, length)) => {
                tell(Part::Token(token));
                rest = &rest[length..];
            }
            None => {
                tell(Part::Text("{"));
                rest = &rest[1..];
            }
        }
    }
    tell(Part::Text(rest));
}

/// The text with every place filled, and how many letters from its end the
/// cursor belongs. What is put in is not looked at again: a copied text
/// that says `{date}` stays so.
pub fn filled(text: &str, fill: &Fill) -> (String, usize) {
    let mut out = String::new();
    let mut cursor = None;
    each(text, |part| match part {
        Part::Text(text) => out.push_str(text),
        Part::Token(Token::Cursor) => cursor = cursor.or(Some(out.len())),
        Part::Token(Token::Selection) => out.push_str(fill.selection),
        Part::Token(Token::Clipboard { trim }) => out.push_str(if trim {
            fill.clipboard.trim()
        } else {
            fill.clipboard
        }),
        Part::Token(Token::Argument(argument)) => {
            let given = fill
                .arguments
                .iter()
                .find(|(name, _)| *name == argument.name);
            let value = given
                .map(|(_, value)| value.as_str())
                .filter(|value| !value.is_empty());
            out.push_str(value.or(argument.default.as_deref()).unwrap_or(""));
        }
        Part::Token(Token::When {
            kind,
            pattern,
            offset,
        }) => {
            let when = offset
                .and_then(|offset| fill.now.checked_add(offset).ok())
                .unwrap_or_else(|| fill.now.clone());
            let usual = match kind {
                "date" => "yyyy-MM-dd",
                "time" => "HH:mm",
                _ => "EEEE",
            };
            out.push_str(&formatted(&when, pattern.as_deref().unwrap_or(usual)));
        }
    });
    let back = cursor.map_or(0, |at| out[at..].chars().count());
    (out, back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(text: &str) -> (String, usize) {
        let now = jiff::civil::date(2027, 1, 31)
            .at(15, 4, 5, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap();
        filled(
            text,
            &Fill {
                now: &now,
                clipboard: " {date} ",
                selection: "chosen",
                arguments: &[("Who".to_string(), "Ada".to_string())],
            },
        )
    }

    #[test]
    fn places_are_filled_and_what_is_put_in_is_left_alone() {
        for (text, wanted) in [
            ("{date} {time} {day}", "2027-01-31 15:04 Sunday"),
            (
                r#"{date format="d MMM yyyy 'at' h:mm a"}"#,
                "31 Jan 2027 at 3:04 PM",
            ),
            (r#"{date offset=+1M}"#, "2027-02-28"),
            (r#"{time format="HH" offset=-2h}"#, "13"),
            ("[{clipboard}]", "[ {date} ]"),
            ("[{clipboard | trim}]", "[{date}]"),
            ("{selection}", "chosen"),
            (
                r#"Dear {argument name="Who"}, {argument name="x" default="hi"}"#,
                "Dear Ada, hi",
            ),
            ("{ not one } {nothing} {date", "{ not one } {nothing} {date"),
            ("{date offset=soon}", "{date offset=soon}"),
        ] {
            assert_eq!(fill(text).0, wanted, "{text}");
        }
    }

    #[test]
    fn the_cursor_is_counted_from_the_end() {
        assert_eq!(fill("a{cursor}bé{cursor}"), ("abé".to_string(), 2));
        assert_eq!(fill("ab"), ("ab".to_string(), 0));
    }

    #[test]
    fn what_is_asked_for_is_asked_once() {
        let asked =
            arguments(r#"{argument name="a"} {argument name="b"} {argument name="a" default="1"}"#);
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0].default.as_deref(), Some("1"));
    }

    #[test]
    fn the_word_goes_before_the_name_and_the_name_before_the_text() {
        let snippet = |keyword: &str, name: &str, text: &str| Snippet {
            keyword: keyword.into(),
            name: name.into(),
            text: text.into(),
        };
        let all = [
            snippet("", "Address", "sig street"),
            snippet("", "Sig of the house", "x"),
            snippet("sig", "Signature", "Best"),
        ];
        let names: Vec<_> = find(&all, "sig")
            .iter()
            .map(|found| found.name.as_str())
            .collect();
        assert_eq!(names, ["Signature", "Sig of the house", "Address"]);
        assert_eq!(find(&all, "").len(), 3);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_told_and_not_taken_for_an_empty_one() {
        let file =
            std::env::temp_dir().join(format!("gevrek-snippets-{}.json", std::process::id()));
        assert!(load(&file).unwrap().is_empty());
        let all = vec![Snippet {
            keyword: "a".into(),
            name: "b".into(),
            text: "c\nd".into(),
        }];
        save(&file, &all).unwrap();
        assert_eq!(load(&file).unwrap(), all);
        std::fs::write(&file, "{").unwrap();
        assert!(load(&file).is_err());
        let _ = std::fs::remove_file(file);
    }
}
