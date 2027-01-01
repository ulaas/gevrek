//! Commands of the person's own, written down in a file: `gevrek.toml` in
//! a folder of its own in `extensions`. Switchblade's `switchblade.toml` of
//! the first kind (`schema = 1`) is read as it is.
//!
//! ```toml
//! schema = 1
//! slug = "work"
//! title = "Work"
//!
//! [[commands]]
//! name = "ticket"
//! title = "Open a ticket"
//! url = "https://tickets.example/{arg}"
//! arg = "Number"
//!
//! [[commands]]
//! name = "notes"
//! title = "Notes of a day"
//! argv = ["code", "C:/notes/{arg}.md"]
//! arg = "Day"
//! ```
//!
//! No shell reads a program's arguments: each goes to it as it is. A command
//! with neither is answered by the extension's own program ([`crate::plugins`]).

use crate::plugins::Plugin;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

/// What a command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// An address is opened.
    Address(String),
    /// A program is started with these arguments.
    Program(Vec<String>),
    /// The extension's own program is asked, by the command's name.
    Plugin(Plugin, String),
}

/// A command of a pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The pack's name.
    pub pack: String,
    pub title: String,
    pub keywords: Vec<String>,
    pub runs: Runs,
    /// What it asks for, and whether that can be left out.
    pub argument: Option<(String, bool)>,
    /// The name the argument has besides `{arg}` and `{query}`.
    called: String,
    /// It is chosen twice.
    pub sure: bool,
    /// What is typed first to have it, as a tool's word is.
    pub word: String,
    /// It has a card under the empty field.
    pub card: bool,
    pub folder: PathBuf,
}

#[derive(Deserialize)]
struct Written {
    schema: u32,
    slug: String,
    title: String,
    /// The file of its own program.
    plugin: Option<String>,
    #[serde(default)]
    commands: Vec<WrittenCommand>,
}

#[derive(Deserialize)]
struct WrittenCommand {
    name: String,
    title: String,
    #[serde(default)]
    keywords: Vec<String>,
    url: Option<String>,
    argv: Option<Vec<String>>,
    applescript: Option<String>,
    arg: Option<String>,
    #[serde(default)]
    arguments: Vec<WrittenArgument>,
    #[serde(default)]
    confirm: bool,
    #[serde(default)]
    word: String,
    #[serde(default)]
    card: bool,
}

#[derive(Deserialize)]
struct WrittenArgument {
    name: String,
    placeholder: Option<String>,
    #[serde(default)]
    optional: bool,
}

/// The slug of a pack, its title, and the file of its own program.
pub fn head(text: &str) -> Result<(String, String, Option<String>), String> {
    let written = written(text)?;
    Ok((written.slug, written.title, written.plugin))
}

fn written(text: &str) -> Result<Written, String> {
    let written: Written = toml::from_str(text).map_err(|error| error.to_string())?;
    if written.schema != 1 {
        return Err(format!("schema {} is not known here", written.schema));
    }
    let is_slug = |text: &str| {
        text.len() <= 64
            && text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c))
    };
    if !is_slug(&written.slug) {
        return Err(format!("{:?} is no slug (a-z, 0-9, _ and -)", written.slug));
    }
    // (In the folder itself, by a plain name.)
    let is_file = |name: &String| {
        name.strip_suffix(".wasm").is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        })
    };
    if let Some(file) = written.plugin.as_ref().filter(|file| !is_file(file)) {
        return Err(format!("{file:?} is no name of a .wasm file beside it"));
    }
    Ok(written)
}

