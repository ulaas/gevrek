//! The machines that are known: how they are reached, what they are known by
//! and the password. Kept as the remote desktop's own secrets are, never in
//! the configuration.

use anyhow::{bail, Context, Result};
use gevrek_system::remote_secret;
use serde::{Deserialize, Serialize};

const KEPT: &str = "machine-";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// `desk.local`, `192.168.1.20:5900`.
    pub address: String,
    /// Of its certificate, as gevrek studio shows it there.
    pub fingerprint: String,
    pub password: String,
}

/// A name is a file's name too, and is typed in the launcher.
pub fn check_name(name: &str) -> Result<()> {
    let fine = |letter: char| letter.is_ascii_lowercase() || letter.is_ascii_digit();
    if name.is_empty()
        || name.len() > 40
        || !name.starts_with(fine)
        || !name.chars().all(|letter| fine(letter) || letter == '-')
    {
        bail!("A machine's name is made of small letters (a to z), digits and hyphens");
    }
    Ok(())
}

pub fn names() -> Vec<String> {
    let mut names = remote_secret::kept_names(KEPT);
    names.retain(|name| check_name(name).is_ok());
    names
}

pub fn get(name: &str) -> Result<Machine> {
    check_name(name)?;
    let kept = remote_secret::kept(&format!("{KEPT}{name}")).with_context(|| {
        format!("No machine is called {name}: add it with `gevrek remote add {name} <address>`")
    })?;
    serde_json::from_slice(&kept).with_context(|| format!("What is kept of {name} is broken"))
}

pub fn keep(name: &str, machine: &Machine) -> Result<()> {
    check_name(name)?;
    remote_secret::keep(&format!("{KEPT}{name}"), &serde_json::to_vec(machine)?)
        .context("the machine could not be kept")
}

pub fn forget(name: &str) -> Result<()> {
    check_name(name)?;
    remote_secret::forget(&format!("{KEPT}{name}"))
        .with_context(|| format!("{name} could not be forgotten"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        for name in ["desk", "pc-2", "0"] {
            assert!(check_name(name).is_ok(), "{name}");
        }
        for name in ["", "../x", "a/b", "a.new", "Desk", "-a", "ş", "a b"] {
            assert!(check_name(name).is_err(), "{name}");
        }
    }
}
