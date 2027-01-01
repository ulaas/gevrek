//! The notifications of this machine, told to gevrek on another one that
//! shows windows of it. The shell here tells the window manager of each
//! (`DispatchCommand::Happened`), whose event this hears.

use crate::line::{Reader, Writer};
use crate::windows::tell;
use anyhow::Result;
use gevrek_link::{Event, Link};
use gevrek_model::remote::RemoteTell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// How often the other side hears that this one is there.
const THERE: Duration = Duration::from_secs(5);
/// Words beyond so many are for reading here.
const LONGEST: usize = 1_000;

fn told(event: Event) -> Option<RemoteTell> {
    let Event::Runtime { kind, fields, .. } = event else {
        return None;
    };
    (kind == "notification.arrived").then(|| {
        let field = |wanted: &str| {
            let found = fields.iter().find(|(name, _)| name == wanted);
            let words = found.map_or("", |(_, value)| value.as_str());
            words.chars().take(LONGEST).collect()
        };
        RemoteTell::Notified {
            app: field("app"),
            title: field("title"),
            text: field("text"),
        }
    })
}

/// Tell of them until the other side goes. `may`: whether it is to hear of
/// them now.
pub fn tell_of_them(mut reader: Reader, mut writer: Writer, may: impl Fn() -> bool) -> Result<()> {
    let (wake, woken) = mpsc::channel();
    let over = Arc::new(AtomicBool::new(false));
    {
        let (over, wake) = (Arc::clone(&over), wake.clone());
        std::thread::Builder::new()
            .name("gevrek-remote-notes".to_string())
            .spawn(move || {
                // (It says nothing: this ends as the line does.)
                let _ = reader.skip(u64::MAX);
                over.store(true, Ordering::SeqCst);
                let _ = wake.send(());
            })?;
    }
    let link = Link::start(
        gevrek_protocol::DEFAULT_WM_ENDPOINT.to_string(),
        move || {
            let _ = wake.send(());
        },
    );
    while !over.load(Ordering::SeqCst) {
        let quiet = woken.recv_timeout(THERE).is_err();
        let notes: Vec<RemoteTell> = link.poll().into_iter().filter_map(told).collect();
        let there = quiet.then_some(RemoteTell::There);
        let notes = notes.into_iter().filter(|_| may());
        if notes
            .chain(there)
            .any(|note| tell(&mut writer, &note).is_err())
        {
            break;
        }
    }
    writer.close();
    Ok(())
}
