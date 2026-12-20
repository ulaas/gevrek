//! The programs pinned to the panels: which, in what order, and which
//! windows belong to each.
//!
//! # Where they are kept
//!
//! In `panel/pins.json` of the state folder, a file the shell writes
//! whole or not at all, and a person can edit:
//!
//! ```json
//! {
//!   "version": 1,
//!   "lists": {
//!     "main": [
//!       {"kind": "app", "id": "org.mozilla.firefox"},
//!       {"kind": "separator"},
//!       {"kind": "command", "exec": ["htop"], "label": "htop",
//!        "windows": {"class": "htop"}},
//!       {"kind": "folder", "path": "/home/ada/Projects"}
//!     ]
//!   },
//!   "mappings": [
//!     {"window": {"app_id": "md.obsidian"}, "app": "md.obsidian.Obsidian"}
//!   ]
//! }
//! ```
//!
//! Each panel shows one list (its `pins`, `main` unless it says another);
//! panels that name the same list share it. A line of a kind this version
//! does not know is kept as it was. The zones' launchers read the `main`
//! list's programs (before this file they kept a list of their own,
//! `zones/pinned-launchers.json`, which is read once into `main` where
//! this file is not there yet).
//!
//! # Which windows are a pin's
//!
//! A window says some of: what it calls itself (`app_id`: Wayland's
//! application id, X11's class name; on Windows its program's name), its
//! class, its program's file, and on Windows its application user model
//! id ([`Facts`]). An installed program is found for a window in layers
//! ([`app_of_window`]): what the person said in `mappings`; the packaged
//! application of that id (Windows); the desktop entry of that name, or
//! whose `StartupWMClass` it is, or whose name ends in it (Linux); the
//! program the entry or the shortcut starts. A pin of an installed
//! program has the windows of that program; any pin also has the windows
//! that say what its `windows` says (written down when a window that was
//! no installed program's was pinned).

use crate::apps::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The version of the file this writes.
pub const VERSION: u32 = 1;

/// The list a panel shows unless it names another.
pub const MAIN: &str = gevrek_model::command::MAIN_PINS;

fn version() -> u32 {
    VERSION
}

/// Everything that is pinned: the lists by their names, and what the
/// person said belongs to which program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pins {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub lists: BTreeMap<String, Vec<Entry>>,
    /// Windows that are an installed program's, though they do not say
    /// so in a way that finds it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mappings: Vec<Mapping>,
    /// The lists that are locked: their pins are not dragged to other
    /// places, off the panel or onto it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub locked: std::collections::BTreeSet<String>,
    /// Keys this version does not know: written back as they were.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl Default for Pins {
    fn default() -> Self {
        Self {
            version: VERSION,
            lists: BTreeMap::new(),
            mappings: Vec::new(),
            locked: Default::default(),
            extra: serde_json::Map::new(),
        }
    }
}

/// A line of a list: a pin, or something of a kind this version does
/// not know (kept, shown as nothing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Entry {
    Pin(Pin),
    Unknown(Value),
}

impl Entry {
    pub fn pin(&self) -> Option<&Pin> {
        match self {
            Entry::Pin(pin) => Some(pin),
            Entry::Unknown(_) => None,
        }
    }

    /// What it is known by (see [`Pin::key`]).
    pub fn key(&self) -> Option<String> {
        self.pin().and_then(Pin::key)
    }
}

/// One pinned thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    #[serde(flatten)]
    pub what: What,
    /// What it is called on the panel (nothing: the program's name, or
    /// the file's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its picture: an icon's name or a file (nothing: the program's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// What its windows say of themselves, where that is not found from
    /// an installed program (see [`Facts::fit`]).
    #[serde(default, skip_serializing_if = "Facts::is_empty")]
    pub windows: Facts,
}

impl Pin {
    /// A pin of an installed program.
    pub fn app(id: &str) -> Self {
        Self::of(What::App { id: id.to_string() })
    }

    pub fn of(what: What) -> Self {
        Self {
            what,
            label: None,
            icon: None,
            windows: Facts::default(),
        }
    }

    /// What it is known by in its list (a command names it so): an
    /// installed program's id, the command, the file or the address.
    /// None for a line between pins.
    pub fn key(&self) -> Option<String> {
        match &self.what {
            What::App { id } => Some(id.clone()),
            What::Command { exec, .. } => {
                Some(gevrek_model::command::join_command_line(exec)).filter(|key| !key.is_empty())
            }
            What::File { path } | What::Folder { path } => Some(path.clone()),
            What::Url { url } => Some(url.clone()),
            What::Separator => None,
        }
    }
}

/// What a pin starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    /// An installed program, by the id the launcher knows it by.
    App { id: String },
    /// A program and its arguments, as they are (no shell reads them).
    Command {
        exec: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
    },
    /// A file, opened with the program that opens its kind.
    File { path: String },
    /// A folder, opened in the file manager.
    Folder { path: String },
    /// An address, opened in the browser.
    Url { url: String },
    /// A thin line between pins.
    Separator,
}

/// What a window says of the program it belongs to. Each is empty where
/// it says nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Facts {
    /// Wayland's application id, X11's class name; on Windows the name
    /// of its program's file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_id: String,
    /// X11's class, Win32's window class.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub class: String,
    /// Its program's file, with its folders.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub exe: String,
    /// Windows' application user model id: what the taskbar of Windows
    /// knows a program by.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aumid: String,
}

impl Facts {
    pub fn is_empty(&self) -> bool {
        self.app_id.is_empty()
            && self.class.is_empty()
            && self.exe.is_empty()
            && self.aumid.is_empty()
    }

