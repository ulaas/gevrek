//! What the taskbar's buttons hear of their programs besides their
//! windows, beside the shell: the programs that play sound (both
//! systems), and on Linux what programs say on the session's bus for
//! their buttons (`com.canonical.Unity.LauncherEntry`: a count, progress,
//! a wish to be looked at). Windows' own is heard by the tray's host
//! (`gevrek_system::tray_host`), which keeps a window the taskbar's
//! messages come to.

use crate::panel::Sound;

/// How often the programs that play are asked for.
const SOUNDS_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Ask which programs play, for as long as one is `wanted` (a panel has a
/// taskbar to show it on): `changed` is called (on a thread of its own)
/// each time they are others. Called again with every change of the panels;
/// the first `changed` stays.
pub fn watch_sounds(wanted: bool, changed: impl Fn(Vec<Sound>) + Send + 'static) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;
    static WANTED: AtomicBool = AtomicBool::new(false);
    static WATCHES: OnceLock<Option<std::thread::Thread>> = OnceLock::new();
    let before = WANTED.swap(wanted, Ordering::AcqRel);
    if !wanted {
        return;
    }
    let watches = WATCHES.get_or_init(move || {
        std::thread::Builder::new()
            .name("gevrek-sounding".to_string())
            .spawn(move || {
                let mut told: Option<Vec<Sound>> = None;
                loop {
                    // (Nobody to show it: until somebody is.)
                    while !WANTED.load(Ordering::Acquire) {
                        std::thread::park();
                    }
                    let now = Sound::of(&gevrek_system::sound::playing());
                    if told.as_ref() != Some(&now) {
                        changed(now.clone());
                        told = Some(now);
                    }
                    std::thread::sleep(SOUNDS_EVERY);
                }
            })
            .map_err(|error| log::warn!("which programs play is not heard: {error}"))
            .ok()
            .map(|thread| thread.thread().clone())
    });
    if let Some(thread) = watches.as_ref().filter(|_| !before) {
        thread.unpark();
    }
}

/// What a program said of its button on the bus: its desktop entry, who
/// said it (its name on the bus), and what it said.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone)]
pub enum EntryNews {
    Said {
        entry: String,
        sender: String,
        said: gevrek_system::badges::EntrySaid,
    },
    /// A program left the bus: what it said is no longer so.
    Gone(String),
}

/// What an `Update`'s properties say.
#[cfg(target_os = "linux")]
fn said_of(
    properties: &std::collections::HashMap<String, zbus::OwnedVariant>,
) -> gevrek_system::badges::EntrySaid {
    use zbus::Variant;
    let value = |name: &str| properties.get(name).map(|value| &**value);
    let number = |name: &str| match value(name)? {
        Variant::I64(number) => Some(*number),
        Variant::I32(number) => Some(i64::from(*number)),
        Variant::U32(number) => Some(i64::from(*number)),
        Variant::U64(number) => i64::try_from(*number).ok(),
        _ => None,
    };
    let yes = |name: &str| match value(name)? {
        Variant::Bool(yes) => Some(*yes),
        _ => None,
    };
    let fraction = |name: &str| match value(name)? {
        Variant::F64(part) => Some(*part),
        _ => None,
    };
    gevrek_system::badges::EntrySaid {
        count: number("count"),
        count_visible: yes("count-visible"),
        progress: fraction("progress"),
        progress_visible: yes("progress-visible"),
        urgent: yes("urgent"),
    }
}

/// Begin to hear what programs say of their buttons on the session's bus:
/// `told` is called (on threads of their own) with each thing said, and
/// when a program that said something leaves the bus.
#[cfg(target_os = "linux")]
pub fn watch_launcher_entries(told: impl Fn(EntryNews) + Send + Sync + 'static) {
    let started = std::thread::Builder::new()
        .name("gevrek-launcher-entries".to_string())
        .spawn(move || {
            if let Err(error) = listen(told) {
                log::info!("what programs say of their buttons is not heard: {error}");
            }
        });
    if let Err(error) = started {
        log::warn!("what programs say of their buttons is not heard: {error}");
    }
}

#[cfg(target_os = "linux")]
fn listen(told: impl Fn(EntryNews) + Send + Sync + 'static) -> zbus::Result<()> {
    let connection = zbus::block_on(zbus::Connection::session())?;
    let updates = crate::bus::Messages::for_match_rule(
        zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.canonical.Unity.LauncherEntry")
            .member("Update")
            .build(),
        &connection,
        64,
    )?;
    let leaving = crate::bus::Messages::for_match_rule(
        zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .interface("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .build(),
        &connection,
        256,
    )?;
    let told = std::sync::Arc::new(told);
    let gone = std::sync::Arc::clone(&told);
    std::thread::Builder::new()
        .name("gevrek-launcher-names".to_string())
        .spawn(move || {
            for message in leaving.flatten() {
                let Ok((name, _old, new)) =
                    message.body().deserialize::<(String, String, String)>()
                else {
                    continue;
                };
                // (A program's own name on the bus, which it said things
                // from, is gone.)
                if new.is_empty() && name.starts_with(':') {
                    gone(EntryNews::Gone(name));
                }
            }
        })
        .map_err(|error| zbus::Error::Failure(error.to_string()))?;
    log::debug!("what programs say of their buttons is heard");
    for message in updates.flatten() {
        let sender = message
            .header()
            .sender()
            .map(|sender| sender.to_string())
            .unwrap_or_default();
        let Ok((address, properties)) = message.body().deserialize::<(
            String,
            std::collections::HashMap<String, zbus::OwnedVariant>,
        )>() else {
            continue;
        };
        let Some(entry) = gevrek_system::badges::entry_of_address(&address) else {
            continue;
        };
        told(EntryNews::Said {
            entry,
            sender,
            said: said_of(&properties),
        });
    }
    Ok(())
}

/// What the programs said of their buttons, kept: by desktop entry, with
/// who said it.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
pub struct Entries {
    kept: std::collections::HashMap<String, (String, gevrek_system::badges::EntryKept)>,
}

#[cfg(target_os = "linux")]
impl Entries {
    /// Take in what was heard: the badges of the programs (by their
    /// desktop entries, in small letters) as they are now, where that
    /// changed anything.
    pub fn take(
        &mut self,
        news: EntryNews,
    ) -> Option<std::collections::HashMap<String, gevrek_system::badges::Badge>> {
        let changed = match news {
            EntryNews::Said {
                entry,
                sender,
                said,
            } => {
                let entry = entry.to_lowercase();
                let before = self
                    .kept
                    .get(&entry)
                    .map(|(_, kept)| *kept)
                    .unwrap_or_default();
                let now = gevrek_system::badges::of_launcher_entry(&before, &said);
                let changed = now != before;
                self.kept.insert(entry, (sender, now));
                changed
            }
            EntryNews::Gone(name) => {
                let before = self.kept.len();
                self.kept.retain(|_, (sender, _)| *sender != name);
                self.kept.len() != before
            }
        };
        changed.then(|| {
            self.kept
                .iter()
                .map(|(entry, (_, kept))| (entry.clone(), kept.badge()))
                .filter(|(_, badge)| !badge.is_empty())
                .collect()
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use gevrek_system::badges::EntrySaid;

    /// What a program says is kept by its entry until it says otherwise
    /// or leaves the bus.
    #[test]
    fn what_programs_say_of_their_buttons_is_kept_until_they_leave() {
        let mut entries = Entries::default();
        let said = |count: i64| EntryNews::Said {
            entry: "org.telegram.desktop".into(),
            sender: ":1.42".into(),
            said: EntrySaid {
                count: Some(count),
                count_visible: Some(true),
                ..Default::default()
            },
        };
        let badges = entries.take(said(3)).unwrap();
        assert_eq!(badges["org.telegram.desktop"].count, Some(3));
        assert!(entries.take(said(3)).is_none());
        assert!(entries.take(EntryNews::Gone(":1.7".into())).is_none());
        let badges = entries.take(EntryNews::Gone(":1.42".into())).unwrap();
        assert!(badges.is_empty());
    }
}
