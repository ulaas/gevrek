//! The remote desktop: this machine's displays, keyboard and mouse for a
//! VNC viewer on another one (`gevrek-remote`). Off unless switched on.
//!
//! Here is what is set of it, and what its program and the window manager
//! tell each other. The password is in neither: it is kept by the system
//! (`gevrek_system::remote_secret`), never in the configuration, whose
//! text is shown, copied and kept in versions.

use serde::{Deserialize, Serialize};

/// The port VNC viewers try first.
pub const PORT: u16 = 5900;
/// A display's own port is counted from the one after `port`; so many
/// displays can have one.
pub const MOST_DISPLAYS: u16 = 16;

/// Who may knock at all. (Whoever does still needs the password.)
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RemoteReach {
    /// Programs on this machine alone: for a tunnel (SSH).
    ThisMachine,
    /// Machines in the same local network, and private networks (a VPN).
    #[default]
    LocalNetwork,
    /// Any address, the internet's too.
    Anywhere,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct RemoteConfig {
    /// Let VNC viewers show and control this desktop. A password has to be
    /// set too (in gevrek studio): without one nothing listens.
    pub enabled: bool,
    /// Viewers only look: their keys and mouse do nothing here.
    pub view_only: bool,
    /// From where a viewer may connect.
    pub reach: RemoteReach,
    /// The port that shows all displays as one picture, laid out as they
    /// stand. 5900 is where viewers look by themselves.
    pub port: u16,
    /// Each display also has a port of its own, counted from the next one
    /// (5901 the first display, 5902 the second): a window for each, or
    /// one display on a small screen.
    pub display_ports: bool,
    /// Also let in viewers that cannot encrypt (RealVNC's, many on phones).
    /// Then what is on the screen and what is typed can be read on the way,
    /// and only the first eight letters of the password count.
    pub allow_unencrypted: bool,
    /// What is copied on one side can be pasted on the other (text).
    pub clipboard: bool,
    /// The most pictures a second a viewer is sent.
    pub max_fps: u32,
    /// gevrek on another machine may show single windows of this one among
    /// its own. Only over an encrypted connection, with the password, and not
    /// while somebody is shown the whole desktop.
    pub windows: bool,
    /// gevrek on another machine that shows windows of this one shows the
    /// notifications that arrive here as well.
    pub notifications: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            view_only: false,
            reach: RemoteReach::default(),
            port: PORT,
            display_ports: false,
            allow_unencrypted: false,
            clipboard: true,
            max_fps: 60,
            windows: false,
            notifications: true,
            extra: Default::default(),
        }
    }
}

impl RemoteConfig {
    /// Whether another machine may hear of the notifications here.
    pub fn tells_of_notifications(&self) -> bool {
        self.enabled && self.windows && self.notifications
    }

    /// What cannot be right, as `(path, message)`.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        if self.port < 1024 || self.port > u16::MAX - MOST_DISPLAYS {
            problems.push((
                "desktop.remote.port".to_string(),
                format!(
                    "The port must be between 1024 and {}",
                    u16::MAX - MOST_DISPLAYS
                ),
            ));
        }
        if !(1..=240).contains(&self.max_fps) {
            problems.push((
                "desktop.remote.max_fps".to_string(),
                "The pictures a second must be between 1 and 240".to_string(),
            ));
        }
        problems
    }
}

/// What gevrek on another machine signs in as, to hear of the windows here
/// and to say what is to be done with them: a line of JSON for each thing,
/// [`RemoteAsk`] one way and [`RemoteTell`] the other. (A VNC viewer signs in
/// by any other name and sees the displays.)
pub const WINDOWS_NAME: &str = "gevrek-windows";
/// With a window's number behind it: to see that window alone, as VNC.
pub const WINDOW_NAME: &str = "gevrek-window:";
/// To be added by a pairing code: as [`WINDOWS_NAME`], after a first line that
/// shows that the machine there knows the code too
/// ([`RemoteTell::Paired`]).
pub const PAIR_NAME: &str = "gevrek-pair";
/// To give files or fetch them ([`Carried`]).
pub const FILES_NAME: &str = "gevrek-files";
/// To hear of the notifications ([`RemoteTell::Notified`]).
pub const NOTES_NAME: &str = "gevrek-notes";

/// Why nobody is let in for the other thing while one goes on: a machine
/// shows its whole desktop or single windows of it, never both, and whoever
/// comes first decides until nobody is connected. (Said word for word, so that
/// gevrek knows that trying again later is of use.)
pub const DESKTOP_IS_SHOWN: &str = "Its whole desktop is being shown now. \
     Single windows of it can be shown once nobody is connected to it";
pub const WINDOWS_ARE_SHOWN: &str = "Single windows of it are being shown now. \
     The whole desktop can be shown once nobody is connected to it";

/// Why nobody is added by a code.
pub const CODE_IS_WRONG: &str = "The code is not the one that is shown there now. \
     Each is of use once, and for five minutes";

