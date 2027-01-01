//! What typing means besides letters: a snippet's word that is replaced by
//! its text, and a modifier pressed twice. Here is only when: the letters and
//! keys are handed in, and what is to be done is told. On Windows the shell
//! hears them, on Linux the compositor, which hands none of them on.
//!
//! No more is remembered of what was typed than the longest word is long.

use std::time::{Duration, Instant};

/// A word was typed: `erase` letters go, and the text of the snippet at
/// `snippet` comes, with `after` behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expansion {
    pub snippet: usize,
    pub erase: usize,
    pub after: &'static str,
}

#[derive(Default)]
pub struct Expander {
    /// The words, with their snippets' places.
    words: Vec<(Vec<char>, usize)>,
    typed: Vec<char>,
    longest: usize,
}

impl Expander {
    /// The words of the snippets, in their order.
    pub fn new<'a>(words: impl IntoIterator<Item = &'a str>) -> Self {
        let words: Vec<(Vec<char>, usize)> = words
            .into_iter()
            .enumerate()
            .map(|(at, word)| (word.trim().chars().collect::<Vec<_>>(), at))
            // (One letter alone, or a word with a blank in it, would be
            // replaced where nobody means it.)
            .filter(|(word, _)| word.len() > 1 && !word.iter().any(|c| c.is_whitespace()))
            .collect();
        let longest = words.iter().map(|(word, _)| word.len()).max().unwrap_or(0);
        Self {
            words,
            typed: Vec::new(),
            longest,
        }
    }

    /// Nothing before this belongs to a word: another window, a click, an
    /// arrow key.
    pub fn forget(&mut self) {
        self.typed.clear();
    }

    /// The last letter was taken back.
    pub fn back(&mut self) {
        self.typed.pop();
    }

    /// A letter was typed. A word that begins with a sign (`;sig`) is
    /// replaced as soon as it is whole; one that is a word like any other
    /// (`addr`), or the beginning of another's, once a blank comes after it.
    pub fn letter(&mut self, letter: char) -> Option<Expansion> {
        let found = if letter == ' ' {
            self.ends_with().map(|(length, snippet)| Expansion {
                snippet,
                erase: length + 1,
                after: " ",
            })
        } else {
            None
        };
        if found.is_some() {
            self.typed.clear();
            return found;
        }
        self.typed.push(letter);
        // (One more than the longest: what is before a word counts.)
        let most = self.longest + 1;
        if self.typed.len() > most {
            self.typed.drain(..self.typed.len() - most);
        }
        let (length, snippet) = self.ends_with()?;
        let word = &self.typed[self.typed.len() - length..];
        let goes_on = self
            .words
            .iter()
            .any(|(other, _)| other.len() > length && other.starts_with(word));
        if word[0].is_alphanumeric() || goes_on {
            return None;
        }
        self.typed.clear();
        Some(Expansion {
            snippet,
            erase: length,
            after: "",
        })
    }

    /// The longest word what was typed ends with.
    fn ends_with(&self) -> Option<(usize, usize)> {
        self.words
            .iter()
            .filter(|(word, _)| self.typed.ends_with(word))
            .filter(|(word, _)| {
                let before = self.typed.len() - word.len();
                !word[0].is_alphanumeric()
                    || before == 0
                    || !self.typed[before - 1].is_alphanumeric()
            })
            .map(|(word, snippet)| (word.len(), *snippet))
            .max_by_key(|(length, _)| *length)
    }
}

/// How long a tap may take, and how long after one the next may come.
const TAP: Duration = Duration::from_millis(250);
const BETWEEN: Duration = Duration::from_millis(300);

/// A key pressed and let go twice, with nothing else in between.
#[derive(Debug, Default)]
pub struct Taps {
    pressed: Option<Instant>,
    /// When the first tap ended.
    once: Option<Instant>,
}

