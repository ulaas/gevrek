//! A snippet's word is replaced by its text while it is typed, in any
//! program. Here is only when: the letters are handed in, and what is to
//! be taken away and put in is told.
//!
//! No more is remembered of what was typed than the longest word is long.

use crate::snippets::Snippet;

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
    pub fn new(snippets: &[Snippet]) -> Self {
        let words: Vec<(Vec<char>, usize)> = snippets
            .iter()
            .enumerate()
            .map(|(at, snippet)| (snippet.keyword.trim().chars().collect::<Vec<_>>(), at))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn of(words: &[&str]) -> Expander {
        let snippets: Vec<Snippet> = words
            .iter()
            .map(|word| Snippet {
                keyword: word.to_string(),
                ..Default::default()
            })
            .collect();
        Expander::new(&snippets)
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
}
