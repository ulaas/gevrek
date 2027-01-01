//! The notifications of a machine whose windows are shown here, shown here
//! too. One of its windows sees to it for all of them.

use crate::line::{NotLetIn, PATIENCE};
use crate::{line, machines};
use anyhow::{ensure, Context, Result};
use gevrek_model::remote::{RemoteTell, NOTES_NAME};
use gevrek_system::remote_windows;
use std::io::{BufRead, BufReader, Read};
use std::time::Duration;

/// How long until it is tried again.
const AGAIN: Duration = Duration::from_secs(5);

/// Show a notification on this machine, as that other one's.
pub fn show(machine: &str, app: &str, title: &str, text: &str) {
    let from = match app {
        "" | "gevrek" => machine.to_string(),
        app => format!("{app} ({machine})"),
    };
    gevrek_remote::wm::dispatch(&serde_json::json!({
        "command": "notify", "title": title, "text": text, "from": from,
    }));
}

/// For as long as this program runs, or until it is refused.
pub fn follow(name: &str) {
    loop {
        // (Another window of that machine does it until it goes.)
        match remote_windows::alone(name) {
            Ok(Some(_held)) => loop {
                match listen(name) {
                    Err(error) if is_refused(&error) => {
                        log::info!("the notifications of {name} are not told here: {error:#}");
                        return;
                    }
                    Err(error) => log::debug!("the notifications of {name}: {error:#}"),
                    Ok(()) => return,
                }
                std::thread::sleep(AGAIN);
            },
            Ok(None) => {}
            Err(error) => {
                log::warn!("the notifications of {name} are not told here: {error}");
                return;
            }
        }
        std::thread::sleep(AGAIN);
    }
}

fn is_refused(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<NotLetIn>()
        .is_some_and(|refused| !refused.passes())
}

/// `Ok`: it has none to tell.
fn listen(name: &str) -> Result<()> {
    let machine = machines::get(name)?;
    // (An older gevrek gives no keys, and knows nothing of this.)
    if !machine.has_key() {
        return Ok(());
    }
    let (reader, _writer) = line::sign_in(&machine, NOTES_NAME)?;
    reader.patience(Some(PATIENCE))?;
    let mut reader = BufReader::new(reader);
    loop {
        let mut line = Vec::new();
        (&mut reader).take(64 << 10).read_until(b'\n', &mut line)?;
        ensure!(line.last() == Some(&b'\n'), "the line went");
        let tell = serde_json::from_slice(&line).context("it says what is not understood")?;
        if let RemoteTell::Notified { app, title, text } = tell {
            show(name, &app, &title, &text);
        }
    }
}
