//! A code that adds a machine to this one's clients: short enough to be
//! typed, of use once and for a few minutes. The studio makes it up,
//! `gevrek-remote` looks at it as somebody comes by it.

use crate::remote_clients::now;
use crate::remote_secret;
use serde::{Deserialize, Serialize};
use std::io;

const KEPT: &str = "pairing";
/// How long a code is of use, in seconds.
pub const LASTS: u64 = 5 * 60;
/// So many wrong ones, and it is of no use any more.
const TRIES: u32 = 5;

#[derive(Serialize, Deserialize)]
struct Kept {
    code: String,
    until: u64,
    wrong: u32,
}

fn kept() -> Option<Kept> {
    let kept: Kept = serde_json::from_slice(&remote_secret::kept(KEPT)?).ok()?;
    // (Also where the clock was set back.)
    (now()..=now() + LASTS)
        .contains(&kept.until)
        .then_some(kept)
}

fn forget() -> io::Result<()> {
    match remote_secret::forget(KEPT) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// A code as it is compared: whatever its case, without what is between its
/// letters.
pub fn plain(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|letter| letter.to_ascii_uppercase())
        .collect()
}

/// Make up a code, in place of the one there was (`K7QF-2MXD`).
pub fn make() -> io::Result<String> {
    // (Eight letters of 32 each.)
    let code = plain(&remote_secret::made_up()?[..8]);
    let code = format!("{}-{}", &code[..4], &code[4..]);
    let _held = remote_secret::hold(KEPT)?;
    let kept = Kept {
        code: code.clone(),
        until: now() + LASTS,
        wrong: 0,
    };
    remote_secret::keep(KEPT, &serde_json::to_vec(&kept)?)?;
    Ok(code)
}

/// The code that is of use now, and for how many seconds still.
pub fn current() -> Option<(String, u64)> {
    let kept = kept()?;
    Some((kept.code, kept.until.saturating_sub(now())))
}

/// It is of no use any more. Whether it was until now.
pub fn end() -> io::Result<bool> {
    let _held = remote_secret::hold(KEPT)?;
    let was = kept().is_some();
    forget()?;
    Ok(was)
}

/// Somebody came by a wrong one.
pub fn was_wrong() -> io::Result<()> {
    let _held = remote_secret::hold(KEPT)?;
    let Some(mut kept) = kept() else {
        return Ok(());
    };
    kept.wrong += 1;
    if kept.wrong >= TRIES {
        return forget();
    }
    remote_secret::keep(KEPT, &serde_json::to_vec(&kept)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_of_use_once_and_not_for_who_guesses() {
        let code = make().unwrap();
        assert_eq!(code.len(), 9);
        assert_eq!(plain(&code.to_lowercase()), plain(&code));
        assert_eq!(current().unwrap().0, code);
        assert!(end().unwrap());
        assert!(!end().unwrap() && current().is_none());

        let other = make().unwrap();
        assert_ne!(other, code);
        for _ in 0..TRIES {
            assert!(current().is_some());
            was_wrong().unwrap();
        }
        assert!(current().is_none());
    }
}
