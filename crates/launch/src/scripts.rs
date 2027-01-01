//! Scripts of the person's own, found by the title they say of themselves
//! in their first lines, as Raycast's script commands do:
//!
//! ```sh
//! #!/bin/sh
//! # @raycast.title Turn the lights off
//! # @raycast.mode silent
//! # @raycast.argument1 { "type": "text", "placeholder": "Room" }
//! ```
//!
//! `@gevrek.` and `@switchblade.` are read as `@raycast.` is.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How much of a script is read for what it says of itself.
const HEAD: u64 = 4096;
/// How long a script may take, and how much of what it says is kept.
const LONGEST: Duration = Duration::from_secs(60);
const MOST_SAID: u64 = 64 * 1024;

/// What is done with what a script says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Its last line is told.
    #[default]
    Compact,
    /// Nothing is told unless it fails.
    Silent,
    /// All of it is shown.
    Full,
    /// It is put on the clipboard.
    Copy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub path: PathBuf,
    pub title: String,
    pub detail: String,
    pub keywords: String,
    pub mode: Mode,
    /// What it asks for: what the field says, and whether it can be left
    /// out.
    pub arguments: Vec<(String, bool)>,
}

/// What a script says of itself; none: it is not one of these.
pub fn read(path: &Path, head: &str) -> Option<Script> {
    let mut script = Script {
        path: path.to_path_buf(),
        ..Default::default()
    };
    for line in head.lines().take(40) {
        let Some(at) = line.find('@') else { continue };
        // (Only in a comment: nothing but its signs before it.)
        if line[..at].chars().any(char::is_alphanumeric) && !line.to_lowercase().starts_with("rem ")
        {
            continue;
        }
        let said = ["@raycast.", "@gevrek.", "@switchblade."]
            .iter()
            .find_map(|mark| line[at..].strip_prefix(mark));
        let Some((key, value)) = said.and_then(|said| said.split_once(char::is_whitespace)) else {
            continue;
        };
        let value = value.trim();
        match key {
            "title" => script.title = value.to_string(),
            "description" => script.detail = value.to_string(),
            "packageName" if script.detail.is_empty() => script.detail = value.to_string(),
            "keywords" | "alias" => script.keywords = value.to_lowercase(),
            "mode" => {
                script.mode = match value.to_lowercase().as_str() {
                    "silent" => Mode::Silent,
                    "fulloutput" | "full" => Mode::Full,
                    "copy" | "paste" => Mode::Copy,
                    _ => Mode::Compact,
                }
            }
            "arg" => script.arguments.push((value.to_string(), false)),
            _ if key.starts_with("argument") => {
                let said: serde_json::Value = serde_json::from_str(value).unwrap_or_default();
                script.arguments.push((
                    said["placeholder"]
                        .as_str()
                        .unwrap_or("Argument")
                        .to_string(),
                    said["optional"].as_bool().unwrap_or(false),
                ));
            }
            _ => {}
        }
    }
    script.arguments.truncate(3);
    (!script.title.is_empty()).then_some(script)
}

/// The scripts of a folder, by their titles.
pub fn of_folder(folder: &Path) -> Vec<Script> {
    let mut scripts: Vec<Script> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let mut head = Vec::new();
            let file = std::fs::File::open(entry.path()).ok()?;
            file.take(HEAD).read_to_end(&mut head).ok()?;
            read(&entry.path(), &String::from_utf8_lossy(&head))
        })
        .collect();
    scripts.sort_by_key(|script| script.title.to_lowercase());
    scripts
}

/// The arguments in what was typed: a word each, the last the rest; words
/// between double quotes are one.
pub fn split(typed: &str, count: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = typed.trim();
    while !rest.is_empty() && out.len() < count {
        if let Some((quoted, after)) = rest.strip_prefix('"').and_then(|rest| rest.split_once('"'))
        {
            out.push(quoted.to_string());
            rest = after.trim_start();
        } else if out.len() + 1 == count {
            out.push(rest.to_string());
            rest = "";
        } else {
            let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            out.push(word.to_string());
            rest = after.trim_start();
        }
    }
    out
}