/// What a client's own key begins with, where a password would stand.
pub const CLIENT_KEY: &str = "gevrek-key:";
/// Why a client that was added is not let in. (Word for word, as above.)
pub const CLIENT_IS_GONE: &str =
    "It does not know this machine any more: it was removed there. Add it again, with the password";
pub const CLIENT_IS_OFF: &str = "This machine is switched off there. \
     gevrek studio there, page Remote desktop, has the switch among its clients";
pub const CLIENT_IS_DISMISSED: &str = "It was disconnected there";

/// A window that can be shown on another machine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteWindow {
    /// Its number, for as long as it is open.
    pub window: u64,
    pub title: String,
    /// What its program is called (`firefox`).
    pub app: String,
    pub width: i32,
    pub height: i32,
}

/// A program that can be started on the other machine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteProgram {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum RemoteAsk {
    /// Ask a window to close, as its own button does.
    Close { window: u64 },
    /// Which programs can be started there.
    Programs,
    /// Start one, by the id it was told of with.
    Start { program: String },
    /// Give this machine a key of its own, to sign in by from now on in place
    /// of the password. `before`: the one it had until now.
    Introduce {
        name: String,
        before: Option<String>,
    },
    /// Forget this machine: its key is no longer of use.
    Leave,
    /// From a newer gevrek.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tell", rename_all = "snake_case")]
pub enum RemoteTell {
    /// The windows there are: at once, and whenever that changes.
    Windows { windows: Vec<RemoteWindow> },
    /// The answer to [`RemoteAsk::Programs`].
    Programs { programs: Vec<RemoteProgram> },
    /// A program was started. (Its window comes when it is there.)
    Started { program: String },
    /// The answer to [`RemoteAsk::Introduce`].
    Introduced { key: String },
    /// The answer to [`RemoteAsk::Leave`].
    Left,
    /// To one that came by a pairing code: this machine knows it as well.
    Paired { proof: String },
    /// A notification arrived.
    Notified {
        app: String,
        title: String,
        text: String,
    },
    /// Nothing new: said now and then, so that a line that went is noticed.
    There,
    /// What was asked is not done, and why, as a sentence.
    Refused { why: String },
    #[serde(other)]
    Unknown,
}

/// What is said about files that are carried: a line of JSON for each, a
/// file's bytes right behind its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "carried", rename_all = "snake_case")]
pub enum Carried {
    /// The machine there waits for what comes next.
    Ready,
    /// Files follow.
    Give,
    /// A file or a folder is wanted.
    Want {
        path: String,
    },
    /// A folder, and what is in it after it (`site`, `site/index.html`).
    Folder {
        name: String,
    },
    File {
        name: String,
        size: u64,
    },
    /// That was all.
    Done,
    /// All of it arrived; where it is.
    Taken {
        places: Vec<String>,
    },
    Refused {
        why: String,
    },
    #[serde(other)]
    Unknown,
}

/// How the remote desktop is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteState {
    #[default]
    Off,
    Starting,
    /// On, and nothing listens: there is no password.
    NeedsPassword,
    Listening,
    /// It cannot (`RemoteStatus::error` says why).
    Failed,
}

impl RemoteState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Starting => "starting",
            Self::NeedsPassword => "needs_password",
            Self::Listening => "listening",
            Self::Failed => "failed",
        }
    }
}

/// A viewer that was let in.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteViewer {
    pub address: String,
    /// What it is shown: `all displays`, or a display's name.
    pub shows: String,
    pub encrypted: bool,
    /// Which connection it is, for as long as it is one.
    pub number: u64,
    /// The machine that was added and is this one: its id and its name.
    /// (Empty: it came by the password.)
    pub client: String,
    pub name: String,
}

/// What `gevrek-remote` says of itself: a line of JSON on its output each
/// time it changes. (What it is told is a `RemoteConfig`, a line of JSON on
/// its input; the end of its input is its end.)
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteStatus {
    pub state: RemoteState,
    pub error: String,
    pub port: u16,
    /// This machine's addresses, to type into a viewer.
    pub addresses: Vec<String>,
    /// The displays that have a port of their own, and which.
    pub display_ports: Vec<(String, u16)>,
    /// The certificate's SHA-256, to compare with what a viewer shows at
    /// its first connection.
    pub fingerprint: String,
    pub viewers: Vec<RemoteViewer>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_and_encrypted_unless_a_file_says_otherwise() {
        let unsaid: RemoteConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(unsaid, RemoteConfig::default());
        assert!(!unsaid.enabled && !unsaid.allow_unencrypted);
        assert_eq!(unsaid.reach, RemoteReach::LocalNetwork);
        assert!(unsaid.problems().is_empty());
        assert!(!crate::Config::new().desktop.remote.enabled);
    }

    #[test]
    fn a_port_with_no_room_for_the_displays_after_it_is_refused() {
        let with = |port| RemoteConfig {
            port,
            ..Default::default()
        };
        assert_eq!(with(80).problems().len(), 1);
        assert_eq!(with(65535).problems().len(), 1);
        assert!(with(5900).problems().is_empty());
        let still = RemoteConfig {
            max_fps: 0,
            ..Default::default()
        };
        assert_eq!(still.problems().len(), 1);
    }
}
