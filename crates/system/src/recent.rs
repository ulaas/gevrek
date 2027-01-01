//! The files a program opened lately, for its button's menu on the panel.
//!
//! On Linux they are the desktop's record (`$XDG_DATA_HOME/
//! recently-used.xbel`, the Desktop Bookmark specification): each file
//! there names the programs that opened it (`<bookmark:application>`, by
//! a name and the command it was opened with). A program's are those it
//! is named in, by its name or by the program its command starts.
//!
//! On Windows they are the shortcuts of the Recent folder (`%APPDATA%\
//! Microsoft\Windows\Recent`), which Explorer writes for each file opened
//! through the shell: a program's are the files whose kind it is the one
//! that opens (its extension's executable, as `AssocQueryString` says).
//! Only the newest few dozen are looked at, as the menu opens.

use std::path::PathBuf;

/// A file a program opened lately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    /// Its name, as the menu shows it.
    pub name: String,
}

/// How many of a program's files the menu shows at most.
pub const MOST: usize = 8;

/// A program as its recent files are found by: the names it may be
/// written down by (its name, its desktop entry's id), and its file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Program {
    pub names: Vec<String>,
    /// Its file, with or without its folders (`/usr/lib/firefox/firefox`,
    /// `firefox`, `C:\…\WINWORD.EXE`).
    pub exe: String,
}

/// The file name of a path, in small letters, without `.exe`.
pub fn file_name(path: &str) -> String {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    name.strip_suffix(".exe")
        .map(str::to_string)
        .unwrap_or(name)
}

impl Program {
    /// Whether a bookmark's program (its `name`, its `exec`) is this one.
    fn is(&self, name: &str, exec: &str) -> bool {
        let name = name.trim();
        if !name.is_empty()
            && self
                .names
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
        {
            return true;
        }
        // (The command it was opened with, quoted as the record has it:
        // `'firefox %u'`.)
        let started = exec
            .trim()
            .trim_matches(['\'', '"'])
            .split_whitespace()
            .next()
            .unwrap_or_default();
        let own = file_name(&self.exe);
        !own.is_empty() && file_name(started) == own
    }
}

/// The attributes of a tag (what stands after its name, up to its `>`),
/// their values as written (with `&apos;` and its kin read).
fn attributes(tag: &str) -> Vec<(&str, String)> {
    let mut found = Vec::new();
    let mut rest = tag;
    while let Some(equals) = rest.find('=') {
        let name = rest[..equals].split_whitespace().last().unwrap_or_default();
        let after = rest[equals + 1..].trim_start();
        let Some(quote) = after
            .chars()
            .next()
            .filter(|quote| *quote == '"' || *quote == '\'')
        else {
            break;
        };
        let Some(end) = after[1..].find(quote) else {
            break;
        };
        let value = after[1..=end]
            .replace("&apos;", "'")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        found.push((name, value));
        rest = &after[end + 2..];
    }
    found
}

/// The files of a record that a program opened, the last opened first:
/// their addresses. (The times are written in one form, `2026-11-19T09:12:
/// 33Z`: as words they stand in the order of the times.)
pub fn in_record(text: &str, program: &Program) -> Vec<String> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<bookmark ") {
        rest = &rest[at + "<bookmark".len()..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let said = attributes(&rest[..end]);
        let value = |name: &str| {
            said.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, value)| value.clone())
        };
        let (Some(href), Some(when)) = (
            value("href"),
            value("visited")
                .or_else(|| value("modified"))
                .or_else(|| value("added")),
        ) else {
            rest = &rest[end..];
            continue;
        };
        // Its programs, up to the end of its bookmark.
        let closed = rest.find("</bookmark>").unwrap_or(rest.len());
        let own = &rest[..closed];
        let mut by_it = false;
        let mut last_by_it = String::new();
        let mut programs = own;
        while let Some(at) = programs.find("<bookmark:application ") {
            programs = &programs[at + "<bookmark:application".len()..];
            let end = programs.find('>').unwrap_or(programs.len());
            let said = attributes(&programs[..end]);
            let value = |name: &str| {
                said.iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default()
            };
            if program.is(&value("name"), &value("exec")) {
                by_it = true;
                last_by_it = value("modified");
            }
        }
        if by_it {
            // (When this program last had it, where the record says.)
            let when = if last_by_it.is_empty() {
                when
            } else {
                last_by_it
            };
            found.push((when, href));
        }
        rest = &rest[closed..];
    }
    found.sort_by(|one, other| other.0.cmp(&one.0));
    let mut seen = std::collections::HashSet::new();
    found
        .into_iter()
        .filter(|(_, href)| seen.insert(href.clone()))
        .map(|(_, href)| href)
        .collect()
}

/// The files a program opened lately that are still there, the last
/// first, no more than `most`.
pub fn of_program(program: &Program, most: usize) -> Vec<Recent> {
    if program.names.is_empty() && program.exe.is_empty() {
        return Vec::new();
    }
    found(program, most)
        .into_iter()
        .filter(|path| path.exists())
        .map(|path| Recent {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
            path,
        })
        .take(most)
        .collect()
}

