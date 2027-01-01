//! What was copied: of which kind it is (`: links`), and the texts a person
//! keeps (`: kept`), which do not go when others are copied.

use std::path::Path;

/// The word a kind is asked for with, and whether a text is of it.
type Kind = (&'static str, fn(&str) -> bool);

/// Every kind of text.
pub const KINDS: &[Kind] = &[
    ("links", is_link),
    ("colours", is_colour),
    ("mail", is_mail),
    ("numbers", is_number),
    ("files", is_file),
    ("code", is_code),
];

fn is_link(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(char::is_whitespace)
}

fn is_colour(text: &str) -> bool {
    crate::colour::is_written(text)
}

fn is_mail(text: &str) -> bool {
    let text = text.trim().trim_start_matches("mailto:");
    !text.contains(char::is_whitespace)
        && text.split_once('@').is_some_and(|(who, at)| {
            !who.is_empty() && at.contains('.') && !at.contains(['/', '@'])
        })
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    text.contains(|letter: char| letter.is_ascii_digit())
        && text
            .chars()
            .all(|letter| letter.is_ascii_digit() || " .,+-()%\u{a0}".contains(letter))
}

fn is_file(text: &str) -> bool {
    let text = text.trim().trim_matches('"');
    !text.contains('\n')
        && (matches!(text.get(1..3), Some(":\\" | ":/"))
            || text.starts_with("~/")
            || text.starts_with("\\\\")
            || text.starts_with('/') && text[1..].contains('/'))
}

fn is_code(text: &str) -> bool {
    let marks = [
        "{", "}", "();", "=>", "->", "</", "==", "fn ", "def ", "import ", "let ", "const ",
    ];
    let found = marks.iter().filter(|mark| text.contains(**mark)).count();
    found >= 2 && !is_link(text)
}

/// What is asked for after the `:`: a kind where the first word is one's,
/// and the words to look for.
pub fn asked(typed: &str) -> (Option<&'static str>, &str) {
    let typed = typed.trim();
    let (word, rest) = typed.split_once(' ').unwrap_or((typed, ""));
    let kind = KINDS
        .iter()
        .map(|(name, _)| *name)
        .chain(["kept", "pictures"])
        .find(|name| name.eq_ignore_ascii_case(word));
    match kind {
        Some(kind) => (Some(kind), rest.trim()),
        None => (None, typed),
    }
}

/// Whether a text is of a kind.
pub fn is(kind: &str, text: &str) -> bool {
    KINDS.iter().any(|(name, fits)| *name == kind && fits(text))
}

/// The texts a person keeps, the last first.
pub fn load(file: &Path) -> std::io::Result<Vec<String>> {
    match std::fs::read(file) {
        Ok(text) => serde_json::from_slice(&text).map_err(std::io::Error::other),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Keep a text, or no longer. (The file is its owner's to read alone.)
pub fn keep(file: &Path, text: &str, kept: bool) -> std::io::Result<()> {
    let mut all = load(file)?;
    all.retain(|known| known != text);
    if kept {
        all.insert(0, text.to_string());
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&new)
        .and_then(|mut to| std::io::Write::write_all(&mut to, &serde_json::to_vec(&all)?))
        .and_then(|()| std::fs::rename(&new, file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_found_by_its_kind() {
        for (text, kind) in [
            ("https://example.org/a?b=c", "links"),
            ("#40e0d0", "colours"),
            ("someone@example.org", "mail"),
            ("+1 (555) 010-0199", "numbers"),
            ("C:\\work\\a.txt", "files"),
            ("fn main() { let a = 1; }", "code"),
        ] {
            let of: Vec<_> = KINDS
                .iter()
                .filter(|(_, fits)| fits(text))
                .map(|(name, _)| *name)
                .collect();
            assert_eq!(of, [kind], "{text}");
        }
        assert!(KINDS.iter().all(|(_, fits)| !fits("just a few words")));
    }

    #[test]
    fn the_kind_is_the_first_word_and_the_rest_is_looked_for() {
        assert_eq!(asked("links rust"), (Some("links"), "rust"));
        assert_eq!(asked("kept"), (Some("kept"), ""));
        assert_eq!(asked("linkage error"), (None, "linkage error"));
    }

    #[test]
    fn what_is_kept_is_there_again_until_it_is_not() {
        let folder = std::env::temp_dir().join(format!("gevrek-copies-{}", std::process::id()));
        let file = folder.join("kept.json");
        keep(&file, "one", true).unwrap();
        keep(&file, "two", true).unwrap();
        keep(&file, "one", true).unwrap();
        assert_eq!(load(&file).unwrap(), ["one", "two"]);
        keep(&file, "one", false).unwrap();
        assert_eq!(load(&file).unwrap(), ["two"]);
        // One that cannot be read is not written over.
        std::fs::write(&file, "{").unwrap();
        assert!(keep(&file, "three", true).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
