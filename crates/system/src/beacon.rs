//! What the terminal beacon tells of its sessions and panes, through its
//! command line (`beacon ctl`) and the JSON that writes. gevrek knows
//! nothing of how beacon and its daemon talk to each other. Where there is
//! no beacon, or one too old to tell, all of this says nothing.

use serde::Deserialize;
use std::io::BufRead;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

/// The variable a shell of beacon's daemon finds its pane in.
const PANE: &str = "BEACON_PANE";

/// How long beacon is waited for by what asks it once.
const PATIENCE: Duration = Duration::from_secs(2);

/// A session, and the processes of the windows that show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Session {
    pub name: String,
    pub pids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Pane {
    pub id: u64,
    /// `idle`, `busy` or `waiting`.
    pub status: String,
    pub title: String,
    pub about: String,
    pub session: String,
    pub progress: Option<Progress>,
    /// What it asked for attention with.
    pub message: Option<String>,
    /// The exit code of its last command, where the shell tells it.
    pub exit: Option<i32>,
}

/// All there is, as `beacon ctl watch` writes it each time it changes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct State {
    pub sessions: Vec<Session>,
    pub panes: Vec<Pane>,
}

impl State {
    /// The processes of the windows that show this pane's session.
    pub fn windows_of(&self, pane: u64) -> &[u32] {
        self.panes
            .iter()
            .find(|one| one.id == pane)
            .and_then(|pane| self.sessions.iter().find(|one| one.name == pane.session))
            .map_or(&[], |session| &session.pids)
    }
}

fn beacon(arguments: &[&str]) -> Command {
    let mut command = Command::new("beacon");
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // (No window for the tool: CREATE_NO_WINDOW.)
        command.creation_flags(0x0800_0000);
    }
    command
}

/// It tells nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended;

/// `beacon ctl watch`, for as long as this lives.
pub struct Watch {
    child: Child,
    told: Receiver<State>,
}

