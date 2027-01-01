//! What the launcher finds and does besides starting programs.
//!
//! Nothing here draws, and what is worked out is worked out from what is
//! handed in: each part is tested without a desktop. The shell shows what
//! comes of it and carries out what is chosen.

pub mod addresses;
pub mod agenda;
pub mod colour;
pub mod combos;
pub mod copies;
pub mod dates;
pub mod emoji;
pub mod files;
pub mod frames;
pub mod imports;
pub mod inspect;
pub mod layouts;
pub mod links;
pub mod machine;
pub mod notes;
pub mod numbers;
pub mod packs;
pub mod plugins;
pub mod processes;
pub mod rayconfig;
pub mod scripts;
pub mod shots;
pub mod snippets;
pub mod space;
pub mod spots;
pub mod sums;
pub mod text;
pub mod timers;
pub mod tools;
pub mod used;
pub mod web;

/// Where a file really is: one that is a link (into a repository of
/// settings, say) stays a link when it is written.
pub(crate) fn real(file: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf())
}

/// Write a file beside itself and put it in its place: it is whole, or as
/// it was.
pub(crate) fn write_whole(file: &std::path::Path, text: &str) -> std::io::Result<()> {
    let file = &real(file);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// The same, for what only the person is to read.
pub(crate) fn write_private(file: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let file = &real(file);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    let _ = std::fs::remove_file(&new);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&new)
        .and_then(|mut open| open.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&new, file));
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// An answer to what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The answer, as it is shown and as it is copied.
    pub text: String,
    /// What was understood, so that a misreading can be seen.
    pub question: String,
}

impl Answer {
    pub(crate) fn new(text: impl Into<String>, question: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            question: question.into(),
        }
    }
}

/// Every answer to `typed`, the best first; none where it is no question.
pub fn answers(typed: &str, now: &jiff::ZonedDateTime) -> Vec<Answer> {
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > inspect::LONGEST {
        return Vec::new();
    }
    let colours = colour::answers(typed);
    if !colours.is_empty() {
        return colours;
    }
    if let Some(answer) = numbers::answer(typed).or_else(|| dates::answer(typed, now)) {
        return vec![answer];
    }
    inspect::inspect(typed, now)
}

/// Without a window of its own: Windows opens a console for a program that
/// wants one.
pub(crate) fn quiet(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn a_file_that_is_a_link_stays_one() {
        let folder = std::env::temp_dir().join(format!("gevrek-link-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (real, link) = (folder.join("real.json"), folder.join("link.json"));
        std::fs::write(&real, "old").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        for write in [super::write_whole, super::write_private] {
            write(&link, "new").unwrap();
            assert!(link.symlink_metadata().unwrap().is_symlink());
            assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
            std::fs::write(&real, "old").unwrap();
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