#[cfg(target_os = "linux")]
fn found(program: &Program, most: usize) -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let Some(data_home) = data_home else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(data_home.join("recently-used.xbel")) else {
        return Vec::new();
    };
    in_record(&text, program)
        .iter()
        .filter_map(|href| crate::pins::path_of_file_url(href))
        .map(PathBuf::from)
        .take(most * 3)
        .collect()
}

#[cfg(windows)]
fn found(program: &Program, most: usize) -> Vec<PathBuf> {
    use std::collections::HashMap;
    /// How many of the newest shortcuts are looked at.
    const LOOKED_AT: usize = 60;
    let Some(folder) = std::env::var_os("APPDATA").map(|data| {
        PathBuf::from(data)
            .join("Microsoft")
            .join("Windows")
            .join("Recent")
    }) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut shortcuts: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    shortcuts.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    let own = file_name(&program.exe);
    let mut opener: HashMap<String, String> = HashMap::new();
    let mut found = Vec::new();
    for (_, shortcut) in shortcuts.into_iter().take(LOOKED_AT) {
        let Some(target) = crate::start_menu::read_one_shortcut(&shortcut)
            .map(|shortcut| shortcut.target)
            .filter(|target| !target.is_empty())
        else {
            continue;
        };
        let path = PathBuf::from(&target);
        let Some(extension) = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
        else {
            continue;
        };
        let opens = opener
            .entry(extension.clone())
            .or_insert_with(|| file_name(&opener_of(&extension)));
        if !own.is_empty() && *opens == own {
            found.push(path);
            if found.len() >= most * 2 {
                break;
            }
        }
    }
    found
}

/// The program that opens files of this extension (`pdf`), by its path.
#[cfg(windows)]
fn opener_of(extension: &str) -> String {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_EXECUTABLE};
    let dotted = HSTRING::from(format!(".{extension}"));
    let mut buffer = [0u16; 520];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer and its length are ours; the system writes no
    // more than it says.
    let answered = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_EXECUTABLE,
            &dotted,
            None,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    };
    if answered.is_err() {
        return String::new();
    }
    let end = buffer
        .iter()
        .position(|letter| *letter == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

#[cfg(not(any(windows, target_os = "linux")))]
fn found(_program: &Program, _most: usize) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files a program opened, by its name or its command, the last
    /// opened by it first; another program's are not.
    #[test]
    fn a_programs_recent_files_are_read_from_the_record() {
        let record = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0" xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks">
  <bookmark href="file:///home/ada/a.txt" added="2026-11-01T10:00:00Z" modified="2026-11-01T10:00:00Z" visited="2026-11-01T10:00:00Z">
    <info><metadata owner="http://freedesktop.org"><bookmark:applications>
      <bookmark:application name="Text Editor" exec="&apos;gnome-text-editor %u&apos;" modified="2026-11-01T10:00:00Z" count="1"/>
    </bookmark:applications></metadata></info>
  </bookmark>
  <bookmark href="file:///home/ada/b%20c.pdf" added="2026-11-02T10:00:00Z" modified="2026-11-02T10:00:00Z" visited="2026-11-02T10:00:00Z">
    <info><metadata owner="http://freedesktop.org"><bookmark:applications>
      <bookmark:application name="Firefox" exec="&apos;firefox %u&apos;" modified="2026-11-03T08:00:00Z" count="2"/>
    </bookmark:applications></metadata></info>
  </bookmark>
  <bookmark href="file:///home/ada/d.html" added="2026-11-04T10:00:00Z" modified="2026-11-04T10:00:00Z" visited="2026-11-04T10:00:00Z">
    <info><metadata owner="http://freedesktop.org"><bookmark:applications>
      <bookmark:application name="org.mozilla.firefox" exec="&apos;/usr/lib/firefox/firefox %u&apos;" modified="2026-11-02T09:00:00Z" count="1"/>
    </bookmark:applications></metadata></info>
  </bookmark>
</xbel>"#;
        let firefox = Program {
            names: vec!["Firefox".into()],
            exe: "/usr/lib/firefox/firefox".into(),
        };
        assert_eq!(
            in_record(record, &firefox),
            ["file:///home/ada/b%20c.pdf", "file:///home/ada/d.html"]
        );
        let editor = Program {
            names: vec!["text editor".into()],
            exe: String::new(),
        };
        assert_eq!(in_record(record, &editor), ["file:///home/ada/a.txt"]);
        assert!(in_record(record, &Program::default()).is_empty());
        assert_eq!(
            crate::pins::path_of_file_url("file:///home/ada/b%20c.pdf").as_deref(),
            Some("/home/ada/b c.pdf")
        );
        assert_eq!(file_name(r"C:\Program Files\Office\WINWORD.EXE"), "winword");
        assert!(of_program(&Program::default(), MOST).is_empty());
    }
}