/// The commands of a pack's file. One that cannot be carried out here (an
/// AppleScript on another system, a prompt for an AI) is left out; what is
/// written wrong is an error that says what.
pub fn read(text: &str, folder: &Path) -> Result<Vec<Command>, String> {
    let written = written(text)?;
    let plugin = written.plugin.map(|file| Plugin {
        slug: written.slug,
        title: written.title.clone(),
        file,
    });
    let mut commands = Vec::new();
    for one in written.commands {
        let wrong = |why: &str| format!("the command {}: {why}", one.name);
        let runs = match (one.url, one.argv, one.applescript) {
            (Some(url), None, None) => {
                if !url.contains(':') {
                    return Err(wrong("its url is no address"));
                }
                Runs::Address(url)
            }
            (None, Some(argv), None) => {
                if argv.first().is_none_or(|program| program.is_empty()) {
                    return Err(wrong("its argv names no program"));
                }
                Runs::Program(argv)
            }
            (None, None, Some(script)) if cfg!(target_os = "macos") => {
                Runs::Program(vec!["osascript".to_string(), "-e".to_string(), script])
            }
            (None, None, None) if plugin.is_some() => match &plugin {
                Some(plugin) => Runs::Plugin(plugin.clone(), one.name.clone()),
                None => continue,
            },
            (None, None, _) => continue,
            _ => return Err(wrong("only one of url, argv and applescript can be there")),
        };
        if one.arguments.len() > 1 {
            return Err(wrong("it can ask for one thing only"));
        }
        let (argument, called) = match (one.arguments.into_iter().next(), one.arg) {
            (Some(asked), _) => (
                Some((
                    asked.placeholder.unwrap_or_else(|| asked.name.clone()),
                    asked.optional,
                )),
                asked.name,
            ),
            (None, Some(placeholder)) => (Some((placeholder, false)), "arg".to_string()),
            (None, None) => (None, "arg".to_string()),
        };
        commands.push(Command {
            pack: written.title.clone(),
            title: one.title,
            keywords: one.keywords,
            runs,
            argument,
            called,
            sure: one.confirm,
            word: one.word.trim().to_lowercase(),
            card: one.card,
            folder: folder.to_path_buf(),
        });
    }
    Ok(commands)
}

/// The folders of the packs, one for each. (One that begins with a dot is
/// being put in its place.)
pub(crate) fn folders(folder: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            path.is_dir() && !name.starts_with('.')
        })
        .collect();
    folders.sort();
    folders
}

/// The file a pack is written down in.
pub(crate) fn file_of(pack: &Path) -> Option<PathBuf> {
    ["gevrek.toml", "switchblade.toml", "manifest.toml"]
        .iter()
        .map(|name| pack.join(name))
        .find(|file| file.is_file())
}

/// Every pack of a folder; what cannot be read is told in the log.
pub fn of_folder(folder: &Path) -> Vec<Command> {
    let mut commands = Vec::new();
    for pack in folders(folder) {
        let Some(file) = file_of(&pack) else { continue };
        let found = std::fs::read_to_string(&file)
            .map_err(|error| error.to_string())
            .and_then(|text| read(&text, &pack));
        match found {
            Ok(found) => commands.extend(found),
            Err(why) => log::warn!("the extension {}: {why}", file.display()),
        }
    }
    commands
}

