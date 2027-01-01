//! What is known here of other machines' windows, without asking them: which
//! machines there are, which of their windows are shown on this desktop, and
//! the programs they had when they were last asked.
//!
//! `gevrek-remote-window` writes it down and is the only one that talks to
//! another machine; the panel and the launcher read it, and start that
//! program for the rest ([`ask`]).

use crate::remote_secret;
use gevrek_model::remote::RemoteProgram;
use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// What a machine's address and password are kept by, with its name after.
pub const KEPT: &str = "machine-";

/// Whether a machine can be called this. (A name is a file's name too, and is
/// typed in the launcher.)
pub fn is_name(name: &str) -> bool {
    let fine = |letter: char| letter.is_ascii_lowercase() || letter.is_ascii_digit();
    name.len() <= 40
        && name.starts_with(fine)
        && name.chars().all(|letter| fine(letter) || letter == '-')
}

/// The machines that are known, by name.
pub fn machines() -> Vec<String> {
    let mut names = remote_secret::kept_names(KEPT);
    names.retain(|name| is_name(name));
    names
}

/// Where a machine is, as it was typed (`192.168.1.20:5900`).
pub fn address(machine: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Machine {
        address: String,
    }
    let kept = remote_secret::kept(&format!("{KEPT}{machine}"))?;
    let machine: Machine = serde_json::from_slice(&kept).ok()?;
    Some(machine.address)
}

fn folder() -> PathBuf {
    gevrek_model::paths::state_dir().join("remote-windows")
}

/// That a window of another machine is shown by this program: a file that is
/// held for as long as it is (`desk.1234.9876`: the machine, the window, the
/// process). Whoever takes the file away asks for the window to go.
pub struct Shown {
    path: PathBuf,
    _held: File,
}

impl Shown {
    /// `None`: another program shows that window already.
    pub fn begin(machine: &str, window: u64) -> io::Result<Option<Self>> {
        std::fs::create_dir_all(folder())?;
        for (path, _, _) in files().filter(|(_, name, number)| name == machine && *number == window)
        {
            if is_held(&path) {
                return Ok(None);
            }
            // (Of one that was ended before it could tidy up.)
            let _ = std::fs::remove_file(path);
        }
        let path = folder().join(format!("{machine}.{window}.{}", std::process::id()));
        let held = File::create(&path)?;
        held.lock()?;
        Ok(Some(Self { path, _held: held }))
    }

    /// It is shown no longer. (Also done as this goes, but the thread that
    /// looks may outlive what shows it.)
    pub fn end(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Whether nobody asked for it to go.
    pub fn stays(&self) -> bool {
        self.path.exists()
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.end();
    }
}

fn files() -> impl Iterator<Item = (PathBuf, String, u64)> {
    std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let mut parts = name.split('.');
            let (machine, window) = (parts.next()?, parts.next()?.parse().ok()?);
            Some((entry.path(), machine.to_string(), window))
        })
}

fn is_held(path: &std::path::Path) -> bool {
    File::open(path).is_ok_and(|file| file.try_lock_shared().is_err())
}

/// The windows that are shown here now: the machine and the window's number
/// there.
pub fn shown() -> Vec<(String, u64)> {
    let mut shown: Vec<_> = files()
        .filter(|(path, ..)| is_held(path))
        .map(|(_, machine, window)| (machine, window))
        .collect();
    shown.sort_unstable();
    shown
}

/// Take a window away from this desktop; it stays open on its machine.
/// Whether it was shown.
pub fn hide(machine: &str, window: u64) -> bool {
    let of_it = |(path, name, number): (PathBuf, String, u64)| {
        name == machine && number == window && is_held(&path) && std::fs::remove_file(path).is_ok()
    };
    files().map(of_it).fold(false, |any, one| any | one)
}

/// Take all of a machine's windows away from this desktop.
pub fn hide_all(machine: &str) {
    for (path, ..) in files().filter(|(_, name, _)| name == machine) {
        let _ = std::fs::remove_file(path);
    }
}

