//! The programs pinned to the panels, as the shell keeps them: read from
//! `panel/pins.json` of the state folder (and again when another wrote
//! it: the zones, or a person), shown on each panel's taskbar, changed by
//! what the panels and the `pins` command ask, and started.
//!
//! The same on every system. What differs is how a program is started
//! ([`Start`]): each system's half does that, as its launcher does.
//!
//! The taskbar's order is kept here too, in `panel/order.json`: where the
//! person put the buttons of the programs that are not pinned (and, where
//! a taskbar has them among the pinned ones, where they stand there), so
//! it is the same after gevrek is started again.

use crate::panel::{Pinned, Task};
use gevrek_model::command::PinsAction;
use gevrek_system::apps::App;
use gevrek_system::pins::{Entry, Facts, Pin, Pins, Store, What};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// How long a program started from its pin is shown starting at most,
/// where its window does not come (or is not known to be its).
pub const STARTING_SHOWN: Duration = Duration::from_secs(15);

/// How often the file is looked at for another's change, at most.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How long the found programs of windows are trusted.
const FOUND_FOR: Duration = Duration::from_secs(30);

/// How many programs the kept order remembers.
const ORDER_LONG: usize = 256;

/// What is to be started for a pin: each system's half starts it.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// An installed program, as the launcher starts it.
    App(Box<App>),
    /// A program and its arguments, in a folder where one is said.
    Command {
        exec: Vec<String>,
        cwd: Option<String>,
    },
    /// A file, a folder or an address, opened with what opens it.
    Open(String),
}

/// What came of something asked of the pins.
#[derive(Debug, Clone, PartialEq)]
pub enum Acted {
    /// Nothing changed (it was so already).
    Nothing,
    /// The pins are other now: the panels are drawn again.
    Changed,
    /// Start this.
    Start(Start),
    /// It cannot be: why, in words for the person.
    Refused(String),
}

/// The pins as the shell has them, and what it found out about windows.
pub struct Board {
    store: Store,
    pins: Pins,
    /// When the file was written, as it was read.
    stamp: Option<SystemTime>,
    looked: Instant,
    order_file: PathBuf,
    order: Vec<String>,
    /// The installed program found for what windows say, kept a while.
    found: HashMap<Facts, Option<String>>,
    found_since: Instant,
    found_apps: usize,
    /// The application user model ids of windows (Windows), by window.
    aumids: HashMap<u64, String>,
    /// The programs started from their pins (by the pins' keys) whose
    /// windows are not there yet, and since when.
    starting: HashMap<String, Instant>,
    /// The installed programs, as this board read them (Linux; the
    /// shell of Windows has its own list, read beside it).
    #[cfg(target_os = "linux")]
    installed: (gevrek_system::apps::Kept, Vec<App>, Option<Instant>),
}

impl Board {
    /// The pins of this session's state folder.
    pub fn load() -> Self {
        Self::under(&gevrek_model::paths::state_dir())
    }

    pub fn under(state_dir: &std::path::Path) -> Self {
        let store = Store::under(state_dir);
        let pins = store.read();
        let stamp = store.stamp();
        let order_file = state_dir.join("panel").join("order.json");
        let order = read_order(&order_file);
        Self {
            store,
            pins,
            stamp,
            looked: Instant::now(),
            order_file,
            order,
            found: HashMap::new(),
            found_since: Instant::now(),
            found_apps: 0,
            aumids: HashMap::new(),
            starting: HashMap::new(),
            #[cfg(target_os = "linux")]
            installed: Default::default(),
        }
    }

    /// Do something with the installed programs, as this board read them
    /// (again where a folder of desktop entries changed; looked at once
    /// in a while).
    #[cfg(target_os = "linux")]
    pub fn with_installed<T>(&mut self, with: impl FnOnce(&mut Self, &[App]) -> T) -> T {
        const LOOK: Duration = Duration::from_secs(5);
        let (kept, apps, read) = &mut self.installed;
        if read.is_none_or(|read| read.elapsed() > LOOK) {
            *apps = kept.installed();
            *read = Some(Instant::now());
        }
        let apps = std::mem::take(&mut self.installed.1);
        let done = with(self, &apps);
        self.installed.1 = apps;
        done
    }

    /// Read the file again where another wrote it since (the zones, or a
    /// person). Whether the pins are other now.
    pub fn fresh(&mut self) -> bool {
        if self.looked.elapsed() < LOOK_AGAIN {
            return false;
        }
        self.looked = Instant::now();
        let stamp = self.store.stamp();
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        let pins = self.store.read();
        if pins == self.pins {
            return false;
        }
        log::debug!("pins: the file was written by another, and is read again");
        self.pins = pins;
        self.found.clear();
        true
    }

    pub fn pins(&self) -> &Pins {
        &self.pins
    }

    /// Where the taskbars' buttons were put down (see [`crate::panel::Slot::program`]).
    pub fn order(&self) -> &[String] {
        &self.order
    }

    /// Find the installed program of each window (and on Windows what the
    /// system knows its program by), as the taskbar matches windows to
    /// pins by them.
    pub fn mark(&mut self, tasks: &mut [Task], apps: &[App]) {
        if self.found_since.elapsed() > FOUND_FOR || self.found_apps != apps.len() {
            self.found.clear();
            self.found_since = Instant::now();
            self.found_apps = apps.len();
        }
        if self.aumids.len() > 1024 {
            self.aumids.clear();
        }
        for task in tasks {
            if cfg!(windows) && task.facts.aumid.is_empty() {
                task.facts.aumid = self
                    .aumids
                    .entry(task.id)
                    .or_insert_with(|| gevrek_system::pins::aumid_of_window(task.id))
                    .clone();
            }
            let mappings = &self.pins.mappings;
            task.app = self
                .found
                .entry(task.facts.clone())
                .or_insert_with(|| {
                    gevrek_system::pins::app_of_window(apps, &task.facts, mappings)
                        .map(|app| app.id.clone())
                })
                .clone()
                .unwrap_or_default();
        }
    }

