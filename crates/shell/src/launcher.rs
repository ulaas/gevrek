//! The launcher: type a few letters, press Enter, the program starts.
//!
//! It finds the installed applications (`gevrek_system::apps`) and, after
//! an `@`, open windows. After a `>` it lists commands that need no extra
//! arguments, and after a `/` what can be typed. It answers sums, units
//! and times itself ([`crate::answers`]), and opens the configuration's
//! links with the words typed after theirs. What is chosen is handed to the window
//! manager to carry out, so a program started here is started the same
//! way as one started by a key. (On Windows an application is started as
//! the Start menu starts it, by the shell's half for that system; the
//! rest is the same.)
//!
//! What the launcher lists and how it is drawn ([`draw`]) is the same on
//! every system; each system's half of the shell opens the surface it is
//! drawn on, gives it the icons, and carries out what was chosen.

use gevrek_launch::sums as answers;
use gevrek_launch::tools::{self, Act, Found, Sign, Tools};
use gevrek_model::settings::LauncherProfile;
use gevrek_system::apps::App;
use gevrek_ui::theme;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock};

/// One line of the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub title: String,
    pub detail: String,
    /// The command the window manager is given when it is chosen.
    pub command: Value,
    /// The application it starts, to count how often it is started.
    pub app: Option<String>,
    /// The name (or file) of its icon; empty: none.
    pub icon: String,
    /// A text to put on the clipboard when it is chosen (instead of a
    /// command for the window manager).
    pub copy: Option<String>,
    /// The application has other things it can be started to do (the
    /// right arrow lists them).
    pub more: bool,
    /// The application is started by a message on the session's bus
    /// (`DBusActivatable`); the `command` is for where that fails.
    pub activate: Option<Activation>,
    /// A program of another machine (its name there, the program's id), to
    /// be started there and its window shown here.
    pub remote: Option<(String, String)>,
    /// An address to open with what opens it, in place of a command.
    pub open: Option<String>,
    /// It is put into the field instead of being carried out (a mark or
    /// a link's word, to go on typing after).
    pub types: Option<String>,
    /// The sign drawn where it has no icon.
    pub sign: Option<&'static str>,
    /// The application has a window open.
    pub running: bool,
    /// What one of the tools does when it is chosen, where that is none of
    /// the above.
    pub act: Option<Act>,
    /// A sign of its own, in place of an icon (an emoji).
    pub glyph: String,
    /// It cannot be taken back: chosen twice.
    pub sure: bool,
    /// A picture drawn in place of an icon.
    pub picture: Option<Pictured>,
    /// The file it is, whose beginning is shown beside the list.
    pub file: Option<Pictured>,
}

/// A picture of a line's own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pictured {
    /// One that was copied, by its number.
    Copied(u64),
    File(std::path::PathBuf),
}

impl Entry {
    /// What choosing it does, by what a tool says.
    fn does(&mut self, act: Act) {
        match act {
            Act::Copy(text) => self.copy = Some(text),
            Act::Type(text) => self.types = Some(text),
            Act::Open(place) => self.open = Some(place),
            act => self.act = Some(act),
        }
    }
}

/// An application to start over the session's bus, or one of the things
/// it can be started to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activation {
    /// The application's name on the bus (the name of its entry).
    pub app: String,
    /// One of its actions; none: the application itself.
    pub action: Option<String>,
}

/// A window that is open, to switch to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Open {
    pub id: u64,
    pub title: String,
    pub class: String,
    /// What it says of the program it belongs to.
    pub facts: gevrek_system::pins::Facts,
}

/// How often each application was started from the launcher, by its id
/// (what is started often and lately comes first in the list), which were
/// started last, the newest first (they stand in a row of their own), and
/// what was typed for them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    counts: HashMap<String, u32>,
    recent: Vec<String>,
    learned: Learned,
}

/// What was learned besides the counts, in a file of its own: the files
/// of the versions before keep their form.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Learned {
    /// When each application was started last, in seconds since 1970.
    last: HashMap<String, u64>,
    /// What was typed and what was then chosen, the newest first.
    picks: Vec<Pick>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Pick {
    typed: String,
    app: String,
    times: u32,
}

/// How many applications are remembered as started lately.
pub const REMEMBERED: usize = 12;

/// How many typed texts are remembered with what was chosen for them,
/// and how long one may be, in letters.
const PICKS: usize = 200;
const LONGEST_PICK: usize = 40;

/// The files beside the counts': what was started last, and what was
/// learned.
fn recent_file(path: &std::path::Path) -> std::path::PathBuf {
    path.with_file_name("launcher-recent.json")
}

fn learned_file(path: &std::path::Path) -> std::path::PathBuf {
    path.with_file_name("launcher-learned.json")
}

/// The seconds since 1970.
fn seconds_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// What was typed, as it is remembered.
fn plain(typed: &str) -> String {
    typed.trim().to_lowercase()
}

impl Usage {
    pub fn load(path: &std::path::Path) -> Self {
        fn read<T: Default + serde::de::DeserializeOwned>(file: &std::path::Path) -> T {
            std::fs::read_to_string(file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        }
        Self {
            counts: read(path),
            recent: read(&recent_file(path)),
            learned: read(&learned_file(path)),
        }
    }

    pub fn count(&self, app: &str) -> u32 {
        self.counts.get(app).copied().unwrap_or(0)
    }

    /// How much its use lifts an application in the list, up to 120:
    /// more for one started often, less the longer ago that was. (One
    /// counted before the days were written down is taken as a month
    /// old.)
    fn weight(&self, app: &str, now: u64) -> u32 {
        let days = self
            .learned
            .last
            .get(app)
            .map_or(30, |last| now.saturating_sub(*last) / 86_400);
        let of_a_hundred = match days {
            0..=3 => 100,
            4..=13 => 80,
            14..=30 => 60,
            31..=89 => 40,
            _ => 20,
        };
        self.count(app).min(20) * 6 * of_a_hundred / 100
    }

    /// How much an application is lifted for having been chosen when
    /// this was typed: after three times it stands before every other
    /// but one of exactly that name.
    fn picked(&self, typed: &str, app: &str) -> u32 {
        self.learned
            .picks
            .iter()
            .find(|pick| pick.app == app && pick.typed == typed)
            .map_or(0, |pick| pick.times.min(3) * 220)
    }

    /// The applications started last, the newest first.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// One more start of `app`: counted, and the newest of those started
    /// last.
    pub fn started(&mut self, app: &str) {
        // (A count as large as numbers get, as a file from outside may
        // say, stays what it is.)
        let count = self.counts.entry(app.to_string()).or_insert(0);
        *count = count.saturating_add(1);
        self.recent.retain(|known| known != app);
        self.recent.insert(0, app.to_string());
        self.recent.truncate(REMEMBERED);
        self.learned.last.insert(app.to_string(), seconds_now());
    }

    /// `app` was chosen when this was typed. What else was chosen for
    /// the same text counts for less from now on.
    fn learn(&mut self, typed: &str, app: &str) {
        let typed = plain(typed);
        if typed.is_empty() || typed.chars().count() > LONGEST_PICK {
            return;
        }
        let picks = &mut self.learned.picks;
        let mut times = 0;
        picks.retain_mut(|pick| {
            if pick.typed != typed {
                return true;
            }
            if pick.app == app {
                times = pick.times;
                return false;
            }
            pick.times = pick.times.min(3).saturating_sub(1);
            pick.times > 0
        });
        picks.insert(
            0,
            Pick {
                typed,
                app: app.to_string(),
                times: times.saturating_add(1),
            },
        );
        picks.truncate(PICKS);
    }

    /// One more start of `app`, written down at once.
    pub fn bump(&mut self, app: &str, path: &std::path::Path) {
        self.started(app);
        self.write(path);
    }

    /// The same, and what was typed for it (empty: nothing was).
    pub fn bump_for(&mut self, app: &str, typed: &str, path: &std::path::Path) {
        self.learn(typed, app);
        self.bump(app, path);
    }

    fn write(&self, path: &std::path::Path) {
        fn put(file: &std::path::Path, value: &impl serde::Serialize) {
            if let Ok(text) = serde_json::to_string(value) {
                let _ = std::fs::write(file, text);
            }
        }
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        put(path, &self.counts);
        put(&recent_file(path), &self.recent);
        put(&learned_file(path), &self.learned);
    }
}

// Keep lightweight references into the launcher's source lists. Even a
// broad search only constructs commands for one screen of results.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    App(usize),
    Window(usize),
    Action(usize, usize),
    Command(usize),
    /// What was typed is a question the launcher answers itself.
    Answer,
    /// A link of the configuration, with the words typed after its own.
    Link(usize),
    /// Another machine whose name begins as is typed.
    Machine(usize),
    /// A program of the machine whose name is typed first.
    Remote(usize),
    /// The link that is offered for whatever is typed.
    Search(usize),
    /// Something the tools found.
    Found(usize),
    /// One of the other things that can be done with what a tool found.
    Other(usize),
    /// A tool, by its word.
    Tool(usize),
    /// A mark that can be typed, or (after them) a link's word, or (after
    /// those) a machine's name.
    Help(usize),
    /// A key or a lesson that answers what was asked after a `?`.
    Way(usize),
}

/// The marks that can be typed first, and what is then found.
const MARKS: &[(&str, &str, &str)] = &[
    (
        "@",
        "Open windows",
        "Switch to a window by its title or program",
    ),
    (">", "Commands", "Everything gevrek can be told to do"),
    (":", "Clipboard", "What was copied lately, to put it back"),
    (
        "?",
        "How do I",
        "The keys and the lessons for what you want to do",
    ),
];

#[derive(Default)]
struct Results {
    query: Option<String>,
    actions: Option<String>,
    hits: Vec<Hit>,
    answer: Option<gevrek_launch::Answer>,
    /// What the tools found: `Hit::Found` counts in it.
    found: Vec<Found>,
    /// How many of them stand before the programs.
    first: usize,
    /// A tool was asked by its word: only what it found is listed.
    led: bool,
    offset: usize,
    wheel: f32,
    visible: Option<Arc<[Entry]>>,
}

pub struct Launcher {
    /// The programs' icons in this one colour (`desktop.shell.icon_tint`);
    /// the icons given it are then grey.
    pub tint: Option<egui::Color32>,
    /// What moves stands still.
    still: bool,
    pub typed: String,
    pub chosen: usize,
    apps: Vec<App>,
    windows: Vec<Open>,
    /// What can be asked about after a `?`.
    ways: Vec<gevrek_tutorial::how::Way>,
    usage: Usage,
    /// What was copied lately, the newest first.
    copied: Vec<String>,
    results: Results,
    recent: OnceLock<Arc<[Entry]>>,
    /// The applications that have a window open, by their ids.
    running: OnceLock<HashSet<String>>,
    /// Links, short names, and whether questions are answered.
    profile: LauncherProfile,
    /// The terminal applications that ask for one are started in.
    terminal: String,
    /// The application whose actions are listed in place of everything
    /// else (the right arrow on it; the left arrow or Escape goes back).
    actions_of: Option<String>,
    /// The button of the row under the field that Tab went to (the
    /// applications started last, then the ones that are always there);
    /// none: the keys are the list's.
    pub on_row: Option<usize>,
    /// The other machines, and their programs.
    remote: crate::remote_windows::Programs,
    tools: Tools,
    /// What a tool found, whose other actions are listed in place of
    /// everything else, and where it stood in the list.
    others_of: Option<(Found, usize)>,
    /// The line that was chosen once and wants to be chosen again.
    armed: Option<Entry>,
    /// The list was asked for though nothing is typed (`compact`).
    opened: bool,
    /// When the lines were made, for those that change by themselves.
    made: std::time::Instant,
    /// The cards under the empty field, and when they were made.
    cards: Arc<[Entry]>,
    cards_made: Option<std::time::Instant>,
    /// The camera, while it is on, and its picture.
    camera: Option<gevrek_system::camera::Camera>,
    live: Option<Live>,
    /// A key was pressed in it. (A link and a program can open the launcher
    /// with a text: the camera stays off for those.)
    by_hand: bool,
}

/// The camera's picture that is drawn, and the one it is made of.
struct Live {
    texture: egui::TextureHandle,
    count: u64,
    frame: gevrek_system::camera::Frame,
}

/// How many lines are shown.
pub const SHOWN: usize = 8;

/// How many applications started last stand in the row.
pub const RECENT: usize = 6;

/// How high the row under the field is, with the room around it.
const ROW: u32 = 52;

/// The size of the launcher's surface, in logical pixels: the field, the
/// row under it, and room for every line.
pub const SIZE: (u32, u32) = (640, 84 + ROW + SHOWN as u32 * 50);

/// Where Tab goes from a place in the row of `count` buttons (none: the
/// field and its list): to the next button, and after the last back to
/// the list; Shift+Tab the other way round.
pub fn tabbed(now: Option<usize>, count: usize, back: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match (now, back) {
        (None, false) => Some(0),
        (None, true) => Some(count - 1),
        (Some(at), false) => (at + 1 < count).then_some(at + 1),
        (Some(at), true) => at.checked_sub(1),
    }
}

/// What is always in the row, at its right: gevrek's own settings, the
/// control centre and the notifications, each with its sign.
pub fn always_there() -> Vec<(&'static str, Entry)> {
    use gevrek_ui::theme::icons;
    let own = |title: &str, detail: &str, command: Value| Entry {
        title: title.to_string(),
        detail: detail.to_string(),
        command,
        app: None,
        icon: String::new(),
        copy: None,
        ..Default::default()
    };
    // (The settings program beside this one, by its whole name: it need
    // not be on the path.)
    let studio = std::env::current_exe()
        .ok()
        .and_then(|own| {
            Some(
                own.parent()?
                    .join(format!("gevrek-studio{}", std::env::consts::EXE_SUFFIX)),
            )
        })
        .filter(|file| file.is_file())
        .map_or_else(
            || "gevrek-studio".to_string(),
            |file| file.display().to_string(),
        );
    let shell = |action: &str| serde_json::json!({"command": "shell", "action": action});
    vec![
        (
            icons::GEAR,
            own(
                "gevrek studio",
                "The settings of gevrek",
                serde_json::json!({"command": "exec", "program": studio, "args": []}),
            ),
        ),
        (
            icons::FADERS,
            own(
                "Control centre",
                "Sound, networks, the night light",
                shell("control_center"),
            ),
        ),
        (
            icons::BELL,
            own(
                "Notifications",
                "What was told lately",
                shell("notification_center"),
            ),
        ),
    ]
}