/// Be the one program that hears of a machine's notifications, for as long as
/// what is returned is there. `None`: another is.
pub fn alone(machine: &str) -> io::Result<Option<File>> {
    std::fs::create_dir_all(folder())?;
    let held = File::create(folder().join(format!("notes-{machine}.lock")))?;
    match held.try_lock() {
        Ok(()) => Ok(Some(held)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

fn programs_file(machine: &str) -> PathBuf {
    folder().join(format!("programs-{machine}.json"))
}

/// The programs a machine had when it was last asked.
pub fn programs(machine: &str) -> Vec<RemoteProgram> {
    std::fs::read(programs_file(machine))
        .ok()
        .and_then(|kept| serde_json::from_slice(&kept).ok())
        .unwrap_or_default()
}

pub fn keep_programs(machine: &str, programs: &[RemoteProgram]) -> io::Result<()> {
    std::fs::create_dir_all(folder())?;
    // (Beside it first: the launcher may read it now.)
    let new = folder().join(format!("programs-{machine}.{}.new", std::process::id()));
    std::fs::write(&new, serde_json::to_vec(programs)?)?;
    std::fs::rename(&new, programs_file(machine)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

pub fn forget_programs(machine: &str) {
    let _ = std::fs::remove_file(programs_file(machine));
}

/// The program that talks to other machines (the one beside this program),
/// told this, without a window of its own.
pub fn command(told: &[&str]) -> Command {
    let name = format!("gevrek-remote-window{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe()
        .ok()
        .and_then(|own| Some(own.parent()?.join(&name)))
        .filter(|file| file.is_file())
        .unwrap_or_else(|| name.into());
    let mut command = Command::new(program);
    command
        .args(told)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Have something done (`["open", "desk", "42"]`) and wait until it is: what
/// it wrote, or why it was not done, as a sentence.
pub fn ask(told: &[&str]) -> Result<String, String> {
    ask_with(told, "")
}

/// The same, with a line on its input: a password is no argument, those are
/// seen by every program.
pub fn ask_with(told: &[&str], line: &str) -> Result<String, String> {
    let no_start = |error| format!("gevrek-remote-window does not start: {error}");
    let mut child = command(told)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(no_start)?;
    if let Some(mut input) = child.stdin.take() {
        // (It may have ended before it reads: what it says then counts.)
        let _ = writeln!(input, "{line}");
    }
    let output = child.wait_with_output().map_err(no_start)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(reason(&said).unwrap_or_else(|| "It did not work, and nothing says why".to_string()))
}

/// What a program says went wrong, without what is around it.
fn reason(said: &str) -> Option<String> {
    let line = said.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.strip_prefix("Error: ").unwrap_or(line).to_string())
}

/// How often a window here looks whether it is to go.
pub const LOOK: Duration = Duration::from_millis(200);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_shown_once_until_it_is_hidden_or_goes() {
        let machine = format!("test-{}", std::process::id());
        let here = || shown().iter().filter(|(name, _)| *name == machine).count();
        let first = Shown::begin(&machine, 7).unwrap().expect("it is free");
        assert!(Shown::begin(&machine, 7).unwrap().is_none(), "not twice");
        let other = Shown::begin(&machine, 8).unwrap().unwrap();
        assert_eq!(here(), 2);

        assert!(first.stays());
        assert!(hide(&machine, 7));
        assert!(!first.stays() && other.stays());
        assert!(!hide(&machine, 7), "it is hidden already");
        drop(other);
        assert_eq!(here(), 0);

        // One that was ended leaves its file: that is no window.
        let left = folder().join(format!("{machine}.9.1"));
        std::fs::write(&left, "").unwrap();
        assert_eq!(here(), 0);
        drop(Shown::begin(&machine, 9).unwrap().expect("it is free"));
        assert!(!left.exists());
    }

    #[test]
    fn the_programs_are_kept() {
        let machine = format!("programs-test-{}", std::process::id());
        assert!(programs(&machine).is_empty());
        let there = vec![RemoteProgram {
            id: "firefox".to_string(),
            name: "Firefox".to_string(),
        }];
        keep_programs(&machine, &there).unwrap();
        assert_eq!(programs(&machine), there);
        forget_programs(&machine);
        assert!(programs(&machine).is_empty());
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        for name in ["desk", "pc-2", "0"] {
            assert!(is_name(name), "{name}");
        }
        for name in ["", "../x", "a/b", "a.new", "Desk", "-a", "ş", "a b"] {
            assert!(!is_name(name), "{name}");
        }
        assert_eq!(
            reason("\nError: No machine is called x\n\nCaused by:").as_deref(),
            Some("No machine is called x")
        );
    }
}