/// Letters that stand for themselves in an address.
fn for_address(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

impl Command {
    /// The places of a text filled, in one go: what is put in is not
    /// looked at again.
    fn filled(&self, text: &str, given: &str, copied: &str, write: fn(&str) -> String) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let name = rest.find('}').map(|end| (&rest[1..end], end + 1));
            let value = name.and_then(|(name, length)| match name {
                "arg" | "query" => Some((given, length)),
                "clipboard" | "selection" => Some((copied, length)),
                name if name == self.called => Some((given, length)),
                _ => None,
            });
            match value {
                Some((value, length)) => {
                    out.push_str(&write(value));
                    rest = &rest[length..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }

    /// The address it opens, where it opens one.
    pub fn address(&self, given: &str, copied: &str) -> Option<String> {
        match &self.runs {
            Runs::Address(url) => Some(self.filled(url, given, copied, for_address)),
            Runs::Program(_) | Runs::Plugin(..) => None,
        }
    }

    /// The program and what it is given, where it starts one. Something
    /// that was left out goes whole, with the `--option` before it.
    fn argv(&self, given: &str, copied: &str) -> Vec<String> {
        let Runs::Program(argv) = &self.runs else {
            return Vec::new();
        };
        let mut out: Vec<String> = Vec::new();
        for one in argv {
            let alone = matches!(one.as_str(), "{arg}" | "{query}")
                || one.strip_prefix('{').and_then(|one| one.strip_suffix('}'))
                    == Some(self.called.as_str());
            if alone && given.is_empty() {
                if out.len() > 1 && out.last().is_some_and(|last| last.starts_with("--")) {
                    out.pop();
                }
                continue;
            }
            out.push(self.filled(one, given, copied, str::to_string));
        }
        out
    }

    /// Start its program, and give what it said.
    pub fn run(&self, given: &str, copied: &str) -> Result<String, String> {
        let argv = self.argv(given, copied);
        let (program, arguments) = argv.split_first().ok_or("there is no program")?;
        // (One that is the pack's own lies beside its file.)
        let own = program.starts_with("./") || program.starts_with(".\\");
        let mut process = if own {
            Process::new(self.folder.join(&program[2..]))
        } else {
            Process::new(program)
        };
        process.args(arguments).current_dir(&self.folder);
        crate::scripts::said_by(process, &self.title)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = r#"
schema = 1
slug = "demo-pack"
title = "Demo Pack"
icon = "puzzlepiece.extension.fill"
[capabilities]
network = true
[[commands]]
name = "open-site"
title = "Open Demo Site"
url = "https://example.com/?q={arg}&c={clipboard}&x={other}"
arg = "Search query"
[[commands]]
name = "make"
title = "Make"
argv = ["tool", "--to", "{target}", "all of {target}", "{clipboard}"]
confirm = true
[[commands.arguments]]
name = "target"
optional = true
[[commands]]
name = "polish"
title = "Polish"
prompt = "Polish this: {selection}"
"#;

    #[test]
    fn a_pack_of_switchblades_is_read_as_it_is() {
        let commands = read(DEMO, Path::new("x")).unwrap();
        // (A prompt for an AI is nothing gevrek carries out.)
        assert_eq!(commands.len(), 2);
        let site = &commands[0];
        assert_eq!(site.argument, Some(("Search query".to_string(), false)));
        assert_eq!(
            site.address("a b&{clipboard}", "ü").unwrap(),
            "https://example.com/?q=a%20b%26%7Bclipboard%7D&c=%C3%BC&x={other}"
        );
        assert!(commands[1].sure);
    }

    #[test]
    fn a_program_is_given_each_argument_as_it_is() {
        let make = &read(DEMO, Path::new("x")).unwrap()[1];
        assert_eq!(
            make.argv("a \"b\"; rm", "{arg}"),
            ["tool", "--to", "a \"b\"; rm", "all of a \"b\"; rm", "{arg}"]
        );
        // What was left out goes with its option.
        assert_eq!(make.argv("", "c"), ["tool", "all of ", "c"]);
    }

    #[test]
    fn what_is_written_wrong_is_told() {
        let pack = |rest: &str| format!("schema = 1\nslug = \"a\"\ntitle = \"A\"\n{rest}");
        let command = |rest: &str| pack(&format!("[[commands]]\nname=\"x\"\ntitle=\"X\"\n{rest}"));
        let read = |text: &str| read(text, Path::new("x"));
        assert!(read(&command("url=\"https://a\"")).is_ok());
        for text in [
            command("url=\"https://a\"\nargv=[\"b\"]"),
            command("url=\"nothing\""),
            command("argv=[]"),
            command("url=\"a:b\"\n[[commands.arguments]]\nname=\"a\"\n[[commands.arguments]]\nname=\"b\""),
            pack("").replace("schema = 1", "schema = 3"),
            pack("").replace("\"a\"", "\"../a\""),
            "schema".to_string(),
        ] {
            assert!(read(&text).is_err(), "{text}");
        }
    }
}
