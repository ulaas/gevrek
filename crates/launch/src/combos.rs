//! Emoji put together: a few in a row, kept under a name and found as any
//! emoji is. In a file a person may write in as well (`emoji-combos.json`).

use crate::emoji;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The most in a row, and the longest name, in letters.
pub const MOST: usize = 6;
const LONGEST_NAME: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Combo {
    pub emoji: String,
    pub name: String,
}

/// Every one; none where there is no file. One that cannot be read is told,
/// so that it is not written over.
pub fn load(file: &Path) -> Result<Vec<Combo>, String> {
    match std::fs::read(file) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|error| format!("{} cannot be read: {error}", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

fn save(file: &Path, all: &[Combo]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(all).map_err(|error| error.to_string())?;
    crate::write_whole(file, &text).map_err(|error| error.to_string())
}

/// Keep one; the same emoji under another name are renamed.
pub fn keep(file: &Path, new: &Combo) -> Result<(), String> {
    let name: String = crate::text::one_line(&new.name)
        .chars()
        .take(LONGEST_NAME)
        .collect();
    if name.trim().is_empty() {
        return Err("It needs a name".to_string());
    }
    let mut all = load(file)?;
    let same = |one: &str| gevrek_letters::plain(one) == gevrek_letters::plain(&name);
    if let Some(other) = all
        .iter()
        .find(|one| one.emoji != new.emoji && same(&one.name))
    {
        return Err(format!("{} is called so already", other.emoji));
    }
    match all.iter_mut().find(|one| one.emoji == new.emoji) {
        Some(known) => known.name = name,
        None => all.push(Combo {
            emoji: new.emoji.clone(),
            name,
        }),
    }
    save(file, &all)
}

pub fn forget(file: &Path, emoji: &str) -> Result<(), String> {
    let mut all = load(file)?;
    all.retain(|one| one.emoji != emoji);
    save(file, &all)
}

/// Those whose name has every word, or that are what was typed.
pub fn find(all: &[Combo], typed: &str) -> Vec<Combo> {
    let plain = gevrek_letters::plain(typed);
    all.iter()
        .filter(|one| {
            let name = gevrek_letters::plain(&one.name);
            one.emoji == typed.trim() || plain.split_whitespace().all(|word| name.contains(word))
        })
        .cloned()
        .collect()
}

/// The emoji of a text that has nothing else in it but blanks and commas,
/// each whole. `None`: there is something else, or nothing.
pub fn pieces(text: &str) -> Option<Vec<String>> {
    let extends = |letter: char| {
        matches!(letter as u32,
            0xFE0E | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
    };
    let of_flag = |letter: char| matches!(letter as u32, 0x1F1E6..=0x1F1FF);
    let mut all = Vec::new();
    let mut letters = text.chars().peekable();
    while let Some(first) = letters.next() {
        if first.is_whitespace() || first == ',' {
            continue;
        }
        let mut one = String::from(first);
        if of_flag(first) {
            one.extend(letters.next_if(|letter| of_flag(*letter)));
        }
        while let Some(next) = letters.next_if(|next| *next == '\u{200D}' || extends(*next)) {
            one.push(next);
            if next == '\u{200D}' {
                one.extend(letters.next());
            }
        }
        if !emoji::is_one(&one) {
            return None;
        }
        all.push(one);
    }
    (!all.is_empty()).then_some(all)
}

/// What is being put together, as it is typed: `fire, dog, ho` or `🔥🐶 =
/// This is fine`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Making {
    pub emoji: Vec<String>,
    /// What is typed after them and is no emoji yet.
    pub rest: String,
    pub name: Option<String>,
}

pub fn making(typed: &str) -> Making {
    let (parts, name) = match typed.split_once('=') {
        Some((parts, name)) => (parts, Some(name.trim().to_string())),
        None => (typed, None),
    };
    let mut made = Making {
        name,
        ..Default::default()
    };
    let count = parts.split(',').count();
    for (at, part) in parts.split(',').enumerate() {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(pieces) = pieces(part) {
            made.emoji.extend(pieces);
        } else if at + 1 == count && made.name.is_none() {
            made.rest = part.to_string();
        } else if let Some(best) = emoji::find(part).first() {
            made.emoji.push(best.emoji.to_string());
        } else {
            made.rest = part.to_string();
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASTRONAUT: &str = "\u{1F468}\u{200D}\u{1F680}";

    #[test]
    fn a_text_of_emoji_is_taken_apart_and_any_other_is_not() {
        let of = |text: &str| pieces(text);
        let all = format!("\u{1F30D}{ASTRONAUT} \u{1F52B},{ASTRONAUT}");
        assert_eq!(
            of(&all).unwrap(),
            ["\u{1F30D}", ASTRONAUT, "\u{1F52B}", ASTRONAUT]
        );
        let flags = "\u{1F1EE}\u{1F1F9}\u{1F1F9}\u{1F1F7}";
        assert_eq!(of(flags).unwrap().len(), 2);
        assert_eq!(of("\u{1F44D}\u{1F3FD}\u{1F525}").unwrap().len(), 2);
        for none in ["", " , ", "fire", "\u{1F525}a", "1"] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn they_are_put_together_by_their_names() {
        let made = making("\u{1F436}\u{1F525}, party");
        assert_eq!(made.emoji, ["\u{1F436}", "\u{1F525}"]);
        assert_eq!((made.rest.as_str(), made.name), ("party", None));
        let made = making("partying face, \u{1F525} = So good ");
        assert_eq!(made.emoji, ["\u{1F973}", "\u{1F525}"]);
        assert_eq!(made.name.as_deref(), Some("So good"));
        assert_eq!(made.rest, "");
        assert_eq!(making("xyzzy = no").rest, "xyzzy");
    }

    #[test]
    fn they_are_kept_renamed_and_forgotten() {
        let file = std::env::temp_dir().join(format!("gevrek-combos-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let of = |emoji: &str, name: &str| Combo {
            emoji: emoji.to_string(),
            name: name.to_string(),
        };
        assert!(load(&file).unwrap().is_empty());
        keep(&file, &of("\u{1F680}\u{1F525}", "Ship it")).unwrap();
        assert!(keep(&file, &of("\u{1F680}", "SHIP IT")).is_err());
        assert!(keep(&file, &of("\u{1F680}", "  ")).is_err());
        keep(&file, &of("\u{1F680}\u{1F525}", "Off it goes")).unwrap();
        let all = load(&file).unwrap();
        assert_eq!(all, [of("\u{1F680}\u{1F525}", "Off it goes")]);
        assert_eq!(find(&all, "goes off").len(), 1);
        assert!(find(&all, "ship").is_empty());
        forget(&file, "\u{1F680}\u{1F525}").unwrap();
        assert!(load(&file).unwrap().is_empty());
        std::fs::write(&file, "broken").unwrap();
        assert!(keep(&file, &of("\u{1F680}", "x")).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "broken");
        std::fs::remove_file(&file).unwrap();
    }
}
