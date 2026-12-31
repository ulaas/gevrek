//! Notes, one line each, in a file a person may write in as well
//! (`notes.md`).

use std::io::Write;
use std::path::Path;

/// One line of the file that says something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    /// The line as it is in the file.
    line: String,
}

/// Every note, the last first.
pub fn load(file: &Path) -> Vec<Note> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut notes: Vec<Note> = text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| Note {
            text: line.trim().trim_start_matches("- ").to_string(),
            line: line.to_string(),
        })
        .collect();
    notes.reverse();
    notes
}

/// Put a note at the end of the file.
pub fn add(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let before = match std::fs::read(file) {
        Ok(before) => before,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    // (Its last line may have no end, where a person wrote it.)
    let begin = if before.is_empty() || before.ends_with(b"\n") {
        ""
    } else {
        "\n"
    };
    let line = crate::text::one_line(text);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    file.write_all(format!("{begin}- {line}\n").as_bytes())
}

/// Take one line out; everything else stays as it was written.
pub fn forget(file: &Path, note: &Note) -> std::io::Result<()> {
    let text = std::fs::read_to_string(file)?;
    let mut gone = false;
    let kept: String = text
        .split_inclusive('\n')
        .filter(|line| {
            let this = !gone && line.trim_end_matches(['\r', '\n']) == note.line;
            gone |= this;
            !this
        })
        .collect();
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, kept)?;
    std::fs::rename(&new, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_put_at_the_end_and_taken_out_alone() {
        let folder = std::env::temp_dir().join(format!("gevrek-notes-{}", std::process::id()));
        let file = folder.join("notes.md");
        add(&file, "buy milk").unwrap();
        // A person wrote in it, without an end to the line.
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str("\n# Work\n\n  a line of my own");
        std::fs::write(&file, text).unwrap();
        add(&file, "two\nlines").unwrap();
        let notes = load(&file);
        let texts: Vec<_> = notes.iter().map(|note| note.text.as_str()).collect();
        assert_eq!(texts, ["two lines", "a line of my own", "buy milk"]);
        forget(&file, &notes[2]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "\n# Work\n\n  a line of my own\n- two lines\n"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