/// The program that runs a script, and what it is given before the
/// script's own arguments. The arguments go to it as they are: no shell
/// reads them.
fn command(path: &Path) -> Command {
    let ending = path
        .extension()
        .map(|end| end.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let by = |program: &str, before: &[&str]| {
        let mut command = Command::new(program);
        command.args(before).arg(path);
        command
    };
    match ending.as_str() {
        "ps1" if cfg!(windows) => by(
            "powershell.exe",
            &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        ),
        "ps1" => by("pwsh", &["-NoProfile", "-File"]),
        "py" if cfg!(windows) => by("python", &[]),
        "js" | "mjs" if cfg!(windows) => by("node", &[]),
        "sh" | "bash" if cfg!(windows) => by("bash", &[]),
        // (The system starts the rest: `#!` on the others, and on Windows
        // `.exe`, `.cmd` and `.bat`, whose arguments the standard library
        // guards.)
        _ => Command::new(path),
    }
}

/// Run a script and give what it said, or why it failed.
pub fn run(script: &Script, arguments: &[String]) -> Result<String, String> {
    run_for(script, arguments, LONGEST)
}

fn run_for(script: &Script, arguments: &[String], longest: Duration) -> Result<String, String> {
    let mut command = command(&script.path);
    command.args(arguments);
    if let Some(folder) = script.path.parent() {
        command.current_dir(folder);
    }
    watched(command, &script.title, longest)
}

/// Run a program and give what it said, or why it failed; `title` is what
/// the person knows it by.
pub(crate) fn said_by(command: Command, title: &str) -> Result<String, String> {
    watched(command, title, LONGEST)
}

fn watched(mut command: Command, title: &str, longest: Duration) -> Result<String, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::quiet(&mut command);
    // (A file that is still open to be written in is not started by Linux:
    // one just saved is, a moment later.)
    let mut tries = 0;
    let started = loop {
        match command.spawn() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 => {
                tries += 1;
                // (Nothing tells when a file is no longer written.)
                std::thread::sleep(Duration::from_millis(25));
            }
            started => break started,
        }
    };
    let mut child = started.map_err(|error| format!("{title} did not start: {error}"))?;
    // Both are read while it runs: a full pipe would hold it up.
    fn reader(from: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut from = from;
            let mut said = Vec::new();
            let _ = from.by_ref().take(MOST_SAID).read_to_end(&mut said);
            let _ = tell.send(said);
            let _ = std::io::copy(&mut from, &mut std::io::sink());
        });
        told
    }
    let said = child.stdout.take().map(reader);
    let wrong = child.stderr.take().map(reader);
    let begun = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            // (A child is waited for with a limit only by looking.)
            Ok(None) if begun.elapsed() < longest => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{title} was ended: it took longer than {} seconds",
                    longest.as_secs()
                ));
            }
            Err(error) => return Err(format!("{title}: {error}")),
        }
    };
    // (What it started may hold the pipe open after it: not waited for.)
    let text = |from: Option<std::sync::mpsc::Receiver<Vec<u8>>>| {
        let said = from.and_then(|from| from.recv_timeout(Duration::from_secs(2)).ok());
        String::from_utf8_lossy(&said.unwrap_or_default())
            .trim()
            .to_string()
    };
    let (said, wrong) = (text(said), text(wrong));
    if status.success() {
        return Ok(said);
    }
    let why = [wrong, said].into_iter().find(|text| !text.is_empty());
    Err(why.unwrap_or_else(|| format!("{title} ended with {status}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_says_what_it_is() {
        let head = "#!/bin/sh\n# @raycast.schemaVersion 1\n# @raycast.title Lights off\n\
                    # @raycast.mode fullOutput\n# @raycast.packageName Home\n\
                    # @raycast.argument1 { \"type\": \"text\", \"placeholder\": \"Room\", \"optional\": true }\n";
        let script = read(Path::new("a.sh"), head).unwrap();
        assert_eq!(script.title, "Lights off");
        assert_eq!(script.detail, "Home");
        assert_eq!(script.mode, Mode::Full);
        assert_eq!(script.arguments, [("Room".to_string(), true)]);
        assert!(read(Path::new("a.cmd"), "REM @gevrek.title Lights").is_some());
        assert!(read(Path::new("a.js"), "// @switchblade.title Lights").is_some());
        // Not a comment, and nothing said.
        assert!(read(Path::new("a.py"), "x = '@raycast.title No'").is_none());
        assert!(read(Path::new("a.py"), "print(1)").is_none());
    }

    #[test]
    fn what_is_typed_is_split_into_as_many_as_are_asked_for() {
        assert_eq!(split("a b c", 2), ["a", "b c"]);
        assert_eq!(split("\"a b\" c", 2), ["a b", "c"]);
        assert_eq!(split("a", 3), ["a"]);
        assert!(split("  ", 2).is_empty());
        assert!(split("a", 0).is_empty());
    }

    fn script(name: &str, windows: &str, unix: &str) -> Script {
        let folder = std::env::temp_dir().join(format!("gevrek-scripts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!(
            "{name}.{}",
            if cfg!(windows) { "cmd" } else { "sh" }
        ));
        std::fs::write(&path, if cfg!(windows) { windows } else { unix }).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Script {
            path,
            title: name.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn a_script_is_run_and_its_arguments_arrive_as_they_are() {
        let says = script(
            "says",
            "@echo off\r\necho %~1\r\n",
            "#!/bin/sh\nprintf '%s' \"$1\"\n",
        );
        assert_eq!(run(&says, &["two words".to_string()]).unwrap(), "two words");
        let fails = script(
            "fails",
            "@echo off\r\necho no 1>&2\r\nexit /b 3\r\n",
            "#!/bin/sh\necho no >&2\nexit 3\n",
        );
        assert_eq!(run(&fails, &[]).unwrap_err(), "no");
    }

    #[test]
    fn a_script_that_does_not_end_is_ended() {
        let waits = script(
            "waits",
            "@echo off\r\n:a\r\ngoto a\r\n",
            "#!/bin/sh\nwhile :; do :; done\n",
        );
        let begun = Instant::now();
        let error = run_for(&waits, &[], Duration::from_millis(300)).unwrap_err();
        assert!(error.contains("was ended"), "{error}");
        assert!(begun.elapsed() < Duration::from_secs(5));
    }
}