    /// What a window of the window manager's state (its JSON) says.
    pub fn of_window(window: &Value) -> Self {
        let said = |key: &str| window[key].as_str().unwrap_or_default().trim().to_string();
        Self {
            app_id: said("app_id"),
            class: said("class"),
            exe: said("exe"),
            aumid: said("aumid"),
        }
    }

    /// Whether a window that says `window` is one of what these facts
    /// (written down for a pin, or said in a mapping) describe. The
    /// strongest fact both say decides: the application user model id,
    /// then the application id, then the program's file, then the class.
    /// (So the windows of two web applications Chrome runs are not one
    /// program for having the same file, nor are two programs Python
    /// runs.) Nothing fits facts that say nothing.
    pub fn fit(&self, window: &Facts) -> bool {
        let both = |mine: &str, theirs: &str| !mine.is_empty() && !theirs.is_empty();
        if both(&self.aumid, &window.aumid) {
            return self.aumid.eq_ignore_ascii_case(&window.aumid);
        }
        if both(&self.app_id, &window.app_id) {
            return self.app_id.eq_ignore_ascii_case(&window.app_id);
        }
        if both(&self.exe, &window.exe) {
            return same_file(&self.exe, &window.exe);
        }
        if both(&self.class, &window.class) {
            return self.class.eq_ignore_ascii_case(&window.class);
        }
        false
    }
}

/// A window the person said belongs to an installed program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    pub window: Facts,
    /// The installed program's id.
    pub app: String,
}

/// Whether two paths name one file, as either system writes them (upper
/// and lower case are the same on Windows).
pub fn same_file(one: &str, other: &str) -> bool {
    let plain = |path: &str| {
        let path = path.trim().replace('\\', "/");
        if cfg!(windows) || path.contains(':') {
            path.to_lowercase()
        } else {
            path
        }
    };
    plain(one) == plain(other)
}

/// The name of a program's file without its folders and its ending.
fn stem_of(file: &str) -> &str {
    let name = file.rsplit(['\\', '/']).next().unwrap_or(file);
    name.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(name, |(stem, _)| stem)
}

/// Programs that run other programs: a window of theirs is not theirs
/// by its file alone.
const RUNNERS: [&str; 14] = [
    "python", "python3", "java", "javaw", "node", "electron", "sh", "bash", "env", "flatpak",
    "wine", "wine64", "mono", "dotnet",
];

/// The installed program a window belongs to, where one is found. See
/// the layers in this module's words.
pub fn app_of_window<'a>(apps: &'a [App], window: &Facts, mappings: &[Mapping]) -> Option<&'a App> {
    let by_id = |id: &str| apps.iter().find(|app| app.id.eq_ignore_ascii_case(id));
    // What the person said.
    if let Some(app) = mappings
        .iter()
        .filter(|mapping| mapping.window.fit(window))
        .find_map(|mapping| by_id(&mapping.app))
    {
        return Some(app);
    }
    // A packaged application, by the id Windows knows it by.
    if !window.aumid.is_empty() {
        if let Some(app) = by_id(&window.aumid) {
            return Some(app);
        }
    }
    let same = |one: &str, other: &str| !one.is_empty() && one.eq_ignore_ascii_case(other);
    for said in [&window.app_id, &window.class] {
        if said.is_empty() {
            continue;
        }
        // An entry of that name; one whose windows are said to be
        // called so; one whose name ends in it (`org.gnome.Nautilus`
        // for `nautilus`).
        let found = by_id(said)
            .or_else(|| apps.iter().find(|app| same(&app.wm_class, said)))
            .or_else(|| {
                apps.iter().find(|app| {
                    app.id
                        .rsplit('.')
                        .next()
                        .is_some_and(|last| same(last, said))
                })
            });
        if found.is_some() {
            return found;
        }
    }
    // The program an entry or a shortcut starts: by its whole path,
    // then by its name (not where the window's program runs others).
    if !window.exe.is_empty() {
        fn starts(app: &App) -> &str {
            app.command.first().map(String::as_str).unwrap_or_default()
        }
        if let Some(app) = apps
            .iter()
            .find(|app| starts(app).contains(['/', '\\']) && same_file(starts(app), &window.exe))
        {
            return Some(app);
        }
        let stem = stem_of(&window.exe);
        let runner = RUNNERS
            .iter()
            .any(|runner| runner.eq_ignore_ascii_case(stem));
        if !stem.is_empty() && !runner {
            if let Some(app) = apps.iter().find(|app| same(stem_of(starts(app)), stem)) {
                return Some(app);
            }
        }
    }
    None
}

/// Whether a window is one of a pin's: of the installed program it
/// starts (`app`: the one the window was found to belong to), or saying
/// what the pin's `windows` says.
pub fn is_pins(pin: &Pin, window: &Facts, app: Option<&str>) -> bool {
    if let (What::App { id }, Some(app)) = (&pin.what, app) {
        if id.eq_ignore_ascii_case(app) {
            return true;
        }
    }
    pin.windows.fit(window)
}

/// What a thing dropped on a panel (or named to `gevrek pins add`) is
/// pinned as: an address (`https://…`), or a file of this machine (by
/// its path or its `file://` address; see [`pin_of_path`]). None for
/// what is neither, or a file that is not there.
pub fn pin_of_dropped(said: &str, apps: &[App]) -> Option<Pin> {
    let said = said.trim();
    if said.is_empty() || said.contains(['\n', '\r']) {
        return None;
    }
    if let Some(path) = path_of_file_url(said) {
        return std::path::Path::new(&path)
            .exists()
            .then(|| pin_of_path(&path, apps));
    }
    if let Some((scheme, rest)) = said.split_once("://") {
        let plain = !scheme.is_empty()
            && scheme
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter));
        if plain && !rest.is_empty() && !said.contains(char::is_whitespace) {
            return Some(Pin::of(What::Url {
                url: said.to_string(),
            }));
        }
        return None;
    }
    std::path::Path::new(said)
        .exists()
        .then(|| pin_of_path(said, apps))
}