/// A text on one line, for a list.
pub fn one_line(text: &str, letters: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > letters {
        format!(
            "{}…",
            flat.chars()
                .take(letters.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        flat
    }
}

/// Where it is kept how often what was started from the launcher.
pub fn usage_file() -> std::path::PathBuf {
    gevrek_model::paths::state_dir().join("launcher-usage.json")
}

/// The windows that are open, as the window manager's state lists them:
/// to switch to by typing.
pub fn open_windows(wm: &Value) -> Vec<Open> {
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
        .filter(|window| window["is_border_window"] != true)
        .filter_map(|window| {
            Some(Open {
                id: window["window_id"].as_u64()?,
                title: window["title"].as_str()?.to_string(),
                class: window["class"].as_str().unwrap_or("").to_string(),
                facts: gevrek_system::pins::Facts::of_window(window),
            })
        })
        .collect()
}

impl Launcher {
    pub fn new(apps: Vec<App>, terminal: &str) -> Self {
        Self {
            ways: Vec::new(),
            typed: String::new(),
            chosen: 0,
            apps,
            windows: Vec::new(),
            usage: Usage::default(),
            copied: Vec::new(),
            results: Results::default(),
            recent: OnceLock::new(),
            running: OnceLock::new(),
            // (Nothing but programs, windows and commands until the
            // configuration is there: `configured`.)
            profile: LauncherProfile {
                answers: false,
                links: Vec::new(),
                search_with: String::new(),
                ..Default::default()
            },
            terminal: terminal.to_string(),
            actions_of: None,
            on_row: None,
            remote: Default::default(),
            tint: None,
            still: false,
            tools: Tools::default(),
            others_of: None,
            armed: None,
            opened: false,
            made: std::time::Instant::now(),
            cards: Default::default(),
            cards_made: None,
            camera: None,
            live: None,
            by_hand: false,
        }
    }

    /// With the tools, which are told what was copied last and what the
    /// window manager says of its displays and windows. `shots`: where
    /// pictures of the screen go, where that is not the usual folder.
    pub fn with_tools(mut self, wm: Option<&Value>, gap: i32, shots: &str) -> Self {
        let mut setting = tools::Setting::usual(
            gevrek_model::paths::config_dir(),
            gevrek_model::paths::cache_dir(),
            &self.profile.folders,
            &self.profile.ignored,
        );
        setting.state = gevrek_model::paths::state_dir();
        setting.system = Some(system());
        setting.gifs_key = self.profile.gifs_key.clone();
        setting.giphy_key = self.profile.giphy_key.clone();
        setting.shots_also(shots);
        setting.online = self.profile.online;
        setting.gap = gap;
        setting.half_on = self.profile.half_again == gevrek_model::settings::HalfAgain::Displays;
        setting.calendars = self.profile.calendars.clone();
        let copied = self.copied.first().cloned().unwrap_or_default();
        self.tools = Tools::new(setting, copied, wm.cloned().unwrap_or_default());
        self.invalidate();
        self
    }

    /// Nothing in it moves (the person wants it so).
    pub fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// The first line `typed` finds, to be carried out without the launcher
    /// being seen. `None`: there is none, or one that is to be looked at
    /// first (it cannot be taken back, only tells something, or wants more
    /// typed).
    pub fn first_of(&mut self, typed: &str) -> Option<Asked> {
        self.typed = typed.to_string();
        let first = self.entries().first()?.clone();
        let to_see = first.sure || first.types.is_some() || first.act == Some(Act::Nothing);
        if to_see {
            return None;
        }
        if let Some(act) = &first.act {
            self.tools.chosen(act, &first.title);
        }
        Some(Asked {
            run: Some(first),
            typed: typed.to_string(),
            ..Default::default()
        })
    }

    /// Where the tools' things are, for what is done beside the drawing.
    pub fn setting(&self) -> tools::Setting {
        self.tools.setting().clone()
    }

    /// With the keys of this configuration, for who asks how something is
    /// done.
    pub fn with_ways(mut self, config: &gevrek_model::Config) -> Self {
        self.ways = gevrek_tutorial::how::ways(config);
        self
    }

    /// With what the configuration says of the launcher.
    pub fn configured(mut self, profile: LauncherProfile) -> Self {
        self.profile = profile;
        // (An address without its scheme could name a program.)
        self.profile
            .links
            .retain(|link| link.is_address() && !link.keyword.trim().is_empty());
        self.invalidate();
        self
    }

    /// Whether it is left out of pictures of the screen.
    // (On Linux a layer rule of the compositor's does it.)
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn is_private(&self) -> bool {
        self.profile.private
    }

    /// With the machines whose programs are found after their names.
    pub fn with_machines(mut self, machines: crate::remote_windows::Programs) -> Self {
        self.remote = machines;
        self.invalidate();
        self
    }

    /// Whether an application has a window open.
    fn is_running(&self, app: &App) -> bool {
        self.running
            .get_or_init(|| {
                self.windows
                    .iter()
                    .filter_map(|window| {
                        let mut facts = window.facts.clone();
                        if cfg!(windows) && facts.aumid.is_empty() && !facts.is_empty() {
                            facts.aumid = gevrek_system::pins::aumid_of_window(window.id);
                        }
                        gevrek_system::pins::app_of_window(&self.apps, &facts, &[])
                    })
                    .map(|app| app.id.clone())
                    .collect()
            })
            .contains(&app.id)
    }

    /// The link whose word is typed first, and the words after it.
    fn link_of<'a>(&self, typed: &'a str) -> Option<(usize, &'a str)> {
        let (word, words) = typed.split_once(char::is_whitespace)?;
        let words = words.trim();
        let at = self
            .profile
            .links
            .iter()
            .position(|link| link.keyword.trim().to_lowercase() == word.to_lowercase())?;
        (!words.is_empty()).then_some((at, words))
    }

    /// What a short name of the configuration stands for.
    fn alias_of(&self, typed: &str) -> Option<Hit> {
        let typed = plain(typed);
        if typed.is_empty() {
            return None;
        }
        self.profile
            .aliases
            .iter()
            .filter(|alias| plain(&alias.alias) == typed)
            .find_map(|alias| {
                let opens = plain(&alias.opens);
                self.apps
                    .iter()
                    .position(|app| app.name.to_lowercase() == opens)
                    .or_else(|| {
                        self.apps
                            .iter()
                            .position(|app| app.id.to_lowercase() == opens)
                    })
                    .map(Hit::App)
                    .or_else(|| {
                        COMMANDS
                            .iter()
                            .position(|entry| entry.title.to_lowercase() == opens)
                            .map(Hit::Command)
                    })
            })
    }

    /// The line of an application.
    fn entry_of(&self, app: &App) -> Entry {
        Entry {
            title: app.name.clone(),
            detail: if app.generic_name.is_empty() {
                app.comment.clone()
            } else {
                app.generic_name.clone()
            },
            command: start_command(app, &self.terminal),
            app: Some(app.id.clone()),
            icon: app.icon.clone(),
            copy: None,
            more: !app.actions.is_empty(),
            activate: app.dbus_activatable.then(|| Activation {
                app: app.id.clone(),
                action: None,
            }),
            running: self.is_running(app),
            ..Default::default()
        }
    }

    /// The applications started last that are still installed, the
    /// newest first: the row under the field.
    pub fn recent(&self) -> Arc<[Entry]> {
        self.recent
            .get_or_init(|| {
                self.usage
                    .recent()
                    .iter()
                    .filter_map(|id| self.apps.iter().find(|app| app.id == *id))
                    .take(RECENT)
                    .map(|app| self.entry_of(app))
                    .collect()
            })
            .clone()
    }

    /// With the windows that are open and how often what was started.
    pub fn with(mut self, windows: Vec<Open>, usage: Usage) -> Self {
        self.windows = windows;
        self.usage = usage;
        self.invalidate();
        self
    }

    /// The application of this id, among those the launcher lists.
    // For the half of the shell that starts applications itself: Windows'.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|app| app.id == id)
    }

    /// Other applications to list (they were read again).
    // Where reading them takes long and is done beside the drawing: Windows.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn set_apps(&mut self, apps: Vec<App>) {
        self.apps = apps;
        self.invalidate();
        if self
            .actions_of
            .as_ref()
            .is_some_and(|id| self.app(id).is_none())
        {
            self.actions_of = None;
        }
    }

    /// With what was copied lately (listed after a `:`).
    pub fn with_copied(mut self, copied: Vec<String>) -> Self {
        self.copied = copied;
        self.results = Results::default();
        self
    }

    /// List the actions of the application the choice is on, when it has
    /// any. Returns whether it has.
    pub fn open_actions(&mut self) -> bool {
        let chosen = self.entries().get(self.chosen).cloned();
        let at = self.results.offset + self.chosen;
        if let Some(Hit::Found(index)) = self.results.hits.get(at).copied() {
            let found = self.results.found[index].clone();
            if found.more.is_empty() {
                return false;
            }
            self.others_of = Some((found, at));
            self.results.query = None;
            self.refresh();
            return true;
        }
        match chosen
            .filter(|entry| entry.more)
            .and_then(|entry| entry.app)
        {
            Some(app) => {
                self.actions_of = Some(app);
                self.chosen = 0;
                true
            }
            None => false,
        }
    }

    /// Back from an application's actions to the list. Returns whether
    /// actions were listed.
    pub fn close_actions(&mut self) -> bool {
        self.armed = None;
        if let Some((_, at)) = self.others_of.take() {
            self.results.query = None;
            self.refresh();
            self.select(at);
            return true;
        }
        match self.actions_of.take() {
            Some(app) => {
                // The choice is on that application again.
                self.refresh();
                let at = self
                    .results
                    .hits
                    .iter()
                    .position(|hit| matches!(hit, Hit::App(index) if self.apps[*index].id == app))
                    .unwrap_or(0);
                self.select(at);
                true
            }
            None => false,
        }
    }

    fn invalidate(&mut self) {
        self.results = Results::default();
        self.recent.take();
        self.running.take();
        self.on_row = None;
    }

    fn matches(&self) -> Vec<Hit> {
        if let Some((found, _)) = &self.others_of {
            return (0..found.more.len()).map(Hit::Other).collect();
        }
        if let Some(index) = self
            .actions_of
            .as_ref()
            .and_then(|id| self.apps.iter().position(|app| app.id == *id))
        {
            return (0..self.apps[index].actions.len())
                .map(|n| Hit::Action(index, n))
                .collect();
        }
        let typed = self.typed.trim();
        let query = typed
            .strip_prefix([':', '>', '@', '?'])
            .unwrap_or(typed)
            .trim()
            .to_lowercase();
        let contains = |text: &str| {
            if query.is_empty() {
                return true;
            }
            let text = text.to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        };
        if let Some(asked) = typed.strip_prefix('/') {
            let asked = plain(asked);
            let marks = MARKS
                .iter()
                .map(|(mark, title, _)| format!("{mark} {title}"));
            let links = self
                .profile
                .links
                .iter()
                .map(|link| format!("{} {}", link.keyword, link.name));
            return marks
                .chain(links)
                .chain(self.remote.machines.iter().cloned())
                .enumerate()
                .filter(|(_, text)| text.to_lowercase().contains(&asked))
                .map(|(n, _)| Hit::Help(n))
                .chain(
                    tools::TOOLS
                        .iter()
                        .enumerate()
                        .filter(|(_, tool)| {
                            format!("{} {}", tool.words[0], tool.name)
                                .to_lowercase()
                                .contains(&asked)
                        })
                        .map(|(n, _)| Hit::Tool(n)),
                )
                .collect();
        }
        if typed.starts_with(':') {
            return self.found_hits().collect();
        }
        if let Some(asked) = typed.strip_prefix('?') {
            return gevrek_tutorial::how::find(&self.ways, asked)
                .into_iter()
                .filter_map(|way| self.ways.iter().position(|one| std::ptr::eq(one, way)))
                .map(Hit::Way)
                .collect();
        }
        if typed.starts_with('>') {
            return COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    query.is_empty() || contains(&format!("{} {}", entry.title, entry.detail))
                })
                .map(|(n, _)| Hit::Command(n))
                .chain(self.found_hits())
                .collect();
        }
        // A machine is named: its programs, and nothing of this one.
        if let Some((machine, words)) = self.remote.named(&self.typed) {
            let found = self.remote.matching(machine, words);
            return found.into_iter().map(Hit::Remote).collect();
        }
        let windows = self
            .windows
            .iter()
            .enumerate()
            .filter(|(_, window)| {
                query.is_empty() || contains(&format!("{} {}", window.title, window.class))
            })
            .map(|(n, _)| Hit::Window(n));
        if typed.starts_with('@') {
            return windows.collect();
        }
        let search = gevrek_system::apps::Query::new(typed);
        let now = seconds_now();
        // An application whose name begins with what is typed, or has a
        // word that does.
        let mut named = false;
        let mut apps: Vec<_> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(index, app)| {
                let (score, name) = search.rank(app)?;
                named |= score >= 700;
                let rank =
                    score + self.usage.weight(&app.id, now) + self.usage.picked(&query, &app.id);
                Some((std::cmp::Reverse(rank), name, index))
            })
            .collect();
        apps.sort_unstable();
        let windows: Vec<Hit> = windows.take(3).collect();
        // Nothing is called so: what is one slip of the finger away.
        if apps.is_empty()
            && !self.results.led
            && windows.is_empty()
            && self.commands_named(&query).next().is_none()
        {
            let near = self.apps.iter().enumerate();
            apps.extend(
                near.filter(|(_, app)| search.is_near(app))
                    .map(|(index, app)| (std::cmp::Reverse(0), app.name.to_lowercase(), index)),
            );
        }
        let of = |list: &[String], index: usize| {
            let app = &self.apps[index];
            list.iter().any(|name| {
                let name = plain(name);
                name == app.name.to_lowercase() || name == app.id.to_lowercase()
            })
        };
        apps.retain(|(.., index)| !of(&self.profile.hidden, *index));
        if typed.is_empty() {
            // (In the order they are named.)
            let names = &self.profile.favourites;
            apps.sort_by_key(|(.., index)| {
                names
                    .iter()
                    .position(|name| of(std::slice::from_ref(name), *index))
                    .unwrap_or(names.len())
            });
        }
        // A tool was asked: what it found, after the programs that are
        // called so ("text editor" is one, though `text` is a tool).
        if self.results.led {
            let link = self.link_of(typed).map(|(link, _)| Hit::Link(link));
            let named = apps
                .into_iter()
                .filter(|(_, _, n)| {
                    search
                        .rank(&self.apps[*n])
                        .is_some_and(|(score, _)| score >= 700)
                })
                .take(3)
                .map(|(_, _, n)| Hit::App(n));
            return named.chain(link).chain(self.found_hits()).collect();
        }
        let mut hits: Vec<_> = apps.into_iter().map(|(_, _, n)| Hit::App(n)).collect();
        if !typed.is_empty() {
            let at = hits.len().min(1);
            hits.splice(at..at, windows);
            hits.extend(self.commands_named(&query).map(Hit::Command));
            hits.extend(self.found_hits().skip(self.results.first));
            // A link's word was typed: before all that merely contains
            // it, after an application that is called so.
            if let Some((link, _)) = self.link_of(typed) {
                hits.insert(if named { 1 } else { 0 }, Hit::Link(link));
            } else {
                // (Each that is named, in that order.)
                let wanted = self.profile.search_with.split_whitespace();
                hits.extend(
                    wanted
                        .filter_map(|word| {
                            self.profile
                                .links
                                .iter()
                                .position(|link| link.keyword.trim().eq_ignore_ascii_case(word))
                        })
                        .map(Hit::Search),
                );
            }
            // (After what is here: Tab takes it wherever it stands.)
            let at = hits.len().min(1);
            let machines = self.remote.beginning(typed);
            hits.splice(at..at, machines.into_iter().map(Hit::Machine));
            if let Some(meant) = self.alias_of(typed) {
                hits.retain(|hit| *hit != meant);
                hits.insert(0, meant);
            }
            if self.results.first > 0 {
                // (A word alone may be a program's name first: "orange" is
                // a colour, and Orange a program.)
                let word = typed.chars().all(char::is_alphabetic);
                let at = usize::from(named && word);
                hits.splice(at..at, self.found_hits().take(self.results.first));
            } else if self.results.answer.is_some() {
                hits.insert(0, Hit::Answer);
            }
        }
        hits
    }

    fn found_hits(&self) -> impl Iterator<Item = Hit> {
        (0..self.results.found.len()).map(Hit::Found)
    }

    /// Ask the tools for what is typed: what they found, how much of it
    /// stands first, and whether one was asked by its word.
    fn ask_tools(&mut self) -> (Vec<Found>, usize, bool) {
        let typed = self.typed.trim_start().to_string();
        // (Another machine's programs, and the lists behind a mark, are
        // nobody else's.)
        if self.actions_of.is_some()
            || self.others_of.is_some()
            || self.remote.named(&typed).is_some()
            || typed.starts_with(['@', '?'])
        {
            return Default::default();
        }
        if let Some(words) = typed.strip_prefix(':') {
            return (self.copies(words), 0, false);
        }
        if let Some(words) = typed.strip_prefix('>') {
            let words = words.trim().to_lowercase();
            let mut all = self.tools.commands();
            all.retain(|one| {
                let text = format!("{} {}", one.title, one.detail).to_lowercase();
                words.split_whitespace().all(|word| text.contains(word))
            });
            return (all, 0, false);
        }
        if let Some(found) = self.tools.asked(&typed) {
            return (found, 0, true);
        }
        if typed.is_empty() || typed.starts_with('/') {
            return Default::default();
        }
        let mut found = if self.profile.answers {
            self.tools.first(&typed, &jiff::ZonedDateTime::now())
        } else {
            Vec::new()
        };
        let first = found.len();
        found.extend(self.tools.after(&typed, first > 0));
        (found, first, false)
    }

    /// What was copied: the texts, and the pictures where they came among
    /// them (`: pictures`: those alone).
    fn copies(&self, words: &str) -> Vec<Found> {
        use gevrek_system::{clipboard, copied_pictures};
        let mut found = self.tools.copies(&self.copied, words);
        for one in &mut found {
            let look = match &one.act {
                Act::Copy(text) if clipboard::has_look(text) => text.clone(),
                _ => continue,
            };
            let plain = ("Copy it without its look".to_string(), Act::Plain(look));
            one.more.insert(0, plain);
        }
        let (kind, rest) = gevrek_launch::copies::asked(words);
        if !rest.is_empty() || !matches!(kind, None | Some("pictures")) {
            return found;
        }
        // (From the last to the first: of two before the same text the
        // newer one ends up first.)
        for picture in copied_pictures::all().into_iter().rev() {
            let before =
                |one: &Found| matches!(&one.act, Act::Copy(text) if *text == picture.before);
            let at = found.iter().position(before).unwrap_or(0);
            let at = found[..at]
                .iter()
                .rposition(|one| !matches!(one.sign, Sign::Picture(_)))
                .map_or(0, |last| last + 1);
            found.insert(at, found_of_picture(&picture));
        }
        found
    }

    fn entry_of_found(&self, found: &Found) -> Entry {
        use theme::icons;
        let mut entry = Entry {
            title: found.title.clone(),
            detail: found.detail.clone(),
            more: !found.more.is_empty(),
            sure: found.sure,
            sign: Some(match &found.sign {
                Sign::Text | Sign::Emoji(_) => icons::FILE_TEXT,
                Sign::File => icons::FILE,
                Sign::Folder => icons::FOLDER,
                Sign::Script => icons::SCROLL,
                Sign::Clock => icons::CLOCK_COUNTDOWN,
                Sign::Web => icons::GLOBE,
                Sign::Program => icons::CPU,
                Sign::Machine => icons::DESKTOP,
                Sign::Window => icons::APP_WINDOW,
                Sign::Copied => icons::CLIPBOARD_TEXT,
                Sign::Picture(_) | Sign::Image(_) => icons::IMAGE,
                Sign::Sound => icons::SPEAKER_HIGH,
                Sign::Camera => icons::CAMERA,
                Sign::Bluetooth => icons::BLUETOOTH,
            }),
            ..Default::default()
        };
        if let Sign::Emoji(emoji) = &found.sign {
            entry.glyph.clone_from(emoji);
        }
        match &found.sign {
            Sign::Picture(id) => entry.picture = Some(Pictured::Copied(*id)),
            Sign::Image(file) => entry.picture = Some(Pictured::File(file.clone())),
            Sign::File => {
                if let Act::Open(path) = &found.act {
                    entry.file = Some(Pictured::File(path.into()));
                }
            }
            _ => {}
        }
        entry.does(found.act.clone());
        entry
    }

    /// gevrek's commands for what is typed without a `>`: a few, each
    /// word typed the beginning of one of the name's. (Those that end
    /// gevrek or close something need the `>`: Enter pressed on a
    /// half-typed name is not to do that.)
    fn commands_named(&self, query: &str) -> impl Iterator<Item = usize> {
        let typed: Vec<String> = query.split_whitespace().map(str::to_string).collect();
        let enough = query.chars().count() >= 3;
        COMMANDS
            .iter()
            .enumerate()
            .filter(move |(_, entry)| {
                let title = entry.title.to_lowercase();
                enough
                    && !title.starts_with("quit")
                    && !title.starts_with("close")
                    && typed
                        .iter()
                        .all(|word| title.split_whitespace().any(|part| part.starts_with(word)))
            })
            .map(|(n, _)| n)
            .take(3)
    }

    fn entry(&self, hit: Hit) -> Entry {
        match hit {
            Hit::App(i) => self.entry_of(&self.apps[i]),
            Hit::Command(i) => COMMANDS[i].clone(),
            Hit::Found(i) => self.entry_of_found(&self.results.found[i]),
            Hit::Tool(i) => self.entry_of_found(&tools::of_tool(&tools::TOOLS[i])),
            Hit::Other(i) => {
                let Some((found, _)) = &self.others_of else {
                    return Entry::default();
                };
                let (name, act) = &found.more[i];
                self.entry_of_found(&Found {
                    title: name.clone(),
                    detail: found.title.clone(),
                    sign: found.sign.clone(),
                    act: act.clone(),
                    ..Default::default()
                })
            }
            Hit::Answer => {
                let answer = self.results.answer.clone();
                let answer = answer.unwrap_or(gevrek_launch::Answer {
                    text: String::new(),
                    question: String::new(),
                });
                Entry {
                    title: answer.text.clone(),
                    detail: format!("{}  \u{b7}  Enter copies it", answer.question),
                    copy: Some(answer.text),
                    sign: Some(theme::icons::CALCULATOR),
                    ..Default::default()
                }
            }
            Hit::Link(i) | Hit::Search(i) => {
                let link = &self.profile.links[i];
                let typed = self.typed.trim();
                let words = match hit {
                    Hit::Link(_) => self.link_of(typed).map_or("", |(_, words)| words),
                    _ => typed,
                };
                Entry {
                    title: format!("{}: {}", link.name, one_line(words, 60)),
                    detail: "Open in the browser".to_string(),
                    open: Some(link.filled(words)),
                    sign: Some(theme::icons::GLOBE),
                    ..Default::default()
                }
            }
            Hit::Machine(i) => {
                let name = &self.remote.machines[i];
                Entry {
                    title: name.clone(),
                    detail: "Programs of this machine  \u{b7}  Tab".to_string(),
                    types: Some(format!("{name} ")),
                    sign: Some(theme::icons::DESKTOP),
                    ..Default::default()
                }
            }
            Hit::Remote(i) => {
                let machine = self.remote.named(&self.typed).map(|(machine, _)| machine);
                let found =
                    machine.and_then(|machine| Some((machine, self.remote.program(machine, i)?)));
                let Some((machine, program)) = found else {
                    return Entry::default();
                };
                Entry {
                    title: program.name.clone(),
                    detail: format!("Start on {machine}, its window comes here"),
                    remote: Some((machine.to_string(), program.id.clone())),
                    sign: Some(theme::icons::SCREENCAST),
                    ..Default::default()
                }
            }
            Hit::Help(i) if i >= MARKS.len() + self.profile.links.len() => {
                self.entry(Hit::Machine(i - MARKS.len() - self.profile.links.len()))
            }
            Hit::Help(i) => match MARKS.get(i) {
                Some((mark, title, detail)) => Entry {
                    title: format!("{mark}   {title}"),
                    detail: detail.to_string(),
                    types: Some(mark.to_string()),
                    sign: Some(theme::icons::KEYBOARD),
                    ..Default::default()
                },
                None => {
                    let link = &self.profile.links[i - MARKS.len()];
                    let keyword = link.keyword.trim();
                    Entry {
                        title: format!("{keyword}   {}", link.name),
                        detail: format!("{keyword} and some words: open it with them"),
                        types: Some(format!("{keyword} ")),
                        sign: Some(theme::icons::GLOBE),
                        ..Default::default()
                    }
                }
            },
            Hit::Way(i) => {
                let way = &self.ways[i];
                let detail = match way.lesson {
                    Some(_) => format!("Lesson  \u{b7}  {}", way.detail),
                    None => way.detail.clone(),
                };
                Entry {
                    title: way.title.clone(),
                    detail,
                    command: way.command.clone(),
                    sign: Some(match way.lesson {
                        Some(_) => theme::icons::GRADUATION_CAP,
                        None => theme::icons::KEYBOARD,
                    }),
                    // (Asked about, not asked for: what ends something is
                    // chosen twice.)
                    sure: matches!(
                        way.command["command"].as_str(),
                        Some("quit" | "close_active")
                    ) || way.command["action"] == "logout",
                    ..Default::default()
                }
            }
            Hit::Window(i) => {
                let window = &self.windows[i];
                Entry {
                    title: window.title.clone(),
                    detail: format!("Switch to this window  \u{b7}  {}", window.class),
                    command: serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": window.id}}),
                    icon: window.class.clone(),
                    app: None,
                    copy: None,
                    ..Default::default()
                }
            }
            Hit::Action(i, n) => {
                let app = &self.apps[i];
                let action = &app.actions[n];
                Entry {
                    title: action.name.clone(),
                    detail: app.name.clone(),
                    command: start_command(
                        &App {
                            command: action.command.clone(),
                            ..app.clone()
                        },
                        &self.terminal,
                    ),
                    app: Some(app.id.clone()),
                    icon: app.icon.clone(),
                    copy: None,
                    more: false,
                    activate: app.dbus_activatable.then(|| Activation {
                        app: app.id.clone(),
                        action: Some(action.id.clone()),
                    }),
                    ..Default::default()
                }
            }
        }
    }

    fn refresh(&mut self) {
        // (Asked once, when it is first named.)
        let named = self.remote.named(&self.typed);
        if let Some(machine) = named.map(|(machine, _)| machine.to_string()) {
            self.remote.ask(&machine);
        }
        if self.remote.hear() {
            // (Its programs are there: the list is made again.)
            self.results.query = None;
        }
        // What came late, and what changes by itself: made again, the
        // choice where it was.
        let mut same = None;
        let heard = self.tools.hear();
        self.make_cards(heard);
        let later = heard
            || self.tools.ticks(&self.typed)
                && self.made.elapsed() >= std::time::Duration::from_secs(1);
        if later && self.results.query.as_deref() == Some(self.typed.as_str()) {
            same = Some(self.results.offset + self.chosen);
            self.results.query = None;
        }
        if self.results.query.as_deref() == Some(self.typed.as_str())
            && self.results.actions == self.actions_of
        {
            return;
        }
        self.made = std::time::Instant::now();
        let (found, first, led) = self.ask_tools();
        self.results = Results {
            found,
            first,
            led,
            query: Some(self.typed.clone()),
            actions: self.actions_of.clone(),
            answer: (self.profile.answers && self.actions_of.is_none())
                .then(|| answers::answer(&self.typed, &jiff::ZonedDateTime::now()))
                .flatten(),
            ..Default::default()
        };
        self.results.hits = self.matches();
        self.chosen = 0;
        if let Some(at) = same {
            self.select(at);
        }
    }

    /// The camera is on while its tool is asked, by who sits here.
    fn look(&mut self, context: &egui::Context) {
        use gevrek_system::camera::Camera;
        let wanted = self.tools.camera_asked(&self.typed);
        let listed = self.actions_of.is_none() && self.others_of.is_none();
        let wanted = wanted.filter(|_| self.by_hand && listed && !cfg!(target_os = "macos"));
        let Some(wanted) = wanted else {
            self.camera = None;
            self.live = None;
            self.tools.looks(None);
            return;
        };
        if self.camera.as_ref().is_some_and(Camera::is_off) {
            self.camera = None;
        }
        let camera = self.camera.get_or_insert_with(|| Camera::on(wanted));
        camera.want(wanted);
        let seen = camera.seen();
        context.request_repaint_after(std::time::Duration::from_millis(33));
        self.tools.looks(Some(tools::Look {
            names: seen.names,
            on: seen.on,
            live: seen.frame.is_some(),
            code: seen.code,
            why: seen.why,
        }));
        let Some(frame) = seen.frame else {
            self.live = None;
            return;
        };
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.count == seen.count)
        {
            return;
        }
        let size = [frame.width as usize, frame.height as usize];
        let picture = egui::ColorImage::from_rgba_unmultiplied(size, &frame.rgba);
        let options = egui::TextureOptions::LINEAR;
        let texture = match self.live.take() {
            Some(mut live) => {
                live.texture.set(picture, options);
                live.texture
            }
            None => context.load_texture("the camera", picture, options),
        };
        self.live = Some(Live {
            texture,
            count: seen.count,
            frame,
        });
    }

    /// The cards are made again once a second, and when something came.
    fn make_cards(&mut self, heard: bool) {
        let wanted = self.typed.is_empty()
            && self.actions_of.is_none()
            && self.others_of.is_none()
            && !(self.profile.compact && !self.opened);
        let second = std::time::Duration::from_secs(1);
        if wanted && !heard && self.cards_made.is_some_and(|at| at.elapsed() < second) {
            return;
        }
        let lines = self.lines();
        self.cards_made = wanted.then(std::time::Instant::now);
        self.cards = match wanted {
            true => {
                let all = self.tools.cards(&self.profile, &self.copied);
                all.iter().map(|one| self.entry_of_found(one)).collect()
            }
            false => Default::default(),
        };
        if lines != self.lines() {
            // (Other pages than before.)
            let at = self.results.offset + self.chosen;
            self.results.visible = None;
            self.select(at);
        }
    }

    /// How many lines there is room for: the cards take that of one.
    fn lines(&self) -> usize {
        SHOWN - usize::from(!self.cards.is_empty())
    }

    fn select(&mut self, at: usize) {
        let lines = self.lines();
        let results = &mut self.results;
        let at = at.min(results.hits.len().saturating_sub(1));
        let offset = at / lines * lines;
        if offset != results.offset {
            results.offset = offset;
            results.visible = None;
        }
        self.chosen = at - offset;
    }

    /// Rows for this page. The renderer and diagnostics share the same snapshot.
    pub fn entries(&mut self) -> Arc<[Entry]> {
        self.refresh();
        let results = &self.results;
        if let Some(entries) = &results.visible {
            return entries.clone();
        }
        let entries: Arc<[Entry]> = results.hits[results.offset..]
            .iter()
            .take(self.lines())
            .map(|&hit| self.entry(hit))
            .collect();
        self.results.visible = Some(entries.clone());
        entries
    }

    /// Move the choice up or down, staying on the list.
    fn step(&mut self, by: isize) {
        self.refresh();
        self.select((self.results.offset + self.chosen).saturating_add_signed(by));
    }

    fn turn_page(&mut self, direction: isize) {
        let offset = self
            .results
            .offset
            .saturating_add_signed(direction * self.lines() as isize);
        if offset < self.results.hits.len() && offset != self.results.offset {
            self.select(offset + self.chosen);
        }
    }
}