impl Taps {
    /// The key went down or up. Says whether that was the second tap.
    pub fn key(&mut self, down: bool, now: Instant) -> bool {
        if down {
            // (A key that is held is told again and again.)
            self.pressed.get_or_insert(now);
            return false;
        }
        let Some(pressed) = self.pressed.take() else {
            return false;
        };
        let was_tap = now.duration_since(pressed) <= TAP;
        let first = self.once.take();
        if !was_tap {
            return false;
        }
        if first.is_some_and(|first| pressed.duration_since(first) <= BETWEEN) {
            return true;
        }
        self.once = Some(now);
        false
    }

    /// Something else was pressed: what was begun does not count.
    pub fn other(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(words: &[&str]) -> Expander {
        Expander::new(words.iter().copied())
    }

    fn typed(expander: &mut Expander, text: &str) -> Vec<(usize, usize, &'static str)> {
        text.chars()
            .filter_map(|letter| expander.letter(letter))
            .map(|found| (found.snippet, found.erase, found.after))
            .collect()
    }

    #[test]
    fn a_word_that_begins_with_a_sign_is_replaced_at_once() {
        let mut words = of(&[";sig", ";date"]);
        assert_eq!(typed(&mut words, "hello;sig"), [(0, 4, "")]);
        assert_eq!(
            typed(&mut words, " and ;date;sig"),
            [(1, 5, ""), (0, 4, "")]
        );
    }

    #[test]
    fn a_plain_word_is_replaced_once_it_is_over_and_only_alone() {
        let mut words = of(&["addr"]);
        assert_eq!(typed(&mut words, "addr "), [(0, 5, " ")]);
        assert_eq!(typed(&mut words, "my addr "), [(0, 5, " ")]);
        for text in ["address ", "xaddr ", "9addr ", "addr"] {
            words.forget();
            assert_eq!(typed(&mut words, text), [], "{text}");
        }
    }

    #[test]
    fn a_word_another_begins_with_waits_for_the_blank() {
        let mut words = of(&[";a1", ";a12"]);
        assert_eq!(typed(&mut words, ";a1 "), [(0, 4, " ")]);
        assert_eq!(typed(&mut words, ";a12"), [(1, 4, "")]);
    }

    #[test]
    fn what_was_taken_back_or_left_does_not_count() {
        let mut words = of(&[";sig"]);
        assert_eq!(typed(&mut words, ";six"), []);
        words.back();
        assert_eq!(typed(&mut words, "g"), [(0, 4, "")]);
        typed(&mut words, ";si");
        words.forget();
        assert_eq!(typed(&mut words, "g"), []);
    }

    #[test]
    fn no_more_is_remembered_than_a_word_is_long() {
        let mut words = of(&[";sig"]);
        typed(&mut words, "a long sentence with a secret in it");
        assert_eq!(words.typed.len(), 5);
        let mut none = of(&["a", "two words", ""]);
        assert_eq!(typed(&mut none, "a two words "), []);
        assert!(none.typed.len() <= 1);
    }

    #[test]
    fn two_quick_taps_are_a_key_and_nothing_else_is() {
        let begun = Instant::now();
        let run = |keys: &[(bool, u64)]| {
            let mut taps = Taps::default();
            keys.iter()
                .map(|(down, at)| taps.key(*down, begun + Duration::from_millis(*at)))
                .collect::<Vec<_>>()
        };
        let twice = [(true, 0), (false, 80), (true, 200), (false, 280)];
        assert_eq!(run(&twice), [false, false, false, true]);
        // (A third tap is the first of the next two.)
        let more = [&twice[..], &[(true, 400), (false, 450)]].concat();
        assert_eq!(run(&more).iter().filter(|one| **one).count(), 1);
        // Held too long, or too far apart.
        for keys in [
            [(true, 0), (false, 80), (true, 200), (false, 700)],
            [(true, 0), (false, 80), (true, 600), (false, 650)],
            [(true, 0), (false, 400), (true, 500), (false, 550)],
        ] {
            assert!(!run(&keys).contains(&true), "{keys:?}");
        }
        // With another key in between.
        let mut taps = Taps::default();
        taps.key(true, begun);
        taps.key(false, begun);
        taps.other();
        taps.key(true, begun);
        assert!(!taps.key(false, begun));
    }
}
