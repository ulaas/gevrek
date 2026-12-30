//! The programs that can be started here from another machine: those the
//! launcher has, and no others. What is asked for is an id of that list, never
//! a command.

use anyhow::{bail, Context, Result};
use gevrek_model::remote::RemoteProgram;
use gevrek_system::apps::{self, App};

pub fn all() -> Vec<RemoteProgram> {
    let mut programs: Vec<RemoteProgram> = apps::installed()
        .into_iter()
        .map(|app| RemoteProgram {
            id: app.id,
            name: app.name,
        })
        .collect();
    programs.sort_by_key(|program| program.name.to_lowercase());
    programs
}

pub fn start(id: &str) -> Result<()> {
    let app = apps::installed()
        .into_iter()
        .find(|app| app.id == id)
        .with_context(|| format!("No program there is called {id}"))?;
    log::info!("{} is started for another machine", app.name);
    begin(&app).with_context(|| format!("{} could not be started", app.name))
}

#[cfg(windows)]
fn begin(app: &App) -> Result<()> {
    if app.command.is_empty() && app.entry.as_os_str().is_empty() {
        bail!("it has nothing to start");
    }
    apps::start(app)?;
    Ok(())
}

/// (By the window manager, in the session's environment, as the launcher
/// has it done.)
#[cfg(not(windows))]
fn begin(app: &App) -> Result<()> {
    let mut words = app.command.clone();
    if words.is_empty() {
        bail!("it is only started by a message on the session's bus");
    }
    if app.terminal {
        words.splice(0..0, [apps::terminal(), "-e".to_string()]);
    }
    let command = serde_json::json!({
        "command": "exec",
        "program": words[0],
        "args": words[1..],
    });
    if !crate::wm::dispatch(&command) {
        bail!("gevrek there did not start it");
    }
    Ok(())
}