/// Consistent initials for programs without an icon, including the
/// interval while the platform loads their pictures.
fn fallback_icon(
    ui: &egui::Ui,
    rect: egui::Rect,
    entry: &Entry,
    palette: &theme::Palette,
    tint: Option<egui::Color32>,
) {
    use theme::icons;
    let (symbol, colour) = if !entry.glyph.is_empty() {
        (entry.glyph.clone(), palette.text)
    } else if let Some(sign) = entry.sign {
        (sign.to_owned(), palette.blue)
    } else if entry.copy.is_some() {
        (icons::COPY.to_owned(), palette.purple)
    } else if entry.app.is_none() {
        if entry.command["command"] == "focus_window" {
            (icons::APP_WINDOW.to_owned(), palette.blue)
        } else {
            (icons::TERMINAL_WINDOW.to_owned(), palette.accent)
        }
    } else {
        let initial = entry.title.chars().next().unwrap_or('?');
        let colours = [
            palette.accent,
            palette.blue,
            palette.purple,
            palette.ok,
            palette.warn,
        ];
        (
            initial.to_uppercase().collect(),
            colours[initial as usize % colours.len()],
        )
    };
    let colour = tint.unwrap_or(colour);
    let family = if entry.glyph.is_empty() {
        egui::FontFamily::Proportional
    } else {
        gevrek_ui::fonts::emoji_family(ui.ctx())
    };
    let bg = theme::mix(palette.control, colour, 0.15);
    ui.painter().rect_filled(rect, 7.0, bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        egui::FontId::new(rect.height() * 0.52, family),
        theme::readable(colour, bg, 4.5),
    );
}

/// The answers that stand in the list: what was asked, and what it is.
fn answers_of(launcher: &Launcher) -> Vec<(String, String)> {
    let results = &launcher.results;
    let sum = results.answer.iter();
    let sum = sum.map(|answer| (answer.question.clone(), answer.text.clone()));
    let found = results.found[..results.first].iter();
    let found = found.filter_map(|found| match &found.act {
        Act::Copy(text) => Some((found.detail.clone(), text.clone())),
        _ => None,
    });
    sum.chain(found).collect()
}

/// What a tool has to say once it did what was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// A title and a text; `stays`: until the person has seen it.
    Say {
        title: String,
        text: String,
        stays: bool,
    },
    /// A text for the clipboard.
    Copy(String),
    /// A command for the window manager.
    Dispatch(String),
    /// Links for the configuration, and what is said besides.
    Links(Vec<gevrek_model::settings::LauncherLink>, String),
    /// The notifications on the screen go.
    PutAway,
    Confetti,
    /// The launcher itself opens, or goes (a key pressed twice).
    #[cfg(windows)]
    Toggle,
}

fn found_of_picture(picture: &gevrek_system::copied_pictures::Picture) -> Found {
    let size = picture.png.len();
    let size = match size >> 10 {
        0 => format!("{size} B"),
        kilo if kilo < 1024 => format!("{kilo} KB"),
        kilo => format!("{:.1} MB", kilo as f32 / 1024.0),
    };
    Found {
        title: format!("Picture, {} \u{d7} {}", picture.width, picture.height),
        detail: format!("Put back on the clipboard  \u{b7}  {size}"),
        sign: Sign::Picture(picture.id),
        act: Act::Picture(picture.id),
        more: vec![
            (
                "Copy the words in it".to_string(),
                Act::Do(tools::Job::Read(picture.png.clone())),
            ),
            ("Forget it".to_string(), Act::ForgetPicture(picture.id)),
        ],
        ..Default::default()
    }
}

/// What is shown of a line beside the list, or in place of its icon.
#[derive(Clone)]
enum Shown {
    Picture(egui::TextureHandle),
    /// A moving one: its pictures, and until when each is seen, from the
    /// beginning.
    Moving(Arc<Vec<(egui::TextureHandle, f64)>>),
    Text(String),
}

/// The side of a small picture, and the most of a large one, in dots.
const SMALL: u32 = 60;
const LARGE: u32 = 560;

/// The most of a large one that moves, in dots, and how many pictures of a
/// moving one are kept.
const MOVING: u32 = 320;
const PICTURES: usize = 48;

/// How much of a file's text is shown, in bytes.
const SHOWN_TEXT: u64 = 3000;

/// A line's picture, small or large, or the beginning of its file's text;
/// kept with the surface it is drawn on. Made beside the drawing; until it
/// is there, there is none.
fn shown_of(context: &egui::Context, of: &Pictured, large: bool) -> Option<Shown> {
    use std::sync::Mutex;
    enum Read {
        Picture(egui::ColorImage),
        Moving(Vec<(egui::ColorImage, f64)>),
        Text(String),
    }
    type Made = Arc<Mutex<Option<Read>>>;
    let key = egui::Id::unique(("a line's picture", of, large));
    if let Some(known) = context.data(|data| data.get_temp::<Shown>(key)) {
        return Some(known);
    }
    let asked = context.data(|data| data.get_temp::<Made>(key));
    let Some(asked) = asked else {
        let made = Made::default();
        context.data_mut(|data| data.insert_temp(key, made.clone()));
        let (context, of) = (context.clone(), of.clone());
        let still = context
            .data(|data| data.get_temp(egui::Id::unique(STILL)))
            .unwrap_or(false);
        std::thread::spawn(move || {
            let moving = (!still).then(|| moving_in(&of, large)).flatten();
            let read = match moving {
                Some(pictures) => Some(Read::Moving(pictures)),
                None => match picture_in(&of, large) {
                    Some(picture) => Some(Read::Picture(picture)),
                    None if large => text_in(&of).map(Read::Text),
                    None => None,
                },
            };
            *made.lock().unwrap_or_else(|error| error.into_inner()) = read;
            context.request_repaint();
        });
        return None;
    };
    let read = asked
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()?;
    let load = |picture: egui::ColorImage| {
        context.load_texture("a line's picture", picture, egui::TextureOptions::LINEAR)
    };
    let shown = match read {
        Read::Picture(picture) => Shown::Picture(load(picture)),
        Read::Moving(pictures) => {
            let each = pictures.into_iter();
            Shown::Moving(Arc::new(
                each.map(|(one, until)| (load(one), until)).collect(),
            ))
        }
        Read::Text(text) => Shown::Text(text),
    };
    context.data_mut(|data| data.insert_temp(key, shown.clone()));
    Some(shown)
}

fn small_picture(context: &egui::Context, of: &Pictured) -> Option<egui::TextureHandle> {
    picture_now(context, &shown_of(context, of, false)?)
}

/// The picture to be seen now; a moving one asks to be drawn again when its
/// next is due.
fn picture_now(context: &egui::Context, shown: &Shown) -> Option<egui::TextureHandle> {
    match shown {
        Shown::Picture(picture) => Some(picture.clone()),
        Shown::Moving(pictures) => {
            let ends: Vec<f64> = pictures.iter().map(|(_, until)| *until).collect();
            let (at, left) = due(&ends, context.input(|input| input.time))?;
            context.request_repaint_after(std::time::Duration::from_secs_f64(left));
            Some(pictures[at].0.clone())
        }
        Shown::Text(_) => None,
    }
}

/// Which of some pictures is seen at a time, where each is until `ends`
/// and they begin again after the last; and how long it still is.
fn due(ends: &[f64], now: f64) -> Option<(usize, f64)> {
    let whole = *ends.last().filter(|whole| **whole > 0.0)?;
    let now = now.rem_euclid(whole);
    let at = ends.iter().position(|end| now < *end)?;
    Some((at, (ends[at] - now).max(0.005)))
}

/// Under this name the surface knows whether what moves is to stand still.
const STILL: &str = "the launcher's pictures stand still";

/// The bytes of a picture that is not too large to be read whole.
fn bytes_of(of: &Pictured) -> Option<Arc<Vec<u8>>> {
    match of {
        Pictured::Copied(id) => Some(gevrek_system::copied_pictures::of(*id)?.png),
        Pictured::File(file) => {
            // (A photograph, and not a whole map; what is no picture by
            // its name is not read whole.)
            image::ImageFormat::from_path(file).ok()?;
            if std::fs::metadata(file).ok()?.len() > 40 << 20 {
                return None;
            }
            Some(std::fs::read(file).ok()?.into())
        }
    }
}

/// As large as it is drawn: whole, or the middle of it where it is small.
/// (All of a wide one would be a thin line.)
fn sized(whole: image::DynamicImage, large: Option<u32>) -> egui::ColorImage {
    let made = match large {
        Some(most) if whole.width() > most || whole.height() > most => whole.thumbnail(most, most),
        Some(_) => whole,
        None => {
            let small = whole.thumbnail(4 * SMALL, 4 * SMALL);
            small.resize_to_fill(SMALL, SMALL, image::imageops::FilterType::Triangle)
        }
    };
    egui::ColorImage::from_rgba_unmultiplied(
        [made.width() as usize, made.height() as usize],
        &made.to_rgba8(),
    )
}

/// The pictures of a moving one (a GIF), each with when it ends, in
/// seconds. Of a long one some are left out, and the time stays what it is.
fn moving_in(of: &Pictured, large: bool) -> Option<Vec<(egui::ColorImage, f64)>> {
    use image::AnimationDecoder;
    if !matches!(of, Pictured::File(file)
        if file.extension().is_some_and(|end| end.eq_ignore_ascii_case("gif")))
    {
        return None;
    }
    let bytes = bytes_of(of)?;
    let frames = || {
        let read = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes[..]));
        read.map(|read| read.into_frames().map_while(Result::ok))
            .ok()
    };
    // (Counted first: the whole of a long one would take much memory.)
    let count = frames()?.take(2000).count();
    if count < 2 {
        return None;
    }
    let each = count.div_ceil(PICTURES);
    let mut all: Vec<(egui::ColorImage, f64)> = Vec::new();
    let mut ends = 0.0;
    for (at, frame) in frames()?.take(count).enumerate() {
        let (over, under) = frame.delay().numer_denom_ms();
        let lasts = f64::from(over) / f64::from(under.max(1)) / 1000.0;
        // (None at all, or next to none, is a tenth, as browsers have it.)
        ends += if lasts < 0.015 { 0.1 } else { lasts };
        if at % each == 0 {
            let whole = image::DynamicImage::ImageRgba8(frame.into_buffer());
            all.push((sized(whole, large.then_some(MOVING)), ends));
        } else if let Some(last) = all.last_mut() {
            last.1 = ends;
        }
    }
    Some(all)
}

fn picture_in(of: &Pictured, large: bool) -> Option<egui::ColorImage> {
    let whole = image::load_from_memory(&bytes_of(of)?).ok()?;
    Some(sized(whole, large.then_some(LARGE)))
}

