//! "How do I …": what a person wants to do, in their own words, and the
//! keys and the lessons that are about it. The keys are those of their own
//! configuration.

use crate::lessons::{lessons, Lesson};
use gevrek_model::settings::{BindingDevice, BindingTrigger};
use gevrek_model::Config;
use serde_json::Value;

/// One answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    /// What it does, or what the lesson is called.
    pub title: String,
    /// The keys for it, or what one can do after the lesson.
    pub detail: String,
    /// What is done when it is chosen.
    pub command: Value,
    /// The lesson it is, where it is one.
    pub lesson: Option<&'static str>,
    /// All it is found by.
    words: String,
}

/// Words that say nothing of what is looked for.
const EMPTY: [&str; 37] = [
    "how", "do", "does", "can", "could", "i", "me", "my", "a", "an", "the", "to", "it", "its",
    "is", "of", "this", "that", "in", "on", "with", "and", "or", "please", "where", "what", "see",
    "get", "make", "want", "use", "have", "for", "from", "there", "take", "you",
];

/// What people say, and what it is called here.
const MEANT: [(&str, &[&str]); 22] = [
    ("fullscreen", &["monocle", "maximi", "all the room"]),
    ("full", &["monocle", "maximi"]),
    ("big", &["wider", "increase", "maximi", "grow"]),
    ("large", &["wider", "increase", "maximi", "grow"]),
    ("small", &["decrease", "shrink", "narrower"]),
    ("resize", &["increase", "decrease", "wider", "axis"]),
    ("screenshot", &["picture of", "pictures of"]),
    ("desktop", &["workspace"]),
    ("monitor", &["display"]),
    ("screen", &["display"]),
    ("tab", &["group"]),
    ("split", &["layout"]),
    ("arrange", &["layout", "tile"]),
    ("switch", &["focus", "go to", "show the"]),
    ("change", &["set", "settings"]),
    ("open", &["launcher", "start"]),
    ("run", &["launcher", "start"]),
    ("app", &["program"]),
    ("quit", &["close", "leave", "stop"]),
    ("exit", &["close", "leave", "stop"]),
    ("shortcut", &["key"]),
    ("logout", &["session", "sign out"]),
];

/// Everything there is an answer for: the keys of this configuration first,
/// then the lessons.
pub fn ways(config: &Config) -> Vec<Way> {
    let mut all: Vec<Way> = Vec::new();
    for binding in config.live_bindings().iter().filter(|binding| {
        binding.enabled
            && binding.device == BindingDevice::Keyboard
            && binding.trigger == BindingTrigger::Press
            && binding.normalized_submap() == "default"
    }) {
        let Ok(command) = serde_json::to_value(&binding.command) else {
            continue;
        };
        let keys = gevrek_model::shortcuts::keys_of(binding);
        // (Two sets of keys for one thing are one answer.)
        if let Some(same) = all.iter_mut().find(|way| way.command == command) {
            same.detail = format!("{}  or  {keys}", same.detail);
            continue;
        }
        let does = binding.command.display_name();
        let name = match binding.name.trim() {
            "" | "New binding" => does,
            name => name,
        };
        all.push(Way {
            title: name.to_string(),
            detail: keys,
            words: format!("{name} {does}").to_lowercase(),
            command,
            lesson: None,
        });
    }
    all.extend(lessons().iter().map(of_lesson));
    all
}

fn of_lesson(lesson: &'static Lesson) -> Way {
    let mut words = format!("{} {}", lesson.title, lesson.summary);
    for step in &lesson.steps {
        words.push(' ');
        words.push_str(step.say);
    }
    Way {
        title: lesson.title.to_string(),
        detail: lesson.summary.to_string(),
        command: serde_json::json!({"command": "tutorial", "lesson": lesson.id}),
        lesson: Some(lesson.id),
        words: words.to_lowercase(),
    }
}

/// The answers to what was asked, the best first: every word that says
/// something has to be in it, as it was said or as it is called here.
pub fn find<'a>(ways: &'a [Way], asked: &str) -> Vec<&'a Way> {
    let asked = asked.to_lowercase();
    let wanted: Vec<&str> = asked
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty() && !EMPTY.contains(word))
        .collect();
    let mut found: Vec<(u32, usize, &Way)> = ways
        .iter()
        .enumerate()
        .filter_map(|(at, way)| {
            let title = way.title.to_lowercase();
            let mut worth = 0;
            for word in &wanted {
                // (Windows, moving, closed: by what they begin with.)
                let stem = stem(word);
                worth += if title.contains(stem) {
                    0
                } else if way.words.contains(stem) {
                    2
                } else if MEANT
                    .iter()
                    .filter(|(said, _)| alike(said, stem))
                    .flat_map(|(_, called)| *called)
                    .any(|called| way.words.contains(called))
                {
                    1
                } else {
                    return None;
                };
            }
            Some((worth, at, way))
        })
        .collect();
    found.sort_by_key(|(worth, at, _)| (*worth, *at));
    found.into_iter().map(|(_, _, way)| way).collect()
}

/// Whether two words are one with other ends (big, bigger; not screen,
/// screenshot).
fn alike(one: &str, other: &str) -> bool {
    (one.starts_with(other) || other.starts_with(one)) && one.len().abs_diff(other.len()) <= 3
}

/// A word without what English puts after it.
fn stem(word: &str) -> &str {
    for end in ["ing", "ed", "es", "s", "e"] {
        if let Some(short) = word.strip_suffix(end) {
            if short.chars().count() >= 3 {
                return short;
            }
        }
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_finds_the_keys_and_the_lessons_about_it() {
        let config = gevrek_model::examples::starting_configuration();
        let ways = ways(&config);
        let first = |asked: &str| -> Vec<(String, Option<&'static str>)> {
            let found = find(&ways, asked);
            assert!(!found.is_empty(), "nothing for {asked}");
            found
                .into_iter()
                .take(3)
                .map(|way| (way.title.to_lowercase(), way.lesson))
                .collect()
        };
        for (asked, wanted) in [
            ("how do I close a window?", "close"),
            ("fullscreen", "fullscreen"),
            ("how can I see the next workspace", "workspace"),
            ("make a window bigger", "wider"),
            ("take a screenshot", "screenshot"),
            ("open an app", "starting programs"),
        ] {
            let found = first(asked);
            assert!(
                found.iter().any(|(title, _)| title.contains(wanted)),
                "{asked}: {found:?}"
            );
        }
        let lessons = |asked: &str| -> Vec<&str> {
            find(&ways, asked)
                .iter()
                .filter_map(|way| way.lesson)
                .collect()
        };
        assert!(lessons("scratchpads").contains(&"scratchpads"));
        assert!(lessons("moving windows").contains(&"move"));
        // Nothing asked: all there is. Nonsense: nothing.
        assert_eq!(find(&ways, "how do I").len(), ways.len());
        assert!(find(&ways, "xylophone").is_empty());
        // Every answer does something the window manager knows.
        for way in &ways {
            let command: gevrek_model::command::DispatchCommand =
                serde_json::from_value(way.command.clone()).expect("a command");
            assert!(
                !matches!(command, gevrek_model::command::DispatchCommand::Unknown(_)),
                "{way:?}"
            );
        }
    }
}
