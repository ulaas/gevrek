//! Single windows, for gevrek on another machine.
//!
//! It signs in as a VNC viewer does, by a name that says what it wants
//! (`gevrek_model::remote`). By one it hears which windows there are and says
//! what to do with them, in lines of JSON. By the other it sees one window:
//! that is VNC as for the displays, with a window's picture in their place,
//! so all that makes the displays fast is had by windows too. A window the
//! viewer makes larger is made larger here.

use crate::line::{Reader, Writer};
use crate::screen::{locked, Screen};
use crate::session::{self, Manners, View};
use crate::{clients, programs, system, Input};
use anyhow::{anyhow, bail, Result};
use gevrek_model::remote::{
    RemoteAsk, RemoteTell, FILES_NAME, NOTES_NAME, PAIR_NAME, WINDOWS_NAME, WINDOW_NAME,
};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often it is looked which windows there are.
const LOOK: Duration = Duration::from_millis(250);
/// A line that is longer is no question.
const MOST_ASKED: usize = 64 << 10;

/// What somebody wants by the name they signed in with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    List,
    One(u64),
    Files,
    Notes,
}

/// `None`: the displays, whatever the name.
pub fn asked(name: &str) -> Option<Asked> {
    match name {
        WINDOWS_NAME | PAIR_NAME => return Some(Asked::List),
        FILES_NAME => return Some(Asked::Files),
        NOTES_NAME => return Some(Asked::Notes),
        _ => {}
    }
    name.strip_prefix(WINDOW_NAME)?.parse().ok().map(Asked::One)
}

pub fn tell(writer: &mut Writer, what: &RemoteTell) -> Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    Ok(writer.send(&line)?)
}

/// Tell of the windows until the other side goes, and do what it asks.
pub fn tell_of_all(
    reader: Reader,
    mut writer: Writer,
    manners: &Arc<Mutex<Manners>>,
    who: Who,
) -> Result<()> {
    let over = Arc::new(AtomicBool::new(false));
    let answers = Arc::new(Mutex::new(Vec::new()));
    let hearing = {
        let (over, answers) = (Arc::clone(&over), Arc::clone(&answers));
        let manners = Arc::clone(manners);
        std::thread::Builder::new()
            .name("gevrek-remote-asked".to_string())
            .spawn(move || {
                let result = hear(reader, &manners, &answers, &who);
                over.store(true, Ordering::SeqCst);
                result
            })?
    };
    let mut told = None;
    while !over.load(Ordering::SeqCst) {
        let windows = system::open_windows();
        let sent = if told.as_ref() == Some(&windows) {
            Ok(())
        } else {
            told = Some(windows.clone());
            tell(&mut writer, &RemoteTell::Windows { windows })
        };
        let answers = std::mem::take(&mut *locked(&answers));
        if sent.is_err() || answers.iter().any(|said| tell(&mut writer, said).is_err()) {
            break;
        }
        std::thread::sleep(LOOK);
    }
    writer.close();
    hearing
        .join()
        .unwrap_or_else(|_| bail!("the hearing thread fell over"))
}

/// Who asks: the id of a machine that was added, and its address.
pub struct Who {
    pub client: Option<String>,
    pub address: std::net::IpAddr,
}

/// What a machine asks about itself. `None`: it asks something else.
fn of_itself(asked: &RemoteAsk, who: &Who) -> Option<Result<Option<RemoteTell>>> {
    Some(match (asked, &who.client) {
        (RemoteAsk::Introduce { name, before }, None) => {
            clients::add(name, before.as_deref(), who.address)
                .map(|key| Some(RemoteTell::Introduced { key }))
        }
        (RemoteAsk::Introduce { .. }, Some(_)) => Err(anyhow!("It has a key already")),
        (RemoteAsk::Leave, Some(id)) => clients::remove(id).map(|()| Some(RemoteTell::Left)),
        (RemoteAsk::Leave, None) => Ok(Some(RemoteTell::Left)),
        _ => return None,
    })
}

fn hear(
    reader: Reader,
    manners: &Mutex<Manners>,
    answers: &Mutex<Vec<RemoteTell>>,
    who: &Who,
) -> Result<()> {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        let most = MOST_ASKED as u64;
        let length = match std::io::Read::take(&mut reader, most).read_until(b'\n', &mut line) {
            Ok(length) => length,
            // (The line went: that is how these end.)
            Err(_) => return Ok(()),
        };
        if length == 0 {
            return Ok(());
        }
        if line.last() != Some(&b'\n') {
            bail!("it asks something longer than any question is");
        }
        let asked = serde_json::from_slice(&line);
        let itself = asked.as_ref().ok().and_then(|asked| of_itself(asked, who));
        let done = match asked {
            _ if itself.is_some() => itself.unwrap_or(Ok(None)),
            _ if locked(manners).view_only => {
                Err(anyhow!("Whoever connects to that machine may only look"))
            }
            Ok(RemoteAsk::Close { window }) => system::ask_to_close(window).map(|()| None),
            Ok(RemoteAsk::Programs) => Ok(Some(RemoteTell::Programs {
                programs: programs::all(),
            })),
            Ok(RemoteAsk::Start { program }) => {
                programs::start(&program).map(|()| Some(RemoteTell::Started { program }))
            }
            Ok(_) => Err(anyhow!("gevrek there is older and cannot do that")),
            Err(error) => bail!("it asks something that is not understood: {error}"),
        };
        let answer = done.unwrap_or_else(|error| {
            let why = format!("{error:#}");
            Some(RemoteTell::Refused { why })
        });
        locked(answers).extend(answer);
    }
}

/// A window whose pictures come to a [`Screen`] of its own, until this goes.
pub struct Shown {
    pub screen: Arc<Screen>,
    pub input: Box<dyn Input>,
    /// Kept: it ends the capture as it goes.
    pub capture: Box<dyn Send>,
}

/// Say that there is nothing to show: a picture of no size, which none has.
/// (Not by hanging up alone: that looks as if the network went, and what was
/// said right before it may not arrive.)
pub fn tell_gone(mut reader: Reader, mut writer: Writer) -> Result<()> {
    reader.u8()?;
    writer.send(&[0; 24])?;
    // Until the other side has it and goes.
    reader.patience(Some(Duration::from_secs(5)))?;
    let _ = reader.skip(1 << 10);
    writer.close();
    Ok(())
}

/// Show one window until the other side goes or the window does.
pub fn show_one(
    reader: Reader,
    writer: Writer,
    window: u64,
    manners: &Arc<Mutex<Manners>>,
) -> Result<()> {
    let line = writer.ender()?;
    let shown = match system::show_window(window, Arc::clone(manners), move || line.end()) {
        Ok(shown) => shown,
        Err(error) => {
            log::info!("a window is not shown: {error:#}");
            return tell_gone(reader, writer);
        }
    };
    // (What is copied here goes along with a window as with the displays.)
    system::clipboard::start(Arc::clone(&shown.screen), Arc::clone(manners))?;
    let result = session::serve(
        reader,
        writer,
        Arc::clone(&shown.screen),
        View::Window,
        Arc::clone(manners),
        shown.input,
    );
    drop(shown.capture);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_what_is_wanted() {
        assert_eq!(asked("gevrek-windows"), Some(Asked::List));
        assert_eq!(asked("gevrek-window:42"), Some(Asked::One(42)));
        for name in ["", "anna", "gevrek-window:", "gevrek-window:-1"] {
            assert_eq!(asked(name), None, "{name}");
        }
    }
}