/// The path of a `file://` address of this machine (its letters that are
/// written `%xx` read back).
pub(crate) fn path_of_file_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    // (`file:///home/…`, `file://localhost/home/…`; on Windows
    // `file:///C:/…`.)
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::new();
    let mut letters = rest.bytes();
    while let Some(byte) = letters.next() {
        if byte == b'%' {
            let high = letters.next()?;
            let low = letters.next()?;
            let hex = |digit: u8| (digit as char).to_digit(16);
            bytes.push((hex(high)? * 16 + hex(low)?) as u8);
        } else {
            bytes.push(byte);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    let drive = path.as_bytes();
    if drive.len() > 2 && drive[2] == b':' && drive[1].is_ascii_alphabetic() {
        return Some(path[1..].replace('/', "\\"));
    }
    Some(path)
}

/// What a file of this machine is pinned as: a folder as a folder; an
/// installed program's own file (its desktop entry, its shortcut in the
/// Start menu, its program) as that program; another shortcut (Windows)
/// as what it starts; a program as a command; anything else as a file,
/// which opens with what opens it.
pub fn pin_of_path(path: &str, apps: &[App]) -> Pin {
    let file = std::path::Path::new(path);
    if file.is_dir() {
        return Pin::of(What::Folder {
            path: path.to_string(),
        });
    }
    let ending = file
        .extension()
        .map(|ending| ending.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let stem = file
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let installed = |id: &str| apps.iter().find(|app| app.id.eq_ignore_ascii_case(id));
    match ending.as_str() {
        "desktop" => {
            if let Some(app) = installed(&stem) {
                return Pin::app(&app.id);
            }
        }
        "lnk" => {
            // (Windows draws a Start menu shortcut's program from the
            // shortcut: it is the program's picture.)
            if let Some(app) = apps.iter().find(|app| same_file(&app.icon, path)) {
                return Pin::app(&app.id);
            }
            if let Some(pin) = pin_of_shortcut(path, &stem) {
                return pin;
            }
        }
        _ => {}
    }
    if is_program(file, &ending) {
        if let Some(app) = apps.iter().find(|app| {
            app.command
                .first()
                .is_some_and(|program| same_file(program, path))
        }) {
            return Pin::app(&app.id);
        }
        let mut pin = Pin::of(What::Command {
            exec: vec![path.to_string()],
            cwd: None,
        });
        pin.label = Some(stem);
        pin.windows.exe = path.to_string();
        return pin;
    }
    Pin::of(What::File {
        path: path.to_string(),
    })
}

/// Whether a file is a program to run: on Windows by its ending, on
/// Linux by being allowed to run (and no script a person edits).
fn is_program(file: &std::path::Path, ending: &str) -> bool {
    if cfg!(windows) {
        return matches!(ending, "exe" | "com");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let runs = std::fs::metadata(file)
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false);
        runs && !matches!(ending, "sh" | "py" | "pl" | "rb" | "txt" | "md")
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        false
    }
}

/// A shortcut that is no installed program's: what it starts, by its
/// file (whose windows are its program's), with its name and picture.
#[cfg(windows)]
fn pin_of_shortcut(path: &str, stem: &str) -> Option<Pin> {
    let shortcut = crate::start_menu::read_one_shortcut(std::path::Path::new(path))?;
    if shortcut.target.is_empty() {
        return None;
    }
    let mut exec = vec![shortcut.target.clone()];
    exec.extend(crate::start_menu::split_arguments(&shortcut.arguments));
    let mut pin = Pin::of(What::Command {
        exec,
        cwd: (!shortcut.directory.is_empty()).then(|| shortcut.directory.clone()),
    });
    pin.label = Some(if shortcut.name.is_empty() {
        stem.to_string()
    } else {
        shortcut.name.clone()
    });
    pin.icon = Some(path.to_string());
    pin.windows.exe = shortcut.target;
    Some(pin)
}

#[cfg(not(windows))]
fn pin_of_shortcut(_path: &str, _stem: &str) -> Option<Pin> {
    None
}

impl Pins {
    /// Whether a list is locked.
    pub fn is_locked(&self, list: &str) -> bool {
        self.locked.contains(self.shown_as(list))
    }

    /// The list that is shown for a list's name: itself, or for a
    /// display's own list that was never changed, its panel's list.
    fn shown_as<'a>(&self, list: &'a str) -> &'a str {
        match gevrek_model::command::pins_base(list) {
            Some(base) if !self.lists.contains_key(list) => base,
            _ => list,
        }
    }

    /// Whether a display's own list was changed, and is no longer its
    /// panel's list.
    pub fn is_own(&self, list: &str) -> bool {
        gevrek_model::command::pins_base(list).is_some() && self.lists.contains_key(list)
    }

    /// Before a display's own list is first changed: a copy of its
    /// panel's list, locked as that is.
    fn own(&mut self, list: &str) {
        let Some(base) = gevrek_model::command::pins_base(list) else {
            return;
        };
        if self.lists.contains_key(list) {
            return;
        }
        let copy = self.lists.get(base).cloned().unwrap_or_default();
        self.lists.insert(list.to_string(), copy);
        if self.locked.contains(base) {
            self.locked.insert(list.to_string());
        }
    }

    /// A display's own list forgotten: its panel's is shown there again.
    /// Whether there was one.
    pub fn reset(&mut self, list: &str) -> bool {
        if gevrek_model::command::pins_base(list).is_none() {
            return false;
        }
        self.locked.remove(list);
        self.lists.remove(list).is_some()
    }

    /// Say what a pin is called, its picture and its windows' class (each
    /// that is said: empty takes it away). Whether it is another now.
    pub fn edit(
        &mut self,
        list: &str,
        key: &str,
        label: Option<&str>,
        icon: Option<&str>,
        class: Option<&str>,
    ) -> bool {
        if self.position(list, key).is_none() {
            return false;
        }
        self.own(list);
        let Some(Entry::Pin(pin)) = self.lists.get_mut(list).and_then(|lines| {
            lines
                .iter_mut()
                .find(|entry| entry.key().as_deref() == Some(key))
        }) else {
            return false;
        };
        let before = pin.clone();
        let said = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
        if let Some(label) = label {
            pin.label = said(label);
        }
        if let Some(icon) = icon {
            pin.icon = said(icon);
        }
        if let Some(class) = class {
            pin.windows.class = class.trim().to_string();
        }
        *pin != before
    }

    /// Lock a list, or unlock it. Whether that changed it.
    pub fn lock(&mut self, list: &str, locked: bool) -> bool {
        if self.is_locked(list) == locked {
            return false;
        }
        self.own(list);
        if locked {
            self.locked.insert(list.to_string())
        } else {
            self.locked.remove(list)
        }
    }

    /// The place in a list before a pin (by its key); none: its end (and
    /// where there is no such pin).
    pub fn place_before(&self, list: &str, before: Option<&str>) -> Option<usize> {
        before.and_then(|key| self.position(list, key))
    }

    /// The lines of a list (none where there is no such list; a
    /// display's own that was never changed: its panel's).
    pub fn list(&self, name: &str) -> &[Entry] {
        self.lists
            .get(self.shown_as(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The place of a pin in a list.
    pub fn position(&self, list: &str, key: &str) -> Option<usize> {
        self.list(list)
            .iter()
            .position(|entry| entry.key().as_deref() == Some(key))
    }

    /// Put a pin in a list at a place (from 0; past the end, or none: at
    /// the end). One that is there already is moved, keeping what was
    /// said of it. Whether the list is another now.
    pub fn pin(&mut self, list: &str, pin: Pin, at: Option<usize>) -> bool {
        self.own(list);
        let key = pin.key();
        let lines = self.lists.entry(list.to_string()).or_default();
        let before = lines.clone();
        let mut pin = pin;
        if let Some(key) = &key {
            if let Some(known) = lines
                .iter()
                .position(|entry| entry.key().as_deref() == Some(key.as_str()))
            {
                if let Entry::Pin(old) = lines.remove(known) {
                    // (What the person said of it stays.)
                    pin.label = pin.label.or(old.label);
                    pin.icon = pin.icon.or(old.icon);
                    if pin.windows.is_empty() {
                        pin.windows = old.windows;
                    }
                }
            }
        }
        let at = at.unwrap_or(usize::MAX).min(lines.len());
        lines.insert(at, Entry::Pin(pin));
        *lines != before
    }

    /// Take a pin off a list. Whether it was there.
    pub fn unpin(&mut self, list: &str, key: &str) -> bool {
        if self.position(list, key).is_some() {
            self.own(list);
        }
        let Some(lines) = self.lists.get_mut(list) else {
            return false;
        };
        let before = lines.len();
        lines.retain(|entry| entry.key().as_deref() != Some(key));
        lines.len() != before
    }

    /// Put a pin at another place of a list (past the end: at the end).
    /// Whether it moved.
    pub fn move_to(&mut self, list: &str, key: &str, to: usize) -> bool {
        if self.position(list, key).is_some() {
            self.own(list);
        }
        let Some(lines) = self.lists.get_mut(list) else {
            return false;
        };
        let Some(from) = lines
            .iter()
            .position(|entry| entry.key().as_deref() == Some(key))
        else {
            return false;
        };
        let entry = lines.remove(from);
        let to = to.min(lines.len());
        lines.insert(to, entry);
        from != to
    }

    /// Put the pins `order` names in that order, in the places such pins
    /// have in the list (the others stay where they are; a name that is
    /// not in the list is passed over). Whether the list is another now.
    pub fn arrange(&mut self, list: &str, order: &[String]) -> bool {
        let made =
            gevrek_model::command::pins_base(list).is_some() && !self.lists.contains_key(list);
        self.own(list);
        let changed = self.arrange_own(list, order);
        // (A display's list that is as its panel's is still its panel's.)
        if made && !changed {
            self.reset(list);
        }
        changed
    }

    fn arrange_own(&mut self, list: &str, order: &[String]) -> bool {
        let Some(lines) = self.lists.get_mut(list) else {
            return false;
        };
        let mut wanted: Vec<&str> = Vec::new();
        for key in order {
            if !wanted.contains(&key.as_str()) {
                wanted.push(key);
            }
        }
        let named = |entry: &Entry| {
            entry
                .key()
                .is_some_and(|key| wanted.contains(&key.as_str()))
        };
        let places: Vec<usize> = (0..lines.len()).filter(|at| named(&lines[*at])).collect();
        let moving: Vec<Entry> = wanted
            .iter()
            .filter_map(|key| {
                lines
                    .iter()
                    .find(|entry| entry.key().as_deref() == Some(*key))
                    .cloned()
            })
            .collect();
        if moving.len() != places.len() {
            return false;
        }
        let before = lines.clone();
        for (at, entry) in places.into_iter().zip(moving) {
            lines[at] = entry;
        }
        *lines != before
    }

    /// The installed programs pinned to a list, in its order.
    pub fn apps(&self, list: &str) -> Vec<String> {
        self.list(list)
            .iter()
            .filter_map(|entry| match entry.pin().map(|pin| &pin.what) {
                Some(What::App { id }) => Some(id.clone()),
                _ => None,
            })
            .collect()
    }

    /// The list with exactly these installed programs pinned, in this
    /// order (the zones' launchers say it so). The other lines stay where
    /// they are; the programs take the places programs had, in the new
    /// order, and those that are new come at the end.
    pub fn set_apps(&mut self, list: &str, apps: &[String]) {
        let lines = self.lists.entry(list.to_string()).or_default();
        let is_app =
            |entry: &Entry| matches!(entry.pin().map(|pin| &pin.what), Some(What::App { .. }));
        let mut kept: std::collections::HashMap<String, Entry> = std::collections::HashMap::new();
        let mut shape: Vec<Option<Entry>> = Vec::new();
        for entry in lines.drain(..) {
            if is_app(&entry) {
                let key = entry.key().unwrap_or_default();
                if apps.contains(&key) && !kept.contains_key(&key) {
                    kept.insert(key, entry);
                    shape.push(None);
                }
            } else {
                shape.push(Some(entry));
            }
        }
        // The programs that stay, in the new order, then those that are new.
        let mut seen = std::collections::HashSet::new();
        let mut staying = Vec::new();
        let mut new = Vec::new();
        for app in apps {
            if !seen.insert(app.clone()) {
                continue;
            }
            match kept.remove(app) {
                Some(entry) => staying.push(entry),
                None => new.push(Entry::Pin(Pin::app(app))),
            }
        }
        let mut staying = staying.into_iter();
        for place in shape {
            match place {
                Some(entry) => lines.push(entry),
                None => lines.extend(staying.next()),
            }
        }
        lines.extend(new);
    }
}

/// Where the pins are kept, and the zones' file they were kept in before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    pub file: PathBuf,
    /// `zones/pinned-launchers.json`: a list of program ids, read once
    /// into `main` while `file` is not there.
    pub before: PathBuf,
}

impl Store {
    pub fn under(state_dir: &Path) -> Self {
        Self {
            file: state_dir.join("panel").join("pins.json"),
            before: state_dir.join("zones").join("pinned-launchers.json"),
        }
    }

    /// The pins as they are written down. Nothing pinned where nothing
    /// was written; the zones' old list where only that was. A file that
    /// cannot be read is said in the log, taken as nothing pinned, and
    /// put aside (`pins.json.unread`) before it is written over.
    pub fn read(&self) -> Pins {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => match serde_json::from_str::<Pins>(&text) {
                Ok(pins) => pins,
                Err(error) => {
                    log::warn!(
                        "pins: {} is not understood, and is taken as nothing pinned: {error}",
                        self.file.display()
                    );
                    let aside = self.file.with_extension("json.unread");
                    if !aside.exists() {
                        let _ = std::fs::copy(&self.file, aside);
                    }
                    Pins::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => self.read_before(),
            Err(error) => {
                log::warn!("pins: {} cannot be read: {error}", self.file.display());
                Pins::default()
            }
        }
    }

    /// The zones' list of before, as the `main` list.
    fn read_before(&self) -> Pins {
        let mut pins = Pins::default();
        let Ok(text) = std::fs::read_to_string(&self.before) else {
            return pins;
        };
        if let Ok(apps) = serde_json::from_str::<Vec<String>>(&text) {
            if !apps.is_empty() {
                log::info!(
                    "pins: the zones' pinned launchers ({}) are the panel's pins now",
                    apps.len()
                );
                pins.set_apps(MAIN, &apps);
            }
        }
        pins
    }

    /// Write the pins down, whole or not at all.
    pub fn write(&self, pins: &Pins) -> std::io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(pins).map_err(std::io::Error::other)?;
        let beside = self.file.with_extension("json.new");
        std::fs::write(&beside, text)?;
        std::fs::rename(&beside, &self.file)
    }

    /// When the file was last written (to read it again when another
    /// wrote it). None where it is not there.
    pub fn stamp(&self) -> Option<std::time::SystemTime> {
        std::fs::metadata(&self.file)
            .and_then(|meta| meta.modified())
            .ok()
    }
}

/// The application user model id of a window (Windows): its own, or its
/// program's. Empty where it has none (most programs that are not
/// packaged say none).
#[cfg(windows)]
pub fn aumid_of_window(window: u64) -> String {
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, SHGetPropertyStoreForWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let hwnd = HWND(window as usize as *mut core::ffi::c_void);
    // The window's own (a program may give each of its windows one).
    // SAFETY: a window that is gone is an error, not a fault; the text
    // the call gives is ours, read once and freed once.
    let own = unsafe {
        SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd)
            .and_then(|store| store.GetValue(&PKEY_AppUserModel_ID))
            .and_then(|value| PropVariantToStringAlloc(&value))
            .map(|text| {
                let said = text.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(text.0 as *const _));
                said
            })
            .unwrap_or_default()
    };
    if !own.trim().is_empty() {
        return own.trim().to_string();
    }
    // Its program's, where the program is packaged.
    let mut pid = 0u32;
    // SAFETY: the number is written into a variable of ours.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return String::new();
    }
    // SAFETY: the handle is closed below, once.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return String::new();
    };
    let mut length = 0u32;
    let mut said = String::new();
    // SAFETY: the buffer is as long as the call is told it is; the handle
    // was opened above and is closed here, once.
    unsafe {
        use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
        let _ = GetApplicationUserModelId(process, &mut length, Some(windows::core::PWSTR::null()));
        if length > 0 && length < 1024 {
            let mut buffer = vec![0u16; length as usize];
            if GetApplicationUserModelId(
                process,
                &mut length,
                Some(windows::core::PWSTR(buffer.as_mut_ptr())),
            )
            .is_ok()
            {
                let end = buffer
                    .iter()
                    .position(|unit| *unit == 0)
                    .unwrap_or(buffer.len());
                said = String::from_utf16_lossy(&buffer[..end]);
            }
        }
        let _ = CloseHandle(process);
    }
    said.trim().to_string()
}