impl Watch {
    /// `None`: there is no beacon here.
    pub fn start() -> Option<Self> {
        let mut child = beacon(&["ctl", "watch"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let output = child.stdout.take()?;
        let (tell, told) = std::sync::mpsc::channel();
        // (Whoever starts it looks at what it tells: woken for it, where it
        // rests by `park_timeout`.)
        let looks = std::thread::current();
        let read = std::thread::Builder::new()
            .name("gevrek-beacon".to_string())
            .spawn(move || {
                for line in std::io::BufReader::new(output).lines() {
                    let Ok(line) = line else { break };
                    match serde_json::from_str(&line) {
                        Ok(state) => {
                            if tell.send(state).is_err() {
                                break;
                            }
                            looks.unpark();
                        }
                        Err(error) => log::debug!("beacon says {line:?}: {error}"),
                    }
                }
            });
        let watch = Self { child, told };
        read.is_ok().then_some(watch)
    }

    /// What it told last since this was asked, if it told anything.
    /// `Err`: it has ended.
    pub fn latest(&self) -> Result<Option<State>, Ended> {
        let mut latest = None;
        loop {
            match self.told.try_recv() {
                Ok(state) => latest = Some(state),
                Err(TryRecvError::Empty) => return Ok(latest),
                Err(TryRecvError::Disconnected) => return latest.map(Some).ok_or(Ended),
            }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The pane this program runs in, where it runs in one of beacon's.
pub fn pane_here() -> Option<u64> {
    std::env::var(PANE).ok()?.parse().ok()
}

/// All there is now. `None`: beacon does not say (in time).
pub fn state_now() -> Option<State> {
    Watch::start()?.told.recv_timeout(PATIENCE).ok()
}

/// The processes of the windows that show this pane now.
pub fn windows_showing(pane: u64) -> Vec<u32> {
    state_now().map_or_else(Vec::new, |state| state.windows_of(pane).to_vec())
}

/// Have beacon go to a pane, beside the caller. A session no window shows
/// (`shown`) gets one first, and the pane is asked for until that is there.
pub fn go_to(pane: u64, session: &str, shown: bool) {
    let session = session.to_string();
    let _ = std::thread::Builder::new()
        .name("gevrek-beacon-go".to_string())
        .spawn(move || {
            let mut window = None;
            if !shown {
                window = beacon(&["--session", &session])
                    .stdout(Stdio::null())
                    .spawn()
                    .map_err(|error| log::warn!("beacon did not start: {error}"))
                    .ok();
                if window.is_none() {
                    return;
                }
            }
            let asked = pane.to_string();
            for _ in 0..if shown { 1 } else { 20 } {
                let went = beacon(&["ctl", "focus", &asked])
                    .stdout(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success());
                if went {
                    break;
                }
                // (The window that was just opened does not say when it can be asked.)
                std::thread::sleep(Duration::from_millis(300));
            }
            // (Waited for, so that nothing of it stays behind on Linux.)
            if let Some(mut window) = window {
                let _ = window.wait();
            }
        });
}

/// Whether beacon can be asked for a session of this name: its own rule
/// (not empty, no `+` before it, no control characters), and nothing it
/// would take for an option.
pub fn is_session(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && !name.starts_with(['+', '-']) && !name.chars().any(char::is_control)
}

/// Show a session: its window comes forward where it has one; else a window
/// is opened on it, which makes the session where there is none. Tells the
/// process of the window that was there, for who can bring it forward.
pub fn show(name: &str) -> Result<Option<u32>, String> {
    let name = name.trim();
    if !is_session(name) {
        return Err(format!("{name:?} cannot be a session's name"));
    }
    // (Asked anew: beacon, told to open a session that is on show, would
    // open a window on a new one beside it.)
    let state = state_now().ok_or("beacon does not answer")?;
    let known = state.sessions.iter().find(|one| one.name == name);
    if let Some(window) = known.and_then(|session| session.pids.first()) {
        if let Some(pane) = state.panes.iter().find(|pane| pane.session == name) {
            go_to(pane.id, name, true);
        }
        return Ok(Some(*window));
    }
    let mut command = beacon(&["--session", name]);
    if let Some(home) = dirs::home_dir() {
        command.current_dir(home);
    }
    let mut window = command
        .stdout(Stdio::null())
        .spawn()
        .map_err(|error| format!("beacon did not start: {error}"))?;
    // (Waited for, so that nothing of it stays behind on Linux.)
    std::thread::spawn(move || {
        let _ = window.wait();
    });
    Ok(None)
}

/// Give a pane a window of its own, which the window manager then places as
/// any other: it leaves the window that shows it now, and what runs in it
/// runs on. (From beacon 1.0.15 on.)
pub fn own_window(pane: u64) -> Result<(), String> {
    let mut window = beacon(&["--pane", &pane.to_string()])
        .stdout(Stdio::null())
        .spawn()
        .map_err(|error| format!("beacon did not start: {error}"))?;
    // (Waited for, so that nothing of it stays behind on Linux.)
    std::thread::spawn(move || {
        let _ = window.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_not_named_as_an_option_or_as_beacon_refuses() {
        assert!(is_session("work") && is_session(" my work ") && is_session("a-b+c"));
        for bad in [
            "",
            "  ",
            "+",
            "+new",
            "-",
            "--daemon",
            " --end-sessions",
            "a\nb",
        ] {
            assert!(!is_session(bad), "{bad:?}");
            assert!(show(bad).is_err());
        }
    }

    #[test]
    fn a_line_of_beacons_is_read_and_a_pane_leads_to_its_windows() {
        let line = r#"{"sessions":[{"name":"work","pids":[7,8]},{"name":"away","pids":[]}],
            "panes":[{"id":3,"cols":80,"rows":24,"status":"waiting","title":"pwsh","agent":"",
            "cwd":"C:\\","session":"work","about":"","progress":{"state":"normal","percent":37},
            "message":"Deploy?","exit":null},
            {"id":4,"status":"idle","session":"away","progress":null,"message":null}]}"#;
        let state: State = serde_json::from_str(line).unwrap();
        assert_eq!(state.windows_of(3), [7, 8]);
        assert!(state.windows_of(4).is_empty() && state.windows_of(5).is_empty());
        let pane = &state.panes[0];
        assert_eq!(pane.progress.as_ref().unwrap().percent, Some(37));
        assert_eq!(pane.message.as_deref(), Some("Deploy?"));
        // A later beacon may tell more, or less.
        let less: State = serde_json::from_str(r#"{"panes":[{"id":1}],"more":true}"#).unwrap();
        assert_eq!(less.panes[0].id, 1);
    }
}
