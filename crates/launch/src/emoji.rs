//! Emoji by their names and by what they are used for.
//!
//! The list (`data/emoji.txt`) is Switchblade's (MIT; its licence is
//! `data/LICENSE-switchblade.txt`): a line for each, the emoji, its name and the words it is found by.

use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Emoji {
    pub emoji: &'static str,
    pub name: &'static str,
    words: &'static str,
}

static ALL: LazyLock<Vec<Emoji>> = LazyLock::new(|| {
    include_str!("../data/emoji.txt")
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            Some(Emoji {
                emoji: parts.next()?,
                name: parts.next()?,
                words: parts.next()?,
            })
        })
        .collect()
});

pub fn all() -> &'static [Emoji] {
    &ALL
}

/// The skin tones, by the names people give them.
pub const TONES: [(&str, char); 5] = [
    ("light", '\u{1F3FB}'),
    ("medium light", '\u{1F3FC}'),
    ("medium", '\u{1F3FD}'),
    ("medium dark", '\u{1F3FE}'),
    ("dark", '\u{1F3FF}'),
];

/// Whether a tone may follow this sign (Unicode's Emoji_Modifier_Base).
fn takes_tone(letter: char) -> bool {
    matches!(letter as u32,
        0x261D | 0x26F9 | 0x270A..=0x270D | 0x1F385 | 0x1F3C2..=0x1F3C4 | 0x1F3C7
        | 0x1F3CA..=0x1F3CC | 0x1F442..=0x1F443 | 0x1F446..=0x1F450 | 0x1F466..=0x1F478
        | 0x1F47C | 0x1F481..=0x1F483 | 0x1F485..=0x1F487 | 0x1F48F | 0x1F491 | 0x1F4AA
        | 0x1F574..=0x1F575 | 0x1F57A | 0x1F590 | 0x1F595..=0x1F596 | 0x1F645..=0x1F647
        | 0x1F64B..=0x1F64F | 0x1F6A3 | 0x1F6B4..=0x1F6B6 | 0x1F6C0 | 0x1F6CC | 0x1F90C
        | 0x1F90F | 0x1F918..=0x1F91F | 0x1F926 | 0x1F930..=0x1F939 | 0x1F93C..=0x1F93E
        | 0x1F977 | 0x1F9B5..=0x1F9B6 | 0x1F9B8..=0x1F9B9 | 0x1F9BB | 0x1F9CD..=0x1F9CF
        | 0x1F9D1..=0x1F9DD | 0x1FAC3..=0x1FAC5 | 0x1FAF0..=0x1FAF8)
}

/// An emoji in a skin tone; as it is where it has none.
pub fn toned(emoji: &str, tone: char) -> String {
    // (Families have no tones: a tone in them would take them apart.)
    let people = emoji.chars().filter(|letter| takes_tone(*letter)).count();
    if people != 1 {
        return emoji.to_string();
    }
    let mut out = String::new();
    let mut letters = emoji.chars().peekable();
    while let Some(letter) = letters.next() {
        out.push(letter);
        if takes_tone(letter) {
            out.push(tone);
            // The tone stands in the place of the sign for "as a picture".
            letters.next_if_eq(&'\u{FE0F}');
        }
    }
    out
}

/// Whether a text is one of them, in whatever tone.
pub fn is_one(text: &str) -> bool {
    let known = |one: &str| ALL.iter().any(|emoji| emoji.emoji == one);
    let toneless = |letter: &char| !('\u{1f3fb}'..='\u{1f3ff}').contains(letter);
    known(text) || known(&text.chars().filter(toneless).collect::<String>())
}

/// Those that `typed` finds, the best first; every one for nothing typed.
pub fn find(typed: &str) -> Vec<Emoji> {
    let typed = typed.trim().trim_matches(':').replace('_', " ");
    let typed = gevrek_letters::plain(&typed);
    if typed.is_empty() {
        return ALL.clone();
    }
    let wanted: Vec<&str> = typed.split_whitespace().collect();
    let mut found: Vec<(u32, usize)> = ALL
        .iter()
        .enumerate()
        .filter_map(|(at, emoji)| {
            let name = gevrek_letters::plain(emoji.name);
            if name == typed || emoji.emoji == typed {
                return Some((0, at));
            }
            let mut worst = if name.starts_with(&typed) { 1 } else { 2 };
            for word in &wanted {
                let starts = |text: &str| {
                    text.split(|letter: char| !letter.is_alphanumeric())
                        .any(|part| part.starts_with(word))
                };
                let whole = emoji.words.split(' ').any(|part| part == *word);
                worst = worst.max(match () {
                    _ if starts(&name) => 1,
                    _ if whole => 3,
                    _ if starts(emoji.words) => 4,
                    _ => return None,
                });
            }
            Some((worst, at))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, at)| ALL[at]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_whole_and_names_none_twice() {
        assert!(ALL.len() > 1800, "{}", ALL.len());
        let mut seen = std::collections::HashSet::new();
        for emoji in all() {
            assert!(!emoji.emoji.is_empty() && !emoji.name.is_empty());
            assert!(seen.insert(emoji.emoji), "{} twice", emoji.name);
        }
    }

    #[test]
    fn an_emoji_is_found_by_its_name_and_by_its_use() {
        assert_eq!(find("partying face")[0].emoji, "\u{1F973}");
        assert!(find("celebrate")
            .iter()
            .any(|emoji| emoji.emoji == "\u{1F973}"));
        assert!(find("xyzzy").is_empty());
        assert_eq!(find("").len(), ALL.len());
    }

    #[test]
    fn a_tone_goes_where_one_can() {
        assert_eq!(toned("\u{1F44D}", '\u{1F3FD}'), "\u{1F44D}\u{1F3FD}");
        assert_eq!(toned("\u{261D}\u{FE0F}", '\u{1F3FB}'), "\u{261D}\u{1F3FB}");
        assert_eq!(toned("\u{1F389}", '\u{1F3FD}'), "\u{1F389}");
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F466}";
        assert_eq!(toned(family, '\u{1F3FD}'), family);
    }
}