    /// The pins of a list as a panel shows them. (While the installed
    /// programs are not known yet, none is said to be missing.)
    pub fn shown(&self, list: &str, apps: &[App]) -> Vec<Pinned> {
        if list.is_empty() {
            return Vec::new();
        }
        self.pins
            .list(list)
            .iter()
            .filter_map(Entry::pin)
            .map(|pin| {
                let mut shown = shown_pin(pin, apps);
                shown.starting = self.starting.contains_key(&shown.key);
                shown
            })
            .collect()
    }

    /// Whether a list is locked (see [`PinsAction::Lock`]).
    pub fn locked(&self, list: &str) -> bool {
        !list.is_empty() && self.pins.is_locked(list)
    }

    /// The place in a list before a pin (by its key): where something
    /// put down in front of it goes. None: at the end.
    pub fn place_before(&self, list: &str, before: Option<&str>) -> Option<usize> {
        self.pins.place_before(list, before)
    }

    /// What was dropped on a panel, pinned to its list in front of a pin
    /// (by its key; none: at the end), in the order it came: files and
    /// folders by their paths, addresses, and words that are one of the
    /// two. Whether anything was pinned.
    pub fn dropped(
        &mut self,
        list: &str,
        before: Option<&str>,
        said: &[String],
        apps: &[App],
    ) -> bool {
        if list.is_empty() || self.locked(list) {
            return false;
        }
        let mut changed = false;
        for one in said {
            let Some(pin) = gevrek_system::pins::pin_of_dropped(one, apps) else {
                log::debug!("{one:?} was dropped on a panel and is nothing to pin");
                continue;
            };
            let at = self.pins.place_before(list, before);
            changed |= self.pins.pin(list, pin, at);
        }
        if changed {
            self.write();
        }
        changed
    }

    /// Carry out something asked of the pins. `wm` is the window
    /// manager's state (for a window it names), `apps` the installed
    /// programs. What changed is written down at once.
    pub fn act(&mut self, action: &PinsAction, wm: Option<&Value>, apps: &[App]) -> Acted {
        let list = action.list().to_string();
        let changed = match action {
            PinsAction::Pin { app, at, .. } => {
                // An installed program by its id; else a file, a folder
                // or an address.
                let pin = match apps.iter().find(|known| known.id.eq_ignore_ascii_case(app)) {
                    Some(known) => Pin::app(&known.id),
                    None => match gevrek_system::pins::pin_of_dropped(app, apps) {
                        Some(pin) => pin,
                        None if apps.is_empty() => Pin::app(app),
                        None => {
                            return Acted::Refused(format!(
                                "No installed program, file or address is \u{201c}{app}\u{201d}."
                            ))
                        }
                    },
                };
                self.pins.pin(&list, pin, *at)
            }
            PinsAction::PinWindow { window, at, .. } => {
                let Some(pin) = wm.and_then(|wm| self.pin_of_window(wm, *window, apps)) else {
                    return Acted::Refused(
                        "That window's program cannot be pinned: it does not say what it is."
                            .to_string(),
                    );
                };
                self.pins.pin(&list, pin, *at)
            }
            PinsAction::Unpin { pin, .. } => {
                if !self.pins.unpin(&list, pin) {
                    return Acted::Refused(format!("\u{201c}{pin}\u{201d} is not pinned."));
                }
                true
            }
            PinsAction::Move { pin, to, .. } => {
                if self.pins.position(&list, pin).is_none() {
                    return Acted::Refused(format!("\u{201c}{pin}\u{201d} is not pinned."));
                }
                self.pins.move_to(&list, pin, *to)
            }
            PinsAction::ToggleFocused { .. } => {
                let Some((window, facts)) = wm.and_then(focused_window) else {
                    return Acted::Refused("No window has the keyboard.".to_string());
                };
                let mut facts = facts;
                if cfg!(windows) && facts.aumid.is_empty() {
                    facts.aumid = gevrek_system::pins::aumid_of_window(window);
                }
                let app = gevrek_system::pins::app_of_window(apps, &facts, &self.pins.mappings)
                    .map(|app| app.id.clone());
                let pinned = self
                    .pins
                    .list(&list)
                    .iter()
                    .filter_map(Entry::pin)
                    .find(|pin| {
                        pin.key().is_some()
                            && gevrek_system::pins::is_pins(pin, &facts, app.as_deref())
                    })
                    .and_then(Pin::key);
                match pinned {
                    Some(key) => self.pins.unpin(&list, &key),
                    None => {
                        let Some(pin) = wm.and_then(|wm| self.pin_of_window(wm, window, apps))
                        else {
                            return Acted::Refused(
                                "The program of the window with the keyboard does not say what it is."
                                    .to_string(),
                            );
                        };
                        self.pins.pin(&list, pin, None)
                    }
                }
            }
            // (The taskbar's: carried out where the panels are drawn.)
            PinsAction::Activate { .. } | PinsAction::Keyboard { .. } => return Acted::Nothing,
            PinsAction::Lock { locked, .. } => {
                let locked = locked.unwrap_or(!self.pins.is_locked(&list));
                self.pins.lock(&list, locked)
            }
            PinsAction::Edit {
                pin,
                label,
                icon,
                class,
                ..
            } => {
                if self.pins.position(&list, pin).is_none() {
                    return Acted::Refused(format!("\u{201c}{pin}\u{201d} is not pinned."));
                }
                self.pins.edit(
                    &list,
                    pin,
                    label.as_deref(),
                    icon.as_deref(),
                    class.as_deref(),
                )
            }
            PinsAction::Reset { .. } => self.pins.reset(&list),
            PinsAction::Open { pin, .. } => {
                return match self.start_of(&list, pin, apps) {
                    Some(start) => Acted::Start(start),
                    None => Acted::Refused(format!(
                        "\u{201c}{pin}\u{201d} is neither pinned nor installed."
                    )),
                };
            }
        };
        if !changed {
            return Acted::Nothing;
        }
        self.write();
        Acted::Changed
    }