/// The beginning of a file, where it is a text.
fn text_in(of: &Pictured) -> Option<String> {
    use std::io::Read;
    let Pictured::File(file) = of else {
        return None;
    };
    // (Not a pipe or a device, which may never end.)
    if !std::fs::metadata(file).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(file).ok()?;
    file.take(SHOWN_TEXT).read_to_end(&mut bytes).ok()?;
    // (The last letter may be cut.)
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if bytes.len() - error.valid_up_to() < 4 => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    let is_text = !text.contains('\0') && !text.trim().is_empty();
    is_text.then(|| text.replace('\t', "    "))
}

/// What a line has to show beside the list: its picture, its file, or a
/// copied text that is longer than a line.
fn beside(context: &egui::Context, entry: &Entry) -> Option<Shown> {
    if let Some(of) = entry.picture.as_ref().or(entry.file.as_ref()) {
        return shown_of(context, of, true);
    }
    let text = entry.copy.as_ref().filter(|_| entry.glyph.is_empty())?;
    let is_long = text.trim().contains('\n') || text.chars().nth(70).is_some();
    is_long.then(|| Shown::Text(text.chars().take(SHOWN_TEXT as usize).collect()))
}

/// The rest of the chosen line's name, where what is typed is its
/// beginning: shown after it, and taken with Tab.
fn rest_of(typed: &str, entry: &Entry) -> Option<String> {
    if typed.trim().is_empty() || entry.app.is_none() {
        return None;
    }
    let mut name = entry.title.chars();
    for letter in typed.chars() {
        if !name.next()?.to_lowercase().eq(letter.to_lowercase()) {
            return None;
        }
    }
    Some(name.collect()).filter(|rest: &String| !rest.is_empty())
}

/// What the tools ask of the system.
fn system() -> tools::System {
    use gevrek_system::{bluetooth, sound};
    use tools::{Switch, Switched};
    fn devices() -> Vec<Switched> {
        let mixer = sound::mixer();
        let of = |all: Vec<sound::Output>, detail: &str, by: fn(u32) -> Switch| {
            let detail = detail.to_string();
            all.into_iter().map(move |one| Switched {
                name: one.name,
                detail: detail.clone(),
                on: one.chosen,
                by: by(one.id),
            })
        };
        let mut found: Vec<Switched> = of(mixer.outputs, "To play on", Switch::Output).collect();
        found.extend(of(mixer.inputs, "To record from", Switch::Input));
        if let Some(bluetooth) = bluetooth::read() {
            found.push(Switched {
                name: "Bluetooth".to_string(),
                detail: if bluetooth.powered {
                    "Switch it off"
                } else {
                    "Switch it on"
                }
                .to_string(),
                on: bluetooth.powered,
                by: Switch::Radio(!bluetooth.powered),
            });
            if bluetooth.powered && bluetooth::can_connect() {
                found.extend(bluetooth.devices.into_iter().map(|one| {
                    Switched {
                        detail: if one.connected {
                            "Let it go"
                        } else {
                            "Connect it"
                        }
                        .to_string(),
                        on: one.connected,
                        by: Switch::Device(one.address, !one.connected),
                        name: one.name,
                    }
                }));
            }
        }
        found
    }
    fn switch(what: &Switch) -> Result<(), String> {
        let done = match what {
            Switch::Output(id) => sound::choose_output(*id),
            Switch::Input(id) => sound::choose_input(*id),
            Switch::Radio(on) => {
                bluetooth::set_power(*on);
                true
            }
            Switch::Device(address, on) => {
                bluetooth::connect(address, *on);
                true
            }
        };
        done.then_some(())
            .ok_or_else(|| "The system did not take it".to_string())
    }
    fn load() -> Vec<(String, String)> {
        use gevrek_system::status;
        // (The processor is told by what it did in between.)
        let mut before = None;
        status::load(&mut before);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut found = Vec::new();
        if let Some(load) = status::load(&mut before) {
            found.push(("Processor".to_string(), format!("{} %", load.processor)));
            found.push(("Memory".to_string(), format!("{} %", load.memory)));
        }
        if let Some(battery) = status::battery() {
            found.push(("Battery".to_string(), format!("{} %", battery.percent)));
        }
        found
    }
    fn installed() -> Vec<(String, String, String)> {
        #[cfg(any(windows, target_os = "linux"))]
        {
            let all = gevrek_system::installed::all().into_iter();
            all.map(|one| (one.name, one.detail, one.remove)).collect()
        }
        #[cfg(target_os = "macos")]
        {
            Vec::new()
        }
    }
    fn take_off(how: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            gevrek_system::installed::remove(how)
        }
        #[cfg(target_os = "linux")]
        {
            let words = gevrek_system::installed::remove(how)?;
            gevrek_launch::spots::in_terminal_to_read(&words)
        }
        #[cfg(target_os = "macos")]
        {
            Err(format!("{how} is not known here"))
        }
    }
    #[cfg(target_os = "linux")]
    fn opens(file: &std::path::Path) -> Vec<(String, String)> {
        let all = gevrek_system::default_apps::programs_for(file).into_iter();
        all.map(|one| (one.id, one.name)).collect()
    }
    #[cfg(target_os = "linux")]
    fn open_in(file: &std::path::Path, program: &str) -> Result<Vec<String>, String> {
        let how = gevrek_system::default_apps::opened_with(program, file)?;
        // (For one file there is one command.)
        let words = how.commands.into_iter().next().unwrap_or_default();
        Ok(match how.terminal {
            true => gevrek_launch::spots::terminal_for(&words),
            false => words,
        })
    }
    // (Windows has a list of its own for it, macOS its Finder.)
    #[cfg(not(target_os = "linux"))]
    fn opens(_: &std::path::Path) -> Vec<(String, String)> {
        Vec::new()
    }
    #[cfg(not(target_os = "linux"))]
    fn open_in(_: &std::path::Path, _: &str) -> Result<Vec<String>, String> {
        Err("It is opened by the system's own way here".to_string())
    }
    #[cfg(windows)]
    fn pressed(all: Vec<gevrek_system::controls::Control>) -> Vec<tools::Pressed> {
        let all = all.into_iter().map(|one| tools::Pressed {
            kind: one.kind as u8,
            path: one.path,
            keys: one.keys,
        });
        all.collect()
    }
    #[cfg(windows)]
    fn menu(window: &tools::Window) -> Vec<tools::Pressed> {
        pressed(gevrek_system::controls::menu(window.id))
    }
    #[cfg(windows)]
    fn tabs(window: &tools::Window) -> Vec<tools::Pressed> {
        pressed(gevrek_system::controls::tabs(window.id))
    }
    #[cfg(windows)]
    fn press(window: &tools::Window, what: &tools::Pressed) -> Result<(), String> {
        use gevrek_system::controls::{Control, Kind};
        let kinds = [Kind::Menu, Kind::Drawn, Kind::Tab];
        let kind = kinds.into_iter().find(|kind| *kind as u8 == what.kind);
        let control = Control {
            kind: kind.ok_or("It is not known what that is")?,
            path: what.path.clone(),
            keys: what.keys.clone(),
        };
        gevrek_system::controls::press(window.id, &control)
    }
    #[cfg(windows)]
    fn within(
        window: &tools::Window,
        menu: &tools::Pressed,
    ) -> Result<Vec<tools::Pressed>, String> {
        let title = menu.path.first().ok_or("It has no name")?;
        gevrek_system::controls::within(window.id, title).map(pressed)
    }
    // (Elsewhere no menu is listed by its title alone.)
    #[cfg(not(windows))]
    fn within(_: &tools::Window, _: &tools::Pressed) -> Result<Vec<tools::Pressed>, String> {
        Err("What is in it cannot be read here".to_string())
    }
    #[cfg(target_os = "linux")]
    use crate::accessible::{menu, press, tabs};
    // (macOS' windows are not asked.)
    #[cfg(target_os = "macos")]
    fn menu(_: &tools::Window) -> Vec<tools::Pressed> {
        Vec::new()
    }
    #[cfg(target_os = "macos")]
    use menu as tabs;
    #[cfg(target_os = "macos")]
    fn press(_: &tools::Window, _: &tools::Pressed) -> Result<(), String> {
        Err("Other programs' windows are not pressed here".to_string())
    }
    fn program(process: u32) -> Option<std::path::PathBuf> {
        #[cfg(windows)]
        {
            let path = gevrek_system::sound::program_of(process);
            (!path.is_empty()).then(|| path.into())
        }
        #[cfg(not(windows))]
        {
            std::fs::read_link(format!("/proc/{process}/exe")).ok()
        }
    }
    fn photo(
        photo: &tools::Photo,
        folder: &std::path::Path,
        stamp: &str,
    ) -> Result<std::path::PathBuf, String> {
        let frame = gevrek_system::camera::Frame {
            width: photo.width,
            height: photo.height,
            rgba: photo.rgba.clone(),
        };
        gevrek_system::camera::save(&frame, folder, stamp)
    }
    fn playing() -> Option<tools::Playing> {
        #[cfg(target_os = "linux")]
        let now = crate::media::playing()?;
        #[cfg(not(target_os = "linux"))]
        let now = gevrek_system::playing::playing(|_, _| false)?;
        Some(tools::Playing {
            title: now.title,
            artist: now.artist,
            plays: now.playing,
        })
    }
    fn sessions() -> Option<Vec<tools::Session>> {
        let state = gevrek_system::beacon::state_now()?;
        Some(sessions_of(state))
    }
    tools::System {
        devices,
        switch,
        words: gevrek_system::read_picture::words,
        load,
        installed,
        take_off,
        opens,
        open_in,
        menu,
        tabs,
        press,
        within,
        photo,
        playing,
        program,
        sessions,
        is_session: gevrek_system::beacon::is_session,
        show_session: gevrek_system::beacon::show,
        pane_window: gevrek_system::beacon::own_window,
        note_workflow: gevrek_system::workflows::noted,
        ready_workflow: gevrek_system::workflows::ready,
    }
}

/// Beacon's sessions, each with what its panes say.
fn sessions_of(state: gevrek_system::beacon::State) -> Vec<tools::Session> {
    let panes = state.panes;
    let of = |session: gevrek_system::beacon::Session| {
        let own = || panes.iter().filter(|pane| pane.session == session.name);
        tools::Session {
            windows: session.pids.clone(),
            shells: own()
                .map(|pane| tools::Shell {
                    pane: pane.id,
                    // (Often both are the same.)
                    words: match pane.about.contains(&pane.title) {
                        true => pane.about.clone(),
                        false => format!("{} {}", pane.title, pane.about).trim().to_string(),
                    },
                })
                .collect(),
            waits: own()
                .find(|pane| pane.status == "waiting")
                .map(|pane| pane.message.clone().unwrap_or_default()),
            busy: own().filter(|pane| pane.status == "busy").count(),
            name: session.name.clone(),
        }
    };
    state.sessions.into_iter().map(of).collect()
}

/// Copy the words in the next picture that is copied: a part of the screen
/// is being chosen.
pub fn read_next_picture(setting: tools::Setting, tell: impl FnOnce(News) + Send + 'static) {
    use gevrek_system::copied_pictures::all;
    use std::time::{Duration, Instant};
    let newest = || {
        all()
            .first()
            .map(|picture| (picture.id, picture.before.clone()))
    };
    let known = newest();
    std::thread::spawn(move || {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(60) {
            // (The history of the clipboard is a list with no line to who looks.)
            std::thread::sleep(Duration::from_millis(100));
            if newest() != known {
                if let Some(picture) = all().into_iter().next() {
                    work(tools::Job::Read(picture.png), setting, tell);
                }
                return;
            }
        }
    });
}

/// Copy the colour under the pointer once Ctrl is pressed.
#[cfg(windows)]
pub fn pick_colour(tell: impl Fn(News) + Send + 'static) {
    std::thread::spawn(move || {
        tell(News::Say {
            title: "Pick a colour".to_string(),
            text: "Point at it and press Ctrl; Escape leaves".to_string(),
            stays: false,
        });
        match gevrek_system::read_picture::colour_at_pointer() {
            Ok(colour) => tell(News::Copy(colour)),
            Err(why) => log::debug!("{why}"),
        }
    });
}

/// Remember what is copied by what the settings say.
pub fn remember_by(profile: &LauncherProfile) {
    gevrek_system::clipboard::set_rules(gevrek_system::clipboard::Rules {
        remembered: profile.copies.clamp(1, 1000) as usize,
        not: profile.copies_not.clone(),
        secrets: profile.copies_secrets,
        not_from: profile.copies_not_from.clone(),
        saved: profile.copies_saved,
    });
    #[cfg(windows)]
    expand_by(profile.expand);
}

/// Hear a key that is pressed twice and make Caps Lock four keys, or no
/// longer.
#[cfg(windows)]
pub fn keys_by(profile: &LauncherProfile, twice: impl FnMut() + Send + 'static) {
    use gevrek_model::settings::{DoubleTap, HyperAlone, HyperKey};
    use gevrek_system::hyper::{self, Listening, Wanted};
    use gevrek_system::hyper::{Alone, Held};
    use std::sync::Mutex;
    static KEPT: Mutex<(Wanted, Option<Listening>)> = Mutex::new((
        Wanted {
            twice: None,
            hyper: None,
        },
        None,
    ));
    let wanted = Wanted {
        twice: match profile.double_tap {
            DoubleTap::None => None,
            DoubleTap::Shift => Some(0x10),
            DoubleTap::Ctrl => Some(0x11),
            DoubleTap::Alt => Some(0x12),
        },
        hyper: profile.hyper.then_some(Held {
            key: match profile.hyper_key {
                HyperKey::CapsLock => 0x14,
                HyperKey::RightCtrl => 0xA3,
                HyperKey::RightAlt => 0xA5,
                HyperKey::RightShift => 0xA1,
                HyperKey::RightWin => 0x5C,
                HyperKey::ScrollLock => 0x91,
                HyperKey::Insert => 0x2D,
            },
            shift: profile.hyper_shift,
            alone: match profile.hyper_alone {
                HyperAlone::Itself => Alone::Itself,
                HyperAlone::Escape => Alone::Key(0x1B),
                HyperAlone::Nothing => Alone::Nothing,
            },
        }),
    };
    let mut kept = KEPT.lock().unwrap_or_else(|error| error.into_inner());
    if kept.0 == wanted {
        return;
    }
    // (The one before is let go of first: two would press the keys twice.)
    *kept = (wanted, None);
    if wanted != Wanted::default() {
        kept.1 = hyper::listen(wanted, twice);
    }
}

/// Replace the words of snippets while they are typed, or no longer.
#[cfg(windows)]
fn expand_by(wanted: bool) {
    use gevrek_launch::snippets;
    use gevrek_model::typed::Expander;
    use gevrek_system::typing::{self, Typed, Typing};
    use std::sync::Mutex;
    use std::time::{Duration, Instant, SystemTime};

    static KEPT: Mutex<Option<Typing>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|error| error.into_inner());
    if !wanted || kept.is_some() {
        if !wanted {
            *kept = None;
        }
        return;
    }
    let file = tools::snippets_file(&gevrek_model::paths::config_dir());
    let mut known: Vec<snippets::Snippet> = Vec::new();
    let mut expander = Expander::default();
    let mut read: Option<SystemTime> = None;
    let mut looked: Option<Instant> = None;
    *kept = typing::listen(move |typed| {
        // (The file is looked at now and then: a snippet may be new.)
        if looked.is_none_or(|at| at.elapsed() > Duration::from_secs(2)) {
            looked = Some(Instant::now());
            let changed = std::fs::metadata(&file)
                .and_then(|data| data.modified())
                .ok();
            if changed != read {
                read = changed;
                known = snippets::load(&file).unwrap_or_default();
                expander = Expander::new(known.iter().map(|one| one.keyword.as_str()));
            }
        }
        let found = match typed {
            Typed::Letter(letter) => expander.letter(letter),
            Typed::Back => {
                expander.back();
                None
            }
            Typed::Else => {
                expander.forget();
                None
            }
        };
        let Some(found) = found else {
            return;
        };
        if typing::in_password() {
            return;
        }
        let (text, back) = filled(&known[found.snippet].text, found.after);
        typing::put(found.erase, &text, back);
    });
}

/// A snippet's text as it is typed, with what was typed after its word, and
/// how far back the cursor goes then.
#[cfg(any(windows, target_os = "linux"))]
fn filled(text: &str, after: &str) -> (String, usize) {
    use gevrek_launch::snippets;
    let (text, back) = snippets::filled(
        text,
        &snippets::Fill {
            now: &jiff::ZonedDateTime::now(),
            clipboard: &gevrek_system::clipboard::newest(),
            selection: "",
            arguments: &[],
        },
    );
    let back = match back {
        0 => 0,
        back => back + after.len(),
    };
    (format!("{text}{after}"), back)
}

/// The word of a snippet was typed into a window, as the compositor told:
/// its text comes in its place, unless that is a password's field.
#[cfg(target_os = "linux")]
pub fn expand(fields: &[(String, String)], window: Option<tools::Window>) {
    let field = |wanted: &str| {
        let found = fields.iter().find(|(name, _)| name == wanted);
        found.map(|(_, value)| value.clone()).unwrap_or_default()
    };
    let (word, after) = (field("word"), field("after"));
    let Ok(erase) = field("erase").parse() else {
        return;
    };
    std::thread::spawn(move || {
        let file = tools::snippets_file(&gevrek_model::paths::config_dir());
        let known = gevrek_launch::snippets::load(&file).unwrap_or_default();
        let snippet = known.iter().find(|one| one.keyword == word);
        let secret = || window.is_some_and(|window| crate::accessible::in_password(&window));
        let Some(snippet) = snippet.filter(|_| !secret()) else {
            // (Nothing is typed: by that the compositor, which has the keys
            // wait for a text, knows that none comes.)
            gevrek_system::typing::put(0, "", 0);
            return;
        };
        let (text, back) = filled(&snippet.text, &after);
        gevrek_system::typing::put(erase, &text, back);
    });
}

/// Do what a tool said, beside the drawing, and tell what came of it.
pub fn work(job: tools::Job, setting: tools::Setting, tell: impl FnOnce(News) + Send + 'static) {
    std::thread::spawn(move || {
        let said = |title: String, text: String| News::Say {
            title,
            text,
            stays: false,
        };
        match job.run(&setting) {
            Ok(tools::Told::Nothing) => {}
            Ok(tools::Told::Say(title, text)) => tell(said(title, text)),
            Ok(tools::Told::Copy(text)) => tell(News::Copy(text)),
            Ok(tools::Told::Dispatch(command)) => tell(News::Dispatch(command.to_string())),
            Ok(tools::Told::Links(links, says)) => tell(News::Links(links, says)),
            Ok(tools::Told::Window(process)) => {
                tell(News::Dispatch(crate::panel::go_to_window_of(process)))
            }
            Err(why) => {
                log::warn!("the launcher's tools: {why}");
                tell(said("That did not work".to_string(), why));
            }
        }
    });
}

