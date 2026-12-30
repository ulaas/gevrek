//! The machines that are known: how they are reached, what they are known by
//! and the password. Kept as the remote desktop's own secrets are, never in
//! the configuration.

use anyhow::{bail, Context, Result};
use gevrek_model::remote::CLIENT_KEY;
use gevrek_system::remote_windows::{self, KEPT};
use gevrek_system::{remote_secret, remote_windows::is_name};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// `desk.local`, `192.168.1.20:5900`.
    pub address: String,
    /// Of its certificate, as gevrek studio shows it there.
    pub fingerprint: String,
    pub password: String,
}

pub fn check_name(name: &str) -> Result<()> {
    if !is_name(name) {
        bail!("A machine's name is made of small letters (a to z), digits and hyphens");
    }
    Ok(())
}

impl Machine {
    /// Whether it has given this one a key, which it can take back; else
    /// it is the password.
    pub fn has_key(&self) -> bool {
        self.password.starts_with(CLIENT_KEY)
    }
}

pub fn names() -> Vec<String> {
    remote_windows::machines()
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

/// Call a machine something else. Its windows here are hidden: they are known
/// by the name.
pub fn rename(name: &str, new: &str) -> Result<()> {
    let machine = get(name)?;
    check_name(new)?;
    if new == name {
        return Ok(());
    }
    if names().iter().any(|other| other == new) {
        bail!("Another machine is called {new} already");
    }
    keep(new, &machine)?;
    let programs = remote_windows::programs(name);
    if let Err(error) = remote_windows::keep_programs(new, &programs) {
        log::debug!("the programs of {new} are asked for again: {error}");
    }
    forget(name)
}

/// The machine that has this certificate, by the name it is known by.
pub fn with_fingerprint(fingerprint: &str) -> Option<String> {
    let has = |name: &String| get(name).is_ok_and(|one| one.fingerprint == fingerprint);
    names().into_iter().find(has)
}

pub fn forget(name: &str) -> Result<()> {
    check_name(name)?;
    remote_windows::hide_all(name);
    remote_windows::forget_programs(name);
    remote_secret::forget(&format!("{KEPT}{name}"))
        .with_context(|| format!("{name} could not be forgotten"))
}