/// No such id outside Windows.
#[cfg(not(windows))]
pub fn aumid_of_window(_window: u64) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(id: &str, command: &str) -> App {
        App {
            id: id.to_string(),
            name: id.to_string(),
            generic_name: String::new(),
            comment: String::new(),
            keywords: Vec::new(),
            icon: String::new(),
            command: vec![command.to_string()],
            terminal: false,
            dbus_activatable: false,
            wm_class: String::new(),
            directory: None,
            entry: PathBuf::new(),
            actions: Vec::new(),
        }
    }

    fn facts(app_id: &str, class: &str, exe: &str, aumid: &str) -> Facts {
        Facts {
            app_id: app_id.to_string(),
            class: class.to_string(),
            exe: exe.to_string(),
            aumid: aumid.to_string(),
        }
    }

    fn keys(pins: &Pins, list: &str) -> Vec<String> {
        pins.list(list)
            .iter()
            .map(|entry| entry.key().unwrap_or_else(|| "|".to_string()))
            .collect()
    }

    #[test]
    fn the_file_is_read_as_it_is_written_and_keeps_what_it_does_not_know() {
        let text = json!({
            "version": 1,
            "lists": {"main": [
                {"kind": "app", "id": "org.mozilla.firefox"},
                {"kind": "separator"},
                {"kind": "command", "exec": ["htop", "-d", "5"], "label": "htop", "windows": {"class": "htop"}},
                {"kind": "folder", "path": "/home/ada/Projects"},
                {"kind": "url", "url": "https://example.org", "icon": "web"},
                {"kind": "hologram", "beam": 3},
            ]},
            "mappings": [{"window": {"app_id": "md.obsidian"}, "app": "md.obsidian.Obsidian"}],
            "later": {"kept": true},
        });
        let pins: Pins = serde_json::from_value(text.clone()).expect("understood");
        assert_eq!(
            keys(&pins, MAIN),
            [
                "org.mozilla.firefox",
                "|",
                "htop -d 5",
                "/home/ada/Projects",
                "https://example.org",
                "|"
            ]
        );
        assert!(matches!(pins.list(MAIN)[5], Entry::Unknown(_)));
        assert_eq!(pins.mappings[0].app, "md.obsidian.Obsidian");
        // Written back, it is what it was.
        assert_eq!(serde_json::to_value(&pins).expect("written"), text);
        assert_eq!(pins.apps(MAIN), ["org.mozilla.firefox"]);
        assert!(pins.list("other").is_empty());
    }

    #[test]
    fn pins_are_put_in_taken_off_and_moved() {
        let mut pins = Pins::default();
        assert!(pins.pin(MAIN, Pin::app("a"), None));
        assert!(pins.pin(MAIN, Pin::app("b"), None));
        assert!(pins.pin(MAIN, Pin::app("c"), Some(0)));
        assert_eq!(keys(&pins, MAIN), ["c", "a", "b"]);
        // Pinned again: moved, with what was said of it.
        let mut named = Pin::app("b");
        named.label = Some("Bee".to_string());
        pins.pin(MAIN, named, None);
        pins.pin(MAIN, Pin::app("b"), Some(0));
        assert_eq!(keys(&pins, MAIN), ["b", "c", "a"]);
        assert_eq!(
            pins.list(MAIN)[0].pin().unwrap().label.as_deref(),
            Some("Bee")
        );
        // Pinned where it already is: nothing changes.
        assert!(!pins.pin(MAIN, Pin::app("b"), Some(0)));
        assert!(pins.move_to(MAIN, "b", 99));
        assert_eq!(keys(&pins, MAIN), ["c", "a", "b"]);
        assert!(!pins.move_to(MAIN, "gone", 0));
        assert!(pins.unpin(MAIN, "a"));
        assert!(!pins.unpin(MAIN, "a"));
        assert!(!pins.unpin("other", "a"));
        assert_eq!(keys(&pins, MAIN), ["c", "b"]);
        assert_eq!(pins.position(MAIN, "b"), Some(1));

        // Put in an order, around what is not named.
        let mut pins: Pins = serde_json::from_value(json!({"lists": {"main": [
            {"kind": "app", "id": "a"},
            {"kind": "separator"},
            {"kind": "app", "id": "b"},
            {"kind": "app", "id": "c"},
        ]}}))
        .unwrap();
        assert!(pins.arrange(MAIN, &["c".into(), "gone".into(), "a".into(), "c".into()]));
        assert_eq!(keys(&pins, MAIN), ["c", "|", "b", "a"]);
        assert!(!pins.arrange(MAIN, &["c".into(), "a".into()]));
        assert!(!pins.arrange("other", &["c".into()]));
    }

    #[test]
    fn the_zones_say_which_programs_are_pinned_and_the_rest_stays() {
        let mut pins: Pins = serde_json::from_value(json!({"lists": {"main": [
            {"kind": "app", "id": "a"},
            {"kind": "separator"},
            {"kind": "app", "id": "b"},
            {"kind": "url", "url": "u"},
            {"kind": "app", "id": "c"},
        ]}}))
        .unwrap();
        pins.set_apps(MAIN, &["c".into(), "a".into(), "d".into(), "c".into()]);
        // (`b` and its place are gone; `c` and `a` take the two places
        // programs keep, in the new order.)
        assert_eq!(keys(&pins, MAIN), ["c", "|", "u", "a", "d"]);
    }

    /// What is dropped on a panel is pinned as what it is: an address, a
    /// folder, a file, a program's own file as the program, a program as
    /// a command; nothing for what is none of them.
    #[test]
    fn what_is_dropped_is_pinned_as_what_it_is() {
        let root = std::env::temp_dir().join(format!("gevrek-pins-dropped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("A folder")).unwrap();
        let note = root.join("note one.txt");
        std::fs::write(&note, "words").unwrap();
        let entry = root.join("org.web.desktop");
        std::fs::write(&entry, "[Desktop Entry]").unwrap();
        let apps = [app("org.web", "web")];
        let what = |said: &str| pin_of_dropped(said, &apps).map(|pin| pin.what);
        assert_eq!(
            what("https://example.org/a?b=c"),
            Some(What::Url {
                url: "https://example.org/a?b=c".to_string()
            })
        );
        assert_eq!(what("not an address://x y"), None);
        assert_eq!(what("words only"), None);
        assert_eq!(what(""), None);
        let folder = root.join("A folder").to_string_lossy().into_owned();
        assert_eq!(
            what(&folder),
            Some(What::Folder {
                path: folder.clone()
            })
        );
        let note_path = note.to_string_lossy().into_owned();
        assert_eq!(
            what(&note_path),
            Some(What::File {
                path: note_path.clone()
            })
        );
        // (By its address too, its blank written as `%20`.)
        let address = if cfg!(windows) {
            format!("file:///{}", note_path.replace('\\', "/"))
        } else {
            format!("file://{note_path}")
        }
        .replace(' ', "%20");
        assert_eq!(
            what(&address),
            Some(What::File {
                path: note_path.clone()
            })
        );
        assert_eq!(what(&format!("{note_path}.gone")), None);
        // An installed program's desktop entry is the program.
        assert_eq!(
            what(&entry.to_string_lossy()),
            Some(What::App {
                id: "org.web".to_string()
            })
        );
        // A program: a command, whose windows are its file's.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = root.join("tool");
            std::fs::write(&tool, "#!/bin/sh").unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            let tool = tool.to_string_lossy().into_owned();
            let pin = pin_of_dropped(&tool, &apps).unwrap();
            assert_eq!(
                pin.what,
                What::Command {
                    exec: vec![tool.clone()],
                    cwd: None
                }
            );
            assert_eq!(pin.windows.exe, tool);
            assert_eq!(pin.label.as_deref(), Some("tool"));
        }
        #[cfg(windows)]
        {
            let tool = root.join("tool.exe");
            std::fs::write(&tool, "MZ").unwrap();
            let tool = tool.to_string_lossy().into_owned();
            let pin = pin_of_dropped(&tool, &apps).unwrap();
            assert_eq!(pin.windows.exe, tool);
            assert!(matches!(pin.what, What::Command { .. }));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_displays_list_is_its_panels_until_it_is_changed_there() {
        let mut pins = Pins::default();
        pins.pin("main", Pin::app("org.web"), None);
        pins.pin("main", Pin::app("org.mail"), None);
        pins.lock("main", true);
        let keys = |pins: &Pins, list: &str| -> Vec<String> {
            pins.list(list).iter().filter_map(Entry::key).collect()
        };
        // Never changed: the panel's, locked as it is, and not written.
        assert_eq!(keys(&pins, "main@DP-2"), ["org.web", "org.mail"]);
        assert!(pins.is_locked("main@DP-2") && !pins.is_own("main@DP-2"));
        assert!(!pins.arrange("main@DP-2", &["org.web".into(), "org.mail".into()]));
        assert!(!pins.is_own("main@DP-2"));
        // Changed there: its own from then on, the panel's as it was.
        assert!(pins.unpin("main@DP-2", "org.web"));
        assert!(pins.pin("main@DP-2", Pin::app("org.files"), Some(0)));
        assert_eq!(keys(&pins, "main@DP-2"), ["org.files", "org.mail"]);
        assert_eq!(keys(&pins, "main"), ["org.web", "org.mail"]);
        assert!(pins.is_own("main@DP-2") && pins.is_locked("main@DP-2"));
        assert!(pins.lock("main@DP-2", false));
        assert!(pins.is_locked("main"));
        // Forgotten: the panel's again. A panel's own list is not.
        assert!(pins.reset("main@DP-2"));
        assert_eq!(keys(&pins, "main@DP-2"), ["org.web", "org.mail"]);
        assert!(!pins.reset("main") && !pins.reset("main@DP-2"));
        // A pin's name, picture and windows said; empty: taken away.
        assert!(pins.edit(
            "main",
            "org.web",
            Some(" Web "),
            Some("globe"),
            Some("Navigator")
        ));
        let pin = pins.list("main")[0].pin().unwrap().clone();
        assert_eq!(
            (
                pin.label.as_deref(),
                pin.icon.as_deref(),
                pin.windows.class.as_str()
            ),
            (Some("Web"), Some("globe"), "Navigator")
        );
        assert!(!pins.edit("main", "org.web", Some("Web"), None, None));
        assert!(pins.edit("main", "org.web", Some(""), None, None));
        assert_eq!(pins.list("main")[0].pin().unwrap().label, None);
        assert!(!pins.edit("main", "org.none", Some("x"), None, None));
    }

    #[test]
    fn a_locked_list_is_kept_locked_and_a_place_is_before_a_pin() {
        let mut pins = Pins::default();
        pins.pin(MAIN, Pin::app("a"), None);
        pins.pin(MAIN, Pin::app("b"), None);
        assert!(!pins.is_locked(MAIN));
        assert!(pins.lock(MAIN, true));
        assert!(!pins.lock(MAIN, true));
        let text = serde_json::to_string(&pins).unwrap();
        assert!(text.contains("\"locked\":[\"main\"]"), "{text}");
        let read: Pins = serde_json::from_str(&text).unwrap();
        assert!(read.is_locked(MAIN));
        assert!(pins.lock(MAIN, false));
        assert!(!serde_json::to_string(&pins).unwrap().contains("locked"));
        assert_eq!(pins.place_before(MAIN, Some("b")), Some(1));
        assert_eq!(pins.place_before(MAIN, Some("x")), None);
        assert_eq!(pins.place_before(MAIN, None), None);
    }

    #[test]
    fn the_zones_list_of_before_becomes_the_main_list_once() {
        let root = std::env::temp_dir().join(format!("gevrek-pins-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Store::under(&root);
        assert_eq!(store.read(), Pins::default());
        assert_eq!(store.stamp(), None);
        std::fs::create_dir_all(root.join("zones")).unwrap();
        std::fs::write(&store.before, r#"["web","mail"]"#).unwrap();
        let read = store.read();
        assert_eq!(read.apps(MAIN), ["web", "mail"]);
        store.write(&read).expect("written");
        assert!(store.stamp().is_some());
        // From now on the file says it; the old list is not read again.
        std::fs::write(&store.before, r#"["other"]"#).unwrap();
        assert_eq!(store.read().apps(MAIN), ["web", "mail"]);
        // A file that is not understood is nothing pinned, and is put aside.
        std::fs::write(&store.file, "{").unwrap();
        assert_eq!(store.read(), Pins::default());
        assert!(store.file.with_extension("json.unread").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_strongest_fact_both_say_decides_whose_a_window_is() {
        let chrome = "C:\\Program Files\\Google\\Chrome\\chrome.exe";
        // Two web applications Chrome runs are not one program.
        assert!(!facts("", "", chrome, "Chrome.App.A").fit(&facts("", "", chrome, "Chrome.App.B")));
        assert!(facts("", "", chrome, "Chrome.App.A").fit(&facts("", "", chrome, "chrome.app.a")));
        // By the file, as either system writes it.
        assert!(facts("", "", chrome, "").fit(&facts(
            "chrome",
            "X",
            "c:/program files/google/chrome/CHROME.EXE",
            ""
        )));
        // Nor are two programs Python runs.
        assert!(!facts("tool-a", "", "/usr/bin/python3", "").fit(&facts(
            "tool-b",
            "",
            "/usr/bin/python3",
            ""
        )));
        assert!(facts("", "htop", "", "").fit(&facts("", "HTOP", "", "")));
        assert!(!Facts::default().fit(&facts("a", "b", "c", "d")));
        assert!(!facts("a", "", "", "").fit(&Facts::default()));
        assert_eq!(
            Facts::of_window(
                &json!({"app_id": "org.x", "class": "X", "exe": "/usr/bin/x", "title": "t"})
            ),
            facts("org.x", "X", "/usr/bin/x", "")
        );
    }

    #[test]
    fn a_window_finds_its_installed_program_in_layers() {
        let mut nautilus = app("org.gnome.Nautilus", "nautilus");
        nautilus.name = "Files".to_string();
        let mut code = app("code", "/usr/share/code/code");
        code.wm_class = "Code".to_string();
        let apps = vec![
            app("firefox", "firefox"),
            nautilus,
            code,
            app(
                "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
                "explorer.exe",
            ),
            app("Programs/Word.lnk", "C:\\Office\\WINWORD.EXE"),
            app("md.obsidian.Obsidian", "obsidian"),
            app("tool", "python3"),
        ];
        let found = |window: Facts, mappings: &[Mapping]| {
            app_of_window(&apps, &window, mappings).map(|app| app.id.clone())
        };
        let none: &[Mapping] = &[];
        assert_eq!(
            found(facts("firefox", "", "/usr/lib/firefox/firefox", ""), none).as_deref(),
            Some("firefox")
        );
        // By the end of an entry's name, and by `StartupWMClass`.
        assert_eq!(
            found(facts("nautilus", "", "", ""), none).as_deref(),
            Some("org.gnome.Nautilus")
        );
        assert_eq!(
            found(facts("", "code", "/usr/share/code/code-bin", ""), none).as_deref(),
            Some("code")
        );
        // A packaged application by its id; a shortcut by its program.
        assert_eq!(
            found(
                facts(
                    "WindowsTerminal",
                    "CASCADIA",
                    "C:\\X\\WindowsTerminal.exe",
                    "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
                ),
                none
            )
            .as_deref(),
            Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")
        );
        assert_eq!(
            found(
                facts("WINWORD", "OpusApp", "c:\\office\\winword.exe", ""),
                none
            )
            .as_deref(),
            Some("Programs/Word.lnk")
        );
        // What runs others is no program by its file.
        assert_eq!(
            found(facts("something", "", "/usr/bin/python3", ""), none),
            None
        );
        // What the person said comes first.
        let said = [Mapping {
            window: facts("electron", "", "", ""),
            app: "md.obsidian.Obsidian".to_string(),
        }];
        assert_eq!(
            found(facts("electron", "", "/opt/x/electron", ""), &said).as_deref(),
            Some("md.obsidian.Obsidian")
        );
        assert_eq!(found(Facts::default(), none), None);

        // A pin has the windows of its program, and those its facts fit.
        let mut htop = Pin::of(What::Command {
            exec: vec!["htop".into()],
            cwd: None,
        });
        htop.windows.class = "htop".to_string();
        assert!(is_pins(
            &Pin::app("Firefox"),
            &Facts::default(),
            Some("firefox")
        ));
        assert!(!is_pins(
            &Pin::app("firefox"),
            &Facts::default(),
            Some("other")
        ));
        assert!(is_pins(&htop, &facts("", "htop", "", ""), None));
        assert!(!is_pins(&htop, &facts("", "top", "", ""), None));
    }
}