/// Put links from elsewhere into the configuration, and say what came of it.
pub fn take_links(
    shell: &mut impl crate::panel_menus::PanelShell,
    links: &[gevrek_model::settings::LauncherLink],
    says: String,
) -> String {
    let mut new = None;
    shell.change_configuration(&mut |config| {
        let count = config.desktop.shell.launcher.take_links(links);
        new = Some(count);
        count > 0
    });
    let of_links = match new {
        Some(new) => format!("{new} links are new; those whose word was taken were left"),
        None => "Its links need the window manager, which is not running".to_string(),
    };
    [says, of_links]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(". ")
}

/// Tell of every timer when it is due, for as long as the shell runs.
pub fn watch_timers(tell: impl Fn(News) + Send + 'static) {
    let file = gevrek_model::paths::state_dir().join("timers.json");
    tools::watch_timers(file, move |timer| {
        tell(News::Say {
            title: timer.label,
            text: "It is time".to_string(),
            stays: true,
        });
    });
}

/// What the launcher's drawing says was asked for.
#[derive(Debug, Default)]
pub struct Asked {
    /// Escape: put the launcher away.
    pub close: bool,
    /// This line was chosen (Enter, or a click on it).
    pub run: Option<Entry>,
    /// What was typed for it, to be learned (empty: it was chosen from
    /// the row, or out of an application's actions).
    pub typed: String,
    /// It was chosen with Shift+Enter: to be started inside gamescope
    /// (a game in a compositor of its own, with its own resolution).
    pub in_gamescope: bool,
    /// It was chosen with Ctrl+Enter, or with the other mouse button: to
    /// be started with an administrator's rights (Windows asks first).
    /// Only where that can be done: on Windows, for an application.
    pub elevated: bool,
    /// A line that copies was chosen with Ctrl+Enter: pasted at once into
    /// the window that gets the keyboard back.
    pub paste: bool,
    /// A file's line is being dragged away.
    pub drag: Option<std::path::PathBuf>,
}

/// The file or folder a line stands for, which can be dragged into another
/// window.
fn file_of(entry: &Entry) -> Option<std::path::PathBuf> {
    let place = match (&entry.open, &entry.picture) {
        (Some(place), _) => std::path::PathBuf::from(place),
        (_, Some(Pictured::File(file))) => file.clone(),
        _ => return None,
    };
    // (An address of a page is opened too, and is no file.)
    (place.is_absolute() && place.exists()).then_some(place)
}

/// The drag of a file out of the launcher, with a small sheet that follows
/// the pointer.
pub fn drag_of(
    file: &std::path::Path,
    palette: &theme::Palette,
    scale: f32,
) -> gevrek_shellkit::dnd::DragStart {
    use gevrek_shellkit::dnd::{DragImage, DragPayload, DragStart};
    let (width, height) = ((36.0 * scale) as u32, (46.0 * scale) as u32);
    let (paper, line) = (palette.control, palette.accent);
    let corner = (12.0 * scale) as u32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            // (Its upper right corner is folded away.)
            let cut = x + corner > width + y;
            let rim = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
            let fold = x + corner == width + y;
            let colour = if rim || fold { line } else { paper };
            let solid = if cut { 0 } else { 235 };
            rgba.extend_from_slice(&[colour.r(), colour.g(), colour.b(), solid]);
        }
    }
    let mut payload = DragPayload::files([file.to_string_lossy().into_owned()]);
    // (A list of what was found is no place to lose a file from: it is
    // copied, or a link to it is made.)
    payload.allowed.moving = false;
    DragStart {
        payload,
        image: Some(DragImage {
            width,
            height,
            rgba,
            hotspot: (width as i32 / 2, height as i32 / 2),
            scale,
        }),
    }
}

/// Whether the drag out of the launcher is over, and whether it was taken.
pub fn drag_ended(events: &[gevrek_shellkit::dnd::DragEvent]) -> Option<bool> {
    use gevrek_shellkit::dnd::{DragEvent, DragOutcome};
    events.iter().find_map(|event| match event {
        DragEvent::Ended { outcome } => Some(*outcome != DragOutcome::Cancelled),
        _ => None,
    })
}

/// Paste what was just put on the clipboard into the window that has the
/// keyboard once the launcher is gone. `tell` hears why not.
pub fn paste_soon(tell: impl FnOnce(News) + Send + 'static) {
    use std::time::Duration;
    std::thread::spawn(move || {
        // (The launcher goes, the window has the keyboard again, and the
        // clipboard is the new one.)
        std::thread::sleep(Duration::from_millis(250));
        #[cfg(any(windows, target_os = "macos"))]
        {
            // The Ctrl of Ctrl+Enter is let go first.
            for _ in 0..40 {
                if !gevrek_system::every_key::modifier_held() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            gevrek_system::every_key::press_chord(&[0x11, 0x56]);
            drop(tell);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            if !gevrek_system::typing::paste() {
                tell(News::Say {
                    title: "It is on the clipboard".to_string(),
                    text: "It could not be pasted at once".to_string(),
                    stays: false,
                });
            }
        }
    });
}

/// The command that starts the same program inside gamescope, filling
/// the display: `gamescope -f -- <program> <arguments>`. Nothing for a
/// command that starts no program.
// (gamescope is a Wayland program: only the Linux shell offers it.)
#[cfg(any(target_os = "linux", test))]
pub fn in_gamescope(command: &Value) -> Option<Value> {
    if command["command"].as_str() != Some("exec") {
        return None;
    }
    let program = command["program"]
        .as_str()
        .filter(|program| !program.is_empty())?;
    let mut args = vec![Value::from("-f"), Value::from("--"), Value::from(program)];
    args.extend(command["args"].as_array().into_iter().flatten().cloned());
    Some(serde_json::json!({"command": "exec", "program": "gamescope", "args": args}))
}

/// Whether gamescope is installed (a program of that name on the path).
// (gamescope is a Wayland program: only the Linux shell offers it.)
#[cfg(target_os = "linux")]
pub fn gamescope_is_there() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|folder| folder.join("gamescope").is_file())
    })
}

/// Draw the launcher and take in the keys: Escape, the arrows, Enter.
/// `hint` is what the empty field says can be typed; `icon` gives the
/// picture of a line that names an icon, when there is one by now.
pub fn draw(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    launcher: &mut Launcher,
    hint: &str,
    icon: &mut dyn FnMut(&egui::Context, &Entry) -> Option<egui::TextureHandle>,
) -> Asked {
    let context = ui.ctx().clone();
    let mut asked = Asked::default();
    let tint = launcher.tint;
    context.data_mut(|data| data.insert_temp(egui::Id::unique(STILL), launcher.still));
    let icon = &mut |context: &egui::Context, entry: &Entry| match &entry.picture {
        Some(of) => small_picture(context, of),
        None => icon(context, entry),
    };

    let pressed =
        |key: egui::Key| context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    // The row under the field: the applications started last, and what
    // is always there. Tab goes along it and back to the list (taken
    // here, before the toolkit moves its own focus with it).
    let recent = launcher.recent();
    static FIXED: LazyLock<Vec<(&str, Entry)>> = LazyLock::new(always_there);
    let fixed = &*FIXED;
    let cards = launcher.cards.clone();
    let row_len = recent.len() + fixed.len() + cards.len();
    let mut completed = None;
    if context.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)) {
        launcher.on_row = tabbed(launcher.on_row, row_len, true);
    } else if pressed(egui::Key::Tab) {
        // (A machine's name that is begun is completed first.)
        completed = launcher
            .remote
            .completed(&launcher.typed)
            .or_else(|| {
                let entry = launcher.entries().get(launcher.chosen).cloned()?;
                rest_of(&launcher.typed, &entry).map(|_| entry.title)
            })
            .filter(|_| launcher.on_row.is_none() && launcher.actions_of.is_none());
        if completed.is_none() {
            launcher.on_row = tabbed(launcher.on_row, row_len, false);
        }
    }
    if launcher.tools.ticks(&launcher.typed) {
        context.request_repaint_after(std::time::Duration::from_secs(1));
    }
    if !launcher.cards.is_empty() {
        // (A timer runs, and a piece ends.)
        context.request_repaint_after(std::time::Duration::from_secs(1));
    }
    if launcher.remote.waits() || launcher.tools.waits() {
        context.request_repaint_after(std::time::Duration::from_millis(150));
    }
    launcher.on_row = launcher.on_row.filter(|at| *at < row_len);
    if let Some(at) = launcher.on_row {
        // On the row: the arrows go along it, Enter presses the button,
        // Escape and the arrows up and down go back to the list.
        if pressed(egui::Key::ArrowRight) {
            launcher.on_row = Some((at + 1).min(row_len - 1));
        }
        if pressed(egui::Key::ArrowLeft) {
            launcher.on_row = Some(at.saturating_sub(1));
        }
        if pressed(egui::Key::Escape)
            || context.input(|input| {
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowUp)
            })
        {
            launcher.on_row = None;
        }
    }
    // Escape from an application's actions goes back to the list first.
    if pressed(egui::Key::Escape) && !launcher.close_actions() {
        asked.close = true;
    }
    // The right arrow on an application that can be started to do other
    // things lists them; the left arrow goes back. (Otherwise the arrows
    // are the field's, to move in what is typed.)
    let right = context.input(|input| input.key_pressed(egui::Key::ArrowRight))
        && launcher
            .entries()
            .get(launcher.chosen)
            .is_some_and(|entry| entry.more)
        && pressed(egui::Key::ArrowRight);
    if (launcher.actions_of.is_some() || launcher.others_of.is_some())
        && pressed(egui::Key::ArrowLeft)
    {
        launcher.close_actions();
    }
    // Reserve navigation and submission before TextEdit sees them, but
    // resolve them against the text it produces in this very frame.
    let down = pressed(egui::Key::ArrowDown);
    let up = pressed(egui::Key::ArrowUp);
    let next = pressed(egui::Key::PageDown);
    let previous = pressed(egui::Key::PageUp);
    let gamescope =
        context.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter));
    let ctrl_enter =
        context.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter));
    let enter = pressed(egui::Key::Enter);
    // Only the field and its row, until something is typed or the arrows
    // ask for the list. (The surface keeps its size: a field that jumps
    // while one types is worse than an empty room under it.)
    launcher.opened |= down || next || !launcher.typed.is_empty();
    let small = launcher.profile.compact && !launcher.opened;
    let frame = egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border_strong()))
        .corner_radius(14)
        .inner_margin(14);
    let mut asked_elsewhere = false;
    let around = if small { egui::Frame::NONE } else { frame };
    let card = egui::CentralPanel::default().frame(around).show(ui, |ui| {
        let inside = |ui: &mut egui::Ui| {
            // The field has the keyboard from the first key on:
            // asked for before it is drawn, not after.
            let field_id = egui::Id::unique("gevrek launcher field");
            ui.memory_mut(|memory| memory.request_focus(field_id));
            let field = egui::Frame::new()
                .fill(palette.control)
                .corner_radius(9)
                .inner_margin(egui::Margin::symmetric(11, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(theme::icons::MAGNIFYING_GLASS)
                                .size(19.0)
                                .color(palette.accent_fg()),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut launcher.typed)
                                .id(field_id)
                                .hint_text(hint)
                                .font(egui::FontId::proportional(17.0))
                                .desired_width(f32::INFINITY)
                                .align(egui::Align2::LEFT_CENTER)
                                .frame(egui::Frame::NONE),
                        )
                    })
                    .inner
                })
                .inner;
            if field.changed() {
                context.request_repaint();
                launcher.actions_of = None;
                launcher.others_of = None;
                launcher.armed = None;
                launcher.on_row = None;
                launcher.by_hand = true;
            } else if right {
                launcher.open_actions();
            }
            launcher.look(&context);
            launcher.refresh();
            let cards = launcher.cards.clone();
            let results = &mut launcher.results;
            let count = results.hits.len();
            results.wheel += context.input(|i| {
                i.events
                    .iter()
                    .map(|event| match event {
                        egui::Event::MouseWheel { unit, delta, .. } => {
                            crate::panel::notches(*unit, delta.y)
                        }
                        _ => 0.0,
                    })
                    .sum::<f32>()
            });
            let scroll = results.wheel.trunc();
            results.wheel = results.wheel.fract();
            if down || up || next || previous || scroll != 0.0 {
                launcher.on_row = None;
                if next || scroll < 0.0 {
                    launcher.turn_page(1);
                } else if previous || scroll > 0.0 {
                    launcher.turn_page(-1);
                } else {
                    launcher.step(if down { 1 } else { -1 });
                }
            }
            ui.add_space(2.0);
            // The row: started last at the left, always there at the right.
            let side = 36.0;
            let mut over = None;
            let mut page = 0;
            let button = |ui: &mut egui::Ui,
                          index: usize,
                          entry: &Entry,
                          sign: Option<&str>,
                          picture: Option<egui::TextureHandle>|
             -> egui::Response {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
                let on = launcher.on_row == Some(index);
                if on || response.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        9.0,
                        if on {
                            theme::mix(palette.surface, palette.accent, 0.22)
                        } else {
                            palette.control_hover()
                        },
                    );
                }
                if on {
                    ui.painter().rect_stroke(
                        rect,
                        9.0,
                        egui::Stroke::new(1.5, palette.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                let place = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
                match (picture, sign) {
                    (Some(texture), _) => {
                        let whole =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        ui.painter()
                            .image(texture.id(), place, whole, egui::Color32::WHITE);
                    }
                    (None, Some(sign)) => {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            sign,
                            egui::FontId::proportional(20.0),
                            if on { palette.text } else { palette.muted },
                        );
                    }
                    (None, None) => fallback_icon(ui, place, entry, palette, tint),
                }
                response.on_hover_text(&entry.title)
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.set_height(side);
                if recent.is_empty() {
                    ui.label(
                        egui::RichText::new("Recent apps appear here")
                            .size(12.0)
                            .color(palette.faint),
                    );
                }
                for (index, entry) in recent.iter().enumerate() {
                    let picture = (!entry.icon.is_empty())
                        .then(|| icon(&context, entry))
                        .flatten();
                    let pressed = button(ui, index, entry, None, picture);
                    if pressed.clicked() {
                        over = Some(entry.clone());
                    }
                    // (The other button: with an administrator's rights.)
                    if cfg!(target_os = "windows") && pressed.secondary_clicked() {
                        over = Some(entry.clone());
                        asked.elevated = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // (Drawn from the right: the last first.)
                    for (offset, (sign, entry)) in fixed.iter().enumerate().rev() {
                        if button(ui, recent.len() + offset, entry, Some(sign), None).clicked() {
                            over = Some(entry.clone());
                        }
                    }
                    let offset = launcher.results.offset;
                    ui.add_space(8.0);
                    let lines = launcher.lines();
                    if count > lines && !small {
                        if ui
                            .add_enabled(
                                offset + lines < count,
                                egui::Button::new(theme::icons::CARET_RIGHT),
                            )
                            .on_hover_text("Next page (Page Down)")
                            .clicked()
                        {
                            page = 1;
                        }
                        ui.label(
                            egui::RichText::new(format!(
                                "{}-{} / {}",
                                offset + 1,
                                (offset + lines).min(count),
                                count
                            ))
                            .size(12.0)
                            .color(palette.muted),
                        );
                        if ui
                            .add_enabled(offset != 0, egui::Button::new(theme::icons::CARET_LEFT))
                            .on_hover_text("Previous page (Page Up)")
                            .clicked()
                        {
                            page = -1;
                        }
                    }
                });
            });
            if page != 0 {
                launcher.on_row = None;
                launcher.turn_page(page);
            }
            let entries = launcher.entries();
            let listed = launcher.actions_of.is_none() && launcher.others_of.is_none();
            let now = entries
                .get(launcher.chosen)
                .filter(|_| launcher.on_row.is_none());
            // What is typed goes on as the chosen line's name (Tab).
            if let Some(rest) = now
                .filter(|_| listed)
                .and_then(|entry| rest_of(&launcher.typed, entry))
            {
                let font = egui::FontId::proportional(17.0);
                let wide = ui.painter().layout_no_wrap(
                    launcher.typed.clone(),
                    font.clone(),
                    palette.faint,
                );
                let at = field.rect.left_center() + egui::vec2(wide.size().x, 0.0);
                if at.x + 40.0 < field.rect.right() {
                    ui.painter().with_clip_rect(field.rect).text(
                        at,
                        egui::Align2::LEFT_CENTER,
                        rest,
                        font,
                        palette.faint,
                    );
                }
            }
            let shown = now
                .filter(|_| !small)
                .and_then(|entry| beside(&context, entry));
            if (enter || gamescope || ctrl_enter) && !asked.close && asked.run.is_none() {
                asked.run = match launcher.on_row {
                    Some(at) if at < recent.len() => Some(recent[at].clone()),
                    Some(at) => match fixed.get(at - recent.len()) {
                        Some((_, entry)) => Some(entry.clone()),
                        None => cards.get(at - recent.len() - fixed.len()).cloned(),
                    },
                    // (A line that is not shown is not chosen.)
                    None if small => None,
                    None => entries.get(launcher.chosen).cloned(),
                };
                asked.in_gamescope = gamescope;
                let copies = asked.run.as_ref().map(|entry| entry.copy.is_some());
                asked.elevated = cfg!(windows) && ctrl_enter && copies == Some(false);
                asked.paste = ctrl_enter && copies == Some(true);
                if listed && launcher.on_row.is_none() {
                    asked.typed.clone_from(&launcher.typed);
                }
            }
            if over.is_some() {
                asked.run = over;
            }
            if !small {
                ui.separator();
            }
            if !small && !cards.is_empty() {
                let on = launcher
                    .on_row
                    .and_then(|at| at.checked_sub(recent.len() + fixed.len()));
                if let Some(at) = draw_cards(ui, palette, &cards, on) {
                    asked.run = Some(cards[at].clone());
                }
            }
            let room = ui.available_rect_before_wrap();
            let wide = match &shown {
                // (The camera's picture is what one looks at: larger.)
                _ if launcher.live.is_some() && !small => {
                    let mut right = room;
                    *right.left_mut() += room.width() * 0.4;
                    if let Some(live) = &launcher.live {
                        draw_live(ui, palette, &live.texture, right);
                    }
                    room.width() * 0.4 - 10.0
                }
                Some(shown) => {
                    let right = egui::Rect::from_min_max(
                        egui::pos2(room.left() + room.width() * 0.56, room.top()),
                        room.max,
                    );
                    draw_beside(ui, palette, shown, right);
                    room.width() * 0.56 - 10.0
                }
                None => room.width(),
            };
            let lines = if small { &[][..] } else { &entries[..] };
            for (index, entry) in lines.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(wide, 42.0), egui::Sense::click_and_drag());
                // (While Tab is on the row, the list's choice is not the
                // one Enter takes: it is shown fainter.)
                let chosen = index == launcher.chosen;
                if chosen && launcher.on_row.is_some() {
                    ui.painter().rect_filled(rect, 8.0, palette.control);
                } else if chosen {
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        theme::mix(palette.surface, palette.accent, 0.22),
                    );
                    let rail = egui::Rect::from_center_size(
                        rect.left_center() + egui::vec2(2.0, 0.0),
                        egui::vec2(3.0, 22.0),
                    );
                    ui.painter().rect_filled(rail, 2.0, palette.accent);
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 8.0, palette.control_hover());
                }
                let picture = (!entry.icon.is_empty())
                    .then(|| icon(&context, entry))
                    .flatten();
                let icon_place = egui::Rect::from_center_size(
                    rect.left_center() + egui::vec2(26.0, 0.0),
                    egui::vec2(30.0, 30.0),
                );
                match &picture {
                    Some(texture) => {
                        let whole =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        ui.painter().image(
                            texture.id(),
                            icon_place,
                            whole,
                            tint.filter(|_| entry.picture.is_none())
                                .unwrap_or(egui::Color32::WHITE),
                        );
                    }
                    None => fallback_icon(ui, icon_place, entry, palette, tint),
                }
                // It has a window open: a dot under its icon.
                if entry.running {
                    ui.painter().circle_filled(
                        icon_place.center_bottom() + egui::vec2(0.0, 3.0),
                        2.0,
                        palette.accent,
                    );
                }
                let end = if entry.more {
                    32.0
                } else if chosen {
                    72.0
                } else {
                    12.0
                };
                let label = |text: &str, size, colour, y| {
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        text.to_string(),
                        egui::FontId::proportional(size),
                        colour,
                    );
                    job.wrap.max_width = (rect.width() - 52.0 - end).max(1.0);
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    let galley = ui.painter().layout_job(job);
                    let pos = rect.left_center() + egui::vec2(52.0, y - galley.size().y / 2.0);
                    ui.painter().galley(pos, galley, colour);
                };
                label(
                    &entry.title,
                    16.0,
                    palette.text,
                    if entry.detail.is_empty() { 0.0 } else { -8.0 },
                );
                if !entry.detail.is_empty() {
                    label(&entry.detail, 12.0, palette.muted, 10.0);
                }
                if chosen && !entry.more && launcher.on_row.is_none() {
                    ui.painter().text(
                        rect.right_center() - egui::vec2(14.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        if launcher.armed.as_ref() == Some(entry) {
                            "Enter again"
                        } else if entry.copy.is_some() {
                            "Copy"
                        } else if entry.act == Some(Act::Nothing) {
                            ""
                        } else {
                            "Enter"
                        },
                        egui::FontId::proportional(12.0),
                        palette.text,
                    );
                }
                // More that it can be started to do: the right arrow.
                if entry.more {
                    ui.painter().text(
                        rect.right_center() - egui::vec2(14.0, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        gevrek_ui::theme::icons::CARET_RIGHT,
                        egui::FontId::proportional(14.0),
                        if chosen { palette.text } else { palette.faint },
                    );
                }
                if response.hovered()
                    && response
                        .ctx
                        .input(|input| input.pointer.delta() != egui::Vec2::ZERO)
                {
                    launcher.chosen = index;
                }
                if response.clicked() {
                    if entry.more
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|pos| pos.x >= rect.right() - 40.0)
                    {
                        launcher.chosen = index;
                        launcher.on_row = None;
                        launcher.open_actions();
                    } else {
                        asked.run = Some(entry.clone());
                        if listed {
                            asked.typed.clone_from(&launcher.typed);
                        }
                    }
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    asked.drag = file_of(entry);
                }
                if cfg!(target_os = "windows") && response.secondary_clicked() {
                    asked.run = Some(entry.clone());
                    asked.elevated = true;
                }
            }
            if entries.is_empty() && !small {
                ui.add_space(64.0);
                ui.vertical_centered(|ui| {
                    let remote = launcher.remote.named(&launcher.typed);
                    let remote = remote.map(|(machine, _)| launcher.remote.nothing(machine));
                    let (title, tip) = match launcher.typed.trim_start().chars().next() {
                        _ if remote.is_some() => remote
                            .as_ref()
                            .map_or(("", ""), |(title, tip)| (title.as_str(), tip.as_str())),
                        Some('@') => (
                            "No matching windows",
                            "Search by window title or application name.",
                        ),
                        Some('?') => (
                            "No key and no lesson for that",
                            "Try another word for it, or ? alone for all there are.",
                        ),
                        Some('>') => (
                            "No matching commands",
                            "Type > alone to browse all commands.",
                        ),
                        Some(':') => (
                            "No matching clipboard items",
                            "Type : alone to browse available items.",
                        ),
                        _ => (
                            "No matching applications or windows",
                            "Try fewer letters, or / for all that can be typed.",
                        ),
                    };
                    ui.label(egui::RichText::new(title).size(17.0).color(palette.text));
                    ui.add(egui::Label::new(egui::RichText::new(tip).color(palette.muted)).wrap());
                });
            }
            // The photo is the picture there is now.
            if let Some(Act::Do(tools::Job::Photo(photo))) =
                asked.run.as_mut().and_then(|entry| entry.act.as_mut())
            {
                if let Some(live) = &launcher.live {
                    *photo = tools::Photo {
                        width: live.frame.width,
                        height: live.frame.height,
                        rgba: live.frame.rgba.clone(),
                    };
                }
            }
            // An answer that is copied is found again (`sums`), and where a
            // window stood.
            if let Some(entry) = &asked.run {
                if let Some(act) = &entry.act {
                    launcher.tools.chosen(act, &entry.title);
                }
                let answers = answers_of(launcher);
                if let Some((question, text)) = answers
                    .into_iter()
                    .find(|(_, text)| entry.copy.as_ref() == Some(text))
                {
                    tools::remember_sum(&question, &text);
                }
            }
            // A line that only tells something does nothing, and one that
            // cannot be taken back is chosen twice.
            if let Some(entry) = asked
                .run
                .take_if(|entry| entry.act == Some(Act::Nothing) || entry.sure)
            {
                if entry.sure && launcher.armed.as_ref() == Some(&entry) {
                    asked.run = Some(entry);
                } else {
                    launcher.armed = entry.sure.then_some(entry);
                    context.request_repaint();
                }
            }
            // A line that only says what to type: into the field with it,
            // the cursor after it.
            let types = asked.run.as_ref().and_then(|entry| entry.types.clone());
            if let Some(types) = completed.or(types) {
                asked = Asked::default();
                let end = egui::text::CCursor::new(types.chars().count());
                let mut field = egui::TextEdit::load_state(&context, field_id).unwrap_or_default();
                field
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                field.store(&context, field_id);
                launcher.typed = types;
                launcher.by_hand = true;
                context.request_repaint();
            }
        };
        if small {
            let drawn = frame.show(ui, inside).response.rect;
            // (A press under it is a press elsewhere.)
            let elsewhere = context.input(|input| {
                let at = input.pointer.interact_pos();
                input.pointer.any_pressed() && at.is_some_and(|at| !drawn.contains(at))
            });
            asked_elsewhere = elsewhere;
        } else {
            inside(ui);
        }
    });
    crate::coach::ring_within(ui, card.response.rect, 14);
    asked.close |= asked_elsewhere;
    asked
}