    /// What a pin (or an installed program of that id) starts: a program
    /// is shown starting on its pin until its window comes.
    pub fn start_of(&mut self, list: &str, key: &str, apps: &[App]) -> Option<Start> {
        let start = self.start_of_pin(list, key, apps);
        if matches!(start, Some(Start::App(_) | Start::Command { .. })) {
            self.starting.insert(key.to_string(), Instant::now());
        }
        start
    }

    /// Programs that were started and whose windows came (or that took
    /// longer than they are shown starting for) are no longer starting.
    /// Whether any is no longer.
    pub fn settle(&mut self, tasks: &[Task]) -> bool {
        if self.starting.is_empty() {
            return false;
        }
        let before = self.starting.len();
        let pins: Vec<Pin> = self
            .pins
            .lists
            .values()
            .flatten()
            .filter_map(Entry::pin)
            .cloned()
            .collect();
        self.starting.retain(|key, since| {
            if since.elapsed() > STARTING_SHOWN {
                return false;
            }
            let pin = pins
                .iter()
                .find(|pin| pin.key().as_deref() == Some(key.as_str()));
            !tasks.iter().any(|task| match pin {
                Some(pin) => gevrek_system::pins::is_pins(pin, &task.facts, Some(&task.app)),
                None => task.app.eq_ignore_ascii_case(key),
            })
        });
        self.starting.len() != before
    }

    /// Whether a program is shown starting (and the panels are to be drawn
    /// again when that ends).
    pub fn anything_starting(&self) -> bool {
        !self.starting.is_empty()
    }

    fn start_of_pin(&self, list: &str, key: &str, apps: &[App]) -> Option<Start> {
        let by_id = |id: &str| apps.iter().find(|app| app.id.eq_ignore_ascii_case(id));
        let pin = self
            .pins
            .list(list)
            .iter()
            .filter_map(Entry::pin)
            .find(|pin| pin.key().as_deref() == Some(key))
            // (A pin of another list: the same program.)
            .or_else(|| {
                self.pins
                    .lists
                    .values()
                    .flatten()
                    .filter_map(Entry::pin)
                    .find(|pin| pin.key().as_deref() == Some(key))
            });
        match pin.map(|pin| &pin.what) {
            Some(What::App { id }) => by_id(id).cloned().map(Box::new).map(Start::App),
            Some(What::Command { exec, cwd }) => (!exec.is_empty()).then(|| Start::Command {
                exec: exec.clone(),
                cwd: cwd.clone(),
            }),
            Some(What::File { path } | What::Folder { path }) => Some(Start::Open(path.clone())),
            Some(What::Url { url }) => Some(Start::Open(url.clone())),
            Some(What::Separator) => None,
            None => by_id(key).cloned().map(Box::new).map(Start::App),
        }
    }

    /// The pin for a window's program: its installed program where one
    /// is found, else what it runs, with what it says of itself (so its
    /// windows are found again).
    fn pin_of_window(&self, wm: &Value, window: u64, apps: &[App]) -> Option<Pin> {
        let said = window_of(wm, window)?;
        let mut facts = Facts::of_window(said);
        if cfg!(windows) && facts.aumid.is_empty() {
            facts.aumid = gevrek_system::pins::aumid_of_window(window);
        }
        if let Some(app) = gevrek_system::pins::app_of_window(apps, &facts, &self.pins.mappings) {
            return Some(Pin::app(&app.id));
        }
        let exec = if !facts.aumid.is_empty() && cfg!(windows) {
            // (A packaged application the Start menu does not list: its
            // place in the folder of applications starts it.)
            vec![
                "explorer.exe".to_string(),
                format!("shell:AppsFolder\\{}", facts.aumid),
            ]
        } else if !facts.exe.is_empty() {
            vec![facts.exe.clone()]
        } else {
            return None;
        };
        let name = [&facts.app_id, &facts.class]
            .into_iter()
            .find(|said| !said.is_empty())
            .cloned()
            .or_else(|| {
                std::path::Path::new(&facts.exe)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            });
        let mut pin = Pin::of(What::Command { exec, cwd: None });
        pin.label = name;
        pin.icon = (cfg!(windows) && !facts.exe.is_empty()).then(|| facts.exe.clone());
        pin.windows = facts;
        Some(pin)
    }

    /// A button of a taskbar was put down on another's place (by their
    /// keys; `slots` are the taskbar's buttons as they stood, with their
    /// programs' keys). The pins of `list` take their new order, the
    /// windows' order (`windows`, kept while the shell runs) and the
    /// programs' (kept in the file) theirs. `mixed`: the taskbar has its
    /// programs among the pinned ones, and one may be put down anywhere;
    /// else a pinned program only among the pinned ones, and the others
    /// only among themselves. Whether anything moved.
    pub fn moved(
        &mut self,
        list: &str,
        mixed: bool,
        slots: &[(String, String)],
        moved: &str,
        onto: &str,
        windows: &mut Vec<u64>,
    ) -> bool {
        let pinned = |key: &str| key.starts_with("pin:");
        if moved == onto || (!mixed && pinned(moved) != pinned(onto)) {
            return false;
        }
        let mut shown: Vec<String> = Vec::new();
        for (key, _) in slots {
            if !shown.contains(key) {
                shown.push(key.clone());
            }
        }
        let (Some(from), Some(to)) = (
            shown.iter().position(|key| key == moved),
            shown.iter().position(|key| key == onto),
        ) else {
            return false;
        };
        let key = shown.remove(from);
        shown.insert(to, key);
        // The pins.
        let pins: Vec<String> = shown
            .iter()
            .filter_map(|key| key.strip_prefix("pin:"))
            .map(str::to_string)
            .collect();
        if !list.is_empty() && self.pins.arrange(list, &pins) {
            self.write();
        }
        // The windows, while the shell runs.
        let ids: Vec<u64> = shown
            .iter()
            .filter_map(|key| key.strip_prefix("window:")?.parse().ok())
            .collect();
        let mut order = ids.clone();
        order.extend(windows.iter().copied().filter(|id| !ids.contains(id)));
        *windows = order;
        // The programs, kept.
        let program_of = |key: &String| {
            slots
                .iter()
                .find(|(slot, _)| slot == key)
                .map(|(_, program)| program.clone())
        };
        let mut programs: Vec<String> = Vec::new();
        for key in &shown {
            if pinned(key) && !mixed {
                continue;
            }
            if let Some(program) = program_of(key) {
                if !programs.contains(&program) {
                    programs.push(program);
                }
            }
        }
        let rest: Vec<String> = self
            .order
            .iter()
            .filter(|known| !programs.contains(known))
            .cloned()
            .collect();
        programs.extend(rest);
        programs.truncate(ORDER_LONG);
        if programs != self.order {
            self.order = programs;
            write_order(&self.order_file, &self.order);
        }
        true
    }

