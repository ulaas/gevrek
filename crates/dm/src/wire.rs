//! What is said between the greeter, the service and a session's worker:
//! one line of JSON each way.

use serde::{Deserialize, Serialize};

/// What the greeter asks of the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    /// Log this user in.
    Login { user: String, password: String },
    /// Log this user in by a finger on the machine's reader (fprintd),
    /// when one is there: answered once the finger was taken, or not.
    /// A password login that comes meanwhile goes first.
    Fingerprint { user: String },
    /// Switch the machine off, or start it again.
    Power { restart: bool },
    /// The greeter has drawn its first picture: a boot splash that was
    /// kept until now may end.
    Shown,
}

/// What a login by a finger says when the finger was not recognised
/// (the greeter waits for another then).
pub const NOT_RECOGNISED: &str = "The finger was not recognised.";

/// What a login by a finger says when a finger was waited for and none
/// came (the greeter asks again: the reader is there).
pub const NOBODY_CAME: &str = "No finger came.";

/// Whether PAM's "not available" to a finger means that nobody came, and
/// not that there is no reader: pam_fprintd waits for 30 seconds and then
/// answers AUTHINFO_UNAVAIL, as it does without a reader. The difference
/// is that it had `asked` for the finger before, and that it `lasted`
/// (a reader that fails as soon as it is asked is not asked for ever).
pub fn nobody_came(asked: bool, lasted: std::time::Duration) -> bool {
    asked && lasted >= std::time::Duration::from_secs(1)
}

/// What the service answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub ok: bool,
    /// Why not, in words for the person at the machine.
    #[serde(default)]
    pub why: String,
    /// A fingerprint login is not to be had here (no reader, no finger
    /// taken for this person, no fprintd): the greeter stops offering it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unavailable: bool,
}

impl Answer {
    pub fn yes() -> Self {
        Self {
            ok: true,
            why: String::new(),
            unavailable: false,
        }
    }

    pub fn no(why: impl Into<String>) -> Self {
        Self {
            ok: false,
            why: why.into(),
            unavailable: false,
        }
    }

    /// No fingerprint login here (`unavailable`).
    pub fn no_fingerprint() -> Self {
        Self {
            unavailable: true,
            ..Self::no("")
        }
    }
}

/// Whose session a worker opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The greeter's own: no password, a session of the class `greeter`.
    Greeter,
    /// A person's: the password is checked.
    User,
}

/// What the service tells a worker (on its standard input, so that the
/// password is in no list of processes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub kind: Kind,
    pub user: String,
    #[serde(default)]
    pub password: String,
    /// The virtual console the session is on.
    pub console: u32,
    /// What the session runs, given to the user's shell.
    pub command: String,
    /// More for the session's environment.
    #[serde(default)]
    pub environment: Vec<(String, String)>,
    /// The person is let in by a finger, not a password (the PAM
    /// service `gevrek-dm-fingerprint`).
    #[serde(default)]
    pub fingerprint: bool,
}

/// A user's name as an account can have it: letters, digits, `_`, `-`,
/// `.` and a `$` at the end, not beginning with `-`, not too long.
/// (Checked before anything is handed to PAM or a shell.)
pub fn is_a_user_name(name: &str) -> bool {
    let body = name.strip_suffix('$').unwrap_or(name);
    !body.is_empty()
        && name.len() <= 64
        && !body.starts_with('-')
        && body
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_that_did_not_come_is_not_a_reader_that_is_not_there() {
        use std::time::Duration;
        // pam_fprintd's half a minute is over.
        assert!(super::nobody_came(true, Duration::from_secs(30)));
        // It never asked for a finger, however long it took to say so.
        assert!(!super::nobody_came(false, Duration::from_secs(30)));
        // It asked, and the reader failed at once.
        assert!(!super::nobody_came(true, Duration::from_millis(50)));
    }

    #[test]
    fn what_the_greeter_asks_is_one_line_of_json() {
        let ask: Ask =
            serde_json::from_str(r#"{"ask": "login", "user": "ada", "password": "s3cret"}"#)
                .expect("a login");
        assert_eq!(
            ask,
            Ask::Login {
                user: "ada".to_string(),
                password: "s3cret".to_string()
            }
        );
        let power: Ask =
            serde_json::from_str(r#"{"ask": "power", "restart": true}"#).expect("power");
        assert_eq!(power, Ask::Power { restart: true });
        assert_eq!(
            serde_json::from_str::<Ask>(r#"{"ask": "shown"}"#).expect("shown"),
            Ask::Shown
        );
        assert_eq!(
            serde_json::from_str::<Ask>(r#"{"ask": "fingerprint", "user": "ada"}"#)
                .expect("a fingerprint"),
            Ask::Fingerprint {
                user: "ada".to_string()
            }
        );
        // (An answer of no fingerprint says so; any other leaves it out.)
        let none = serde_json::to_string(&Answer::no_fingerprint()).expect("a line");
        assert!(none.contains("unavailable"));
        assert_eq!(
            serde_json::from_str::<Answer>(&none).expect("an answer"),
            Answer::no_fingerprint()
        );
        assert!(!serde_json::to_string(&Answer::yes())
            .expect("a line")
            .contains("unavailable"));
        assert!(serde_json::from_str::<Ask>(r#"{"ask": "session", "name": "plasma"}"#).is_err());
        let line = serde_json::to_string(&Answer::no("Wrong password.")).expect("a line");
        assert!(!line.contains('\n'));
        assert_eq!(
            serde_json::from_str::<Answer>(&line).expect("an answer"),
            Answer::no("Wrong password.")
        );
        assert_eq!(
            serde_json::from_str::<Answer>(r#"{"ok": true}"#).expect("an answer"),
            Answer::yes()
        );
    }

    #[test]
    fn a_user_name_is_one_an_account_can_have() {
        for good in ["ada", "ada.lovelace", "a_b-c", "machine$", "u1"] {
            assert!(is_a_user_name(good), "{good}");
        }
        for bad in [
            "",
            "-rf",
            "a b",
            "a/b",
            "a;b",
            "$",
            "a$b",
            "ü",
            &"x".repeat(65),
        ] {
            assert!(!is_a_user_name(bad), "{bad}");
        }
    }
}