/// The camera's picture, as a mirror shows it.
fn draw_live(
    ui: &egui::Ui,
    palette: &theme::Palette,
    picture: &egui::TextureHandle,
    room: egui::Rect,
) {
    let size = picture.resolution_vec2();
    let scale = (room.width() / size.x).min(room.height() / size.y);
    let place = egui::Align2::CENTER_TOP.align_size_within_rect(size * scale, room);
    let mirrored = egui::Rect::from_min_max(egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0));
    egui::Image::new((picture.id(), place.size()))
        .uv(mirrored)
        .corner_radius(9)
        .paint_at(ui, place);
    ui.painter().rect_stroke(
        place,
        9.0,
        egui::Stroke::new(1.0, palette.border_strong()),
        egui::StrokeKind::Inside,
    );
}

/// The cards beside each other, in the room of one line; which of them was
/// pressed. `on`: the one that Tab went to.
fn draw_cards(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    cards: &[Entry],
    on: Option<usize>,
) -> Option<usize> {
    const BETWEEN: f32 = 8.0;
    let (room, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), egui::Sense::hover());
    let count = cards.len() as f32;
    let wide = (room.width() - BETWEEN * (count - 1.0)) / count;
    let mut pressed = None;
    for (at, card) in cards.iter().enumerate() {
        let left = room.left() + at as f32 * (wide + BETWEEN);
        let place = egui::Rect::from_min_size(egui::pos2(left, room.top()), egui::vec2(wide, 42.0));
        let response = ui.interact(
            place,
            ui.scope_id().with(("card", at)),
            egui::Sense::click(),
        );
        let fill = match on == Some(at) {
            true => theme::mix(palette.surface, palette.accent, 0.22),
            false if response.hovered() => palette.control_hover(),
            false => palette.control,
        };
        ui.painter().rect_filled(place, 8.0, fill);
        if on == Some(at) {
            let line = egui::Stroke::new(1.5, palette.accent);
            ui.painter()
                .rect_stroke(place, 8.0, line, egui::StrokeKind::Inside);
        }
        ui.painter().text(
            place.left_center() + egui::vec2(18.0, 0.0),
            egui::Align2::CENTER_CENTER,
            card.sign.unwrap_or(theme::icons::INFO),
            egui::FontId::proportional(17.0),
            palette.accent_fg(),
        );
        for (text, size, colour, down) in [
            (&card.title, 13.5, palette.text, -8.0),
            (&card.detail, 11.0, palette.muted, 9.0),
        ] {
            let font = egui::FontId::proportional(size);
            let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), font, colour);
            job.wrap.max_width = (wide - 42.0).max(1.0);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let galley = ui.painter().layout_job(job);
            let at = place.left_center() + egui::vec2(34.0, down - galley.size().y / 2.0);
            ui.painter().galley(at, galley, colour);
        }
        let response = response.on_hover_text(format!("{}\n{}", card.title, card.detail));
        if response.clicked() {
            pressed = Some(at);
        }
    }
    pressed
}

/// What the chosen line has to show, in the room beside the list.
fn draw_beside(ui: &egui::Ui, palette: &theme::Palette, shown: &Shown, room: egui::Rect) {
    ui.painter().rect_filled(room, 9.0, palette.control);
    let inner = room.shrink(10.0);
    match shown {
        Shown::Picture(_) | Shown::Moving(_) => {
            let Some(picture) = picture_now(ui.ctx(), shown) else {
                return;
            };
            let size = picture.resolution_vec2();
            let scale = (inner.width() / size.x)
                .min(inner.height() / size.y)
                .min(1.0);
            let place = egui::Rect::from_center_size(inner.center(), size * scale);
            let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter()
                .image(picture.id(), place, whole, egui::Color32::WHITE);
        }
        Shown::Text(text) => {
            let text = ui.painter().layout(
                text.clone(),
                egui::FontId::proportional(12.5),
                palette.muted,
                inner.width(),
            );
            ui.painter()
                .with_clip_rect(inner)
                .galley(inner.min, text, palette.muted);
        }
    }
}

/// The command that starts an application: its program and arguments, in
/// the terminal when it asks for one.
pub fn start_command(app: &App, terminal: &str) -> Value {
    let mut words = app.command.clone();
    if app.terminal && !words.is_empty() {
        let mut wrapped = vec![terminal.to_string(), "-e".to_string()];
        wrapped.append(&mut words);
        words = wrapped;
    }
    // An application that is only started over the bus has no command.
    let Some((program, args)) = words.split_first() else {
        return Value::Null;
    };
    serde_json::json!({"command": "exec", "program": program, "args": args})
}

/// What the shell can be told to do, but for what makes sense only from a
/// key: the launcher itself, the switcher that a key holds open, and the
/// steps of the tutorial.
fn shell_actions() -> impl Iterator<Item = Entry> {
    use gevrek_model::command::ShellAction;
    ShellAction::ALL
        .into_iter()
        .filter(|action| {
            !matches!(
                action,
                ShellAction::Launcher
                    | ShellAction::WindowSwitcher
                    | ShellAction::TutorialNext
                    | ShellAction::TutorialBack
                    | ShellAction::TutorialLeave
            ) && (cfg!(target_os = "linux") || *action != ShellAction::ShareOther)
        })
        .map(|action| {
            let (title, detail) = match action {
                ShellAction::Tutorial => (
                    "Tutorial",
                    "Learn gevrek by doing: begin, or go on where it was left",
                ),
                ShellAction::Welcome => (
                    "Welcome",
                    "The window of the first start: the setup and the tour",
                ),
                ShellAction::ShareOther => (
                    action.display_name(),
                    "Another window or display in a screen share that runs",
                ),
                _ => (action.display_name(), ""),
            };
            Entry {
                title: title.to_string(),
                detail: detail.to_string(),
                command: serde_json::json!({"command": "shell", "action": action}),
                sure: action == ShellAction::Logout,
                ..Default::default()
            }
        })
}

/// Everything gevrek can be told to do that needs nothing said with it.
static COMMANDS: LazyLock<Vec<Entry>> = LazyLock::new(commands);

fn commands() -> Vec<Entry> {
    let Some(node) = gevrek_schema::schema().at("/desktop/bindings/0/command") else {
        return Vec::new();
    };
    let gevrek_schema::Kind::Union(variants) = node.kind() else {
        return Vec::new();
    };
    variants
        .iter()
        .filter(|variant| match &variant.shape {
            gevrek_schema::VariantShape::Word => true,
            gevrek_schema::VariantShape::Tagged { fields, .. } => {
                fields.iter().all(|field| !field.required)
            }
            gevrek_schema::VariantShape::Wrapped(_) => false,
        })
        .filter(|variant| variant.name != "exec")
        .map(|variant| Entry {
            title: gevrek_schema::title(variant.name),
            detail: variant.description.lines().next().unwrap_or("").to_string(),
            command: variant.blank(),
            app: None,
            icon: String::new(),
            copy: None,
            ..Default::default()
        })
        // What the shell does: found by its name, whatever keys a person
        // has for it.
        .chain(shell_actions())
        .collect()
}