    fn write(&mut self) {
        match self.store.write(&self.pins) {
            Ok(()) => self.stamp = self.store.stamp(),
            Err(error) => log::warn!(
                "pins: {} could not be written: {error}",
                self.store.file.display()
            ),
        }
        self.found.clear();
    }
}

/// A pin as a panel shows it: its name and picture, found from the
/// installed program it starts where it starts one.
fn shown_pin(pin: &Pin, apps: &[App]) -> Pinned {
    let key = pin.key().unwrap_or_default();
    let (name, icon, missing) = match &pin.what {
        What::App { id } => match apps.iter().find(|app| app.id.eq_ignore_ascii_case(id)) {
            Some(app) => (app.name.clone(), app.icon.clone(), false),
            None => (name_of_id(id), String::new(), !apps.is_empty()),
        },
        What::Command { exec, .. } => {
            let program = exec.first().cloned().unwrap_or_default();
            let name = std::path::Path::new(&program)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            // (On Linux its picture by its name, in the icon theme; on
            // Windows the shell draws its file's.)
            let icon = if cfg!(windows) { program } else { name.clone() };
            (name, icon, false)
        }
        What::File { path } | What::Folder { path } => {
            let name = std::path::Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let icon = if cfg!(windows) {
                path.clone()
            } else if matches!(pin.what, What::Folder { .. }) {
                "folder".to_string()
            } else {
                "text-x-generic".to_string()
            };
            (name, icon, false)
        }
        What::Url { url } => {
            let host = url
                .split_once("://")
                .map_or(url.as_str(), |(_, rest)| rest)
                .split('/')
                .next()
                .unwrap_or(url)
                .to_string();
            (host, "web-browser".to_string(), false)
        }
        What::Separator => (String::new(), String::new(), false),
    };
    Pinned {
        key,
        name: pin
            .label
            .clone()
            .filter(|label| !label.is_empty())
            .unwrap_or(name),
        icon: pin
            .icon
            .clone()
            .filter(|icon| !icon.is_empty())
            .unwrap_or(icon),
        pin: pin.clone(),
        missing,
        starting: false,
    }
}

/// A name for a program known only by its id: the last part of it
/// (`org.gnome.Nautilus`: `Nautilus`; a shortcut's place: its name).
fn name_of_id(id: &str) -> String {
    let last = id.rsplit(['/', '\\']).next().unwrap_or(id);
    let last = last.strip_suffix(".lnk").unwrap_or(last);
    let last = last.rsplit('.').next().unwrap_or(last);
    let last = last.split('!').next().unwrap_or(last);
    if last.is_empty() {
        id.to_string()
    } else {
        last.to_string()
    }
}

/// A window of the window manager's state, by its handle.
fn window_of(wm: &Value, window: u64) -> Option<&Value> {
    all_windows(wm).find(|said| said["window_id"].as_u64() == Some(window))
}

