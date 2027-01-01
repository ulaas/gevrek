//! What happens outside the windows and can start an automation: a file
//! changed, a command finished, the battery, a notification, a program that
//! waits. The shell (or a script) tells the window manager
//! (`DispatchCommand::Happened`), whose graph has a node for each.

use crate::graph::NodeType;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Happening {
    /// A file (or what a folder has in it) is another than it was.
    FileChanged { path: String },
    /// A command in a terminal is over, or a program said it is done.
    CommandFinished {
        #[serde(default)]
        text: String,
        /// Where it ran: the session of the terminal, where it has one.
        #[serde(default)]
        place: String,
        #[serde(default)]
        failed: bool,
        /// What it is told apart from others by.
        #[serde(default)]
        id: String,
    },
    /// The battery is used, and has less than before (from 101: the mains
    /// were just taken off, or nobody looked until now).
    Battery { percent: u8, before: u8 },
    Notification {
        #[serde(default)]
        app: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        text: String,
    },
    /// A program waits for the person.
    Waiting {
        #[serde(default)]
        text: String,
        #[serde(default)]
        place: String,
        #[serde(default)]
        id: String,
    },
}

/// Words in a text, whatever their case; no words are in every text.
fn has(text: &str, words: &str) -> bool {
    text.to_lowercase().contains(&words.trim().to_lowercase())
}

impl Happening {
    /// Whether this starts a node, and then what its pins after the first
    /// say.
    pub fn starts(&self, node: &NodeType) -> Option<Vec<Said>> {
        let text = |text: &String| Said::Text(text.clone());
        match (self, node) {
            (Self::FileChanged { path }, NodeType::OnFileChanged { path: watched }) => {
                let (known, changed) = (watched_path(watched)?, Path::new(path));
                (known == changed).then(|| vec![text(path)])
            }
            (
                Self::CommandFinished {
                    text: says,
                    place,
                    failed,
                    ..
                },
                NodeType::OnCommandFinished { only_failed },
            ) => {
                (*failed || !only_failed).then(|| vec![text(says), text(place), Said::Yes(*failed)])
            }
            (Self::Battery { percent, before }, NodeType::OnBattery { below }) => {
                (percent <= below && before > below)
                    .then(|| vec![Said::Number(f64::from(*percent))])
            }
            (
                Self::Notification {
                    app,
                    title,
                    text: says,
                },
                NodeType::OnNotification {
                    app: of,
                    text: words,
                },
            ) => (has(app, of) && (has(title, words) || has(says, words)))
                .then(|| vec![text(app), text(title), text(says)]),
            (
                Self::Waiting {
                    text: says, place, ..
                },
                NodeType::OnProgramWaiting,
            ) => Some(vec![text(says), text(place)]),
            _ => None,
        }
    }

    /// What is not to start the same node twice within a moment: what a
    /// node does may send a notification itself, and one program is told of
    /// by itself and by the terminal it is in.
    pub fn once(&self) -> Option<&str> {
        match self {
            Self::Notification { .. } => Some(""),
            Self::CommandFinished { id, .. } | Self::Waiting { id, .. } if !id.is_empty() => {
                Some(id)
            }
            _ => None,
        }
    }
}

/// What a pin is given.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Text(String),
    Number(f64),
    Yes(bool),
}

/// The file a node watches, `~` being the person's folder. `None`: none is
/// named, or one that is in no particular place.
pub fn watched_path(named: &str) -> Option<PathBuf> {
    let named = named.trim();
    let path = match named.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            dirs::home_dir()?.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(named),
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_happens_starts_the_nodes_it_is_for() {
        let low = NodeType::OnBattery { below: 20 };
        let battery = |before, percent| Happening::Battery { percent, before }.starts(&low);
        assert_eq!(battery(21, 20), Some(vec![Said::Number(20.0)]));
        assert_eq!(battery(101, 5), Some(vec![Said::Number(5.0)]));
        // (Once on the way down.)
        assert_eq!(battery(20, 19), None);
        assert_eq!(battery(30, 21), None);

        let mail = Happening::Notification {
            app: "Thunderbird".to_string(),
            title: "New mail".to_string(),
            text: "From Ada".to_string(),
        };
        let node = |app: &str, text: &str| NodeType::OnNotification {
            app: app.to_string(),
            text: text.to_string(),
        };
        assert!(mail.starts(&node("", "")).is_some());
        assert!(mail.starts(&node("thunder", "ada")).is_some());
        assert!(mail.starts(&node("", "MAIL")).is_some());
        assert!(mail.starts(&node("slack", "")).is_none());
        assert!(mail.starts(&node("", "bob")).is_none());
        assert!(mail.starts(&low).is_none());

        let over = |failed| Happening::CommandFinished {
            text: "cargo test".to_string(),
            place: "work".to_string(),
            failed,
            id: "beacon:3".to_string(),
        };
        let failed = NodeType::OnCommandFinished { only_failed: true };
        assert!(over(false).starts(&failed).is_none());
        assert_eq!(over(true).starts(&failed).unwrap()[2], Said::Yes(true));
        assert_eq!(
            (over(true).once(), mail.once()),
            (Some("beacon:3"), Some(""))
        );

        let home = dirs::home_dir().unwrap();
        let changed = Happening::FileChanged {
            path: home.join("notes.txt").display().to_string(),
        };
        let file = |path: &str| NodeType::OnFileChanged {
            path: path.to_string(),
        };
        assert!(changed.starts(&file(" ~/notes.txt")).is_some());
        assert!(changed.starts(&file("~/other.txt")).is_none());
        assert!(changed.starts(&file("notes.txt")).is_none());
        assert!(watched_path("").is_none() && watched_path("~ada/x").is_none());
    }
}