/// What was copied is one list for the program: a test that fills it, or
/// counts what is in it, is alone with it while this is held.
#[cfg(test)]
pub(crate) fn copied_alone() -> std::sync::MutexGuard<'static, ()> {
    static COPIED: std::sync::Mutex<()> = std::sync::Mutex::new(());
    COPIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_started_inside_gamescope_by_its_own_command() {
        let command = serde_json::json!({"command": "exec", "program": "/usr/bin/supertux2", "args": ["--fullscreen"]});
        assert_eq!(
            in_gamescope(&command),
            Some(
                serde_json::json!({"command": "exec", "program": "gamescope",
                "args": ["-f", "--", "/usr/bin/supertux2", "--fullscreen"]})
            )
        );
        // What starts no program is left as it is.
        assert_eq!(
            in_gamescope(&serde_json::json!({"command": "focus_window"})),
            None
        );
        assert_eq!(
            in_gamescope(&serde_json::json!({"command": "exec", "program": ""})),
            None
        );
        assert_eq!(in_gamescope(&Value::Null), None);
    }
    use std::path::PathBuf;

    #[test]
    fn an_application_of_the_bus_is_started_there_and_keeps_its_command_for_else() {
        use gevrek_system::apps::AppAction;
        let mut calculator = app("Calculator", &["gnome-calculator"], false);
        calculator.id = "org.gnome.Calculator".to_string();
        calculator.dbus_activatable = true;
        calculator.actions = vec![AppAction {
            id: "new".to_string(),
            name: "New Window".to_string(),
            command: Vec::new(),
        }];
        let mut launcher = Launcher::new(vec![calculator, app("Files", &["files"], false)], "foot");
        launcher.typed = "calc".to_string();
        let entries = launcher.entries();
        assert_eq!(
            entries[0].activate,
            Some(Activation {
                app: "org.gnome.Calculator".to_string(),
                action: None
            })
        );
        assert_eq!(entries[0].command["program"], "gnome-calculator");
        launcher.typed = "files".to_string();
        assert_eq!(launcher.entries()[0].activate, None);
        // An action without a command of its own has only the bus.
        launcher.actions_of = Some("org.gnome.Calculator".to_string());
        let actions = launcher.entries();
        assert_eq!(
            actions[0]
                .activate
                .as_ref()
                .and_then(|activation| activation.action.as_deref()),
            Some("new")
        );
        assert!(actions[0].command.is_null());
    }

    fn app(name: &str, command: &[&str], terminal: bool) -> App {
        App {
            id: name.to_lowercase(),
            name: name.to_string(),
            generic_name: String::new(),
            comment: format!("{name} does things"),
            keywords: Vec::new(),
            icon: String::new(),
            command: command.iter().map(|word| word.to_string()).collect(),
            terminal,
            dbus_activatable: false,
            wm_class: String::new(),
            directory: None,
            entry: PathBuf::new(),
            actions: Vec::new(),
        }
    }

    #[test]
    fn an_applications_actions_are_listed_in_its_place_and_left_again() {
        use gevrek_system::apps::AppAction;
        let mut browser = app("Browser", &["browser"], false);
        browser.actions = vec![
            AppAction {
                id: "new".to_string(),
                name: "New Window".to_string(),
                command: vec!["browser".to_string(), "--new-window".to_string()],
            },
            AppAction {
                id: "private".to_string(),
                name: "New Private Window".to_string(),
                command: vec!["browser".to_string(), "--private".to_string()],
            },
        ];
        let mut launcher = Launcher::new(vec![app("Editor", &["editor"], false), browser], "term");
        launcher.typed = "brow".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].title, "Browser");
        assert!(entries[0].more, "it has more it can be started to do");
        // An application without actions has no list to open.
        launcher.typed = "edit".to_string();
        assert!(!launcher.entries()[0].more && !launcher.open_actions());

        launcher.typed = "brow".to_string();
        assert!(launcher.open_actions());
        let actions = launcher.entries();
        let titles: Vec<&str> = actions.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(titles, ["New Window", "New Private Window"]);
        assert_eq!(actions[1].detail, "Browser");
        assert_eq!(
            actions[1].command,
            serde_json::json!({"command": "exec", "program": "browser", "args": ["--private"]})
        );
        assert_eq!(
            actions[1].app.as_deref(),
            Some("browser"),
            "counted as a start of it"
        );
        // Back: the list again, the choice on the application.
        assert!(launcher.close_actions());
        assert_eq!(launcher.entries()[launcher.chosen].title, "Browser");
        assert!(!launcher.close_actions());
    }

    #[test]
    fn what_is_typed_finds_applications_and_after_a_mark_commands() {
        let mut launcher = Launcher::new(
            vec![
                app("Firefox", &["firefox"], false),
                app("Files", &["nautilus", "--new-window"], false),
            ],
            "foot",
        );
        launcher.typed = "fire".to_string();
        let entries = launcher.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Firefox");
        assert_eq!(
            entries[0].command,
            serde_json::json!({"command": "exec", "program": "firefox", "args": []})
        );
        launcher.typed = "> quit".to_string();
        let entries = launcher.entries();
        assert!(
            entries
                .iter()
                .any(|entry| entry.command == serde_json::json!({"command": "quit"})),
            "{entries:?}"
        );
        // A command that needs something said with it is not offered here.
        launcher.typed = ">".to_string();
        COMMANDS.iter().for_each(|entry| {
            let read: Result<gevrek_model::command::DispatchCommand, _> =
                serde_json::from_value(entry.command.clone());
            assert!(
                read.is_ok(),
                "{} is not a whole command: {}",
                entry.title,
                entry.command
            );
        });
        assert!(COMMANDS.len() > 20);
    }

    #[test]
    fn an_application_for_the_terminal_is_started_in_one() {
        let command = start_command(&app("htop", &["htop", "-d", "5"], true), "foot");
        assert_eq!(
            command,
            serde_json::json!({"command": "exec", "program": "foot", "args": ["-e", "htop", "-d", "5"]})
        );
        let plain = start_command(&app("Files", &["nautilus", "--new-window"], false), "foot");
        assert_eq!(plain["args"], serde_json::json!(["--new-window"]));
    }

    #[test]
    fn what_is_started_often_comes_first_and_open_windows_are_offered() {
        let apps = vec![
            app("Files", &["nautilus"], false),
            app("Firefox", &["firefox"], false),
            app("Figma", &["figma"], false),
        ];
        let folder = std::env::temp_dir().join(format!("gevrek-launcher-{}", std::process::id()));
        let path = folder.join("usage.json");
        let mut usage = Usage::load(&path);
        assert_eq!(usage.count("firefox"), 0);
        for _ in 0..3 {
            usage.bump("firefox", &path);
        }
        assert_eq!(Usage::load(&path).count("firefox"), 3, "it is written down");
        let windows = vec![
            Open {
                id: 7,
                title: "Budget 2026 - Files".to_string(),
                class: "org.gnome.Nautilus".to_string(),
                ..Default::default()
            },
            Open {
                id: 9,
                title: "notes.txt".to_string(),
                class: "editor".to_string(),
                ..Default::default()
            },
        ];
        let mut launcher = Launcher::new(apps, "foot").with(windows, usage);
        // Nothing typed: by use, then by name; no windows.
        let names: Vec<String> = launcher
            .entries()
            .iter()
            .map(|entry| entry.title.clone())
            .collect();
        assert_eq!(names, ["Firefox", "Figma", "Files"]);
        // "fi" fits all three equally at the start: the one used most first.
        launcher.typed = "fi".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].title, "Firefox");
        assert_eq!(entries[0].app.as_deref(), Some("firefox"));
        // The open window that answers "files" is offered right after the
        // best application.
        launcher.typed = "files".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].title, "Files");
        assert_eq!(entries[1].title, "Budget 2026 - Files");
        assert_eq!(
            entries[1].command,
            serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": 7}})
        );
        let read: gevrek_model::command::DispatchCommand =
            serde_json::from_value(entries[1].command.clone()).expect("a command");
        assert!(!matches!(
            read,
            gevrek_model::command::DispatchCommand::Unknown(_)
        ));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn what_was_started_last_stands_in_the_row_and_tab_goes_along_it() {
        let apps = vec![
            app("Files", &["nautilus"], false),
            app("Firefox", &["firefox"], false),
            app("Figma", &["figma"], false),
        ];
        let folder =
            std::env::temp_dir().join(format!("gevrek-launcher-row-{}", std::process::id()));
        let path = folder.join("usage.json");
        let mut usage = Usage::load(&path);
        assert!(usage.recent().is_empty());
        for id in ["files", "firefox", "gone", "files"] {
            usage.bump(id, &path);
        }
        // The newest first, each once; written down beside the counts.
        assert_eq!(usage.recent(), ["files", "gone", "firefox"]);
        let read = Usage::load(&path);
        assert_eq!(read.recent(), ["files", "gone", "firefox"]);
        assert_eq!(read.count("files"), 2);
        // No more than are remembered.
        let mut many = Usage::default();
        for index in 0..REMEMBERED + 5 {
            many.started(&format!("app-{index}"));
        }
        assert_eq!(many.recent().len(), REMEMBERED);
        assert_eq!(many.recent()[0], format!("app-{}", REMEMBERED + 4));
        // In the row: those of them that are installed, as their lines.
        let launcher = Launcher::new(apps, "foot").with(Vec::new(), read);
        let row: Vec<String> = launcher
            .recent()
            .iter()
            .map(|entry| entry.title.clone())
            .collect();
        assert_eq!(row, ["Files", "Firefox"]);
        assert_eq!(launcher.recent()[0].app.as_deref(), Some("files"));
        // Tab: from the list along the row and back to the list; Shift+Tab
        // the other way.
        let mut at = None;
        let mut seen = Vec::new();
        for _ in 0..6 {
            at = tabbed(at, 5, false);
            seen.push(at);
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), Some(3), Some(4), None]);
        assert_eq!(tabbed(None, 5, true), Some(4));
        assert_eq!(tabbed(Some(0), 5, true), None);
        assert_eq!(tabbed(None, 0, false), None);
        // What is always there: three, each a command the window manager
        // knows.
        let fixed = always_there();
        assert_eq!(fixed.len(), 3);
        for (_, entry) in &fixed {
            let read: gevrek_model::command::DispatchCommand =
                serde_json::from_value(entry.command.clone()).expect("a command");
            assert!(
                !matches!(read, gevrek_model::command::DispatchCommand::Unknown(_)),
                "{}",
                entry.title
            );
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn configured(apps: Vec<App>) -> Launcher {
        let mut profile = LauncherProfile::default();
        for (alias, opens) in [("ed", "Zed"), ("ov", "Workspace overview")] {
            profile.aliases.push(gevrek_model::settings::LauncherAlias {
                alias: alias.to_string(),
                opens: opens.to_string(),
            });
        }
        Launcher::new(apps, "foot").configured(profile)
    }

    #[test]
    fn after_a_question_mark_are_the_keys_and_the_lessons_for_it() {
        let config = gevrek_model::examples::starting_configuration();
        let mut launcher = configured(vec![app("Close", &["close"], false)]).with_ways(&config);
        launcher.typed = "? how do I close a window".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].command["command"], "close_active", "{entries:?}");
        assert!(entries[0].sure && entries[0].detail.ends_with('Q'));
        assert!(entries.iter().all(|entry| entry.app.is_none()));
        launcher.typed = "?scratchpad".to_string();
        let entries = launcher.entries();
        assert!(entries
            .iter()
            .any(|entry| entry.command["lesson"] == "scratchpads"));
        // And `/` names it.
        assert!(titles(&mut launcher, "/how do")
            .iter()
            .any(|one| one.starts_with('?')));
    }

    fn titles(launcher: &mut Launcher, typed: &str) -> Vec<String> {
        launcher.typed = typed.to_string();
        let entries = launcher.entries();
        entries.iter().map(|entry| entry.title.clone()).collect()
    }

    #[test]
    fn cards_take_the_room_of_one_line_while_nothing_is_typed() {
        let apps = (0..20)
            .map(|n| app(&format!("Program {n:02}"), &["x"], false))
            .collect();
        let mut launcher = configured(apps);
        launcher.copied = vec!["a copied text".to_string()];
        launcher.profile.cards = vec![gevrek_model::settings::LauncherCard::Clipboard];
        assert_eq!(launcher.entries().len(), SHOWN - 1);
        assert_eq!(launcher.cards.len(), 1);
        assert_eq!(launcher.cards[0].copy.as_deref(), Some("a copied text"));
        // No line is left out between two pages.
        launcher.turn_page(1);
        assert_eq!(launcher.results.offset, SHOWN - 1);
        assert_eq!(launcher.entries()[0].title, "Program 07");
        launcher.typed = "program".to_string();
        assert_eq!(launcher.entries().len(), SHOWN);
        assert!(launcher.cards.is_empty());
        // Only the field is there: no cards either.
        launcher.typed.clear();
        launcher.profile.compact = true;
        launcher.opened = false;
        launcher.entries();
        assert!(launcher.cards.is_empty());
    }

    #[test]
    fn what_is_typed_goes_on_as_the_programs_name() {
        let named = |title: &str, app: bool| Entry {
            title: title.to_string(),
            app: app.then(String::new),
            ..Default::default()
        };
        let rest = |typed: &str, title: &str| rest_of(typed, &named(title, true));
        assert_eq!(rest("fire", "Firefox").as_deref(), Some("fox"));
        assert_eq!(
            rest("\u{fc}b", "\u{dc}bersicht").as_deref(),
            Some("ersicht")
        );
        for (typed, title) in [("", "Firefox"), ("fox", "Firefox"), ("firefox", "Firefox")] {
            assert_eq!(rest(typed, title), None, "{typed}");
        }
        assert_eq!(rest_of("so", &named("Something", false)), None);
    }

    #[test]
    fn a_files_beginning_is_shown_where_it_is_a_text() {
        let folder = std::env::temp_dir().join(format!("gevrek-beside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shown = |name: &str, bytes: &[u8]| {
            let file = folder.join(name);
            std::fs::write(&file, bytes).unwrap();
            text_in(&Pictured::File(file))
        };
        assert_eq!(
            shown("a.txt", b"one\n\ttwo").as_deref(),
            Some("one\n    two")
        );
        // (Cut within a letter.)
        let long = "x".to_string() + &"\u{e9}".repeat(3000);
        assert!(shown("b.txt", long.as_bytes()).is_some());
        assert_eq!(shown("c.bin", b"a\0b"), None);
        assert_eq!(shown("d.bin", &[0xff, 0xfe, 0x41, 0x41, 0x41, 0x41]), None);
        assert_eq!(text_in(&Pictured::File(folder.clone())), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_question_is_answered_first_and_the_answer_is_copied() {
        let mut launcher = configured(vec![app("Files", &["files"], false)]);
        launcher.typed = "20% off 150".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].title, "120");
        assert_eq!(entries[0].copy.as_deref(), Some("120"));
        assert_eq!(titles(&mut launcher, "files")[0], "Files");
        // Where the configuration wants none, there is none.
        let mut silent = Launcher::new(Vec::new(), "");
        assert!(titles(&mut silent, "2+2").is_empty());
    }

    /// Another machine's programs are found after its name, and not before.
    #[test]
    fn a_machines_name_leads_to_its_programs() {
        let mut launcher = configured(vec![app("Desktop icons", &["icons"], false)]);
        launcher.remote.machines = vec!["desk".to_string()];
        let titles = titles(&mut launcher, "des");
        assert_eq!(titles[..2], ["Desktop icons", "desk"]);
        let machine = launcher.entries()[1].clone();
        assert_eq!(machine.types.as_deref(), Some("desk "));
        launcher.typed = "/desk".to_string();
        assert_eq!(launcher.entries()[0].types.as_deref(), Some("desk "));
        // (No program of the other machine is there to be asked: the test has
        // none beside it. Nothing of this machine is offered in its place.)
        launcher.typed = "desk icons".to_string();
        assert!(launcher.entries().is_empty());
    }

    #[test]
    fn a_links_word_opens_it_with_the_words_after_it() {
        let mut launcher = configured(vec![
            app("Map Editor", &["map"], false),
            app("Highlighter", &["high"], false),
        ]);
        launcher.typed = "gh a&b c++ \u{e7}".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].title, "GitHub: a&b c++ \u{e7}");
        assert_eq!(
            entries[0].open.as_deref(),
            Some("https://github.com/search?q=a%26b%20c%2B%2B%20%C3%A7")
        );
        // A program that is called so goes before it.
        assert_eq!(
            titles(&mut launcher, "map ed"),
            ["Map Editor", "OpenStreetMap: ed"]
        );
        // Anything else can be searched for, last.
        assert_eq!(
            titles(&mut launcher, "high"),
            ["Highlighter", "Google: high"]
        );
        assert!(titles(&mut launcher, "")
            .iter()
            .all(|title| !title.contains("Google")));
        // What is no address is not opened: it could name a program.
        let mut profile = LauncherProfile::default();
        for address in [
            "calc.exe",
            "C:\\x.exe",
            "file:///c:/x.exe",
            "c://x.exe",
            "https://",
        ] {
            profile.links[0].address = address.to_string();
            let mut launcher = Launcher::new(Vec::new(), "").configured(profile.clone());
            assert!(titles(&mut launcher, "g x").is_empty(), "{address}");
        }
    }

    #[test]
    fn a_short_name_finds_what_it_stands_for_first() {
        let mut launcher = configured(vec![
            app("Editor", &["editor"], false),
            app("Zed", &["zed"], false),
        ]);
        let found = titles(&mut launcher, "ED");
        assert_eq!(found[..2], ["Zed", "Editor"]);
        assert_eq!(titles(&mut launcher, "ov")[0], "Workspace overview");
    }

    #[test]
    fn commands_are_found_without_the_mark_but_not_those_that_end_something() {
        let mut launcher = Launcher::new(vec![app("Workspace Tool", &["w"], false)], "");
        assert_eq!(
            titles(&mut launcher, "workspace ov")[..1],
            ["Workspace overview"]
        );
        assert_eq!(titles(&mut launcher, "workspace")[0], "Workspace Tool");
        // (A tool's word is offered: it is only put into the field.)
        launcher.typed = "quit".to_string();
        let entries = launcher.entries();
        assert!(entries.iter().all(|entry| entry.types.is_some()));
        assert!(titles(&mut launcher, "close").is_empty());
        assert!(!titles(&mut launcher, "> quit").is_empty());
    }

    #[test]
    fn what_was_chosen_for_a_text_comes_first_for_it() {
        let folder =
            std::env::temp_dir().join(format!("gevrek-launcher-picks-{}", std::process::id()));
        let path = folder.join("usage.json");
        let apps = || {
            vec![
                app("Firefox", &["firefox"], false),
                app("Font Finder", &["fonts"], false),
            ]
        };
        let first = |usage: Usage, typed: &str| {
            titles(
                &mut Launcher::new(apps(), "").with(Vec::new(), usage),
                typed,
            )[0]
            .clone()
        };
        assert_eq!(first(Usage::load(&path), "fi"), "Firefox");
        for _ in 0..3 {
            Usage::load(&path).bump_for("font finder", " Fi", &path);
        }
        assert_eq!(first(Usage::load(&path), "fi"), "Font Finder");
        assert_eq!(first(Usage::load(&path), "firefox"), "Firefox");
        // Another choice for the same text takes over in its turn.
        for _ in 0..3 {
            Usage::load(&path).bump_for("firefox", "fi", &path);
        }
        assert_eq!(first(Usage::load(&path), "fi"), "Firefox");
        // Not more than are remembered, and no long texts.
        let mut many = Usage::default();
        for index in 0..PICKS + 5 {
            many.learn(&format!("text {index}"), "firefox");
        }
        many.learn(&"x".repeat(LONGEST_PICK + 1), "firefox");
        assert_eq!(many.learned.picks.len(), PICKS);
        assert_eq!(many.learned.picks[0].typed, format!("text {}", PICKS + 4));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_program_called_so_goes_before_what_a_tool_finds() {
        let mut launcher = configured(vec![
            app("Text Editor", &["edit"], false),
            app("Orange", &["orange"], false),
        ]);
        let found = titles(&mut launcher, "text ed");
        assert_eq!(found[..2], ["Text Editor", "ED"]);
        // A colour's name is a program's first; its sign is only a colour's.
        assert_eq!(titles(&mut launcher, "orange")[..2], ["Orange", "#FFA500"]);
        assert_eq!(titles(&mut launcher, "#ffa500")[0], "#FFA500");
        assert_eq!(titles(&mut launcher, "255 in hex")[0], "0xff");
        // A day, and not a sum of its numbers.
        assert_eq!(
            titles(&mut launcher, "2027-03-15 - 2027-01-01")[0],
            "73 days"
        );
    }

    #[test]
    fn a_tool_is_listed_with_what_can_be_typed_and_puts_its_word_there() {
        let mut launcher = configured(Vec::new());
        launcher.typed = "/emoji".to_string();
        assert_eq!(launcher.entries()[0].types.as_deref(), Some("emoji "));
        launcher.typed = "emoji partying face".to_string();
        let entries = launcher.entries();
        assert_eq!(entries[0].glyph, "\u{1F973}");
        assert_eq!(entries[0].copy.as_deref(), Some("\u{1F973}"));
    }

    #[test]
    fn what_else_can_be_done_is_listed_and_left_again() {
        let mut launcher = configured(Vec::new());
        assert!(!titles(&mut launcher, "emoji thumbs up").is_empty());
        assert!(launcher.entries()[0].more);
        assert!(launcher.open_actions());
        let tones = launcher.entries();
        assert_eq!(tones.len(), 6);
        assert_eq!(tones[0].copy.as_deref(), Some("\u{1F44D}\u{1F3FB}"));
        assert!(launcher.close_actions());
        assert_eq!(launcher.entries()[0].copy.as_deref(), Some("\u{1F44D}"));
        assert!(!launcher.close_actions());
    }

    #[test]
    fn the_shells_own_actions_are_commands_but_those_of_a_key_are_not() {
        let mut launcher = Launcher::new(Vec::new(), "");
        assert_eq!(
            titles(&mut launcher, "> lock the screen"),
            ["Lock the screen"]
        );
        assert_eq!(titles(&mut launcher, "night li")[0], "Night light");
        assert!(titles(&mut launcher, "> window switcher").is_empty());
        launcher.typed = "> log out".to_string();
        assert!(launcher.entries()[0].sure);
    }

    /// Enter, as a person presses it, on the first line of what is typed.
    fn entered(launcher: &mut Launcher, times: usize) -> Vec<Option<Entry>> {
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::WHITE);
        (0..times)
            .map(|_| {
                let mut run = None;
                let input = egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let mut output = context.run_ui(input, |ui| {
                    let asked = draw(ui, &palette, launcher, "", &mut |_, _| None);
                    run = run.take().or(asked.run);
                });
                output.textures_delta.clear();
                run
            })
            .collect()
    }

    #[test]
    fn a_line_is_carried_out_unseen_but_not_one_to_be_looked_at() {
        let mut launcher = configured(vec![app("Firefox", &["firefox"], false)]);
        let asked = launcher.first_of("firef").expect("a program");
        assert_eq!(asked.run.unwrap().title, "Firefox");
        assert_eq!(asked.typed, "firef");
        assert!(launcher.first_of("timer 5m tea").is_some());
        for typed in [
            "> empty the bin",
            "> shut down",
            "weather ",
            "/emoji",
            "@ nothing",
        ] {
            assert!(launcher.first_of(typed).is_none(), "{typed}");
        }
    }

    #[test]
    fn what_cannot_be_taken_back_is_chosen_twice() {
        let mut launcher = Launcher::new(Vec::new(), "");
        launcher.typed = "> empty the bin".to_string();
        let runs = entered(&mut launcher, 2);
        assert!(runs[0].is_none(), "{runs:?}");
        assert!(runs[1].as_ref().is_some_and(|entry| entry.act.is_some()));
        // Another line in between: the first is asked for again.
        launcher.armed = None;
        launcher.typed = "> sleep".to_string();
        assert!(entered(&mut launcher, 1)[0].is_some());
        // What only tells something is not carried out.
        launcher.typed = "weather ".to_string();
        assert!(entered(&mut launcher, 2).iter().all(Option::is_none));
    }

    #[test]
    fn a_program_is_first_hidden_or_found_in_spite_of_a_slip() {
        let mut launcher = Launcher::new(
            vec![
                app("Alpha", &["a"], false),
                app("Firefox", &["f"], false),
                app("Zulu", &["z"], false),
            ],
            "",
        )
        .configured(LauncherProfile {
            favourites: vec!["zulu".to_string()],
            hidden: vec!["Alpha".to_string()],
            ..Default::default()
        });
        assert_eq!(titles(&mut launcher, "")[..2], ["Zulu", "Firefox"]);
        assert!(!titles(&mut launcher, "alpha").contains(&"Alpha".to_string()));
        assert_eq!(titles(&mut launcher, "fierfox")[0], "Firefox");
        // A slip is only looked for where nothing is called so.
        assert_eq!(titles(&mut launcher, "zulu")[0], "Zulu");
    }

    #[test]
    fn copied_pictures_are_listed_where_they_came_among_the_texts() {
        use gevrek_system::{clipboard, copied_pictures};
        let _alone = copied_alone();
        let png = |shade: u8| {
            let picture = image::RgbaImage::from_pixel(2, 2, image::Rgba([shade, 0, 0, 255]));
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
            png.into_inner()
        };
        clipboard::set_newest("older");
        copied_pictures::remember(png(1));
        copied_pictures::remember(png(2));
        clipboard::set_newest("newer");
        copied_pictures::remember(png(3));
        let copied = ["newer", "older"].map(str::to_string).to_vec();
        let launcher = Launcher::new(Vec::new(), "foot").with_copied(copied);
        let ids: Vec<u64> = copied_pictures::all().iter().map(|one| one.id).collect();
        let listed: Vec<Sign> = launcher
            .copies("")
            .into_iter()
            .map(|one| one.sign)
            .collect();
        let picture = |at: usize| Sign::Picture(ids[at]);
        assert_eq!(
            listed[..5],
            [
                picture(0),
                Sign::Copied,
                picture(1),
                picture(2),
                Sign::Copied
            ]
        );
        assert_eq!(launcher.copies("pictures").len(), 3);
        copied_pictures::forget(None);
    }

    #[test]
    fn what_was_copied_is_listed_by_its_kind_and_can_be_forgotten() {
        let _alone = copied_alone();
        let copied = ["https://example.org", "two\nlines", "#40e0d0"];
        let mut launcher = Launcher::new(Vec::new(), "")
            .with_copied(copied.iter().map(|text| text.to_string()).collect());
        assert_eq!(titles(&mut launcher, ": links"), ["https://example.org"]);
        assert_eq!(titles(&mut launcher, ":colours"), ["#40e0d0"]);
        assert_eq!(titles(&mut launcher, ": two")[0], "two lines");
        assert!(launcher.open_actions());
        let more = launcher.entries();
        let of = |title: &str| more.iter().find(|entry| entry.title.starts_with(title));
        assert!(of("Keep it").is_some());
        assert_eq!(
            of("Copy it with the 1").unwrap().copy.as_deref(),
            Some("two\nlines\nhttps://example.org")
        );
        assert_eq!(
            of("Forget it").unwrap().act,
            Some(Act::Forget(Some("two\nlines".to_string())))
        );
        launcher.close_actions();
        titles(&mut launcher, ":");
        assert!(launcher.entries().last().unwrap().sure);
    }

    #[test]
    fn use_long_ago_counts_for_less() {
        let mut usage = Usage::default();
        for _ in 0..10 {
            usage.started("old");
        }
        let now = seconds_now();
        assert_eq!(usage.weight("old", now), 60);
        assert_eq!(usage.weight("old", now + 40 * 86_400), 24);
        assert_eq!(usage.weight("never", now), 0);
        // (A clock that was put back.)
        assert_eq!(usage.weight("old", 0), 60);
    }

    #[test]
    fn an_application_with_a_window_is_marked() {
        let windows = vec![Open {
            id: 1,
            title: "x".to_string(),
            class: "firefox".to_string(),
            facts: gevrek_system::pins::Facts {
                class: "firefox".to_string(),
                ..Default::default()
            },
        }];
        let mut launcher = Launcher::new(
            vec![
                app("Files", &["files"], false),
                app("Firefox", &["firefox"], false),
            ],
            "",
        )
        .with(windows, Usage::default());
        let running: Vec<bool> = launcher
            .entries()
            .iter()
            .map(|entry| entry.running)
            .collect();
        assert_eq!(running, [false, true]);
    }

    /// The launcher drawn into a picture, to be looked at:
    ///
    ///     GEVREK_LOOK_OUT=launcher.png cargo test -p gevrek-shell \
    ///         launcher_is_drawn_to_be_looked_at -- --ignored
    ///
    /// `GEVREK_LOOK_TABS=4` presses Tab so many times before the picture,
    /// `GEVREK_LOOK_COMPACT=1` draws it as `compact` has it.
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_launcher_is_drawn_to_be_looked_at() {
        let said = |name: &str| std::env::var(name).ok().filter(|text| !text.is_empty());
        let out =
            std::path::PathBuf::from(said("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file"));
        let tabs: usize = said("GEVREK_LOOK_TABS")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        let apps = [
            ("Files", "File manager"),
            ("Firefox", "Web browser"),
            ("Figma", "Interface design"),
            ("Terminal", "Command line"),
            ("Calculator", "Scientific calculator"),
            ("Music", "Music player"),
            ("Mail", "Email client"),
            ("Maps", "Maps and directions"),
            ("Notes", "Text editor"),
        ]
        .into_iter()
        .map(|(name, detail)| App {
            generic_name: detail.to_owned(),
            ..app(name, &[name], false)
        })
        .collect();
        let mut usage = Usage::default();
        for id in ["mail", "music", "terminal", "firefox"] {
            usage.started(id);
        }
        let mut launcher = Launcher::new(apps, "foot")
            .with(Vec::new(), usage)
            .configured(LauncherProfile {
                compact: said("GEVREK_LOOK_COMPACT").is_some(),
                ..Default::default()
            })
            .with_copied(vec![
                "A line".to_string(),
                "The first of several lines\n\nand what comes after it, which is longer than the \
                 room beside the list is wide.\n- one\n- two"
                    .to_string(),
            ])
            .with_machines(crate::remote_windows::Programs::of_known_machines());
        launcher.typed = said("GEVREK_LOOK_QUERY").unwrap_or_default();
        let mut painter = gevrek_ui::picture::Painter::sized((SIZE.0, SIZE.1))
            .expect("a graphics device that computes on the processor");
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts_for(&context, &settings, gevrek_ui::fonts::Area::Launcher);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        theme::apply(&context, &palette, &settings);
        let mut pixels = Vec::new();
        for step in 0..(4 + tabs) {
            let events = if step >= 2 && step < 2 + tabs {
                vec![egui::Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]
            } else {
                Vec::new()
            };
            pixels = painter.frame_of(&context, 10.0 + step as f64 * 0.4, events, |ui| {
                draw(
                    ui,
                    &palette,
                    &mut launcher,
                    "Search apps    @ windows    > commands    Ctrl+Enter as admin",
                    &mut |_, _| None,
                );
            });
        }
        println!("on the row: {:?}", launcher.on_row);
        painter.save(&pixels, &out).expect("the picture is written");
    }

    #[test]
    fn what_was_copied_is_listed_after_a_colon() {
        let _alone = copied_alone();
        let mut launcher = Launcher::new(Vec::new(), "foot").with_copied(vec![
            "the newest text".to_string(),
            "an address:\n12 Quince Lane".to_string(),
        ]);
        launcher.typed = ":".to_string();
        let entries = launcher.entries();
        // (And the line that forgets them.)
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].copy.as_deref(), Some("the newest text"));
        assert_eq!(entries[1].title, "an address: 12 Quince Lane");
        launcher.typed = ": quince".to_string();
        let entries = launcher.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].copy.as_deref(),
            Some("an address:\n12 Quince Lane")
        );
    }

    #[test]
    fn the_open_windows_are_read_from_the_window_managers_state() {
        let wm = serde_json::json!({"monitors": [
            {"workspaces": [
                {"detailed_windows": [
                    {"window_id": 7, "title": "notes.txt", "class": "editor"},
                    // No class: still a window to switch to.
                    {"window_id": 9, "title": "Budget"},
                    // No title, or no number: nothing to show or to switch to.
                    {"window_id": 11},
                    {"window_id": 13, "title": "internal border", "is_border_window": true},
                    {"title": "lost"},
                ]},
                {"detailed_windows": []},
            ]},
            {"workspaces": [{"detailed_windows": [
                {"window_id": 12, "title": "on the other display", "class": "viewer"},
            ]}]},
        ]});
        let windows = open_windows(&wm);
        let ids: Vec<u64> = windows.iter().map(|window| window.id).collect();
        assert_eq!(ids, [7, 9, 12]);
        assert_eq!(windows[0].class, "editor");
        assert_eq!(windows[1].class, "");
        assert!(open_windows(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn a_line_names_its_application_and_the_list_can_be_read_again() {
        let mut launcher = Launcher::new(vec![app("Files", &["nautilus"], false)], "foot");
        let entries = launcher.entries();
        let id = entries[0].app.as_deref().expect("an application's line");
        assert_eq!(launcher.app(id).map(|app| app.name.as_str()), Some("Files"));
        assert!(launcher.app("nothing").is_none());
        // Read again while it is open: what is typed stays, the lines follow.
        launcher.typed = "fire".to_string();
        assert!(launcher.entries().is_empty());
        launcher.set_apps(vec![app("Firefox", &["firefox"], false)]);
        assert_eq!(launcher.entries()[0].title, "Firefox");
        assert!(launcher.app(id).is_none());
    }

    #[test]
    fn pages_cover_every_match_and_return_to_the_app_after_actions() {
        let mut apps: Vec<_> = (0..19)
            .map(|i| app(&format!("App {i:02}"), &["app"], false))
            .collect();
        apps[18].actions = (0..10)
            .map(|n| gevrek_system::apps::AppAction {
                id: n.to_string(),
                name: format!("Action {n}"),
                command: vec!["app".into()],
            })
            .collect();
        let mut launcher = Launcher::new(apps, "");
        // The list is kept from one look to the next. (Unless an index of files
        // or screenshots, which every test here shares, was finished between
        // the two: that happens a few times and no more.)
        assert!((0..50).any(|_| Arc::ptr_eq(&launcher.entries(), &launcher.entries())));
        launcher.turn_page(-1);
        assert_eq!(launcher.chosen, 0);
        launcher.step(7);
        launcher.step(1);
        assert_eq!(launcher.entries()[0].title, "App 08");
        launcher.step(-1);
        assert_eq!(launcher.entries()[launcher.chosen].title, "App 07");
        launcher.turn_page(1);
        launcher.turn_page(1);
        assert_eq!(launcher.entries().len(), 3);
        assert_eq!(launcher.chosen, 2);
        assert!(launcher.open_actions());
        assert_eq!(launcher.entries()[0].title, "Action 0");
        launcher.turn_page(1);
        assert_eq!(launcher.entries()[0].title, "Action 8");
        assert!(launcher.close_actions());
        assert_eq!(launcher.entries()[launcher.chosen].title, "App 18");
        launcher.set_apps(vec![app("New", &["new"], false)]);
        assert_eq!(launcher.entries()[0].title, "New");
        assert_eq!(launcher.chosen, 0);
    }

    #[test]
    fn window_search_can_reach_every_window_and_resets_for_new_text() {
        let windows = (0..12)
            .map(|id| Open {
                id,
                title: format!("Report {id}"),
                class: "Writer".into(),
                ..Default::default()
            })
            .collect();
        let mut launcher = Launcher::new(vec![app("Report", &["report"], false)], "")
            .with(windows, Usage::default());
        launcher.typed = "@".into();
        assert_eq!(launcher.entries().len(), SHOWN);
        launcher.turn_page(1);
        assert_eq!(launcher.entries()[3].command["selector"]["value"], 11);
        launcher.typed = "@ writer REPORT 5".into();
        assert_eq!(launcher.entries().len(), 1);
        assert_eq!(launcher.entries()[0].command["selector"]["value"], 5);
        launcher.typed = "report".into();
        assert_eq!(launcher.entries()[0].title, "Report");
    }

    #[test]
    fn text_and_enter_in_one_frame_run_the_new_result() {
        let mut launcher = Launcher::new(
            vec![
                app("Calculator", &["calc"], false),
                app("Mail", &["mail"], false),
            ],
            "",
        );
        let ctx = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&ctx, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::LIGHT_BLUE);
        theme::apply(&ctx, &palette, &settings);
        let mut frame = |events| {
            let mut run = None;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(SIZE.0 as f32, SIZE.1 as f32),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                if let Some(entry) =
                    draw(ui, &palette, &mut launcher, "Search", &mut |_, _| None).run
                {
                    run = Some(entry.title);
                }
            });
            output.textures_delta.clear();
            run
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(frame(vec![]).is_none());
        assert!(frame(vec![key(egui::Key::Tab)]).is_none());
        assert_eq!(
            frame(vec![egui::Event::Text("mai".into()), key(egui::Key::Enter)]).as_deref(),
            Some("Mail")
        );
        assert!(frame(vec![egui::Event::Text("zzz".into()), key(egui::Key::Enter)]).is_none());
        // Enter on a mark of the `/` list puts it into the field, and what
        // is typed next goes after it.
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        assert!(frame(vec![select_all]).is_none());
        assert!(frame(vec![
            egui::Event::Text("/comm".into()),
            key(egui::Key::Enter)
        ])
        .is_none());
        assert_eq!(
            frame(vec![
                egui::Event::Text("tutorial".into()),
                key(egui::Key::Enter)
            ])
            .as_deref(),
            Some("Tutorial")
        );
        assert_eq!(launcher.typed, ">tutorial");
    }

    #[test]
    #[ignore = "local launcher performance measurement"]
    fn measure_launcher_queries() {
        use std::{hint::black_box, time::Instant};
        let apps = (0..2000)
            .map(|n| app(&format!("Editor {n:04}"), &["editor"], false))
            .collect();
        let mut launcher = Launcher::new(apps, "");
        for query in ["", "editor", "ed99"] {
            launcher.typed = query.into();
            let start = Instant::now();
            black_box(launcher.entries());
            let first = start.elapsed();
            let start = Instant::now();
            for _ in 0..100 {
                black_box(launcher.entries());
            }
            println!(
                "{query:?}: first {first:?}, 100 repeats {:?}",
                start.elapsed()
            );
        }
    }

    #[test]
    fn a_long_text_is_one_short_line_in_a_list() {
        assert_eq!(
            one_line("  several\n  lines\tof text ", 40),
            "several lines of text"
        );
        assert_eq!(one_line("abcdefghij", 6), "abcde…");
    }

    #[test]
    fn the_choice_stays_on_the_list() {
        let mut launcher = Launcher::new(
            vec![
                app("A", &[], false),
                app("B", &[], false),
                app("C", &[], false),
            ],
            "foot",
        );
        launcher.step(1);
        launcher.step(1);
        launcher.step(1);
        assert_eq!(launcher.chosen, 2);
        launcher.step(-5);
        assert_eq!(launcher.chosen, 0);
        launcher.set_apps(Vec::new());
        launcher.step(1);
        assert_eq!(launcher.chosen, 0);
    }

    /// The counts are a file anyone may have written: a count as large
    /// as numbers get is not counted past (it ended a debug build, and
    /// began again at nought otherwise), and what is no count is none.
    #[test]
    fn counts_from_outside_are_lived_with() {
        let folder =
            std::env::temp_dir().join(format!("gevrek-launcher-outside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("usage.json");
        std::fs::write(&path, r#"{"firefox": 4294967295}"#).expect("written");
        let mut usage = Usage::load(&path);
        usage.started("firefox");
        assert_eq!(usage.count("firefox"), u32::MAX);

        for nonsense in [
            r#"{"firefox": -1}"#,
            r#"{"firefox": 4294967296}"#,
            r#"{"firefox": "often"}"#,
            r#"["firefox"]"#,
            "null",
            "",
            r#"{"firefox": 3"#,
        ] {
            std::fs::write(&path, nonsense).expect("written");
            std::fs::write(recent_file(&path), nonsense).expect("written");
            let mut usage = Usage::load(&path);
            assert_eq!(usage.count("firefox"), 0, "{nonsense}");
            usage.started("firefox");
            assert_eq!(usage.recent(), ["firefox".to_string()]);
        }
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_moving_picture_goes_through_its_pictures_and_begins_again() {
        let ends = [0.1, 0.3, 0.4];
        let at = |now: f64| due(&ends, now).unwrap();
        assert_eq!((at(0.0).0, at(0.2).0, at(0.35).0, at(0.45).0), (0, 1, 2, 0));
        assert!((at(0.2).1 - 0.1).abs() < 1e-9);
        assert_eq!(due(&[], 1.0), None);
        // A file of many: fewer are kept, and it lasts as long.
        let file = std::env::temp_dir().join(format!("gevrek-moves-{}.gif", std::process::id()));
        let frames = (0..100u8).map(|n| {
            image::Frame::from_parts(
                image::RgbaImage::from_pixel(80, 40, image::Rgba([n, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(50, 1),
            )
        });
        let made = std::fs::File::create(&file).unwrap();
        image::codecs::gif::GifEncoder::new(made)
            .encode_frames(frames)
            .unwrap();
        let of = Pictured::File(file.clone());
        let small = moving_in(&of, false).unwrap();
        assert!(
            small.len() > 20 && small.len() <= PICTURES,
            "{}",
            small.len()
        );
        assert!((small.last().unwrap().1 - 5.0).abs() < 0.01);
        assert_eq!(small[0].0.resolution(), [SMALL as usize; 2]);
        assert_eq!(moving_in(&of, true).unwrap()[0].0.resolution(), [80, 40]);
        std::fs::remove_file(&file).unwrap();
        assert!(moving_in(&of, true).is_none());
    }

    #[test]
    fn a_file_that_is_there_can_be_dragged_and_an_address_cannot() {
        let here = std::env::temp_dir();
        let launcher = configured(Vec::new());
        let of = |place: &str| {
            launcher.entry_of_found(&Found {
                act: Act::Open(place.to_string()),
                ..Default::default()
            })
        };
        assert_eq!(file_of(&of(&here.to_string_lossy())), Some(here.clone()));
        assert_eq!(file_of(&of("https://example.com")), None);
        assert_eq!(
            file_of(&of(&here.join("not there").to_string_lossy())),
            None
        );
        assert_eq!(file_of(&Entry::default()), None);
        let palette =
            theme::Settings::default().resolve(egui::Theme::Dark, egui::Color32::LIGHT_BLUE);
        let drag = drag_of(&here, &palette, 1.5);
        assert!(drag.image.unwrap().is_sound());
        assert!(!drag.payload.allowed.moving);
        use gevrek_shellkit::dnd::{DragEvent, DragOutcome};
        let over = |outcome| drag_ended(&[DragEvent::Left, DragEvent::Ended { outcome }]);
        assert_eq!(over(DragOutcome::Cancelled), Some(false));
        assert_eq!(drag_ended(&[DragEvent::Left]), None);
    }
}