fn all_windows(wm: &Value) -> impl Iterator<Item = &Value> {
    wm["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|monitor| monitor["workspaces"].as_array().into_iter().flatten())
        .flat_map(|workspace| {
            workspace["detailed_windows"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .filter(|window| !window["is_border_window"].as_bool().unwrap_or(false))
}

/// The window with the keyboard: the focused one of the display that has
/// the keyboard, on the workspace it shows.
pub fn focused_window(wm: &Value) -> Option<(u64, Facts)> {
    let monitors = wm["monitors"].as_array()?;
    let monitor = monitors
        .iter()
        .find(|monitor| monitor["is_focused"].as_bool().unwrap_or(false))
        .or_else(|| monitors.first())?;
    let shown = monitor["workspace"]["id"].as_u64();
    let window = monitor["workspaces"]
        .as_array()?
        .iter()
        .filter(|workspace| shown.is_none() || workspace["id"].as_u64() == shown)
        .flat_map(|workspace| {
            workspace["detailed_windows"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .find(|window| {
            window["is_focused"].as_bool().unwrap_or(false)
                && !window["is_border_window"].as_bool().unwrap_or(false)
        })?;
    Some((window["window_id"].as_u64()?, Facts::of_window(window)))
}

/// The taskbars' order of programs, as it was written down.
fn read_order(file: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|kept| serde_json::from_value::<Vec<String>>(kept["order"].clone()).ok())
        .unwrap_or_default()
}

/// Write the order down, whole or not at all.
fn write_order(file: &std::path::Path, order: &[String]) {
    let written = (|| -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(&serde_json::json!({"version": 1, "order": order}))
            .map_err(std::io::Error::other)?;
        let beside = file.with_extension("json.new");
        std::fs::write(&beside, text)?;
        std::fs::rename(&beside, file)
    })();
    if let Err(error) = written {
        log::warn!("the taskbar's order could not be written down: {error}");
    }
}

/// The windows of a taskbar in the order the person put their buttons
/// in: by their programs' places in `programs` (the kept order), then by
/// their own in `windows` (while the shell runs); what neither names
/// after, as it came.
pub fn in_order(mut tasks: Vec<Task>, programs: &[String], windows: &[u64]) -> Vec<Task> {
    if programs.is_empty() && windows.is_empty() {
        return tasks;
    }
    let place = |task: &Task| {
        let key = crate::panel::task_key(task);
        (
            programs
                .iter()
                .position(|known| *known == key)
                .unwrap_or(usize::MAX),
            windows
                .iter()
                .position(|window| *window == task.id)
                .unwrap_or(usize::MAX),
        )
    };
    // (Stable: what is not named keeps its order among itself.)
    tasks.sort_by_key(place);
    tasks
}

/// Carry out what came of something asked of the pins, as far as it is
/// the same on every system: the person is told what cannot be (in the
/// log; `tell` shows it), and the panels drawn again where the pins
/// changed. What is to be started is given back.
pub fn after(acted: Acted, tell: impl FnOnce(String), redraw: impl FnOnce()) -> Option<Start> {
    match acted {
        Acted::Nothing => None,
        Acted::Changed => {
            redraw();
            None
        }
        Acted::Start(start) => Some(start),
        Acted::Refused(why) => {
            log::info!("pins: {why}");
            tell(why);
            None
        }
    }
}

/// The modifiers held (Ctrl, Alt, Shift, Super), as the window manager
/// tells them (`keys.held`).
pub type Held = (bool, bool, bool, bool);

/// The modifiers a `keys.held` event says are held.
pub fn held_of(fields: &[(String, String)]) -> Held {
    let held = |name: &str| {
        fields
            .iter()
            .any(|(field, value)| field == name && value == "true")
    };
    (held("ctrl"), held("alt"), held("shift"), held("super"))
}

/// The modifiers of the configuration's keys that go to the taskbar's
/// buttons by their numbers (`pins` `activate`, not another window): while
/// one of them is held, the numbers are shown. Nothing where no key does.
pub fn number_keys(bindings: &[gevrek_model::settings::BindingProfile]) -> Vec<Held> {
    use gevrek_model::command::DispatchCommand;
    let mut keys = Vec::new();
    for binding in bindings.iter().filter(|binding| binding.enabled) {
        if let DispatchCommand::Pins {
            action: PinsAction::Activate { another: false, .. },
        } = &binding.command
        {
            let held = (binding.ctrl, binding.alt, binding.shift, binding.win);
            if held != (false, false, false, false) && !keys.contains(&held) {
                keys.push(held);
            }
        }
    }
    keys
}

/// The taskbars' buttons by their numbers, as each panel drew them last,
/// for the command that goes to one: by the panel, with its list of pins
/// and whether its display has the keyboard.
#[derive(Debug, Default)]
pub struct Numbers {
    drawn: HashMap<String, Drawn>,
}

/// What a panel drew: its list of pins, whether its display has the
/// keyboard, and its buttons.
type Drawn = (String, bool, Vec<crate::panel::Numbered>);

impl Numbers {
    /// What a panel drew.
    pub fn drew(
        &mut self,
        panel: &str,
        list: &str,
        focused: bool,
        numbered: Vec<crate::panel::Numbered>,
    ) {
        self.drawn
            .insert(panel.to_string(), (list.to_string(), focused, numbered));
    }

    /// A panel that is gone.
    pub fn forget(&mut self, panel: &str) {
        self.drawn.remove(panel);
    }

    /// The buttons a command for `list` goes to: those of the panel on the
    /// display with the keyboard that shows that list, else of any that
    /// does; and that panel.
    pub fn of(&self, list: &str) -> Option<(&str, &[crate::panel::Numbered])> {
        let mut panels: Vec<(&String, &Drawn)> = self
            .drawn
            .iter()
            .filter(|(_, (shows, _, _))| shows == list)
            .collect();
        // (The display with the keyboard first; else in a steady order.)
        panels.sort_by(|one, other| other.1 .1.cmp(&one.1 .1).then(one.0.cmp(other.0)));
        panels
            .first()
            .map(|(panel, (_, _, numbered))| (panel.as_str(), numbered.as_slice()))
    }

    /// The panel the keyboard goes to for a taskbar of `list`.
    pub fn keyboard_panel(&self, list: &str) -> Option<String> {
        self.of(list).map(|(panel, _)| panel.to_string())
    }
}

/// What a panel accepts of what other programs drag over it before it
/// has looked: to be pinned, which takes nothing away (a link where the
/// system has links, else a copy).
pub const PANEL_DROPS: gevrek_shellkit::dnd::DropAnswer = gevrek_shellkit::dnd::DropAnswer {
    accept: gevrek_shellkit::dnd::DragActions {
        copy: true,
        moving: false,
        link: true,
    },
    prefer: Some(gevrek_shellkit::dnd::DragAction::Link),
};

/// What a panel's surface was told of drags over it, from frame to frame.
#[derive(Debug, Default)]
pub struct Drops {
    /// Where what is dragged is over the panel.
    pub over: Option<egui::Pos2>,
}

impl Drops {
    /// Take in what the system said; what was dropped, as words (paths,
    /// addresses, lines of text), and where. While it is there, `over`
    /// says where it is (at the drop as well, for the frame that decides
    /// where it goes).
    pub fn take(
        &mut self,
        events: Vec<gevrek_shellkit::dnd::DragEvent>,
    ) -> Option<(egui::Pos2, Vec<String>)> {
        use gevrek_shellkit::dnd::DragEvent;
        let mut dropped = None;
        for event in events {
            match event {
                DragEvent::Entered { at, .. } | DragEvent::Moved { at } => self.over = Some(at),
                DragEvent::Left | DragEvent::Ended { .. } => self.over = None,
                DragEvent::Dropped { at, payload, .. } => {
                    self.over = Some(at);
                    dropped = Some((at, said_of(&payload)));
                }
            }
        }
        dropped
    }

    /// The answer to the system for the drag that is over the panel: what
    /// the panel's drawing found (a place among its pins, or none).
    pub fn answer(&self, place: bool) -> gevrek_shellkit::dnd::DropAnswer {
        if place {
            PANEL_DROPS
        } else {
            gevrek_shellkit::dnd::DropAnswer::REFUSE
        }
    }
}

/// What a drop carries, as words to pin: its files' paths, its addresses,
/// and the lines of its text.
pub fn said_of(payload: &gevrek_shellkit::dnd::DragPayload) -> Vec<String> {
    let mut said: Vec<String> = payload.paths.clone();
    said.extend(payload.uris.iter().cloned());
    if said.is_empty() {
        if let Some(text) = &payload.text {
            said.extend(
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(str::to_string),
            );
        }
    }
    said
}

/// What was asked of the pins, as `shell.command` carries it (its field
/// `json`). None where it is not understood (said in the log).
pub fn asked_of(fields: &[(String, String)]) -> Option<PinsAction> {
    let json = fields
        .iter()
        .find(|(name, _)| name == "json")
        .map(|(_, value)| value.as_str())?;
    serde_json::from_str(json)
        .inspect_err(|error| log::warn!("pins: {json} is not understood: {error}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(id: &str, name: &str, command: &str) -> App {
        App {
            id: id.to_string(),
            name: name.to_string(),
            generic_name: String::new(),
            comment: String::new(),
            keywords: Vec::new(),
            icon: format!("icon-{id}"),
            command: vec![command.to_string()],
            terminal: false,
            dbus_activatable: false,
            wm_class: String::new(),
            directory: None,
            entry: PathBuf::new(),
            actions: Vec::new(),
        }
    }

    fn folder(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("gevrek-shell-pins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn state() -> Value {
        json!({"monitors": [{"is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "detailed_windows": [
                {"window_id": 7, "title": "Mail", "app_id": "org.mail", "exe": "/usr/bin/mail"},
                {"window_id": 8, "title": "top", "class": "htop", "exe": "/usr/bin/htop", "is_focused": true},
            ]},
        ]}]})
    }

    fn keys(board: &Board) -> Vec<String> {
        board
            .pins()
            .list("main")
            .iter()
            .map(|entry| entry.key().unwrap_or_default())
            .collect()
    }

    /// What another program drops on a panel is pinned where the place
    /// opened; nothing on a locked list. The lock is asked for and kept.
    #[test]
    fn what_is_dropped_is_pinned_where_the_place_opened() {
        let root = folder("dropped");
        let apps = [
            app("org.mail", "Mail", "mail"),
            app("org.web", "Web", "web"),
        ];
        let mut board = Board::under(&root);
        let pin = |app: &str| PinsAction::Pin {
            app: app.to_string(),
            list: None,
            at: None,
        };
        board.act(&pin("org.mail"), None, &apps);
        board.act(&pin("org.web"), None, &apps);
        let said = [
            "https://example.org".to_string(),
            "no such thing".to_string(),
        ];
        assert!(board.dropped("main", Some("org.web"), &said, &apps));
        assert_eq!(keys(&board), ["org.mail", "https://example.org", "org.web"]);
        // (An address given to the command is pinned as well.)
        assert_eq!(
            board.act(&pin("https://other.example"), None, &apps),
            Acted::Changed
        );
        assert!(matches!(
            board.act(&pin("nothing at all"), None, &apps),
            Acted::Refused(_)
        ));
        let lock = |locked| PinsAction::Lock { locked, list: None };
        assert_eq!(board.act(&lock(None), None, &apps), Acted::Changed);
        assert!(board.locked("main"));
        assert!(Board::under(&root).locked("main"));
        assert!(!board.dropped("main", None, &["https://third.example".to_string()], &apps));
        assert_eq!(board.act(&lock(Some(true)), None, &apps), Acted::Nothing);
        assert_eq!(board.act(&lock(None), None, &apps), Acted::Changed);
        assert!(!board.locked("main"));
        assert!(!board.locked(""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_dragged_over_a_panel_is_followed_and_read_when_it_is_dropped() {
        use gevrek_shellkit::dnd::{DragAction, DragEvent, DragPayload, Offered};
        let mut drops = Drops::default();
        let at = egui::pos2(40.0, 10.0);
        assert_eq!(
            drops.take(vec![DragEvent::Entered {
                at,
                offered: Offered::default()
            }]),
            None
        );
        assert_eq!(drops.over, Some(at));
        assert_eq!(drops.answer(true), PANEL_DROPS);
        assert_eq!(
            drops.answer(false),
            gevrek_shellkit::dnd::DropAnswer::REFUSE
        );
        drops.take(vec![DragEvent::Left]);
        assert_eq!(drops.over, None);
        let payload = DragPayload {
            paths: vec!["/home/a/notes".to_string()],
            uris: vec!["https://example.org".to_string()],
            ..Default::default()
        };
        let dropped = drops.take(vec![DragEvent::Dropped {
            at,
            payload,
            action: DragAction::Link,
        }]);
        assert_eq!(
            dropped,
            Some((
                at,
                vec![
                    "/home/a/notes".to_string(),
                    "https://example.org".to_string()
                ]
            ))
        );
        // Text: its lines, but not the comments of a list of addresses.
        let text = DragPayload {
            text: Some("# a list\nhttps://a.example\n\n https://b.example ".to_string()),
            ..Default::default()
        };
        assert_eq!(said_of(&text), ["https://a.example", "https://b.example"]);
    }

    #[test]
    fn what_is_asked_of_the_pins_is_done_and_written_down() {
        let root = folder("act");
        let apps = [
            app("org.mail", "Mail", "mail"),
            app("org.web", "Web", "web"),
        ];
        let mut board = Board::under(&root);
        let pin = |app: &str| PinsAction::Pin {
            app: app.to_string(),
            list: None,
            at: None,
        };
        assert_eq!(board.act(&pin("ORG.WEB"), None, &apps), Acted::Changed);
        assert_eq!(board.act(&pin("org.web"), None, &apps), Acted::Nothing);
        assert!(matches!(
            board.act(&pin("nothing"), None, &apps),
            Acted::Refused(_)
        ));
        // A window of an installed program pins the program.
        let window = |window: u64| PinsAction::PinWindow {
            window,
            list: None,
            at: Some(0),
        };
        assert_eq!(board.act(&window(7), Some(&state()), &apps), Acted::Changed);
        // One that is not: what it runs, with what it says of itself.
        assert_eq!(board.act(&window(8), Some(&state()), &apps), Acted::Changed);
        assert_eq!(keys(&board), ["/usr/bin/htop", "org.mail", "org.web"]);
        let htop = board.pins().list("main")[0].pin().unwrap().clone();
        assert_eq!(htop.label.as_deref(), Some("htop"));
        assert_eq!(htop.windows.class, "htop");
        assert!(matches!(
            board.act(&window(99), Some(&state()), &apps),
            Acted::Refused(_)
        ));
        // The focused window's program, pinned: taken off.
        let toggle = PinsAction::ToggleFocused { list: None };
        assert_eq!(board.act(&toggle, Some(&state()), &apps), Acted::Changed);
        assert_eq!(keys(&board), ["org.mail", "org.web"]);
        assert_eq!(board.act(&toggle, Some(&state()), &apps), Acted::Changed);
        assert_eq!(keys(&board), ["org.mail", "org.web", "/usr/bin/htop"]);
        let moved = PinsAction::Move {
            pin: "org.web".to_string(),
            to: 0,
            list: None,
        };
        assert_eq!(board.act(&moved, None, &apps), Acted::Changed);
        let unpin = PinsAction::Unpin {
            pin: "org.mail".to_string(),
            list: None,
        };
        assert_eq!(board.act(&unpin, None, &apps), Acted::Changed);
        assert!(matches!(board.act(&unpin, None, &apps), Acted::Refused(_)));
        // Written down: another board reads the same.
        assert_eq!(keys(&Board::under(&root)), ["org.web", "/usr/bin/htop"]);
        // Opened: a pin, or an installed program that is not one.
        let open = |pin: &str| PinsAction::Open {
            pin: pin.to_string(),
            list: None,
        };
        assert_eq!(
            board.act(&open("org.web"), None, &apps),
            Acted::Start(Start::App(Box::new(apps[1].clone())))
        );
        assert_eq!(
            board.act(&open("org.mail"), None, &apps),
            Acted::Start(Start::App(Box::new(apps[0].clone())))
        );
        assert_eq!(
            board.act(&open("/usr/bin/htop"), None, &apps),
            Acted::Start(Start::Command {
                exec: vec!["/usr/bin/htop".to_string()],
                cwd: None
            })
        );
        assert!(matches!(
            board.act(&open("x"), None, &apps),
            Acted::Refused(_)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pins_are_shown_by_their_programs_and_one_not_installed_is_missing() {
        let root = folder("shown");
        std::fs::create_dir_all(root.join("panel")).unwrap();
        std::fs::write(
            root.join("panel").join("pins.json"),
            json!({"lists": {"main": [
                {"kind": "app", "id": "org.mail"},
                {"kind": "app", "id": "org.gnome.Gone"},
                {"kind": "separator"},
                {"kind": "url", "url": "https://example.org/x"},
                {"kind": "folder", "path": "/home/ada/Projects", "label": "Work"},
            ]}})
            .to_string(),
        )
        .unwrap();
        let board = Board::under(&root);
        let apps = [app("org.mail", "Mail", "mail")];
        let shown = board.shown("main", &apps);
        let said: Vec<(&str, &str, bool, bool)> = shown
            .iter()
            .map(|pin| {
                (
                    pin.key.as_str(),
                    pin.name.as_str(),
                    pin.missing,
                    pin.is_line(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("org.mail", "Mail", false, false),
                ("org.gnome.Gone", "Gone", true, false),
                ("", "", false, true),
                ("https://example.org/x", "example.org", false, false),
                ("/home/ada/Projects", "Work", false, false),
            ]
        );
        assert_eq!(shown[0].icon, "icon-org.mail");
        // While the installed programs are not known, none is missing.
        assert!(!board.shown("main", &[])[1].missing);
        assert!(board.shown("", &apps).is_empty());
        assert!(board.shown("other", &apps).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_button_put_down_elsewhere_moves_its_pin_or_its_program() {
        let root = folder("moved");
        let mut board = Board::under(&root);
        let apps: [App; 0] = [];
        for id in ["a", "b"] {
            board.act(
                &PinsAction::Pin {
                    app: id.to_string(),
                    list: None,
                    at: None,
                },
                None,
                &apps,
            );
        }
        let slots: Vec<(String, String)> = [
            ("pin:a", "pin:a"),
            ("pin:b", "pin:b"),
            ("window:7", "app:mail"),
            ("exe:/usr/bin/web", "exe:/usr/bin/web"),
        ]
        .map(|(key, program)| (key.to_string(), program.to_string()))
        .to_vec();
        let mut windows = vec![3];
        // A pinned program among the pinned ones.
        assert!(board.moved("main", false, &slots, "pin:b", "pin:a", &mut windows));
        assert_eq!(keys(&board), ["b", "a"]);
        // Not among the others, where they stand apart.
        assert!(!board.moved("main", false, &slots, "pin:b", "window:7", &mut windows));
        // The others among themselves: kept by their programs.
        assert!(board.moved(
            "main",
            false,
            &slots,
            "exe:/usr/bin/web",
            "window:7",
            &mut windows
        ));
        assert_eq!(board.order(), ["exe:/usr/bin/web", "app:mail"]);
        assert_eq!(windows, [7, 3]);
        // Where they stand among the pinned ones, anywhere.
        assert!(board.moved("main", true, &slots, "window:7", "pin:a", &mut windows));
        assert_eq!(
            board.order(),
            ["app:mail", "pin:a", "pin:b", "exe:/usr/bin/web"]
        );
        // Kept: another board reads it.
        assert_eq!(Board::under(&root).order(), board.order());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_shell_command_carries_what_is_asked_of_the_pins() {
        let command = gevrek_model::command::DispatchCommand::Pins {
            action: PinsAction::Unpin {
                pin: "org.web".to_string(),
                list: Some("side".to_string()),
            },
        };
        let fields = command.shell_fields().expect("told to the shell");
        assert_eq!(fields[0], ("action".to_string(), "pins".to_string()));
        let asked = asked_of(&fields).expect("understood");
        assert_eq!(asked.list(), "side");
        assert!(matches!(asked, PinsAction::Unpin { ref pin, .. } if pin == "org.web"));
        assert_eq!(asked_of(&[("json".to_string(), "{".to_string())]), None);
        // As a command is written.
        let written: gevrek_model::command::DispatchCommand = serde_json::from_value(
            json!({"command": "pins", "action": {"kind": "pin", "app": "org.web"}}),
        )
        .expect("a command");
        assert!(matches!(
            written,
            gevrek_model::command::DispatchCommand::Pins {
                action: PinsAction::Pin { ref app, list: None, at: None }
            } if app == "org.web"
        ));
    }

    /// A program started from its pin is shown starting until a window
    /// of it comes; one that is not a program (a folder) never is.
    #[test]
    fn a_program_started_from_its_pin_is_starting_until_its_window_comes() {
        let root = folder("starting");
        let mut board = Board::under(&root);
        let apps = [app("org.mail", "Mail", "mail")];
        board.act(
            &PinsAction::Pin {
                app: "org.mail".into(),
                list: None,
                at: None,
            },
            None,
            &apps,
        );
        let starting = |board: &Board| {
            board
                .shown("main", &apps)
                .iter()
                .map(|pin| pin.starting)
                .collect::<Vec<_>>()
        };
        assert_eq!(starting(&board), [false]);
        assert!(matches!(
            board.start_of("main", "org.mail", &apps),
            Some(Start::App(_))
        ));
        assert_eq!(starting(&board), [true]);
        assert!(board.anything_starting());
        // Another program's window: still starting.
        let window = |app: &str| Task {
            id: 9,
            title: String::new(),
            class: String::new(),
            icon: String::new(),
            focused: false,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Facts::default(),
            app: app.to_string(),
        };
        assert!(!board.settle(&[window("org.other")]));
        assert_eq!(starting(&board), [true]);
        assert!(board.settle(&[window("org.mail")]));
        assert_eq!(starting(&board), [false]);
        assert!(!board.anything_starting());
        // What opens a file is not waited for.
        assert!(matches!(
            board.start_of("main", "/tmp/a folder", &apps),
            None | Some(Start::Open(_))
        ));
        assert!(!board.anything_starting());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The numbers are shown while the modifiers of a key that goes to a
    /// button by its number are held; the buttons of the panel on the
    /// display with the keyboard are the ones gone to.
    #[test]
    fn the_numbers_follow_the_keys_bound_to_them_and_the_display_in_use() {
        use gevrek_model::command::DispatchCommand;
        use gevrek_model::settings::BindingProfile;
        let bound = |index: usize, another: bool, ctrl: bool, enabled: bool| BindingProfile {
            key: index.to_string(),
            ctrl,
            win: true,
            enabled,
            command: DispatchCommand::Pins {
                action: PinsAction::Activate {
                    index,
                    another,
                    list: None,
                },
            },
            ..BindingProfile::default()
        };
        let bindings = [
            bound(1, false, false, true),
            bound(2, false, false, true),
            bound(1, true, true, true),
            bound(3, false, true, false),
        ];
        assert_eq!(number_keys(&bindings), [(false, false, false, true)]);
        assert_eq!(
            held_of(&[
                ("super".into(), "true".into()),
                ("ctrl".into(), "false".into())
            ]),
            (false, false, false, true)
        );
        let button = |window: u64| crate::panel::Numbered {
            windows: vec![window],
            ..Default::default()
        };
        let mut numbers = Numbers::default();
        assert!(numbers.of("main").is_none());
        numbers.drew("left", "main", false, vec![button(1)]);
        numbers.drew("right", "main", true, vec![button(2)]);
        numbers.drew("other", "work", true, vec![button(3)]);
        assert_eq!(numbers.of("main").map(|(panel, _)| panel), Some("right"));
        numbers.forget("right");
        assert_eq!(numbers.keyboard_panel("main").as_deref(), Some("left"));
        assert!(numbers.of("none").is_none());
    }

    #[test]
    fn windows_stand_by_their_programs_kept_order_then_their_own() {
        let task = |id: u64, app: &str| Task {
            id,
            title: String::new(),
            class: String::new(),
            icon: String::new(),
            focused: false,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Facts::default(),
            app: app.to_string(),
        };
        let tasks = vec![task(1, "a"), task(2, "b"), task(3, "a"), task(4, "")];
        let ids = |tasks: Vec<Task>| tasks.iter().map(|task| task.id).collect::<Vec<_>>();
        assert_eq!(ids(in_order(tasks.clone(), &[], &[])), [1, 2, 3, 4]);
        assert_eq!(
            ids(in_order(tasks.clone(), &["app:b".to_string()], &[])),
            [2, 1, 3, 4]
        );
        assert_eq!(
            ids(in_order(
                tasks,
                &["app:b".to_string(), "app:a".to_string()],
                &[3]
            )),
            [2, 3, 1, 4]
        );
    }
}
