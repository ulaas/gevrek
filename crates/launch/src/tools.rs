//! The launcher's tools: each is found by a word typed first (`emoji
//! party`, `files report`, `timer 12m tea`), and a few speak up without
//! one.
//!
//! What takes time (the files, the programs that run, what is asked of
//! the network) is done beside the drawing: a tool says what it has, and
//! `hear` says when there is more.

use crate::agenda::{self, Event, Person};
use crate::combos::Combo;
use crate::frames::{self, Frame};
use crate::layouts::{self, Layouts, Stood};
use crate::machine::{self, Do};
use crate::notes::{self, Note};
use crate::processes::{Listener, Process};
use crate::scripts::{Mode, Script};
use crate::snippets::Snippet;
use crate::spots::{self, Spot, Spots};
use crate::timers::{self, Timer, Timers};
use crate::used::Used;
use crate::{
    addresses, combos, copies, emoji, files, imports, inspect, packs, plugins, processes, scripts,
    shots, snippets, space, text, web, Answer,
};
use gevrek_model::command::DispatchCommand;
use gevrek_model::settings::{LauncherCard, LauncherProfile};
use gevrek_model::workflow::{self, Workflow};
use jiff::ZonedDateTime;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What kind of thing a line is: the shell has a sign for each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sign {
    #[default]
    Text,
    Emoji(String),
    File,
    Folder,
    Script,
    Clock,
    Web,
    Program,
    Machine,
    Window,
    /// A text that was copied.
    Copied,
    /// A picture that was copied, by its number.
    Picture(u64),
    Sound,
    Camera,
    Bluetooth,
    /// A picture's file, shown small.
    Image(PathBuf),
}

/// What comes of choosing a line.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Act {
    /// It only tells something.
    #[default]
    Nothing,
    Copy(String),
    /// Into the launcher's own field.
    Type(String),
    /// A file, a folder or an address, with what opens it.
    Open(String),
    /// Commands for the window manager, one after the other.
    Dispatch(Vec<Value>),
    /// The end of the session's machine: `sleep`, `restart`, `shut_down`.
    End(&'static str),
    /// Kept awake, or no longer.
    Awake,
    /// No longer known as copied: one text, or (none named) every one.
    Forget(Option<String>),
    /// A text, without how it looked where it was copied.
    Plain(String),
    /// A picture that was copied goes on the clipboard again.
    Picture(u64),
    /// Known as copied no longer.
    ForgetPicture(u64),
    /// A part of the screen is chosen, and the words in it are copied.
    ReadScreen,
    /// A colour of the screen is picked, and copied.
    PickColour,
    /// The notifications that are shown go; they stay in the list.
    PutAway,
    Confetti,
    /// One after the other.
    All(Vec<Act>),
    /// Something this crate does itself, beside the drawing.
    Do(Job),
}

/// Something of the machine's to choose or to switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switch {
    Output(u32),
    Input(u32),
    /// Bluetooth itself, on or off.
    Radio(bool),
    /// A device by its address: connected, or let go.
    Device(String, bool),
}

/// Another program's window, as the system finds it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    /// Its process, where that is known, or 0.
    pub process: u32,
    pub title: String,
}

/// A photo: its size, and red, green, blue and one byte more for each dot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Photo {
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<Vec<u8>>,
}

/// What the camera shows while the launcher has it on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Look {
    /// The names of all cameras, and which is on.
    pub names: Vec<String>,
    pub on: Option<usize>,
    /// There is a picture.
    pub live: bool,
    /// What the code said that was held up last.
    pub code: Option<String>,
    /// Why there is no picture.
    pub why: Option<String>,
}

/// What a player has on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    /// It plays now, and is not stopped.
    pub plays: bool,
}

/// Something that can be pressed in another program's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pressed {
    /// What it is, as the system tells them apart.
    pub kind: u8,
    /// The menus on the way to it, and its name.
    pub path: Vec<String>,
    /// The keys that do the same.
    pub keys: String,
}

impl Pressed {
    /// The kind of no thing in a window: pressed, it lets programs say what
    /// they have, which they do not do by themselves.
    pub const ALLOW: u8 = 255;
    /// The kind of a menu that the program draws itself, and of its items.
    pub const DRAWN: u8 = 1;

    /// A menu whose items are not known, by its title alone.
    fn is_closed(&self) -> bool {
        self.kind == Self::DRAWN && self.path.len() == 1
    }
}

/// What was read in a menu of a window's, and when.
struct Read {
    window: u64,
    title: String,
    items: Vec<Pressed>,
    at: Instant,
}

/// The menus that were opened to be read. (Kept here: the launcher is made
/// anew each time it opens, as it does to show them.)
static READ: std::sync::Mutex<Vec<Read>> = std::sync::Mutex::new(Vec::new());

/// So many cards are there at the most.
pub const CARDS: usize = 4;

/// How long it counts: the items may be others later.
const READ_FOR: Duration = Duration::from_secs(300);

fn read_menus() -> std::sync::MutexGuard<'static, Vec<Read>> {
    let mut all = READ.lock().unwrap_or_else(|error| error.into_inner());
    all.retain(|one| one.at.elapsed() < READ_FOR);
    all
}

/// One of them, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switched {
    pub name: String,
    pub detail: String,
    /// It is the one that is used, or it is on.
    pub on: bool,
    pub by: Switch,
}

/// A workflow, and what was left out of it.
pub type Noted = (Workflow, Vec<String>);

/// A shell in a pane of the terminal beacon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shell {
    /// The pane, by beacon's number.
    pub pane: u64,
    /// What it is called, and what runs in it.
    pub words: String,
}

/// A session of the terminal beacon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Session {
    pub name: String,
    /// The processes of the windows that show it.
    pub windows: Vec<u32>,
    pub shells: Vec<Shell>,
    /// One of them waits for the person, and what it says.
    pub waits: Option<String>,
    /// How many of them run something.
    pub busy: usize,
}

/// What of the machine is not this crate's to ask: the shell hands it in.
#[derive(Debug, Clone, Copy)]
pub struct System {
    /// The devices for sound, and those of Bluetooth.
    pub devices: fn() -> Vec<Switched>,
    pub switch: fn(&Switch) -> Result<(), String>,
    /// The words in a picture (a file's bytes).
    pub words: fn(&[u8]) -> Result<String, String>,
    /// How busy the machine is: a name and what is said of it.
    pub load: fn() -> Vec<(String, String)>,
    /// The programs that can be taken off: name, detail, and how.
    pub installed: fn() -> Vec<(String, String, String)>,
    /// Begin to take one off.
    pub take_off: fn(&str) -> Result<(), String>,
    /// The programs that open a file, each with what it is known by; and a
    /// command that opens a file with one of them. (Linux; Windows has a
    /// list of its own.)
    pub opens: fn(&Path) -> Vec<(String, String)>,
    pub open_in: fn(&Path, &str) -> Result<Vec<String>, String>,
    /// The items of a window's menus, and the tabs of one.
    pub menu: fn(&Window) -> Vec<Pressed>,
    pub tabs: fn(&Window) -> Vec<Pressed>,
    /// Press one of them in that window.
    pub press: fn(&Window, &Pressed) -> Result<(), String>,
    /// Keep a photo in a folder, named by the time; says where.
    pub photo: fn(&Photo, &Path, &str) -> Result<PathBuf, String>,
    /// What plays, or nothing.
    pub playing: fn() -> Option<Playing>,
    /// What is in a menu that the window's program draws itself: it is
    /// opened for it, read and closed. Nothing: it stays open.
    pub within: fn(&Window, &Pressed) -> Result<Vec<Pressed>, String>,
    /// The file of a program that runs.
    pub program: fn(u32) -> Option<PathBuf>,
    /// Beacon's sessions. `None`: beacon does not say.
    pub sessions: fn() -> Option<Vec<Session>>,
    /// Whether a session can have this name.
    pub is_session: fn(&str) -> bool,
    /// Show a session, or make it. Tells the process of the window that
    /// has it, where there is one already.
    pub show_session: fn(&str) -> Result<Option<u32>, String>,
    /// Give a pane of beacon's a window of its own.
    pub pane_window: fn(u64) -> Result<(), String>,
    /// The workspace in use as a workflow of a name, out of the window
    /// manager's state; and what of it could not be noted.
    pub note_workflow: fn(&Value, &str) -> Result<Noted, String>,
    /// A workflow as it can be opened now, and the sessions left out
    /// because a window shows them already.
    pub ready_workflow: fn(Workflow) -> Noted,
}

/// What [`Job::run`] does.
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    Machine(Do),
    Script(Script, Vec<String>),
    /// A command of an extension's, what was typed for it, and what was
    /// copied last.
    Pack(Box<packs::Command>, String, String),
    /// A line of an extension's own program, by what it called it.
    Plugin(Box<plugins::Question>, String),
    End {
        process: u32,
        name: String,
        force: bool,
    },
    /// Asked to end, and started again once it did.
    Restart(u32, String),
    /// Something in a window is pressed.
    Press(Window, Pressed),
    /// The camera's picture is kept. (Which one that is the launcher puts
    /// in when the line is chosen.)
    Photo(Photo),
    /// A menu of a window's is opened to be read, and its items listed.
    Within(Window, Pressed),
    /// A program is taken off, by its own way.
    TakeOff(String),
    /// A file is opened with a program that is chosen then (Windows).
    OpenWith(PathBuf),
    /// A file is opened with this program.
    OpenIn(PathBuf, String),
    ToBin(PathBuf),
    Show(PathBuf),
    KeepSnippet(Snippet),
    ForgetSnippet(Snippet),
    StartTimer(Timer),
    PauseTimer(u64),
    StopTimer(u64),
    LookAgain,
    /// A session with a machine, in the terminal.
    Connect(String),
    /// A session of beacon's is shown, or made.
    Session(String),
    /// A pane of beacon's gets a window of its own.
    PaneWindow(u64),
    /// The workspace in use, out of this state, is kept under a name.
    KeepWorkflow(String, Box<Value>),
    OpenWorkflow(String),
    ForgetWorkflow(String),
    KeepNote(String),
    ForgetNote(Note),
    /// The snippets of a file, to one's own; and its password, or nothing.
    Import(PathBuf, String),
    /// Emoji in a row are kept under a name, or forgotten.
    KeepCombo(Combo),
    ForgetCombo(String),
    /// A text that was copied is kept, or no longer.
    KeepCopy(String, bool),
    /// The stopwatch is started, or stopped.
    Watch,
    /// Where the windows stand, under a name; nothing: known no longer.
    KeepLayout(String, Option<Vec<Stood>>),
    /// How fast the connection is.
    Speed,
    Switch(Switch),
    /// The words in a picture's file are copied.
    ReadFile(PathBuf),
    /// The words in a picture (a file's bytes).
    Read(std::sync::Arc<Vec<u8>>),
}

/// What came of a job, for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    Nothing,
    /// A title and a text.
    Say(String, String),
    Copy(String),
    /// The window of this process is to have the keyboard.
    Window(u32),
    /// A command for the window manager.
    Dispatch(Value),
    /// Links for the configuration, where their words and addresses are
    /// new; and what is said besides.
    Links(Vec<gevrek_model::settings::LauncherLink>, String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub title: String,
    pub detail: String,
    pub sign: Sign,
    pub act: Act,
    /// What else can be done with it.
    pub more: Vec<(String, Act)>,
    /// It cannot be taken back: chosen twice.
    pub sure: bool,
}

impl Found {
    fn new(title: impl Into<String>, detail: impl Into<String>, sign: Sign, act: Act) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            sign,
            act,
            ..Default::default()
        }
    }

    fn of_answer(answer: &Answer, sign: Sign) -> Self {
        Self::new(
            text::one_line(&answer.text),
            answer.question.clone(),
            sign,
            Act::Copy(answer.text.clone()),
        )
    }
}

/// How long something lasted: `4.2 s`, `1:04.2`.
fn lasted(time: Duration) -> String {
    let tenths = time.as_millis() / 100;
    let (minutes, rest) = (tenths / 600, tenths % 600);
    match minutes {
        0 => format!("{}.{} s", rest / 10, rest % 10),
        _ if minutes < 60 => format!("{minutes}:{:02}.{}", rest / 10, rest % 10),
        _ => format!("{}:{:02}:{:02}", minutes / 60, minutes % 60, rest / 10),
    }
}

fn of_spot(spot: &Spot, sign: Sign) -> Found {
    let act = if sign == Sign::Program {
        Act::Do(Job::Connect(spot.opens.clone()))
    } else {
        Act::Open(spot.opens.clone())
    };
    let mut found = Found::new(spot.name.clone(), spot.detail.clone(), sign, act);
    if spot.opens.starts_with("http") {
        found.more = vec![
            ("Open".to_string(), Act::Open(spot.opens.clone())),
            (
                "Copy its address".to_string(),
                Act::Copy(spot.opens.clone()),
            ),
        ];
    }
    found
}

fn of_setting(name: &str, page: &str) -> Found {
    Found::new(
        name,
        "System settings",
        Sign::Machine,
        Act::Open(page.to_string()),
    )
}

/// A tool, by the words it is found by; the first is the one it is shown
/// with.
pub struct Tool {
    pub words: &'static [&'static str],
    pub name: &'static str,
    pub detail: &'static str,
    find: fn(&mut Tools, &str) -> Vec<Found>,
}

pub const TOOLS: &[Tool] = &[
    Tool {
        words: &["files", "file", "find"],
        name: "Files",
        detail: "Files and folders by their names",
        find: Tools::files,
    },
    Tool {
        words: &["emoji"],
        name: "Emoji",
        detail: "By name or by what it is for",
        find: Tools::emoji,
    },
    Tool {
        words: &["snip", "snippet", "snippets"],
        name: "Snippets",
        detail: "Texts kept to be put in again; snip add keeps one",
        find: Tools::snips,
    },
    Tool {
        words: &["text"],
        name: "Write it another way",
        detail: "What is typed, or was copied last: case, style, code",
        find: Tools::text,
    },
    Tool {
        words: &["run", "script", "scripts"],
        name: "Scripts",
        detail: "Scripts of your own",
        find: Tools::run,
    },
    Tool {
        words: &["ext", "extension", "extensions"],
        name: "Extensions",
        detail: "Commands of your own, written down in files",
        find: Tools::extensions,
    },
    Tool {
        words: &["window"],
        name: "Window",
        detail: "The window in use: halves, thirds, corners",
        find: Tools::window,
    },
    Tool {
        words: &["timers"],
        name: "Timers",
        detail: "What runs; timer 12m tea, alarm 7:30, remind me to call at 3pm",
        find: Tools::timers,
    },
    Tool {
        words: &["agenda", "calendar"],
        name: "Agenda",
        detail: "What is to come, and the meeting to join",
        find: Tools::agenda,
    },
    Tool {
        words: &["contact", "contacts", "people"],
        name: "People",
        detail: "Mail, telephone and birthday, from your cards",
        find: Tools::people,
    },
    Tool {
        words: &["space"],
        name: "Space",
        detail: "What takes the room in a folder: space ~/Downloads",
        find: Tools::space,
    },
    Tool {
        words: &["quit"],
        name: "Quit a program",
        detail: "Every window of it is asked to close",
        find: Tools::quit,
    },
    Tool {
        words: &["hide"],
        name: "Hide a program",
        detail: "Its windows in sight are minimized; show brings them back",
        find: Tools::hide,
    },
    Tool {
        words: &["show"],
        name: "Show a program again",
        detail: "Its minimized windows come back",
        find: Tools::show,
    },
    Tool {
        words: &["monitor"],
        name: "How busy the machine is",
        detail: "Processor, memory, and the programs that take the most",
        find: Tools::monitor,
    },
    Tool {
        words: &["uninstall"],
        name: "Take a program off",
        detail: "By its own way, which asks before it does",
        find: Tools::uninstall,
    },
    Tool {
        words: &["with"],
        name: "Programs for a file",
        detail: "with ~/notes.txt lists those that can (Linux)",
        find: Tools::with,
    },
    Tool {
        words: &["menu"],
        name: "Menus of the window in use",
        detail: "What can be chosen in them (Windows)",
        find: Tools::menu,
    },
    Tool {
        words: &["tabs", "tab"],
        name: "Tabs in browsers",
        detail: "And in the file manager and the terminal (Windows)",
        find: Tools::tabs,
    },
    Tool {
        words: CAMERA,
        name: "Look into the camera",
        detail: "Its picture, a photo, and what a code held up to it says",
        find: Tools::camera,
    },
    Tool {
        words: &["shots", "screenshots"],
        name: "Pictures of the screen",
        detail: "The newest first",
        find: Tools::shots,
    },
    Tool {
        words: &["gif", "gifs"],
        name: "Moving pictures",
        detail: "From KLIPY or GIPHY, with a key of your own",
        find: Tools::gifs,
    },
    Tool {
        words: &["sound", "audio"],
        name: "Sound",
        detail: "The device to play on, and the microphone",
        find: Tools::sound,
    },
    Tool {
        words: &["bluetooth"],
        name: "Bluetooth",
        detail: "On and off, and its devices",
        find: Tools::bluetooth,
    },
    Tool {
        words: &["speed"],
        name: "Speed of the connection",
        detail: "Down and up, measured with Cloudflare",
        find: Tools::speed,
    },
    Tool {
        words: &["stopwatch"],
        name: "Stopwatch",
        detail: "Start it, and see how long it was",
        find: Tools::stopwatch,
    },
    Tool {
        words: &["note", "notes"],
        name: "Notes",
        detail: "note buy milk keeps it; what was kept is found again",
        find: Tools::notes,
    },
    Tool {
        words: &["news"],
        name: "What is new in gevrek",
        detail: "What came with this version, and with those before",
        find: Tools::news,
    },
    Tool {
        words: &["sums"],
        name: "Sums",
        detail: "The answers that were copied lately",
        find: Tools::sums,
    },
    Tool {
        words: &["project", "projects"],
        name: "Projects",
        detail: "The folders your editor had open",
        find: Tools::projects,
    },
    Tool {
        words: &["bookmark", "bookmarks"],
        name: "Bookmarks",
        detail: "The pages your browser keeps",
        find: Tools::bookmarks,
    },
    Tool {
        words: &["ssh"],
        name: "Machines",
        detail: "Those of your ssh configuration, in the terminal",
        find: Tools::hosts,
    },
    Tool {
        words: &["beacon", "session", "sessions"],
        name: "Terminal sessions",
        detail: "Beacon's: go to one, open it again, or make one",
        find: Tools::sessions,
    },
    Tool {
        words: &["workflow", "workflows"],
        name: "Workflows",
        detail: "workflow save site keeps the programs of this workspace; workflow site opens them",
        find: Tools::workflows,
    },
    Tool {
        words: &["settings", "setting"],
        name: "System settings",
        detail: "A page of the system's own settings",
        find: Tools::settings,
    },
    Tool {
        words: &["kill", "processes", "process"],
        name: "Programs that run",
        detail: "And end one",
        find: Tools::kill,
    },
    Tool {
        words: &["port", "ports"],
        name: "Ports",
        detail: "Which program listens on which",
        find: Tools::ports,
    },
    Tool {
        words: &["weather"],
        name: "Weather",
        detail: "In a place, now and this week",
        find: Tools::weather,
    },
    Tool {
        words: &["define", "meaning"],
        name: "Dictionary",
        detail: "What an English word means",
        find: Tools::define,
    },
    Tool {
        words: &["translate"],
        name: "Translate",
        detail: "translate tr good morning: opens Google Translate",
        find: Tools::translate,
    },
];

/// Something that is asked for beside the drawing, and kept once it came.
struct Later<T> {
    asked: HashMap<String, std::sync::mpsc::Receiver<Result<T, String>>>,
    known: HashMap<String, (Result<T, String>, Instant)>,
    /// What is being typed, and since when: it is asked for once the
    /// typing rests.
    typing: Option<(String, Instant)>,
}

/// How long the typing rests before something is asked of the network.
const RESTS: Duration = Duration::from_millis(450);

impl<T> Default for Later<T> {
    fn default() -> Self {
        Self {
            asked: HashMap::new(),
            known: HashMap::new(),
            typing: None,
        }
    }
}

impl<T: Send + 'static> Later<T> {
    /// What is known by this name, none older than `lasts`; asked for
    /// where nothing is.
    fn get(
        &mut self,
        key: &str,
        rest: Duration,
        lasts: Duration,
        ask: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Option<&Result<T, String>> {
        let old = self
            .known
            .get(key)
            .is_some_and(|(_, at)| at.elapsed() > lasts);
        if old && !self.asked.contains_key(key)
            || !self.known.contains_key(key) && !self.asked.contains_key(key)
        {
            let since = match &self.typing {
                Some((typed, since)) if typed == key => *since,
                _ => {
                    self.typing = Some((key.to_string(), Instant::now()));
                    Instant::now()
                }
            };
            if since.elapsed() >= rest {
                self.typing = None;
                let (tell, told) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tell.send(ask());
                });
                self.asked.insert(key.to_string(), told);
            }
        }
        self.known.get(key).map(|(known, _)| known)
    }

    /// Whether something came, or is to be asked for now.
    fn hear(&mut self) -> bool {
        let known = &mut self.known;
        let before = self.asked.len();
        self.asked.retain(|key, told| {
            let came = match told.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(_) => Err("It fell over".to_string()),
                Ok(came) => came,
            };
            known.insert(key.clone(), (came, Instant::now()));
            false
        });
        before != self.asked.len()
            || self
                .typing
                .as_ref()
                .is_some_and(|(_, since)| since.elapsed() >= RESTS)
    }

    fn waits(&self) -> bool {
        !self.asked.is_empty() || self.typing.is_some()
    }
}

/// Where things are, and what is allowed.
#[derive(Debug, Clone, Default)]
pub struct Setting {
    pub home: PathBuf,
    pub downloads: PathBuf,
    /// Where the person's scripts and snippets are.
    pub config: PathBuf,
    /// Where the rates are kept.
    pub cache: PathBuf,
    /// Where what was chosen and worked out is remembered; empty: nowhere.
    pub state: PathBuf,
    pub places: files::Where,
    /// Other machines may be asked.
    pub online: bool,
    /// The gap between windows.
    pub gap: i32,
    /// A half asked for again goes on to the next display.
    pub half_on: bool,
    /// The addresses of calendars.
    pub calendars: Vec<String>,
    /// The folder photos go into.
    pub photos: PathBuf,
    /// The folders pictures of the screen go into.
    pub shots: Vec<PathBuf>,
    /// The person's keys for KLIPY's and GIPHY's moving pictures; empty:
    /// none.
    pub gifs_key: String,
    pub giphy_key: String,
    /// What the shell asks of the system; none in a test.
    pub system: Option<System>,
}

/// What is to come, and the people one knows.
#[derive(Default)]
struct Days {
    events: Vec<Event>,
    people: Vec<Person>,
    /// Calendars that could not be read, and why.
    not: Vec<String>,
}

/// The words of the camera's tool.
const CAMERA: &[&str] = &["camera", "webcam"];

const NOTHING_TO_COME: &str = "Nothing is to come";

/// A calendar's text, kept for a quarter of an hour: the launcher is made
/// anew each time it opens, and its card asks for it each time.
fn calendar(address: &str) -> Result<String, String> {
    static KEPT: LazyLock<Mutex<HashMap<String, (Instant, String)>>> =
        LazyLock::new(Default::default);
    if let Some((at, text)) = held(&KEPT).get(address) {
        if at.elapsed() < Duration::from_secs(900) {
            return Ok(text.clone());
        }
    }
    let text = web::calendar(address)?;
    held(&KEPT).insert(address.to_string(), (Instant::now(), text.clone()));
    Ok(text)
}

/// Where windows stood before they were put somewhere, by their numbers.
static BEFORE: LazyLock<Mutex<HashMap<u64, Frame>>> = LazyLock::new(Default::default);

impl Setting {
    /// Where things usually are: the person's own folders, and those that
    /// are named besides (`~` is the home).
    pub fn usual(config: PathBuf, cache: PathBuf, folders: &[String], ignored: &[String]) -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let named = folders
            .iter()
            .map(|folder| folder.trim())
            .filter(|folder| !folder.is_empty());
        let named = named.map(|folder| match folder.strip_prefix('~') {
            Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(folder),
        });
        // (The folders people keep things in go before the rest of the
        // home: they are found though the home holds more than is kept.)
        let own = [
            dirs::desktop_dir(),
            dirs::download_dir(),
            dirs::document_dir(),
        ];
        let places = files::Where {
            folders: own
                .into_iter()
                .flatten()
                .chain(named)
                .chain([home.clone()])
                .collect(),
            ignored: ignored.to_vec(),
        };
        let pictures = dirs::picture_dir().unwrap_or_else(|| home.join("Pictures"));
        let mut shots = vec![pictures.join("Screenshots")];
        // (macOS puts them on the desktop.)
        if cfg!(target_os = "macos") {
            shots.extend(dirs::desktop_dir());
        }
        Self {
            photos: pictures.join("Camera"),
            shots,
            downloads: dirs::download_dir().unwrap_or_else(|| home.join("Downloads")),
            home,
            config,
            cache,
            places,
            ..Default::default()
        }
    }

    /// Pictures of the screen are in this folder too (empty: in none).
    pub fn shots_also(&mut self, folder: &str) {
        let folder = match folder.trim().strip_prefix('~') {
            Some(rest) => self.home.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(folder.trim()),
        };
        if folder.is_absolute() && !self.shots.contains(&folder) {
            self.shots.insert(0, folder);
        }
    }
}

/// The files, once for the whole program: they are found while the
/// launcher is closed as well.
#[derive(Default)]
struct Index {
    places: std::sync::Arc<Vec<files::Place>>,
    of: files::Where,
    at: Option<Instant>,
    walking: bool,
    /// Counted up each time the files are other ones.
    round: u64,
}

static INDEX: LazyLock<Mutex<Index>> = LazyLock::new(Default::default);

/// How old the list of files may be before it is made anew.
const FILES_LAST: Duration = Duration::from_secs(300);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Look for the files, unless that was done just now for the same places.
fn look_for_files(of: &files::Where, again: bool) {
    let mut index = held(&INDEX);
    let new = index.at.is_some_and(|at| at.elapsed() < FILES_LAST) && index.of == *of;
    if index.walking || new && !again {
        return;
    }
    index.walking = true;
    let of = of.clone();
    std::thread::spawn(move || {
        let places = files::walk(&of, &AtomicBool::new(false));
        log::debug!("{} files and folders are known", places.len());
        let mut index = held(&INDEX);
        index.places = std::sync::Arc::new(places);
        index.of = of;
        index.at = Some(Instant::now());
        index.walking = false;
        index.round += 1;
    });
}

/// Since when the stopwatch runs.
static WATCH: Mutex<Option<Instant>> = Mutex::new(None);

/// The answers that were copied, the last first: what was asked, and what
/// it came to.
static SUMS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The file they are kept in over a restart; none in a test.
static SUMS_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Read them, the first time they are asked for.
fn know_sums(state: &Path) {
    let mut file = held(&SUMS_FILE);
    if file.is_some() || state.as_os_str().is_empty() {
        return;
    }
    let path = state.join("sums.json");
    if let Some(known) = std::fs::read(&path)
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
    {
        *held(&SUMS) = known;
    }
    *file = Some(path);
}

/// An answer was copied.
pub fn remember_sum(question: &str, answer: &str) {
    let mut sums = held(&SUMS);
    let one = (question.to_string(), answer.to_string());
    sums.retain(|known| *known != one);
    sums.insert(0, one);
    sums.truncate(50);
    if let Some(file) = &*held(&SUMS_FILE) {
        let written = serde_json::to_string(&*sums)
            .map_err(std::io::Error::other)
            .and_then(|text| crate::write_whole(file, &text));
        if let Err(error) = written {
            log::warn!("the answers cannot be kept: {error}");
        }
    }
}

static TIMERS: LazyLock<(Mutex<Timers>, Condvar)> = LazyLock::new(Default::default);

/// Read the timers that were kept, and tell each one when it is due, for as
/// long as the program runs.
pub fn watch_timers(file: PathBuf, tell: impl Fn(Timer) + Send + 'static) {
    *held(&TIMERS.0) = Timers::load(&file);
    std::thread::spawn(move || {
        let mut timers = held(&TIMERS.0);
        loop {
            let now = jiff::Timestamp::now().as_second();
            let due = timers.due(now);
            if !due.is_empty() {
                drop(timers);
                due.into_iter().for_each(&tell);
                timers = held(&TIMERS.0);
                continue;
            }
            // (Not longer than a minute at once: the machine may have slept,
            // and the clock may be put on.)
            let rest = timers.next(now).unwrap_or(3600).clamp(1, 60) as u64;
            timers = if timers.all.is_empty() {
                TIMERS
                    .1
                    .wait(timers)
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            } else {
                let waited = TIMERS.1.wait_timeout(timers, Duration::from_secs(rest));
                waited.unwrap_or_else(|poisoned| poisoned.into_inner()).0
            };
        }
    });
}

fn change_timers(change: impl FnOnce(&mut Timers)) {
    change(&mut held(&TIMERS.0));
    TIMERS.1.notify_all();
}

pub fn snippets_file(config: &Path) -> PathBuf {
    config.join("snippets.json")
}

pub fn notes_file(config: &Path) -> PathBuf {
    config.join("notes.md")
}

pub fn combos_file(config: &Path) -> PathBuf {
    config.join("emoji-combos.json")
}

pub fn layouts_file(config: &Path) -> PathBuf {
    config.join("window-layouts.json")
}

/// The texts that were copied and are kept.
pub fn kept_file(config: &Path) -> PathBuf {
    config.join("kept-copies.json")
}

pub fn packs_folder(config: &Path) -> PathBuf {
    config.join("extensions")
}

pub fn scripts_folder(config: &Path) -> PathBuf {
    config.join("scripts")
}

impl Job {
    /// Do it: this takes as long as it takes, and is not for the thread
    /// that draws.
    pub fn run(self, setting: &Setting) -> Result<Told, String> {
        let file = snippets_file(&setting.config);
        match self {
            Job::Machine(what) => machine::carry_out(what)?,
            Job::Script(script, arguments) => {
                let said = scripts::run(&script, &arguments)?;
                return Ok(match script.mode {
                    _ if said.is_empty() => Told::Nothing,
                    Mode::Silent => Told::Nothing,
                    Mode::Full => Told::Say(script.title, said),
                    Mode::Copy => Told::Copy(said),
                    Mode::Compact => {
                        Told::Say(script.title, said.lines().last().unwrap_or("").to_string())
                    }
                });
            }
            Job::Pack(command, given, copied) => {
                let said = command.run(&given, &copied)?;
                return Ok(match said.lines().last() {
                    Some(last) => Told::Say(command.title, last.to_string()),
                    None => Told::Nothing,
                });
            }
            Job::Plugin(question, chosen) => {
                return question.run(&setting.state, &chosen);
            }
            Job::End {
                process,
                name,
                force,
            } => processes::end(process, &name, force)?,
            Job::Restart(process, name) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                let program = (system.program)(process)
                    .ok_or_else(|| format!("It is not known where {name} is"))?;
                processes::end(process, &name, false)?;
                let begun = Instant::now();
                while processes::running().iter().any(|one| one.id == process) {
                    if begun.elapsed() > Duration::from_secs(20) {
                        return Err(format!("{name} did not end: it may be asking something"));
                    }
                    // (The program is nobody's child here: its end is seen by looking.)
                    std::thread::sleep(Duration::from_millis(250));
                }
                let mut command = std::process::Command::new(&program);
                crate::quiet(&mut command)
                    .spawn()
                    .map_err(|error| format!("{name} could not be started again: {error}"))?;
            }
            Job::Press(window, what) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                (system.press)(&window, &what)?;
            }
            Job::Photo(photo) => {
                if photo.width == 0 {
                    return Err("The camera gave no picture".to_string());
                }
                let system = setting.system.ok_or("The system cannot be asked")?;
                let stamp = ZonedDateTime::now().strftime("%Y-%m-%d %H-%M-%S");
                let path = (system.photo)(&photo, &setting.photos, &stamp.to_string())?;
                return Ok(Told::Say(
                    "The photo is taken".to_string(),
                    path.display().to_string(),
                ));
            }
            Job::Within(window, what) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                // (The launcher goes first, and the window gets the keyboard.)
                std::thread::sleep(Duration::from_millis(250));
                let items = (system.within)(&window, &what)?;
                if items.is_empty() {
                    return Ok(Told::Nothing);
                }
                let title = what.path.join(" ");
                let typed = format!("menu {title} ");
                let mut all = read_menus();
                all.retain(|one| (one.window, &one.title) != (window.id, &title));
                all.push(Read {
                    window: window.id,
                    title,
                    items,
                    at: Instant::now(),
                });
                return Ok(Told::Dispatch(
                    json!({"command": "launcher", "typed": typed}),
                ));
            }
            Job::TakeOff(how) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                (system.take_off)(&how)?;
            }
            Job::OpenWith(path) => {
                let mut command = std::process::Command::new("rundll32.exe");
                command.arg("shell32.dll,OpenAs_RunDLL").arg(&path);
                command.spawn().map_err(|error| error.to_string())?;
            }
            Job::OpenIn(path, program) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                // (The window manager starts it, as it starts every program:
                // it outlives the shell.)
                let words = (system.open_in)(&path, &program)?;
                let (program, args) = words.split_first().ok_or("It names no program")?;
                return Ok(Told::Dispatch(serde_json::json!({
                    "command": "exec", "program": program, "args": args,
                })));
            }
            Job::ToBin(path) => {
                machine::to_bin(&path)?;
                look_for_files(&setting.places, true);
            }
            Job::Show(path) => machine::show(&path)?,
            Job::KeepSnippet(snippet) => {
                let mut all = snippets::load(&file).map_err(|error| error.to_string())?;
                all.retain(|known| known.keyword.is_empty() || known.keyword != snippet.keyword);
                let name = snippet.name.clone();
                all.push(snippet);
                snippets::save(&file, &all).map_err(|error| error.to_string())?;
                return Ok(Told::Say("Snippet kept".to_string(), name));
            }
            Job::ForgetSnippet(snippet) => {
                let mut all = snippets::load(&file).map_err(|error| error.to_string())?;
                all.retain(|known| *known != snippet);
                snippets::save(&file, &all).map_err(|error| error.to_string())?;
            }
            Job::StartTimer(timer) => {
                let left = timer.left(jiff::Timestamp::now().as_second());
                let says = format!("{} in {}", timer.label, timers::shown(left));
                change_timers(|timers| timers.start(timer));
                return Ok(Told::Say("Timer".to_string(), says));
            }
            Job::PauseTimer(id) => {
                change_timers(|timers| timers.pause(id, jiff::Timestamp::now().as_second()))
            }
            Job::StopTimer(id) => change_timers(|timers| timers.remove(id)),
            Job::LookAgain => look_for_files(&setting.places, true),
            Job::Connect(host) => spots::connect(&host)?,
            Job::PaneWindow(pane) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                (system.pane_window)(pane)?;
            }
            Job::Session(name) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                return Ok(match (system.show_session)(&name)? {
                    Some(process) => Told::Window(process),
                    None => Told::Nothing,
                });
            }
            Job::KeepWorkflow(name, state) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                let (kept, left) = (system.note_workflow)(&state, &name)?;
                workflow::save(&setting.config, &kept)?;
                let mut says = vec![counted(kept.windows.len(), "window")];
                says.extend(left);
                return Ok(Told::Say(format!("Workflow {name}"), says.join(". ")));
            }
            Job::OpenWorkflow(name) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                let kept = workflow::load(&setting.config, &name)?;
                let (ready, left) = (system.ready_workflow)(kept);
                if !left.is_empty() {
                    log::info!(
                        "the workflow {name} is opened without {}, on show",
                        left.join(", ")
                    );
                }
                let command = DispatchCommand::OpenWorkflow {
                    workflow: Box::new(ready),
                };
                let command = serde_json::to_value(command).map_err(|error| error.to_string())?;
                return Ok(Told::Dispatch(command));
            }
            Job::ForgetWorkflow(name) => workflow::remove(&setting.config, &name)?,
            Job::KeepNote(text) => {
                notes::add(&notes_file(&setting.config), &text)
                    .map_err(|error| error.to_string())?;
                return Ok(Told::Say("Note kept".to_string(), text));
            }
            Job::ForgetNote(note) => notes::forget(&notes_file(&setting.config), &note)
                .map_err(|error| error.to_string())?,
            Job::KeepCopy(text, kept) => copies::keep(&kept_file(&setting.config), &text, kept)
                .map_err(|error| error.to_string())?,
            Job::KeepCombo(combo) => {
                combos::keep(&combos_file(&setting.config), &combo)?;
                return Ok(Told::Say(
                    format!("{} is kept", combo.emoji),
                    format!("Found with emoji {}", combo.name),
                ));
            }
            Job::ForgetCombo(emoji) => combos::forget(&combos_file(&setting.config), &emoji)?,
            Job::Import(from, password) => {
                let (found, links) = imports::read(&from, &password)?;
                let nothing = found.is_empty();
                let mut all = snippets::load(&file).map_err(|error| error.to_string())?;
                let before = all.len();
                // (One's own word stays one's own.)
                for one in found {
                    let known = all.iter().any(|known| {
                        *known == one || !one.keyword.is_empty() && known.keyword == one.keyword
                    });
                    if !known {
                        all.push(one);
                    }
                }
                let new = all.len() - before;
                snippets::save(&file, &all).map_err(|error| error.to_string())?;
                let says = match nothing {
                    true => String::new(),
                    false => {
                        format!("{new} snippets are new; those whose word was taken were left")
                    }
                };
                return Ok(match links.is_empty() {
                    true => Told::Say("Snippets".to_string(), says),
                    false => Told::Links(links, says),
                });
            }
            Job::KeepLayout(name, windows) => {
                let told = windows.as_ref().map(|windows| windows.len());
                layouts::keep(&layouts_file(&setting.config), &name, windows)
                    .map_err(|error| error.to_string())?;
                return Ok(match told {
                    Some(count) => Told::Say(
                        format!("Layout {name}"),
                        format!("{count} windows are kept"),
                    ),
                    None => Told::Nothing,
                });
            }
            Job::Switch(switch) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                (system.switch)(&switch)?;
            }
            Job::ReadFile(path) => {
                let size = std::fs::metadata(&path).map_or(0, |data| data.len());
                if size > 64 << 20 {
                    return Err("The picture is too large to be read".to_string());
                }
                let picture = std::fs::read(&path).map_err(|error| error.to_string())?;
                return Job::Read(picture.into()).run(setting);
            }
            Job::Read(picture) => {
                let system = setting.system.ok_or("The system cannot be asked")?;
                return Ok(Told::Copy((system.words)(&picture)?));
            }
            Job::Speed => {
                let (down, up) = web::speed()?;
                return Ok(Told::Say(
                    "Speed of the connection".to_string(),
                    format!("{down:.0} Mbit/s down, {up:.0} Mbit/s up"),
                ));
            }
            Job::Watch => {
                let mut watch = held(&WATCH);
                return Ok(match watch.take() {
                    Some(since) => Told::Say("Stopwatch".to_string(), lasted(since.elapsed())),
                    None => {
                        *watch = Some(Instant::now());
                        Told::Nothing
                    }
                });
            }
        }
        Ok(Told::Nothing)
    }
}

/// Everything the tools answer to a text, without a launcher; what is asked
/// of the disk or the network is waited for, but not longer than `patience`.
pub fn ask(setting: Setting, wm: Value, typed: &str, patience: Duration) -> Vec<Found> {
    let mut tools = Tools::new(setting, String::new(), wm);
    let begun = Instant::now();
    loop {
        tools.hear();
        let found = tools.asked(typed).unwrap_or_else(|| {
            let now = ZonedDateTime::now();
            let sum = crate::sums::answer(typed, &now);
            let sum = sum.map(|sum| Found::of_answer(&sum, Sign::Text));
            let mut found: Vec<Found> = sum.into_iter().collect();
            found.extend(tools.first(typed, &now));
            let answered = !found.is_empty();
            found.extend(tools.after(typed, answered));
            found
        });
        if !tools.waits() || begun.elapsed() > patience {
            return found;
        }
        // (What the tools wait for comes from several places: looked at.)
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// The tools of one launcher, while it is open.
#[derive(Default)]
pub struct Tools {
    setting: Setting,
    /// What was copied last.
    copied: String,
    /// What the window manager says of its displays.
    wm: Value,
    scripts: Vec<Script>,
    packs: Vec<packs::Command>,
    /// What the programs of extensions answered.
    plugged: Later<Vec<Found>>,
    used: Used,
    snippets: Vec<Snippet>,
    running: Later<(Vec<Process>, Vec<Listener>)>,
    pages: Later<Vec<Answer>>,
    playing: Later<Option<Playing>>,
    /// What the camera shows, where it is on; and that it is news.
    look: Option<Look>,
    look_is_new: bool,
    rates: Later<web::Rates>,
    spots: Later<Spots>,
    notes: Vec<Note>,
    kept: Vec<String>,
    days: Later<Days>,
    room: Later<Vec<space::Taken>>,
    devices: Later<Vec<Switched>>,
    load: Later<Vec<(String, String)>>,
    installed: Later<Vec<(String, String, String)>>,
    /// Of one file.
    opens: Later<Vec<(String, String)>>,
    gifs: Later<Vec<web::Gif>>,
    shots: Later<Vec<files::Place>>,
    sessions: Later<Vec<Session>>,
    /// What can be pressed in which window.
    pressed: Later<Vec<(Window, Pressed)>>,
    round: u64,
    /// That of the words in the pictures, as it was seen last.
    shots_round: u64,
}

const LISTED: usize = 200;

/// The endings of pictures that are shown small, and read.
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

impl Tools {
    pub fn new(setting: Setting, copied: String, wm: Value) -> Self {
        look_for_files(&setting.places, false);
        know_sums(&setting.state);
        let snippets = snippets::load(&snippets_file(&setting.config)).unwrap_or_else(|error| {
            log::warn!("the snippets cannot be read: {error}");
            Vec::new()
        });
        Self {
            notes: notes::load(&notes_file(&setting.config)),
            kept: copies::load(&kept_file(&setting.config)).unwrap_or_else(|error| {
                log::warn!("the kept texts cannot be read: {error}");
                Vec::new()
            }),
            scripts: scripts::of_folder(&scripts_folder(&setting.config)),
            packs: packs::of_folder(&packs_folder(&setting.config)),
            used: if setting.state.as_os_str().is_empty() {
                Used::default()
            } else {
                Used::load(&setting.state.join("launcher-used.json"))
            },
            snippets,
            copied,
            wm,
            setting,
            ..Default::default()
        }
    }

    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    /// Whether there is more to show than before.
    pub fn hear(&mut self) -> bool {
        let round = held(&INDEX).round;
        let files = std::mem::replace(&mut self.round, round) != round;
        let read = shots::round();
        let shots = std::mem::replace(&mut self.shots_round, read) != read;
        // (Each is asked: none is left waiting for the others.)
        let heard = [
            self.running.hear(),
            self.pages.hear(),
            self.playing.hear(),
            self.rates.hear(),
            self.spots.hear(),
            self.days.hear(),
            self.room.hear(),
            self.devices.hear(),
            self.load.hear(),
            self.installed.hear(),
            self.opens.hear(),
            self.gifs.hear(),
            self.shots.hear(),
            self.sessions.hear(),
            self.pressed.hear(),
            self.plugged.hear(),
        ];
        let look = std::mem::take(&mut self.look_is_new);
        files || shots || look || heard.contains(&true)
    }

    /// What the camera shows now; nothing: it is off.
    pub fn looks(&mut self, look: Option<Look>) {
        self.look_is_new |= self.look != look;
        self.look = look;
    }

    /// The camera that is meant, where its tool is asked: a part of its
    /// name, or nothing for any.
    pub fn camera_asked<'a>(&self, typed: &'a str) -> Option<&'a str> {
        let (tool, rest) = self.led(typed)?;
        (tool.words == CAMERA).then_some(rest)
    }

    pub fn waits(&self) -> bool {
        self.running.waits()
            || self.pages.waits()
            || self.playing.waits()
            || self.rates.waits()
            || self.spots.waits()
            || self.days.waits()
            || self.room.waits()
            || self.devices.waits()
            || self.load.waits()
            || self.installed.waits()
            || self.opens.waits()
            || self.gifs.waits()
            || self.shots.waits()
            || self.sessions.waits()
            || self.pressed.waits()
            || self.plugged.waits()
            || held(&INDEX).walking
            || shots::progress().0 > 0
    }

    /// The tool whose word is typed first, and what comes after it.
    fn led<'a>(&self, typed: &'a str) -> Option<(&'static Tool, &'a str)> {
        let typed = typed.trim_start();
        let (word, rest) = typed.split_once(char::is_whitespace)?;
        let tool = TOOLS.iter().find(|tool| {
            tool.words
                .iter()
                .any(|known| known.eq_ignore_ascii_case(word))
        })?;
        Some((tool, rest.trim()))
    }

    /// What a tool finds, where one is asked; none: nothing is a tool's.
    pub fn asked(&mut self, typed: &str) -> Option<Vec<Found>> {
        let begun = typed.trim_start();
        // (`/` and a word lists what can be typed: a path there has a second
        // stroke.)
        let is_path = begun.starts_with('~')
            || begun.starts_with('/') && begun[1..].contains('/')
            || matches!(begun.get(1..3), Some(":\\" | ":/"));
        if is_path {
            let found = files::beside(begun, &self.setting.home, LISTED);
            if !found.is_empty() {
                return Some(
                    found
                        .iter()
                        .map(|place| self.of_place(place, true))
                        .collect(),
                );
            }
        }
        if let Some((tool, rest)) = self.led(typed) {
            return Some((tool.find)(self, rest));
        }
        // An extension's command by a word of its own.
        let (word, rest) = begun.split_once(char::is_whitespace)?;
        let word = word.to_lowercase();
        let command = self.packs.iter().find(|one| one.word == word)?.clone();
        Some(self.of_command(&command, rest.trim()))
    }

    /// What is said without being asked: the answers to what is typed, to
    /// stand before the programs.
    pub fn first(&mut self, typed: &str, now: &ZonedDateTime) -> Vec<Found> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Vec::new();
        }
        if let Some(timer) = timers::read(typed, now) {
            let left = timer.left(now.timestamp().as_second());
            let at = jiff::Timestamp::from_second(timer.due)
                .map(|due| {
                    due.to_zoned_datetime(now.time_zone().clone())
                        .strftime("%H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            return vec![Found::new(
                format!("{} in {}", timer.label, timers::shown(left)),
                format!("Start it: told at {at}"),
                Sign::Clock,
                Act::Do(Job::StartTimer(timer)),
            )];
        }
        if let Some((value, from, to)) = web::exchange(typed).filter(|_| self.setting.online) {
            let file = self.setting.cache.join("rates.json");
            let hour = Duration::from_secs(3600);
            let rates = self
                .rates
                .get("rates", Duration::ZERO, hour, move || web::rates(&file));
            return match rates {
                Some(Ok(rates)) => web::exchanged(rates, value, &from, &to)
                    .map(|answer| Found::of_answer(&answer, Sign::Text))
                    .into_iter()
                    .collect(),
                Some(Err(why)) => vec![Found::new(
                    why.clone(),
                    "The rates are not there",
                    Sign::Web,
                    Act::Nothing,
                )],
                None => vec![asking("What money is worth today")],
            };
        }
        if let Some(share) = web::share(typed).filter(|_| self.setting.online) {
            return self.page(&share.clone(), move || web::price(&share));
        }
        if let Some(address) = addresses::address(typed) {
            if typed.contains("://") {
                let mut found = vec![to_open(&address)];
                let answers = crate::answers(typed, now);
                found.extend(
                    answers
                        .iter()
                        .map(|answer| Found::of_answer(answer, Sign::Text)),
                );
                return found;
            }
        }
        crate::answers(typed, now)
            .iter()
            .map(|answer| Found::of_answer(answer, Sign::Text))
            .collect()
    }

    /// What is found by a name without a tool's word, to stand after the
    /// programs. `answered`: what is typed has an answer already, and files
    /// have to be named so, not only to have its letters in their names.
    pub fn after(&mut self, typed: &str, answered: bool) -> Vec<Found> {
        let typed = typed.trim();
        let mut found = Vec::new();
        if typed.is_empty() {
            return found;
        }
        let lower = typed.to_lowercase();
        // A snippet by its very word goes before everything else here.
        found.extend(
            self.snippets
                .iter()
                .filter(|snippet| {
                    !snippet.keyword.is_empty() && snippet.keyword.to_lowercase() == lower
                })
                .map(|snippet| self.of_snippet(snippet, "")),
        );
        found.extend(
            addresses::address(typed)
                .filter(|_| !typed.contains("://"))
                .map(|address| to_open(&address)),
        );
        found.extend(
            TOOLS
                .iter()
                .filter(|tool| {
                    lower.chars().count() >= 2
                        && (tool.words.iter().any(|word| word.starts_with(&lower))
                            || tool.name.to_lowercase().starts_with(&lower))
                })
                .map(of_tool),
        );
        if lower.chars().count() < 3 {
            return found;
        }
        // (From here on, what is chosen often goes before the rest.)
        let settled = found.len();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let named = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|word| {
                text.split(|c: char| !c.is_alphanumeric())
                    .any(|part| part.starts_with(word))
            })
        };
        found.extend(
            self.scripts
                .iter()
                .filter(|script| {
                    named(&script.title)
                        || script.keywords.split([' ', ',']).any(|word| word == lower)
                })
                .take(4)
                .map(of_script),
        );
        found.extend(
            self.packs
                .iter()
                .filter(|command| {
                    let word = |word: &String| word.to_lowercase() == lower;
                    named(&command.title) || command.keywords.iter().any(word)
                })
                .take(4)
                .map(|command| self.of_pack(command, "")),
        );
        found.extend(
            self.commands()
                .into_iter()
                .filter(|command| named(&command.title))
                .take(4),
        );
        for (kind, sign) in [
            (
                Self::known_projects as fn(&mut Self) -> &[Spot],
                Sign::Folder,
            ),
            (Self::known_hosts, Sign::Program),
            (Self::known_bookmarks, Sign::Web),
        ] {
            found.extend(
                spots::find(kind(self), typed)
                    .into_iter()
                    .filter(|spot| named(&spot.name))
                    .take(2)
                    .map(|spot| of_spot(spot, sign.clone())),
            );
        }
        found.extend(
            spots::SETTINGS
                .iter()
                .filter(|(name, _)| named(name))
                .take(2)
                .map(|(name, page)| of_setting(name, page)),
        );
        let index = held(&INDEX).places.clone();
        found.extend(
            if answered {
                files::find_named(&index, typed, 3)
            } else {
                files::find(&index, typed, 3)
            }
            .into_iter()
            .map(|place| self.of_place(place, false)),
        );
        found[settled..].sort_by_key(|one| std::cmp::Reverse(self.used.count(&one.title)));
        found
    }

    /// What the machine can be told, all of it.
    pub fn commands(&self) -> Vec<Found> {
        let mut all: Vec<Found> = Do::all()
            .map(|(what, name, detail)| Found {
                sure: what.is_final(),
                ..Found::new(name, detail, Sign::Machine, Act::Do(Job::Machine(what)))
            })
            .collect();
        for (name, detail, end) in [
            ("Sleep", "The machine sleeps", "sleep"),
            (
                "Restart",
                "Every program ends, and the machine starts anew",
                "restart",
            ),
            (
                "Shut down",
                "Every program ends, and the machine is off",
                "shut_down",
            ),
        ] {
            all.push(Found {
                sure: end != "sleep",
                ..Found::new(name, detail, Sign::Machine, Act::End(end))
            });
        }
        all.push(Found::new(
            "Keep awake",
            "No sleep and no dark display, until told again",
            Sign::Machine,
            Act::Awake,
        ));
        all.push(Found::new(
            "Copy words off the screen",
            "Choose a part of it; the words in it, or what a code says, are copied",
            Sign::Text,
            Act::ReadScreen,
        ));
        all.push(Found::new(
            "Put the notifications away",
            "Those on the screen go; the centre still lists them",
            Sign::Machine,
            Act::PutAway,
        ));
        all.push(Found::new(
            "Confetti",
            "Over the whole display",
            Sign::Machine,
            Act::Confetti,
        ));
        let camera = match () {
            () if cfg!(windows) => "microsoft.windows.camera:",
            () if cfg!(target_os = "macos") => "/System/Applications/Photo Booth.app",
            () => "",
        };
        if !camera.is_empty() {
            all.push(Found::new(
                "Camera",
                "The system's own",
                Sign::Machine,
                Act::Open(camera.to_string()),
            ));
        }
        if !cfg!(target_os = "macos") {
            all.push(Found::new(
                "Pick a colour",
                "One of the screen's, copied as #40e0d0",
                Sign::Text,
                Act::PickColour,
            ));
        }
        let bin = if cfg!(windows) {
            "shell:RecycleBinFolder".to_string()
        } else if cfg!(target_os = "macos") {
            self.setting.home.join(".Trash").display().to_string()
        } else {
            "trash:///".to_string()
        };
        all.push(Found::new(
            "Open the bin",
            "What was thrown away",
            Sign::Folder,
            Act::Open(bin),
        ));
        if let Some(path) = files::latest_download(&self.setting.downloads) {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut found = self.of_place(&files::Place::of(path), false);
            found.title = "Latest download".to_string();
            found.detail = name;
            all.push(found);
        }
        let windows = self.windows();
        if !windows.is_empty() {
            let close = |all: bool| {
                let closed = windows.iter().filter(|(_, _, focused)| all || !focused);
                Act::Dispatch(
                    closed
                        .map(|(id, ..)| json!({"command": "close_window", "selector": handle(*id)}))
                        .collect(),
                )
            };
            all.push(Found {
                sure: true,
                ..Found::new(
                    "Close every window",
                    "Each is asked to close",
                    Sign::Window,
                    close(true),
                )
            });
            all.push(Found {
                sure: true,
                ..Found::new(
                    "Close every other window",
                    "All but the one in use",
                    Sign::Window,
                    close(false),
                )
            });
        }
        all.push(Found::new(
            "Look for files again",
            "The list of files is made anew",
            Sign::File,
            Act::Do(Job::LookAgain),
        ));
        all
    }

    /// The windows: number, place, and whether it is the one in use.
    fn windows(&self) -> Vec<(u64, Frame, bool)> {
        let monitors = self.wm["monitors"].as_array().into_iter().flatten();
        monitors
            .flat_map(|monitor| monitor["workspaces"].as_array().into_iter().flatten())
            .flat_map(|workspace| {
                workspace["detailed_windows"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .filter(|window| window["is_border_window"] != true)
            .filter_map(|window| {
                Some((
                    window["window_id"].as_u64()?,
                    frame_of(&window["position"], &window["size"])?,
                    window["is_focused"] == true,
                ))
            })
            .collect()
    }

    /// Those windows with the program and the title of each.
    fn named_windows(&self) -> Vec<(u64, String, String)> {
        let mut found = Vec::new();
        for monitor in self.wm["monitors"].as_array().into_iter().flatten() {
            for workspace in monitor["workspaces"].as_array().into_iter().flatten() {
                let windows = workspace["detailed_windows"].as_array();
                for window in windows.into_iter().flatten() {
                    let text = |name: &str| window[name].as_str().unwrap_or("").to_string();
                    if let (Some(id), true) = (
                        window["window_id"].as_u64(),
                        window["is_border_window"] != true,
                    ) {
                        found.push((id, text("class"), text("title")));
                    }
                }
            }
        }
        found
    }

    /// The windows that are wanted by their id and class, as the system is
    /// asked of them.
    fn told_windows(&self, wanted: impl Fn(u64, &str) -> bool) -> Vec<Window> {
        let named = self.named_windows().into_iter();
        named
            .filter(|(id, class, _)| wanted(*id, class))
            .map(|(id, _, title)| Window {
                id,
                process: self.process_of(id).unwrap_or_default(),
                title,
            })
            .collect()
    }

    fn process_of(&self, id: u64) -> Option<u32> {
        let monitors = self.wm["monitors"].as_array()?.iter();
        let workspaces =
            monitors.flat_map(|one| one["workspaces"].as_array().into_iter().flatten());
        let mut windows =
            workspaces.flat_map(|one| one["detailed_windows"].as_array().into_iter().flatten());
        let window = windows.find(|window| window["window_id"].as_u64() == Some(id))?;
        window["pid"].as_u64()?.try_into().ok()
    }

    /// Something was chosen: where the windows it moves stood is known, to
    /// put them there again; and what is not a text of the person's is
    /// remembered by its name (`title`), to go first the next time.
    pub fn chosen(&mut self, act: &Act, title: &str) {
        let name = match act {
            Act::Copy(text) => emoji::is_one(text).then_some(text.as_str()),
            Act::Open(_) | Act::Dispatch(_) | Act::Awake => Some(title),
            Act::Do(
                Job::Machine(_) | Job::Script(..) | Job::Pack(..) | Job::Connect(_) | Job::Speed,
            ) => Some(title),
            _ => None,
        };
        if let Some(name) = name {
            self.used.bump(name, jiff::Timestamp::now().as_second());
        }
        let Act::Dispatch(commands) = act else {
            return;
        };
        let windows = self.windows();
        let mut before = held(&BEFORE);
        for command in commands
            .iter()
            .filter(|command| command["command"] == "move_window")
        {
            let id = command["selector"]["value"].as_u64();
            if let Some((id, frame, _)) = windows.iter().find(|(one, ..)| Some(*one) == id) {
                before.insert(*id, *frame);
            }
        }
        before.retain(|id, _| windows.iter().any(|(one, ..)| one == id));
    }

    /// `save work`, `layout work`: where every window stands.
    fn layouts(&self, typed: &str) -> Option<Vec<Found>> {
        let (word, name) = typed.split_once(' ').unwrap_or((typed, ""));
        let name = name.trim();
        match word {
            "save" if name.is_empty() => Some(vec![Found::new(
                "Keep where the windows stand",
                "Type a name for it",
                Sign::Window,
                Act::Nothing,
            )]),
            "save" => {
                let frames = self.windows();
                let stood: Vec<Stood> = self
                    .named_windows()
                    .into_iter()
                    .filter_map(|(id, class, title)| {
                        let (_, frame, _) = frames.iter().find(|(one, ..)| *one == id)?;
                        Some(Stood {
                            class,
                            title,
                            x: frame.x,
                            y: frame.y,
                            width: frame.width,
                            height: frame.height,
                        })
                    })
                    .collect();
                Some(vec![Found::new(
                    format!("Keep it as {name}"),
                    format!("Where {} windows stand", stood.len()),
                    Sign::Window,
                    Act::Do(Job::KeepLayout(name.to_string(), Some(stood))),
                )])
            }
            "layout" | "layouts" => {
                let all: Layouts = layouts::load(&layouts_file(&self.setting.config))
                    .unwrap_or_else(|error| {
                        log::warn!("the layouts cannot be read: {error}");
                        Layouts::new()
                    });
                let open = self.named_windows();
                let found: Vec<Found> = all
                    .iter()
                    .filter(|(known, _)| known.to_lowercase().contains(&name.to_lowercase()))
                    .map(|(known, stood)| {
                        let to = layouts::matched(stood, &open);
                        Found {
                            more: vec![(
                                "Forget this layout".to_string(),
                                Act::Do(Job::KeepLayout(known.clone(), None)),
                            )],
                            ..Found::new(
                                known.clone(),
                                format!("{} of its {} windows are open", to.len(), stood.len()),
                                Sign::Window,
                                Act::Dispatch(
                                    to.into_iter().flat_map(|(id, to)| put(id, to)).collect(),
                                ),
                            )
                        }
                    })
                    .collect();
                Some(if found.is_empty() {
                    vec![Found::new(
                        "No layout is kept",
                        "window save, and a name, keeps where the windows stand",
                        Sign::Window,
                        Act::Nothing,
                    )]
                } else {
                    found
                })
            }
            _ => None,
        }
    }

    fn quit(&mut self, typed: &str) -> Vec<Found> {
        let lower = typed.to_lowercase();
        let mut programs: Vec<(String, Vec<u64>, String)> = Vec::new();
        for (id, class, title) in self.named_windows() {
            if class.is_empty() {
                continue;
            }
            match programs.iter_mut().find(|(known, ..)| *known == class) {
                Some((_, ids, _)) => ids.push(id),
                None => programs.push((class, vec![id], title)),
            }
        }
        programs
            .into_iter()
            .filter(|(class, _, title)| format!("{class} {title}").to_lowercase().contains(&lower))
            .map(|(class, ids, title)| {
                let close = ids
                    .iter()
                    .map(|id| json!({"command": "close_window", "selector": handle(*id)}));
                let detail = match ids.len() {
                    1 => title,
                    many => format!("{many} windows"),
                };
                Found::new(class, detail, Sign::Window, Act::Dispatch(close.collect()))
            })
            .collect()
    }

    fn hide(&mut self, typed: &str) -> Vec<Found> {
        self.hidden(typed, true)
    }

    fn show(&mut self, typed: &str) -> Vec<Found> {
        self.hidden(typed, false)
    }

    /// The programs with windows to minimize, or to bring back; the one in
    /// use first.
    fn hidden(&self, typed: &str, hide: bool) -> Vec<Found> {
        let lower = typed.to_lowercase();
        let monitors = self.wm["monitors"].as_array().into_iter().flatten();
        let windows = monitors
            .flat_map(|monitor| monitor["workspaces"].as_array().into_iter().flatten())
            .flat_map(|workspace| workspace["detailed_windows"].as_array())
            .flatten()
            .filter(|window| window["is_border_window"] != true)
            .filter(|window| (window["is_minimized"] == true) != hide);
        let mut programs: Vec<(&str, Vec<u64>, &str, bool)> = Vec::new();
        for window in windows {
            let text = |name: &str| window[name].as_str().unwrap_or("");
            let (class, title, used) = (text("class"), text("title"), window["is_focused"] == true);
            let Some(id) = window["window_id"].as_u64().filter(|_| !class.is_empty()) else {
                continue;
            };
            match programs.iter_mut().find(|(known, ..)| *known == class) {
                Some((_, ids, _, in_use)) => {
                    ids.push(id);
                    *in_use |= used;
                }
                None => programs.push((class, vec![id], title, used)),
            }
        }
        programs.sort_by_key(|(.., in_use)| !in_use);
        let found: Vec<Found> = programs
            .into_iter()
            .filter(|(class, _, title, _)| {
                format!("{class} {title}").to_lowercase().contains(&lower)
            })
            .map(|(class, ids, title, _)| {
                let each = ids.iter().map(|id| {
                    json!({"command": "set_window_minimized", "selector": handle(*id), "enabled": hide})
                });
                let detail = match ids.len() {
                    1 => title.to_string(),
                    many => format!("{many} windows"),
                };
                Found::new(class, detail, Sign::Window, Act::Dispatch(each.collect()))
            })
            .collect();
        if found.is_empty() && typed.is_empty() && !hide {
            return vec![Found::new(
                "No window is minimized",
                "",
                Sign::Window,
                Act::Nothing,
            )];
        }
        found
    }

    fn monitor(&mut self, typed: &str) -> Vec<Found> {
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let lasts = Duration::from_secs(2);
        let load = self
            .load
            .get("", Duration::ZERO, lasts, move || Ok((system.load)()));
        let mut found: Vec<Found> = match load {
            Some(Ok(load)) => load
                .iter()
                .map(|(name, says)| {
                    let copy = Act::Copy(format!("{name}: {says}"));
                    Found::new(format!("{name}   {says}"), "", Sign::Machine, copy)
                })
                .collect(),
            _ => vec![asking("How busy the machine is")],
        };
        // (The list is by memory: the largest first.)
        if let Some((mut running, _)) = self.what_runs() {
            running.sort_by_key(|one| std::cmp::Reverse(one.memory));
            let typed = typed.to_lowercase();
            running.retain(|one| one.name.to_lowercase().contains(&typed));
            found.extend(running.into_iter().take(15).map(|one| {
                let detail = processes::size(one.memory);
                of_process(one.id, &one.name, &one.name, detail)
            }));
        }
        found
    }

    fn uninstall(&mut self, typed: &str) -> Vec<Found> {
        let none = |title: &str| vec![Found::new(title, "", Sign::Program, Act::Nothing)];
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let minute = Duration::from_secs(60);
        let known =
            self.installed
                .get("", Duration::ZERO, minute, move || Ok((system.installed)()));
        let Some(Ok(known)) = known else {
            return vec![asking("What is installed")];
        };
        if known.is_empty() {
            return none("This system's own way takes programs off");
        }
        let typed = gevrek_letters::plain(typed);
        known
            .iter()
            .filter(|(name, ..)| gevrek_letters::plain(name).contains(&typed))
            .take(LISTED)
            .map(|(name, detail, how)| Found {
                sure: true,
                ..Found::new(
                    name.clone(),
                    detail.clone(),
                    Sign::Program,
                    Act::Do(Job::TakeOff(how.clone())),
                )
            })
            .collect()
    }

    /// `with ~/notes.txt kate`: the programs that open a file.
    fn with(&mut self, typed: &str) -> Vec<Found> {
        let none = |title: &str| vec![Found::new(title, "", Sign::File, Act::Nothing)];
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let at_home = |typed: &str| match typed.strip_prefix("~/") {
            Some(rest) => self.setting.home.join(rest),
            None => PathBuf::from(typed),
        };
        // (A name may have blanks: the longest beginning that is a file is
        // it, and the rest is the program's name.)
        let ends = typed.match_indices(' ').map(|(at, _)| at);
        let ends: Vec<usize> = ends.chain([typed.len()]).collect();
        let file = ends.iter().rev().find_map(|end| {
            let file = at_home(&typed[..*end]);
            (file.is_absolute() && file.is_file()).then(|| (file, typed[*end..].trim()))
        });
        let Some((file, named)) = file else {
            let beside = files::beside(typed, &self.setting.home, LISTED);
            if beside.is_empty() {
                return none("Type a file's name after it");
            }
            return beside
                .into_iter()
                .filter_map(|place| {
                    let name = place.path.file_name()?.to_string_lossy().into_owned();
                    let path = place.path.display();
                    let (sign, next) = match place.folder {
                        true => (
                            Sign::Folder,
                            format!("with {path}{}", std::path::MAIN_SEPARATOR),
                        ),
                        false => (Sign::File, format!("with {path} ")),
                    };
                    Some(Found::new(name, "", sign, Act::Type(next)))
                })
                .collect();
        };
        let key = file.display().to_string();
        let minute = Duration::from_secs(60);
        let asked = file.clone();
        let known = self.opens.get(&key, Duration::ZERO, minute, move || {
            Ok((system.opens)(&asked))
        });
        let Some(Ok(known)) = known else {
            return vec![asking("Which programs open it")];
        };
        if known.is_empty() {
            return none("No program says that it opens this");
        }
        let named = gevrek_letters::plain(named);
        known
            .iter()
            .filter(|(_, name)| gevrek_letters::plain(name).contains(&named))
            .take(LISTED)
            .map(|(id, name)| {
                Found::new(
                    name.clone(),
                    format!("Open {key}"),
                    Sign::Program,
                    Act::Do(Job::OpenIn(file.clone(), id.clone())),
                )
            })
            .collect()
    }

    /// What can be pressed in some windows, of those that `typed` names.
    fn pressed(
        &mut self,
        key: &str,
        typed: &str,
        windows: Vec<Window>,
        none: &str,
        ask: fn(&Window) -> Vec<Pressed>,
    ) -> Vec<Found> {
        // (Each window's by itself: another may be in use the next time.)
        let ids: Vec<String> = windows.iter().map(|one| one.id.to_string()).collect();
        let key = format!("{key} {}", ids.join(" "));
        let minute = Duration::from_secs(60);
        self.pressed
            .known
            .retain(|_, (_, at)| at.elapsed() < minute);
        let refused = self.pressed.known.get(&key).is_some_and(|(all, _)| {
            let mut all = all.iter().flatten();
            all.any(|(_, one)| one.kind == Pressed::ALLOW)
        });
        let lasts = Duration::from_secs(if refused { 2 } else { 20 });
        let found = self.pressed.get(&key, Duration::ZERO, lasts, move || {
            // (At the same time: one program that hangs is waited for once.)
            Ok(std::thread::scope(|all| {
                let each: Vec<_> = windows
                    .iter()
                    .map(|window| (window.clone(), all.spawn(move || ask(window))))
                    .collect();
                let each = each.into_iter().flat_map(|(window, asked)| {
                    let found = asked.join().unwrap_or_default();
                    found.into_iter().map(move |one| (window.clone(), one))
                });
                each.collect()
            }))
        });
        let Some(Ok(found)) = found else {
            return vec![asking("What the windows can be told")];
        };
        if found.is_empty() {
            return vec![Found::new(none, "", Sign::Window, Act::Nothing)];
        }
        let mut found = found.clone();
        // (What was read of a menu stands before its title.)
        for read in read_menus().iter() {
            let is = |(window, one): &(Window, Pressed)| {
                window.id == read.window && one.is_closed() && one.path[0] == read.title
            };
            if let Some(at) = found.iter().position(is) {
                let window = found[at].0.clone();
                let items = read.items.iter().map(|one| (window.clone(), one.clone()));
                found.splice(at..at, items.collect::<Vec<_>>());
            }
        }
        // (Asked of every window, and answered by the session for all.)
        if let Some((window, one)) = found.iter().find(|(_, one)| one.kind == Pressed::ALLOW) {
            if found.iter().all(|(_, one)| one.kind == Pressed::ALLOW) {
                return vec![Found::new(
                    one.path.join(" "),
                    "Accessibility is off. Programs begun after it is on may need it too",
                    Sign::Window,
                    Act::Do(Job::Press(window.clone(), one.clone())),
                )];
            }
        }
        let typed = gevrek_letters::plain(typed);
        found
            .into_iter()
            .filter(|(_, one)| one.kind != Pressed::ALLOW)
            .filter(|(_, one)| {
                let all = gevrek_letters::plain(&one.path.join(" "));
                typed.split_whitespace().all(|word| all.contains(word))
            })
            .take(LISTED)
            .filter_map(|(window, one)| {
                let (name, before) = one.path.split_last()?;
                let detail = match before.is_empty() {
                    true => window.title.clone(),
                    false => before.join(" \u{203a} "),
                };
                let detail = match one.keys.is_empty() {
                    true => detail,
                    false => format!("{detail}  \u{b7}  {}", one.keys),
                };
                let to = json!({"command": "focus_window", "selector": handle(window.id)});
                let name = name.clone();
                let (detail, press) = match one.is_closed() {
                    true => (
                        "Opens it to list what is in it".to_string(),
                        Act::Do(Job::Within(window, one)),
                    ),
                    false => (detail, Act::Do(Job::Press(window, one))),
                };
                let act = Act::All(vec![Act::Dispatch(vec![to]), press]);
                Some(Found::new(name, detail, Sign::Window, act))
            })
            .collect()
    }

    fn menu(&mut self, typed: &str) -> Vec<Found> {
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let in_use = self.windows().into_iter().find(|(.., focused)| *focused);
        let in_use = in_use.map(|(id, ..)| id);
        let windows = self.told_windows(|id, _| Some(id) == in_use);
        let none = "The window in use has no menus that can be read";
        self.pressed("menu", typed, windows, none, system.menu)
    }

    fn tabs(&mut self, typed: &str) -> Vec<Found> {
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        // (By the kinds of window that have tabs: looking through every
        // program's would take long.)
        const TABBED: &[&str] = &[
            "chrome_widgetwin_1",
            "mozillawindowclass",
            "cabinetwclass",
            "cascadia_hosting_window_class",
        ];
        // (On Linux a class says nothing of it.)
        let windows = self.told_windows(|_, class| {
            cfg!(target_os = "linux") || TABBED.contains(&class.to_lowercase().as_str())
        });
        self.pressed("tabs", typed, windows, "No tabs are found", system.tabs)
    }

    fn shots(&mut self, typed: &str) -> Vec<Found> {
        let folders = self.setting.shots.clone();
        let lasts = Duration::from_secs(5);
        let found = self.shots.get("", Duration::ZERO, lasts, move || {
            Ok(files::pictures(&folders, PICTURES))
        });
        let Some(Ok(found)) = found else {
            return vec![asking("Pictures of the screen")];
        };
        let found = found.clone();
        let typed = gevrek_letters::plain(typed);
        if let Some(system) = self.setting.system.filter(|_| !typed.trim().is_empty()) {
            let cache = &self.setting.cache;
            let file = if cache.as_os_str().is_empty() {
                PathBuf::new()
            } else {
                cache.join("words-in-pictures.json")
            };
            shots::read(&found, &file, system.words);
        }
        let mut all: Vec<Found> = found
            .iter()
            .filter_map(|place| Some((place, shots::has(&place.path, &typed)?)))
            .take(LISTED)
            .map(|(place, line)| {
                let mut found = self.of_place(place, false);
                if let Some(line) = line {
                    found.detail = line;
                }
                found
            })
            .collect();
        if typed.trim().is_empty() {
            return all;
        }
        let (left, why) = shots::progress();
        if left > 0 {
            all.push(Found::new(
                format!("The words in {left} more are being read"),
                "On this machine; they are found by them afterwards",
                Sign::Text,
                Act::Nothing,
            ));
        } else if let (Some(why), true) = (why, all.is_empty()) {
            all.push(Found::new(
                "The words in the pictures cannot be read",
                why,
                Sign::Text,
                Act::Nothing,
            ));
        }
        all
    }

    fn gifs(&mut self, typed: &str) -> Vec<Found> {
        let keys = web::Keys {
            klipy: self.setting.gifs_key.trim().to_string(),
            giphy: self.setting.giphy_key.trim().to_string(),
        };
        if keys.klipy.is_empty() && keys.giphy.is_empty() {
            let page = "https://klipy.com/developers".to_string();
            return vec![Found::new(
                "A key of your own is needed",
                "From KLIPY (gifs_key of the launcher) or GIPHY (giphy_key)",
                Sign::Web,
                Act::Open(page),
            )];
        }
        let words = match self.may_ask(if typed.is_empty() { " " } else { typed }, "gif") {
            Ok(words) => words.trim().to_string(),
            Err(why) => return why,
        };
        let folder = self.setting.cache.join("gifs");
        let hour = Duration::from_secs(3600);
        let asked = words.clone();
        let found = self.gifs.get(&words, RESTS, hour, move || {
            web::gifs(&keys, &asked, &folder)
        });
        match found {
            None => vec![asking("Moving pictures")],
            Some(Err(why)) => vec![Found::new(why.clone(), "", Sign::Web, Act::Nothing)],
            Some(Ok(gifs)) => gifs
                .iter()
                .map(|gif| Found {
                    more: vec![("Open".to_string(), Act::Open(gif.address.clone()))],
                    ..Found::new(
                        gif.title.clone(),
                        "Copy its address: a chat shows it",
                        Sign::Image(gif.small.clone()),
                        Act::Copy(gif.address.clone()),
                    )
                })
                .collect(),
        }
    }

    /// The devices there are, of one kind, that have what is typed.
    fn switched(
        &mut self,
        typed: &str,
        sign: Sign,
        none: &str,
        of: fn(&Switch) -> bool,
    ) -> Vec<Found> {
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let known = self
            .devices
            .get("", Duration::ZERO, Duration::from_secs(5), move || {
                Ok((system.devices)())
            });
        let Some(Ok(known)) = known else {
            return vec![asking("The devices")];
        };
        let known: Vec<&Switched> = known.iter().filter(|one| of(&one.by)).collect();
        if known.is_empty() {
            return vec![Found::new(none, "", sign, Act::Nothing)];
        }
        let typed = gevrek_letters::plain(typed);
        let named = |one: &&Switched| gevrek_letters::plain(&one.name).contains(&typed);
        known
            .into_iter()
            .filter(named)
            .map(|one| {
                let act = Act::Do(Job::Switch(one.by.clone()));
                let title = if one.on {
                    format!("\u{2713} {}", one.name)
                } else {
                    one.name.clone()
                };
                Found::new(title, one.detail.clone(), sign.clone(), act)
            })
            .collect()
    }

    fn sound(&mut self, typed: &str) -> Vec<Found> {
        let of = |by: &Switch| matches!(by, Switch::Output(_) | Switch::Input(_));
        self.switched(typed, Sign::Sound, "There is no device for sound", of)
    }

    fn bluetooth(&mut self, typed: &str) -> Vec<Found> {
        let of = |by: &Switch| matches!(by, Switch::Radio(_) | Switch::Device(..));
        self.switched(typed, Sign::Bluetooth, "There is no Bluetooth here", of)
    }

    fn speed(&mut self, _: &str) -> Vec<Found> {
        match self.may_ask("speed", "") {
            Ok(_) => vec![Found::new(
                "Measure the connection",
                "Up to 35 MB, with speed.cloudflare.com; a notification says what it is",
                Sign::Web,
                Act::Do(Job::Speed),
            )],
            Err(why) => why,
        }
    }

    fn space(&mut self, typed: &str) -> Vec<Found> {
        let home = self.setting.home.clone();
        let folder = match typed.strip_prefix('~') {
            _ if typed.is_empty() => home,
            Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(typed),
        };
        if !folder.is_absolute() || !folder.is_dir() {
            return vec![Found::new(
                "Type a folder after it",
                "space ~/Downloads",
                Sign::Folder,
                Act::Nothing,
            )];
        }
        let lasts = Duration::from_secs(300);
        let of = folder.clone();
        let taken = self
            .room
            .get(&folder.display().to_string(), RESTS, lasts, move || {
                space::of(&of).map_err(|error| error.to_string())
            });
        match taken {
            None => vec![asking("What is in it is counted")],
            Some(Err(why)) => vec![Found::new(why.clone(), "", Sign::Folder, Act::Nothing)],
            Some(Ok(taken)) => {
                let taken: Vec<space::Taken> = taken.iter().take(LISTED).cloned().collect();
                let all: u64 = taken.iter().map(|one| one.bytes).sum();
                taken
                    .iter()
                    .map(|one| {
                        let mut found = self.of_place(&files::Place::of(one.path.clone()), false);
                        found.detail = format!(
                            "{}{}  \u{b7}  {} %",
                            if one.more { "more than " } else { "" },
                            processes::size(one.bytes),
                            (one.bytes * 100).checked_div(all).unwrap_or(0),
                        );
                        if one.folder {
                            found.act = Act::Type(format!("space {}", one.path.display()));
                        }
                        found
                    })
                    .collect()
            }
        }
    }

    fn days(&mut self) -> Option<&Days> {
        let config = self.setting.config.clone();
        let addresses = if self.setting.online {
            self.setting.calendars.clone()
        } else {
            Vec::new()
        };
        let lasts = Duration::from_secs(900);
        let known = self.days.get("days", Duration::ZERO, lasts, move || {
            let now = ZonedDateTime::now();
            let mut days = Days::default();
            for text in agenda::texts(&config.join("calendars"), "ics") {
                days.events.extend(agenda::events(&text, &now, 60));
            }
            for address in addresses.iter().filter(|one| !one.trim().is_empty()) {
                match calendar(address) {
                    Ok(text) => days.events.extend(agenda::events(&text, &now, 60)),
                    // (Not the address: it may hold a key.)
                    Err(why) => days.not.push(why),
                }
            }
            days.events.sort_by_key(|event| event.begins.timestamp());
            for text in agenda::texts(&config.join("contacts"), "vcf") {
                days.people.extend(agenda::people(&text));
            }
            Ok(days)
        });
        known.and_then(|known| known.as_ref().ok())
    }

    fn agenda(&mut self, typed: &str) -> Vec<Found> {
        let words = typed.to_lowercase();
        let folder = self.setting.config.join("calendars").display().to_string();
        let Some(days) = self.days() else {
            return vec![asking("The calendars are read")];
        };
        let now = ZonedDateTime::now();
        let today = now.date();
        let mut lines: Vec<(jiff::civil::Date, Found)> = days
            .events
            .iter()
            .map(|event| {
                let mut detail = agenda::when(event, &now);
                if !event.place.is_empty() {
                    detail = format!("{detail}  \u{b7}  {}", event.place);
                }
                let mut found = Found::new(
                    event.title.clone(),
                    detail.clone(),
                    Sign::Clock,
                    Act::Copy(format!("{}: {detail}", event.title)),
                );
                if let Some(joins) = &event.joins {
                    found.detail = format!("{detail}  \u{b7}  Enter joins it");
                    found.act = Act::Open(joins.clone());
                    found.more = vec![
                        ("Join".to_string(), Act::Open(joins.clone())),
                        ("Copy its address".to_string(), Act::Copy(joins.clone())),
                    ];
                }
                (event.begins.date().max(today), found)
            })
            .collect();
        lines.extend(days.people.iter().filter_map(|person| {
            let day = agenda::next_birthday(person, today)?;
            (day <= today.checked_add(jiff::Span::new().days(60)).ok()?).then(|| {
                let of = Event {
                    title: String::new(),
                    begins: day
                        .to_zoned_datetime(now.time_zone().clone())
                        .unwrap_or_else(|_| now.clone()),
                    all_day: true,
                    place: String::new(),
                    joins: None,
                };
                let found = Found::new(
                    format!("{}'s birthday", person.name),
                    agenda::when(&of, &now),
                    Sign::Clock,
                    Act::Copy(person.name.clone()),
                );
                (day, found)
            })
        }));
        lines.sort_by_key(|(day, _)| *day);
        let mut found: Vec<Found> = lines
            .into_iter()
            .map(|(_, line)| line)
            .filter(|line| {
                let text = format!("{} {}", line.title, line.detail).to_lowercase();
                words.split_whitespace().all(|word| text.contains(word))
            })
            .take(LISTED)
            .collect();
        found.extend(days.not.iter().map(|why| {
            Found::new(
                "A calendar could not be read",
                why.clone(),
                Sign::Web,
                Act::Nothing,
            )
        }));
        if found.is_empty() && words.is_empty() {
            found.push(Found::new(
                NOTHING_TO_COME,
                format!("Calendars (.ics) are read from {folder}, and from desktop.shell.launcher.calendars"),
                Sign::Clock,
                Act::Copy(folder),
            ));
        }
        found
    }

    fn people(&mut self, typed: &str) -> Vec<Found> {
        let words = typed.to_lowercase();
        let folder = self.setting.config.join("contacts").display().to_string();
        let Some(days) = self.days() else {
            return vec![asking("The cards are read")];
        };
        if days.people.is_empty() {
            return vec![Found::new(
                "Nobody is known",
                format!("Put cards (.vcf) into {folder}"),
                Sign::Text,
                Act::Copy(folder),
            )];
        }
        days.people
            .iter()
            .filter(|person| {
                let all = format!("{} {}", person.name, person.mail.join(" ")).to_lowercase();
                words.split_whitespace().all(|word| all.contains(word))
            })
            .take(LISTED)
            .map(|person| {
                let mut more = Vec::new();
                for mail in &person.mail {
                    more.push((
                        format!("Write to {mail}"),
                        Act::Open(format!("mailto:{mail}")),
                    ));
                    more.push((format!("Copy {mail}"), Act::Copy(mail.clone())));
                }
                for phone in &person.phone {
                    more.push((format!("Copy {phone}"), Act::Copy(phone.clone())));
                }
                let of: Vec<&str> = person
                    .mail
                    .iter()
                    .chain(&person.phone)
                    .map(String::as_str)
                    .collect();
                let first = of.first().map_or(person.name.as_str(), |first| first);
                Found {
                    more,
                    ..Found::new(
                        person.name.clone(),
                        of.join("  \u{b7}  "),
                        Sign::Text,
                        Act::Copy(first.to_string()),
                    )
                }
            })
            .collect()
    }

    fn window(&mut self, typed: &str) -> Vec<Found> {
        if let Some(found) = self.layouts(typed) {
            return found;
        }
        let Some((id, window, _)) = self.windows().into_iter().find(|(.., focused)| *focused)
        else {
            return vec![Found::new(
                "No window is in use",
                "Go to one, and open the launcher again",
                Sign::Window,
                Act::Nothing,
            )];
        };
        let rooms: Vec<Frame> = self.wm["monitors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|monitor| frame_of(&monitor["work_position"], &monitor["work_size"]))
            .collect();
        let on = frames::display_of(window, &rooms);
        let words = typed.to_lowercase();
        // `beside notes`: this window left, that one right.
        if let Some(rest) = words.strip_prefix("beside") {
            let gap = self.setting.gap;
            let half = |name: &str| frames::placed(name, window, &rooms, on, gap);
            let (Some(left), Some(right)) = (half("Left half"), half("Right half")) else {
                return Vec::new();
            };
            return self
                .named_windows()
                .into_iter()
                .filter(|(other, ..)| *other != id)
                .filter(|(_, class, title)| {
                    let all = format!("{class} {title}").to_lowercase();
                    rest.split_whitespace().all(|word| all.contains(word))
                })
                .map(|(other, class, title)| {
                    let mut both = put(id, left);
                    both.extend(put(other, right));
                    let title = if title.is_empty() { class } else { title };
                    Found::new(
                        format!("Beside {title}"),
                        "This window left, that one right",
                        Sign::Window,
                        Act::Dispatch(both),
                    )
                })
                .collect();
        }
        let before = held(&BEFORE).get(&id).copied();
        let before = before
            .filter(|before| *before != window && "as it was before".contains(&words))
            .map(|to| {
                Found::new(
                    "As it was before",
                    format!("{} \u{d7} {}", to.width, to.height),
                    Sign::Window,
                    Act::Dispatch(put(id, to)),
                )
            });
        let places = frames::names()
            .filter(|name| {
                words
                    .split_whitespace()
                    .all(|word| name.to_lowercase().contains(word))
            })
            .filter_map(|name| {
                let place = if self.setting.half_on {
                    frames::placed_on
                } else {
                    frames::placed_again
                };
                let to = place(name, window, &rooms, on, self.setting.gap)?;
                Some(Found::new(
                    name,
                    format!("{} \u{d7} {}", to.width, to.height),
                    Sign::Window,
                    Act::Dispatch(put(id, to)),
                ))
            });
        before.into_iter().chain(places).collect()
    }

    fn of_place(&self, place: &files::Place, typed: bool) -> Found {
        let path = place.path.display().to_string();
        let name = place
            .path
            .file_name()
            .map_or(path.clone(), |name| name.to_string_lossy().into_owned());
        let folder = place.path.parent().map_or(String::new(), |folder| {
            match folder.strip_prefix(&self.setting.home) {
                Ok(rest) if !self.setting.home.as_os_str().is_empty() => {
                    Path::new("~").join(rest).display().to_string()
                }
                _ => folder.display().to_string(),
            }
        });
        let mut more = vec![
            ("Open".to_string(), Act::Open(path.clone())),
            (
                "Show in its folder".to_string(),
                Act::Do(Job::Show(place.path.clone())),
            ),
            ("Copy its path".to_string(), Act::Copy(path.clone())),
            ("Copy its name".to_string(), Act::Copy(name.clone())),
            (
                "Put into the bin".to_string(),
                Act::Do(Job::ToBin(place.path.clone())),
            ),
        ];
        let ending = place.path.extension().unwrap_or_default().to_string_lossy();
        let ending = ending.to_ascii_lowercase();
        if cfg!(windows) && !place.folder {
            let with = Act::Do(Job::OpenWith(place.path.clone()));
            more.insert(1, ("Open with\u{2026}".to_string(), with));
        }
        if cfg!(target_os = "linux") && !place.folder {
            let with = Act::Type(format!("with {path} "));
            more.insert(1, ("Open with\u{2026}".to_string(), with));
        }
        if PICTURES.contains(&ending.as_str()) {
            more.push((
                "Copy the words in it".to_string(),
                Act::Do(Job::ReadFile(place.path.clone())),
            ));
        }
        // A folder on the way to something is gone into.
        let into = format!("{path}{}", std::path::MAIN_SEPARATOR);
        let act = if typed && place.folder {
            Act::Type(into)
        } else {
            if place.folder {
                more.insert(1, ("What is in it".to_string(), Act::Type(into)));
            }
            Act::Open(path)
        };
        Found {
            more,
            ..Found::new(
                name,
                folder,
                if place.folder {
                    Sign::Folder
                } else if PICTURES.contains(&ending.as_str()) {
                    Sign::Image(place.path.clone())
                } else {
                    Sign::File
                },
                act,
            )
        }
    }

    fn files(&mut self, typed: &str) -> Vec<Found> {
        let index = held(&INDEX).places.clone();
        if index.is_empty() && held(&INDEX).walking {
            return vec![asking("Files and folders are looked for")];
        }
        files::find(&index, typed, LISTED)
            .into_iter()
            .map(|place| self.of_place(place, false))
            .collect()
    }

    /// `emoji add fire, dog = Name`: a few in a row, kept under a name.
    fn combo_made(&self, typed: &str) -> Vec<Found> {
        let made = combos::making(typed);
        let row = made.emoji.concat();
        let first = made.emoji.first().cloned().unwrap_or_default();
        if made.emoji.len() > combos::MOST {
            let title = format!("No more than {} in a row", combos::MOST);
            return vec![Found::new(title, row, Sign::Emoji(first), Act::Nothing)];
        }
        let mut found = Vec::new();
        if let Some(name) = made.name.filter(|name| !name.is_empty()) {
            if made.rest.is_empty() && !row.is_empty() {
                let combo = Combo { emoji: row, name };
                found.push(Found::new(
                    combo.name.clone(),
                    format!("Keep {} under this name", combo.emoji),
                    Sign::Emoji(first),
                    Act::Do(Job::KeepCombo(combo)),
                ));
            }
            return found;
        }
        if !row.is_empty() && made.rest.is_empty() {
            found.push(Found::new(
                "Give them a name",
                format!("{row}   or go on with the name of another"),
                Sign::Emoji(first),
                Act::Type(format!("emoji add {row} = ")),
            ));
        }
        if made.emoji.len() < combos::MOST {
            let next = emoji::find(&made.rest).into_iter().take(LISTED);
            found.extend(next.map(|one| {
                Found::new(
                    one.name,
                    format!("{row}{}", one.emoji),
                    Sign::Emoji(one.emoji.to_string()),
                    Act::Type(format!("emoji add {row}{}, ", one.emoji)),
                )
            }));
        }
        found
    }

    fn emoji(&mut self, typed: &str) -> Vec<Found> {
        let adds = |rest: &&str| rest.is_empty() || rest.starts_with(' ');
        if let Some(rest) = typed.strip_prefix("add").filter(adds) {
            return self.combo_made(rest);
        }
        let mut found: Vec<Found> = match combos::load(&combos_file(&self.setting.config)) {
            Ok(all) => combos::find(&all, typed)
                .into_iter()
                .map(|one| Found {
                    more: vec![
                        (
                            "Another name\u{2026}".to_string(),
                            Act::Type(format!("emoji add {} = {}", one.emoji, one.name)),
                        ),
                        (
                            "Forget it".to_string(),
                            Act::Do(Job::ForgetCombo(one.emoji.clone())),
                        ),
                    ],
                    ..Found::new(
                        one.name,
                        one.emoji.clone(),
                        Sign::Emoji(
                            combos::pieces(&one.emoji)
                                .map_or(one.emoji.clone(), |pieces| pieces[0].clone()),
                        ),
                        Act::Copy(one.emoji),
                    )
                })
                .collect(),
            Err(why) => vec![Found::new(
                "The emoji put together",
                why,
                Sign::Text,
                Act::Nothing,
            )],
        };
        let mut all = emoji::find(typed);
        if typed.is_empty() {
            // (Those that are used often, first.)
            all.sort_by_key(|one| std::cmp::Reverse(self.used.count(one.emoji)));
        }
        found.extend(all.into_iter().take(LISTED).map(|one| {
            Found {
                more: emoji::TONES
                    .iter()
                    .map(|(name, tone)| (name, emoji::toned(one.emoji, *tone)))
                    .filter(|(_, toned)| toned != one.emoji)
                    .map(|(name, toned)| (format!("{toned}   {name}"), Act::Copy(toned)))
                    .chain([(
                        "Put together with others\u{2026}".to_string(),
                        Act::Type(format!("emoji add {}, ", one.emoji)),
                    )])
                    .collect(),
                ..Found::new(
                    one.name,
                    "",
                    Sign::Emoji(one.emoji.to_string()),
                    Act::Copy(one.emoji.to_string()),
                )
            }
        }));
        found
    }

    fn of_snippet(&self, snippet: &Snippet, rest: &str) -> Found {
        let asked = snippets::arguments(&snippet.text);
        let given = scripts::split(rest, asked.len());
        let missing = asked
            .iter()
            .skip(given.len())
            .find(|argument| argument.default.is_none());
        let by = if snippet.keyword.is_empty() {
            &snippet.name
        } else {
            &snippet.keyword
        };
        let title = if snippet.name.is_empty() {
            snippet.keyword.clone()
        } else {
            snippet.name.clone()
        };
        let mut found = match missing {
            Some(argument) => Found::new(
                title,
                format!("Then type: {}", argument.name),
                Sign::Text,
                Act::Type(format!(
                    "snip {by} {}",
                    given
                        .iter()
                        .map(|word| format!("{word} "))
                        .collect::<String>()
                )),
            ),
            None => {
                let arguments: Vec<(String, String)> = asked
                    .into_iter()
                    .map(|argument| argument.name)
                    .zip(given)
                    .collect();
                let (text, _) = snippets::filled(
                    &snippet.text,
                    &snippets::Fill {
                        now: &ZonedDateTime::now(),
                        clipboard: &self.copied,
                        selection: "",
                        arguments: &arguments,
                    },
                );
                Found::new(title, text::one_line(&text), Sign::Text, Act::Copy(text))
            }
        };
        found.more = vec![(
            "Forget this snippet".to_string(),
            Act::Do(Job::ForgetSnippet(snippet.clone())),
        )];
        found
    }

    fn spots(&mut self) -> Option<&Spots> {
        let home = self.setting.home.clone();
        let lasts = Duration::from_secs(600);
        self.spots
            .get("spots", Duration::ZERO, lasts, move || {
                Ok(spots::read(&home))
            })
            .and_then(|known| known.as_ref().ok())
    }

    fn known_projects(&mut self) -> &[Spot] {
        self.spots().map_or(&[], |spots| &spots.projects)
    }

    fn known_hosts(&mut self) -> &[Spot] {
        self.spots().map_or(&[], |spots| &spots.hosts)
    }

    fn known_bookmarks(&mut self) -> &[Spot] {
        self.spots().map_or(&[], |spots| &spots.bookmarks)
    }

    fn projects(&mut self, typed: &str) -> Vec<Found> {
        let found = spots::find(self.known_projects(), typed);
        let found = found.into_iter().take(LISTED);
        found.map(|spot| of_spot(spot, Sign::Folder)).collect()
    }

    fn bookmarks(&mut self, typed: &str) -> Vec<Found> {
        let found = spots::find(self.known_bookmarks(), typed);
        let found = found.into_iter().take(LISTED);
        found.map(|spot| of_spot(spot, Sign::Web)).collect()
    }

    fn hosts(&mut self, typed: &str) -> Vec<Found> {
        let mut found: Vec<Found> = spots::find(self.known_hosts(), typed)
            .into_iter()
            .map(|spot| of_spot(spot, Sign::Program))
            .collect();
        // One that is not in the configuration: `ssh me@box`.
        if spots::is_host(typed) && !found.iter().any(|known| known.title == typed) {
            found.push(Found::new(
                typed,
                "ssh, as it is typed",
                Sign::Program,
                Act::Do(Job::Connect(typed.to_string())),
            ));
        }
        found
    }

    fn sessions(&mut self, typed: &str) -> Vec<Found> {
        let Some(system) = self.setting.system else {
            return Vec::new();
        };
        let lasts = Duration::from_secs(3);
        let known = self.sessions.get("", Duration::ZERO, lasts, move || {
            (system.sessions)().ok_or_else(|| "Beacon does not answer".to_string())
        });
        let known = match known {
            // (The one of that very name needs no list: a key for it does
            // not wait, and does not take another that begins so.)
            None => {
                let mut found = vec![asking("Beacon is asked for its sessions")];
                if (system.is_session)(typed) {
                    let act = Act::Do(Job::Session(typed.to_string()));
                    let detail = "The session of this name, or a new one";
                    found.insert(0, Found::new(typed, detail, Sign::Program, act));
                }
                return found;
            }
            Some(Err(why)) => {
                return vec![Found::new(
                    why.clone(),
                    "Beacon 1.0.9 or later has to be installed, and on the PATH",
                    Sign::Program,
                    Act::Nothing,
                )]
            }
            Some(Ok(known)) => known,
        };
        let known_none = known.is_empty();
        let plain = gevrek_letters::plain(typed);
        let mut all: Vec<&Session> = known
            .iter()
            .filter(|session| {
                let mut named = gevrek_letters::plain(&session.name);
                for shell in &session.shells {
                    named.push(' ');
                    named.push_str(&gevrek_letters::plain(&shell.words));
                }
                plain.split_whitespace().all(|word| named.contains(word))
            })
            .collect();
        // (The one of that very name, those whose name begins so, and what
        // waits before what does not.)
        all.sort_by_key(|session| {
            let begins = gevrek_letters::plain(&session.name).starts_with(&plain);
            (session.name != typed, !begins, session.waits.is_none())
        });
        let mut found: Vec<Found> = all.into_iter().map(of_session).collect();
        // (A pane that shares a window can have one to itself.)
        for session in known.iter().filter(|session| session.shells.len() > 1) {
            for shell in &session.shells {
                let words = gevrek_letters::plain(&shell.words);
                if !plain.is_empty() && plain.split_whitespace().all(|word| words.contains(word)) {
                    found.push(Found::new(
                        text::one_line(&shell.words),
                        format!("In a window of its own \u{b7} a pane of {}", session.name),
                        Sign::Program,
                        Act::Do(Job::PaneWindow(shell.pane)),
                    ));
                }
            }
        }
        if (system.is_session)(typed) && !known.iter().any(|session| session.name == typed) {
            found.push(Found::new(
                format!("Make the session {typed}"),
                "A window of Beacon, whose shells go on when it is closed",
                Sign::Program,
                Act::Do(Job::Session(typed.to_string())),
            ));
        }
        if known_none && found.is_empty() {
            found.push(Found::new(
                "There are no sessions yet",
                "Type a name to make one",
                Sign::Program,
                Act::Nothing,
            ));
        }
        found
    }

    fn workflows(&mut self, typed: &str) -> Vec<Found> {
        if self.setting.system.is_none() {
            return Vec::new();
        }
        let typed = typed.trim();
        let (word, name) = typed.split_once(' ').unwrap_or((typed, ""));
        let name = name.trim();
        let known = workflow::names(&self.setting.config);
        if word == "save" && !known.iter().any(|known| known == typed) {
            let (title, detail) = match name {
                "" => ("Keep this workspace".to_string(), "Type a name for it"),
                name if !workflow::is_name(name) => (
                    format!("{name} cannot be its name"),
                    "It is a file's name as well",
                ),
                name if known.iter().any(|known| known == name) => (
                    format!("Keep this workspace as {name}"),
                    "In place of the one of that name",
                ),
                name => (
                    format!("Keep this workspace as {name}"),
                    "Its programs, their folders and where they stand",
                ),
            };
            let act = match workflow::is_name(name) {
                true => Act::Do(Job::KeepWorkflow(
                    name.to_string(),
                    Box::new(self.wm.clone()),
                )),
                false => Act::Nothing,
            };
            return vec![Found::new(title, detail, Sign::Window, act)];
        }
        let none = known.is_empty();
        let plain = gevrek_letters::plain(typed);
        let mut all: Vec<String> = known
            .into_iter()
            .filter(|name| gevrek_letters::plain(name).contains(&plain))
            .collect();
        all.sort_by_key(|name| {
            (
                name != typed,
                !gevrek_letters::plain(name).starts_with(&plain),
            )
        });
        let mut found: Vec<Found> = all
            .into_iter()
            .map(|name| Found {
                more: vec![(
                    "Forget it".to_string(),
                    Act::Do(Job::ForgetWorkflow(name.clone())),
                )],
                ..Found::new(
                    name.clone(),
                    match workflow::load(&self.setting.config, &name) {
                        Ok(kept) => of_workflow(&kept),
                        Err(why) => why,
                    },
                    Sign::Window,
                    Act::Do(Job::OpenWorkflow(name)),
                )
            })
            .collect();
        if none && found.is_empty() {
            found.push(Found::new(
                "There are no workflows yet",
                "workflow save and a name keeps this workspace",
                Sign::Window,
                Act::Nothing,
            ));
        }
        found
    }

    fn settings(&mut self, typed: &str) -> Vec<Found> {
        let lower = typed.to_lowercase();
        spots::SETTINGS
            .iter()
            .filter(|(name, _)| {
                let name = name.to_lowercase();
                lower.split_whitespace().all(|word| name.contains(word))
            })
            .map(|(name, page)| of_setting(name, page))
            .collect()
    }

    fn news(&mut self, typed: &str) -> Vec<Found> {
        let typed = gevrek_letters::plain(typed);
        let all = gevrek_model::news::all();
        let each = all
            .iter()
            .flat_map(|release| release.news.iter().map(move |news| (release, news)));
        each.filter(|(release, news)| {
            let text = format!("{} {} {}", release.title, news.title, news.text);
            let text = gevrek_letters::plain(&text);
            typed.split_whitespace().all(|word| text.contains(word))
        })
        .take(LISTED)
        .map(|(release, news)| {
            let text = format!("{}. {}", news.title, news.text);
            Found::new(
                news.title.clone(),
                format!("{}  \u{b7}  {}", release.title, news.text),
                Sign::Text,
                Act::Copy(text.trim().to_string()),
            )
        })
        .collect()
    }

    fn notes(&mut self, typed: &str) -> Vec<Found> {
        let lower = typed.to_lowercase();
        let mut found: Vec<Found> = self
            .notes
            .iter()
            .filter(|note| {
                let text = note.text.to_lowercase();
                lower.split_whitespace().all(|word| text.contains(word))
            })
            .take(LISTED)
            .map(|note| Found {
                more: vec![(
                    "Take this note out".to_string(),
                    Act::Do(Job::ForgetNote(note.clone())),
                )],
                ..Found::new(
                    text::one_line(&note.text),
                    "",
                    Sign::Text,
                    Act::Copy(note.text.clone()),
                )
            })
            .collect();
        if typed.is_empty() {
            if !found.is_empty() {
                let file = notes_file(&self.setting.config).display().to_string();
                found.push(Found::new(
                    "Open the notes",
                    file.clone(),
                    Sign::File,
                    Act::Open(file),
                ));
            }
        } else {
            found.insert(
                0,
                Found::new(
                    typed,
                    "Keep it as a note",
                    Sign::Text,
                    Act::Do(Job::KeepNote(typed.to_string())),
                ),
            );
        }
        found
    }

    fn sums(&mut self, typed: &str) -> Vec<Found> {
        held(&SUMS)
            .iter()
            .filter(|(question, answer)| question.contains(typed) || answer.contains(typed))
            .map(|(question, answer)| {
                Found::new(
                    answer.clone(),
                    question.clone(),
                    Sign::Text,
                    Act::Copy(answer.clone()),
                )
            })
            .collect()
    }

    fn stopwatch(&mut self, _: &str) -> Vec<Found> {
        let (title, detail) = match *held(&WATCH) {
            Some(since) => (
                lasted(since.elapsed()),
                "Stop it, and be told how long it was",
            ),
            None => (
                "Start the stopwatch".to_string(),
                "It runs while this is closed",
            ),
        };
        vec![Found::new(title, detail, Sign::Clock, Act::Do(Job::Watch))]
    }

    /// The texts that were copied, for what is typed after the `:`: of one
    /// kind (`: links`), or every one that has the words.
    pub fn copies(&self, copied: &[String], typed: &str) -> Vec<Found> {
        let (kind, words) = copies::asked(typed);
        let words = words.to_lowercase();
        let kept = |text: &String| self.kept.contains(text);
        let mut found: Vec<Found> = copied
            .iter()
            .chain(self.kept.iter().filter(|text| !copied.contains(text)))
            .enumerate()
            .filter(|(_, text)| match kind {
                Some("kept") => kept(text),
                Some(kind) => copies::is(kind, text),
                None => true,
            })
            .filter(|(_, text)| {
                let text = text.to_lowercase();
                words.split_whitespace().all(|word| text.contains(word))
            })
            .map(|(at, text)| {
                let is_kept = kept(text);
                let mut more = vec![(
                    if is_kept {
                        "No longer keep it"
                    } else {
                        "Keep it"
                    }
                    .to_string(),
                    Act::Do(Job::KeepCopy(text.clone(), !is_kept)),
                )];
                if (1..copied.len()).contains(&at) {
                    let together: Vec<&str> =
                        copied[..=at].iter().rev().map(String::as_str).collect();
                    more.push((
                        format!("Copy it with the {at} copied after it"),
                        Act::Copy(together.join("\n")),
                    ));
                }
                if text.lines().count() > 1 {
                    more.push((
                        "Copy it as one line".to_string(),
                        Act::Copy(text::one_line(text)),
                    ));
                }
                if at < copied.len() {
                    more.push(("Forget it".to_string(), Act::Forget(Some(text.clone()))));
                }
                let shown = text::one_line(text);
                let cut: String = shown.chars().take(70).collect();
                let long = if cut.len() < shown.len() {
                    "\u{2026}"
                } else {
                    ""
                };
                Found {
                    more,
                    ..Found::new(
                        format!("{cut}{long}"),
                        format!(
                            "{}  \u{b7}  {} letters",
                            if is_kept {
                                "Kept"
                            } else {
                                "Put back on the clipboard"
                            },
                            text.chars().count()
                        ),
                        Sign::Copied,
                        Act::Copy(text.clone()),
                    )
                }
            })
            .collect();
        if typed.trim().is_empty() && copied.len() > 1 {
            found.push(Found {
                sure: true,
                ..Found::new(
                    "Forget all that was copied",
                    "But for what is kept",
                    Sign::Copied,
                    Act::Forget(None),
                )
            });
        }
        found
    }

    fn snips(&mut self, typed: &str) -> Vec<Found> {
        // `import ~/Downloads/snippets.json`: those of another program.
        if let Some(rest) = typed.strip_prefix("import") {
            // (`… backup.rayconfig the password`)
            const PACKED: &str = ".rayconfig ";
            let (rest, password) = match rest.to_ascii_lowercase().find(PACKED) {
                Some(at) => {
                    let (file, password) = rest.split_at(at + PACKED.len());
                    (file.trim(), password.trim())
                }
                None => (rest.trim(), ""),
            };
            let found = files::beside(rest, &self.setting.home, LISTED);
            let mut lines: Vec<Found> = found
                .into_iter()
                .filter_map(|place| {
                    let path = place.path.display().to_string();
                    let kind = place.path.extension().unwrap_or_default();
                    let name = place.path.file_name()?.to_string_lossy().into_owned();
                    if place.folder {
                        let into = format!("snip import {path}{}", std::path::MAIN_SEPARATOR);
                        Some(Found::new(
                            name,
                            "Go into it",
                            Sign::Folder,
                            Act::Type(into),
                        ))
                    } else if imports::KINDS.iter().any(|one| kind == *one) {
                        let act = Act::Do(Job::Import(place.path.clone(), password.to_string()));
                        let detail = match (kind == "rayconfig", password.is_empty()) {
                            (true, true) => {
                                "Take its snippets in; its password, if it has one, after it"
                            }
                            (true, false) => "Take its snippets in, with this password",
                            _ => "Take its snippets in",
                        };
                        Some(Found::new(name, detail, Sign::File, act))
                    } else {
                        None
                    }
                })
                .collect();
            if lines.is_empty() {
                lines.push(Found::new(
                    "Type the file after it",
                    "From Raycast, Alfred, TextExpander, Espanso, macOS, or a table (.csv)",
                    Sign::Text,
                    Act::Nothing,
                ));
            }
            return lines;
        }
        // `add ;sig My signature`: what was copied last, kept.
        if let Some(rest) = typed
            .strip_prefix("add")
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
        {
            let (keyword, name) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            if keyword.is_empty() || self.copied.is_empty() {
                return vec![Found::new(
                    "Keep what was copied last",
                    "Copy a text, then: snip add, a word for it, and its name",
                    Sign::Text,
                    Act::Nothing,
                )];
            }
            let snippet = Snippet {
                keyword: keyword.to_string(),
                name: if name.trim().is_empty() {
                    keyword.to_string()
                } else {
                    name.trim().to_string()
                },
                text: self.copied.clone(),
            };
            return vec![Found::new(
                format!("Keep it as {}", snippet.name),
                text::one_line(&self.copied),
                Sign::Text,
                Act::Do(Job::KeepSnippet(snippet)),
            )];
        }
        // One by its word, and what it asks for after it.
        let lower = typed.to_lowercase();
        for snippet in &self.snippets {
            for by in [&snippet.keyword, &snippet.name] {
                let by = by.to_lowercase();
                if by.is_empty() || snippets::arguments(&snippet.text).is_empty() {
                    continue;
                }
                if let Some(rest) = lower.strip_prefix(&by).filter(|rest| rest.starts_with(' ')) {
                    let rest = typed.get(typed.len() - rest.len()..).unwrap_or("");
                    return vec![self.of_snippet(snippet, rest)];
                }
            }
        }
        snippets::find(&self.snippets, typed)
            .into_iter()
            .map(|snippet| self.of_snippet(snippet, ""))
            .collect()
    }

    fn text(&mut self, typed: &str) -> Vec<Found> {
        let (text, says) = if typed.is_empty() {
            (self.copied.as_str(), "copied")
        } else {
            (typed, "typed")
        };
        if text.is_empty() || text.len() > inspect::LONGEST {
            return vec![Found::new(
                "Nothing was copied",
                "Type a text after it, or copy one",
                Sign::Text,
                Act::Nothing,
            )];
        }
        text::written(text)
            .into_iter()
            .map(|(name, written)| {
                let title = text::one_line(&written)
                    .chars()
                    .take(120)
                    .collect::<String>();
                Found::new(
                    title,
                    format!("{name}, of what was {says}"),
                    Sign::Text,
                    Act::Copy(written),
                )
            })
            .collect()
    }

    fn run(&mut self, typed: &str) -> Vec<Found> {
        let lower = typed.to_lowercase();
        for script in self
            .scripts
            .iter()
            .filter(|script| !script.arguments.is_empty())
        {
            let rest = lower.strip_prefix(&script.title.to_lowercase());
            if let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with(' ')) {
                let rest = typed.get(typed.len() - rest.len()..).unwrap_or("");
                let given = scripts::split(rest, script.arguments.len());
                let missing = script
                    .arguments
                    .iter()
                    .skip(given.len())
                    .find(|(_, optional)| !optional);
                return vec![match missing {
                    Some((name, _)) => Found::new(
                        script.title.clone(),
                        format!("Then type: {name}"),
                        Sign::Script,
                        Act::Nothing,
                    ),
                    None => Found::new(
                        script.title.clone(),
                        if given.is_empty() {
                            script.detail.clone()
                        } else {
                            given.join("  \u{b7}  ")
                        },
                        Sign::Script,
                        Act::Do(Job::Script(script.clone(), given)),
                    ),
                }];
            }
        }
        let folder = scripts_folder(&self.setting.config);
        if self.scripts.is_empty() {
            return vec![Found::new(
                "No scripts yet",
                format!(
                    "Put one with a line \"# @gevrek.title Name\" into {}",
                    folder.display()
                ),
                Sign::Script,
                Act::Copy(folder.display().to_string()),
            )];
        }
        let words: Vec<&str> = lower.split_whitespace().collect();
        self.scripts
            .iter()
            .filter(|script| {
                let all = format!("{} {} {}", script.title, script.detail, script.keywords)
                    .to_lowercase();
                words.iter().all(|word| all.contains(word))
            })
            .map(of_script)
            .collect()
    }

    /// A command of an extension's with what was typed after it.
    fn of_pack(&self, command: &packs::Command, given: &str) -> Found {
        if let packs::Runs::Plugin(..) = command.runs {
            let typed = match command.word.as_str() {
                "" => format!("ext {} ", command.title),
                word => format!("{word} "),
            };
            return Found::new(
                command.title.clone(),
                command.pack.clone(),
                Sign::Script,
                Act::Type(typed),
            );
        }
        let asks = command
            .argument
            .as_ref()
            .filter(|(_, optional)| given.is_empty() && !optional);
        let act = match (asks, command.address(given, &self.copied)) {
            (Some(_), _) => Act::Type(format!("ext {} ", command.title)),
            (None, Some(address)) => Act::Open(address),
            (None, None) => Act::Do(Job::Pack(
                Box::new(command.clone()),
                given.to_string(),
                self.copied.clone(),
            )),
        };
        let detail = match asks {
            Some((name, _)) => format!("{}  \u{b7}  Then type: {name}", command.pack),
            None if given.is_empty() => command.pack.clone(),
            None => format!("{}  \u{b7}  {given}", command.pack),
        };
        Found {
            sure: command.sure && asks.is_none(),
            ..Found::new(command.title.clone(), detail, Sign::Script, act)
        }
    }

    /// What a command has for what was typed after it: its one line, or the
    /// lines its extension's program answers with.
    fn of_command(&mut self, command: &packs::Command, given: &str) -> Vec<Found> {
        match &command.runs {
            packs::Runs::Plugin(..) => self.plugin(command, given, "list"),
            _ => vec![self.of_pack(command, given)],
        }
    }

    /// The lines of an extension's program: asked once the typing rests, as
    /// the network is.
    fn plugin(&mut self, command: &packs::Command, typed: &str, ask: &'static str) -> Vec<Found> {
        let packs::Runs::Plugin(plugin, name) = &command.runs else {
            return Vec::new();
        };
        if !plugins::is_agreed(&self.setting.state, &plugin.slug) {
            let how = plugins::how_to_agree(&command.folder);
            return vec![Found::new(
                format!("{} may not run yet", plugin.title),
                format!("See what it asks for: {how}"),
                Sign::Script,
                Act::Copy(how),
            )];
        }
        let question = plugins::Question {
            plugin: plugin.clone(),
            folder: command.folder.clone(),
            command: name.clone(),
            title: command.title.clone(),
            typed: typed.to_string(),
            world: plugins::World {
                copied: self.copied.clone(),
                windows: plugins::windows_of(&self.wm),
                online: self.setting.online,
            },
        };
        let state = self.setting.state.clone();
        let (rest, lasts) = match (ask, typed) {
            ("card", _) => (Duration::ZERO, Duration::from_secs(900)),
            (_, "") => (Duration::ZERO, Duration::from_secs(60)),
            _ => (RESTS, Duration::from_secs(60)),
        };
        let key = format!("{ask}\n{}\n{name}\n{typed}", plugin.slug);
        let asked = self
            .plugged
            .get(&key, rest, lasts, move || question.lines(&state, ask));
        match asked {
            Some(Ok(lines)) if lines.is_empty() && ask == "list" => vec![Found::new(
                "Nothing was found",
                plugin.title.clone(),
                Sign::Script,
                Act::Nothing,
            )],
            Some(Ok(lines)) => lines.clone(),
            Some(Err(why)) => vec![Found::new(
                why.clone(),
                plugin.title.clone(),
                Sign::Script,
                Act::Nothing,
            )],
            None => vec![asking(&plugin.title)],
        }
    }

    fn extensions(&mut self, typed: &str) -> Vec<Found> {
        let lower = typed.to_lowercase();
        let asked = self.packs.iter().find_map(|command| {
            let is_plugin = matches!(command.runs, packs::Runs::Plugin(..));
            let rest = lower.strip_prefix(&command.title.to_lowercase())?;
            let is_led = rest.starts_with(' ') || is_plugin && rest.is_empty();
            // (Small letters can be longer than what was typed.)
            let at = typed.len().checked_sub(rest.len());
            let rest = at.and_then(|at| typed.get(at..)).unwrap_or("");
            (is_led && (is_plugin || command.argument.is_some()))
                .then(|| (command.clone(), rest.trim().to_string()))
        });
        if let Some((command, rest)) = asked {
            return self.of_command(&command, &rest);
        }
        if self.packs.is_empty() {
            let folder = packs_folder(&self.setting.config).display().to_string();
            return vec![Found::new(
                "No extensions yet",
                format!("Put a folder with a gevrek.toml into {folder}"),
                Sign::Script,
                Act::Copy(folder),
            )];
        }
        let words: Vec<&str> = lower.split_whitespace().collect();
        self.packs
            .iter()
            .filter(|one| {
                let all = format!("{} {} {}", one.title, one.pack, one.keywords.join(" "));
                let all = all.to_lowercase();
                words.iter().all(|word| all.contains(word))
            })
            .map(|one| self.of_pack(one, ""))
            .collect()
    }

    fn timers(&mut self, _typed: &str) -> Vec<Found> {
        let now = jiff::Timestamp::now().as_second();
        let all = held(&TIMERS.0).all.clone();
        if all.is_empty() {
            return vec![Found::new(
                "No timer runs",
                "timer 12m tea  \u{b7}  alarm 7:30  \u{b7}  remind me to call at 3pm",
                Sign::Clock,
                Act::Type("timer ".to_string()),
            )];
        }
        all.into_iter()
            .map(|timer| {
                let stopped = timer.paused.is_some();
                Found {
                    more: vec![(
                        "Take it away".to_string(),
                        Act::Do(Job::StopTimer(timer.id)),
                    )],
                    ..Found::new(
                        format!("{}   {}", timers::shown(timer.left(now)), timer.label),
                        if stopped {
                            "Stopped: let it go on"
                        } else {
                            "Runs: stop it for now"
                        },
                        Sign::Clock,
                        Act::Do(Job::PauseTimer(timer.id)),
                    )
                }
            })
            .collect()
    }

    fn what_runs(&mut self) -> Option<(Vec<Process>, Vec<Listener>)> {
        let known = self
            .running
            .get("all", Duration::ZERO, Duration::from_secs(5), || {
                let running = processes::running();
                let listening = processes::listening(&running);
                Ok((running, listening))
            });
        known.and_then(|known| known.as_ref().ok()).cloned()
    }

    fn kill(&mut self, typed: &str) -> Vec<Found> {
        let Some((running, _)) = self.what_runs() else {
            return vec![asking("The programs that run")];
        };
        let typed = typed.to_lowercase();
        running
            .iter()
            .filter(|process| {
                process.name.to_lowercase().contains(&typed) || process.id.to_string() == typed
            })
            .take(LISTED)
            .map(|process| {
                of_process(
                    process.id,
                    &process.name,
                    &process.name,
                    format!(
                        "{}  \u{b7}  number {}",
                        processes::size(process.memory),
                        process.id
                    ),
                )
            })
            .collect()
    }

    fn ports(&mut self, typed: &str) -> Vec<Found> {
        let Some((_, listening)) = self.what_runs() else {
            return vec![asking("The ports that are listened on")];
        };
        let typed = typed.trim_start_matches(':').to_lowercase();
        listening
            .iter()
            .filter(|one| {
                one.port.to_string().starts_with(&typed) || one.name.to_lowercase().contains(&typed)
            })
            .take(LISTED)
            .map(|one| {
                of_process(
                    one.process,
                    &one.name,
                    &format!("{}   {}", one.port, one.name),
                    format!("Listens there  \u{b7}  number {}", one.process),
                )
            })
            .collect()
    }

    /// Whether what is shown changes by itself.
    pub fn ticks(&self, typed: &str) -> bool {
        self.led(typed)
            .is_some_and(|(tool, _)| match tool.words[0] {
                "timers" => !held(&TIMERS.0).all.is_empty(),
                "stopwatch" => held(&WATCH).is_some(),
                _ => false,
            })
    }

    fn page(
        &mut self,
        key: &str,
        ask: impl FnOnce() -> Result<Vec<Answer>, String> + Send + 'static,
    ) -> Vec<Found> {
        match self.pages.get(key, RESTS, Duration::from_secs(900), ask) {
            Some(Ok(lines)) => lines
                .iter()
                .map(|line| Found::of_answer(line, Sign::Web))
                .collect(),
            Some(Err(why)) => vec![Found::new(why.clone(), "", Sign::Web, Act::Nothing)],
            None => vec![asking("It is asked for")],
        }
    }

    /// What can be done with the camera. (Its picture is the launcher's:
    /// it switches it on once a key was pressed in it.)
    fn camera(&mut self, _typed: &str) -> Vec<Found> {
        if cfg!(target_os = "macos") {
            let own = "/System/Applications/Photo Booth.app".to_string();
            return vec![Found::new(
                "Camera",
                "The system's own program",
                Sign::Machine,
                Act::Open(own),
            )];
        }
        let Some(look) = &self.look else {
            return vec![Found::new(
                "Switch the camera on",
                "Its picture is shown here, and goes nowhere else",
                Sign::Camera,
                Act::Type("camera ".to_string()),
            )];
        };
        let mut found = Vec::new();
        let on = look.on.and_then(|on| look.names.get(on));
        match &look.why {
            Some(why) => found.push(Found::new(why, "", Sign::Camera, Act::Nothing)),
            None if !look.live => found.push(asking("The camera is switched on")),
            None => found.push(Found::new(
                "Take a photo",
                on.cloned().unwrap_or_default(),
                Sign::Camera,
                Act::Do(Job::Photo(Photo::default())),
            )),
        }
        // (After the photo: a code that is seen is not to be opened by who
        // is about to press Enter for a photo.)
        if let Some(code) = &look.code {
            let line = text::one_line(code);
            let copy = ("Copy it".to_string(), Act::Copy(code.clone()));
            let is_page = addresses::address(code)
                .filter(|_| code.starts_with("https://") || code.starts_with("http://"));
            found.push(match is_page {
                Some(address) => Found {
                    more: vec![copy],
                    ..Found::new(line, "In the code: open it", Sign::Web, Act::Open(address))
                },
                None => Found::new(line, "In the code: copy it", Sign::Text, copy.1),
            });
        }
        for (at, name) in look.names.iter().enumerate() {
            if Some(at) != look.on {
                let other = Act::Type(format!("camera {name} "));
                found.push(Found::new(name, "Another camera", Sign::Camera, other));
            }
        }
        found
    }

    /// The cards under the empty field: each that has something to show.
    pub fn cards(&mut self, profile: &LauncherProfile, copied: &[String]) -> Vec<Found> {
        let mut all = Vec::new();
        for card in &profile.cards {
            match card {
                LauncherCard::Event => all.extend(self.event_card()),
                LauncherCard::Timer => {
                    let now = jiff::Timestamp::now().as_second();
                    let timers = held(&TIMERS.0).all.clone();
                    let first = timers
                        .into_iter()
                        .filter(|timer| timer.paused.is_none())
                        .min_by_key(|timer| timer.left(now));
                    all.extend(first.map(|timer| {
                        let left = timers::shown(timer.left(now));
                        let act = Act::Type("timers ".to_string());
                        Found::new(left, timer.label, Sign::Clock, act)
                    }));
                }
                LauncherCard::Playing => all.extend(self.playing_card()),
                LauncherCard::Weather => {
                    let place = profile.cards_weather.trim().to_string();
                    let typed = format!("weather {place}");
                    if !place.is_empty() {
                        all.extend(self.asked_card(typed, move || web::weather(&place)));
                    }
                }
                LauncherCard::Share => {
                    for share in &profile.cards_shares {
                        let typed = format!("${}", share.trim());
                        if let Some(share) = web::share(&typed) {
                            all.extend(self.asked_card(typed, move || web::price(&share)));
                        }
                    }
                }
                LauncherCard::Extensions => {
                    let packs: Vec<packs::Command> =
                        self.packs.iter().filter(|one| one.card).cloned().collect();
                    for command in packs {
                        // (Only what it has to show: no fault and no wait.)
                        let lines = self.plugin(&command, "", "card");
                        let has = lines.into_iter().filter(|line| line.act != Act::Nothing);
                        all.extend(has.take(1));
                    }
                }
                LauncherCard::Clipboard => {
                    let newest = copied.iter().find(|text| !text.trim().is_empty());
                    all.extend(newest.map(|text| {
                        let copy = Act::Copy(text.clone());
                        Found::new(text::one_line(text), "Copied last", Sign::Copied, copy)
                    }));
                }
            }
        }
        for card in &mut all {
            card.more.clear();
        }
        all.truncate(CARDS);
        all
    }

    /// What is next: of a meeting to join, or a day, the agenda's first line.
    fn event_card(&mut self) -> Option<Found> {
        // (Else the first line says that there is nothing.)
        let days = self.days()?;
        if days.events.is_empty() && days.people.is_empty() {
            return None;
        }
        let next = self.agenda("").into_iter().next()?;
        if next.sign != Sign::Clock || next.title == NOTHING_TO_COME {
            return None;
        }
        match next.act {
            Act::Open(_) => Some(next),
            Act::Nothing | Act::Type(_) => None,
            _ => Some(Found {
                act: Act::Type("agenda ".to_string()),
                ..next
            }),
        }
    }

    fn playing_card(&mut self) -> Option<Found> {
        let ask = self.setting.system?.playing;
        let lasts = Duration::from_secs(2);
        let known = self
            .playing
            .get("playing", Duration::ZERO, lasts, move || Ok(ask()));
        let playing = known?.as_ref().ok()?.as_ref()?;
        let state = match (playing.artist.trim(), playing.plays) {
            ("", true) => "Plays".to_string(),
            ("", false) => "Stopped for now".to_string(),
            (artist, true) => artist.to_string(),
            (artist, false) => format!("{artist}  \u{b7}  stopped for now"),
        };
        let other = json!({"command": "shell", "action": "media_play_pause"});
        let act = Act::Dispatch(vec![other]);
        let title = playing.title.trim();
        (!title.is_empty()).then(|| Found::new(title, state, Sign::Sound, act))
    }

    /// What another machine answers, by what is typed for it. It is kept for
    /// a quarter of an hour: the launcher is made anew each time it opens.
    fn asked_card(
        &mut self,
        typed: String,
        ask: impl FnOnce() -> Result<Vec<Answer>, String> + Send + 'static,
    ) -> Option<Found> {
        static KEPT: LazyLock<Mutex<HashMap<String, (Instant, Answer)>>> =
            LazyLock::new(Default::default);
        if !self.setting.online {
            return None;
        }
        let card = |answer: &Answer| {
            let card = Found::of_answer(answer, Sign::Web);
            Found {
                act: Act::Type(typed.clone()),
                ..card
            }
        };
        let quarter = Duration::from_secs(900);
        if let Some((at, answer)) = held(&KEPT).get(&typed) {
            if at.elapsed() < quarter {
                return Some(card(answer));
            }
        }
        let known = self.pages.get(&typed, Duration::ZERO, quarter, ask);
        let answer = known?.as_ref().ok()?.first()?;
        held(&KEPT).insert(typed.clone(), (Instant::now(), answer.clone()));
        Some(card(answer))
    }

    /// What is typed after a word that asks other machines; else why not.
    fn may_ask(&self, typed: &str, what: &str) -> Result<String, Vec<Found>> {
        let (title, detail) = match () {
            _ if !self.setting.online => (
                "Nothing is asked of other machines",
                "desktop.shell.launcher.online turns it on",
            ),
            _ if typed.is_empty() => (what, "What is typed after it is sent there"),
            _ => return Ok(typed.to_string()),
        };
        Err(vec![Found::new(title, detail, Sign::Web, Act::Nothing)])
    }

    fn weather(&mut self, typed: &str) -> Vec<Found> {
        match self.may_ask(typed, "Type a place: asked of open-meteo.com") {
            Ok(place) => self.page(&format!("weather {place}"), move || web::weather(&place)),
            Err(why) => why,
        }
    }

    fn define(&mut self, typed: &str) -> Vec<Found> {
        match self.may_ask(typed, "Type a word: asked of en.wiktionary.org") {
            Ok(word) => self.page(&format!("define {word}"), move || web::meanings(&word)),
            Err(why) => why,
        }
    }

    fn translate(&mut self, typed: &str) -> Vec<Found> {
        let (to, said) = typed.split_once(' ').unwrap_or((typed, ""));
        let said = if said.trim().is_empty() {
            self.copied.as_str()
        } else {
            said.trim()
        };
        let language = (2..=5).contains(&to.len())
            && to
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic() || byte == b'-');
        if !language || said.is_empty() {
            return vec![Found::new(
                "Type a language and a text",
                "translate tr good morning; without a text, what was copied last",
                Sign::Web,
                Act::Nothing,
            )];
        }
        // (An address holds only so much.)
        let said: String = said.chars().take(1500).collect();
        vec![Found::new(
            text::one_line(&said),
            format!("Translate to {to} in the browser"),
            Sign::Web,
            Act::Open(format!(
                "https://translate.google.com/?sl=auto&tl={to}&op=translate&text={}",
                text::address_encoded(&said)
            )),
        )]
    }
}

fn handle(id: u64) -> Value {
    json!({"kind": "handle", "value": id})
}

/// The commands that put a window somewhere.
fn put(id: u64, to: Frame) -> Vec<Value> {
    vec![
        json!({"command": "move_window", "selector": handle(id), "x": to.x, "y": to.y, "relative": false}),
        json!({"command": "resize_window", "selector": handle(id), "width": to.width, "height": to.height, "relative": false}),
    ]
}

fn frame_of(position: &Value, size: &Value) -> Option<Frame> {
    let number = |value: &Value| Some(value.as_i64()? as i32);
    Some(Frame {
        // (A nought may be left out.)
        x: number(&position["x"]).unwrap_or(0),
        y: number(&position["y"]).unwrap_or(0),
        width: number(&size["width"])?,
        height: number(&size["height"])?,
    })
}

fn of_session(session: &Session) -> Found {
    let mut detail = vec![match session.windows.is_empty() {
        true => "Open it again".to_string(),
        false => "Go to it".to_string(),
    }];
    detail.push(match session.shells.len() {
        1 => "1 shell".to_string(),
        count => format!("{count} shells"),
    });
    match &session.waits {
        Some(says) if says.is_empty() => detail.push("waits for you".to_string()),
        Some(says) => detail.push(format!("waits for you: {}", text::one_line(says))),
        None if session.busy > 0 => detail.push(format!("{} at work", session.busy)),
        None => {}
    }
    Found::new(
        session.name.clone(),
        detail.join(" \u{b7} "),
        Sign::Program,
        Act::Do(Job::Session(session.name.clone())),
    )
}

fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}

/// The programs of a workflow, each once.
fn of_workflow(kept: &Workflow) -> String {
    let mut names: Vec<String> = Vec::new();
    for window in &kept.windows {
        let program = || {
            let file = window.launch.program.rsplit(['/', '\\']).next();
            file.unwrap_or("").to_string()
        };
        let name = match (&window.session, window.app.is_empty()) {
            (Some(session), _) => format!("session {session}"),
            (None, true) => program(),
            (None, false) => window.app.clone(),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

fn asking(what: &str) -> Found {
    Found::new("One moment\u{2026}", what, Sign::Clock, Act::Nothing)
}

fn to_open(address: &str) -> Found {
    Found {
        more: vec![(
            "Copy the address".to_string(),
            Act::Copy(address.to_string()),
        )],
        ..Found::new(
            address,
            "Open in the browser",
            Sign::Web,
            Act::Open(address.to_string()),
        )
    }
}

pub fn of_tool(tool: &Tool) -> Found {
    let word = tool.words[0];
    Found::new(
        format!("{word}   {}", tool.name),
        tool.detail,
        Sign::Program,
        Act::Type(format!("{word} ")),
    )
}

fn of_script(script: &Script) -> Found {
    let act = if script.arguments.is_empty() {
        Act::Do(Job::Script(script.clone(), Vec::new()))
    } else {
        Act::Type(format!("run {} ", script.title))
    };
    let path = script.path.display().to_string();
    Found {
        more: vec![
            (
                "Show in its folder".to_string(),
                Act::Do(Job::Show(script.path.clone())),
            ),
            ("Copy its path".to_string(), Act::Copy(path)),
        ],
        ..Found::new(
            script.title.clone(),
            if script.detail.is_empty() {
                "Script"
            } else {
                &script.detail
            },
            Sign::Script,
            act,
        )
    }
}

fn of_process(id: u32, name: &str, title: &str, detail: String) -> Found {
    let end = |force| {
        Act::Do(Job::End {
            process: id,
            name: name.to_string(),
            force,
        })
    };
    Found {
        sure: true,
        more: vec![
            ("Ask it to end".to_string(), end(false)),
            ("End it at once".to_string(), end(true)),
            (
                "End it and start it again".to_string(),
                Act::Do(Job::Restart(id, name.to_string())),
            ),
            ("Copy its number".to_string(), Act::Copy(id.to_string())),
        ],
        ..Found::new(title, detail, Sign::Program, end(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Tools {
        let wm = json!({"monitors": [{
            "work_position": {"x": 0, "y": 40}, "work_size": {"width": 1000, "height": 600},
            "workspaces": [{"detailed_windows": [
                {"window_id": 7, "is_focused": true, "position": {"x": 10, "y": 50}, "size": {"width": 300, "height": 200}},
                {"window_id": 8, "is_focused": false, "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 200}}
            ]}]
        }]});
        Tools {
            copied: "Hello There".to_string(),
            wm,
            snippets: vec![
                Snippet {
                    keyword: ";hi".into(),
                    name: "Greeting".into(),
                    text: "Dear {argument name=\"Who\"}".into(),
                },
                Snippet {
                    keyword: ";sig".into(),
                    name: "Signature".into(),
                    text: "Best".into(),
                },
            ],
            scripts: vec![Script {
                title: "Lights off".into(),
                arguments: vec![("Room".into(), false)],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn titles(found: &[Found]) -> Vec<&str> {
        found.iter().map(|one| one.title.as_str()).collect()
    }

    #[test]
    fn every_tool_is_found_by_words_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for tool in TOOLS {
            for word in tool.words {
                assert!(seen.insert(word), "{word} twice");
            }
        }
        let mut tools = tools();
        assert!(tools.asked("emoji party").is_some());
        assert!(tools.asked("Emoji party").is_some());
        // Not yet: the word alone may be a program's name.
        assert!(tools.asked("emoji").is_none());
        assert!(tools.asked("nothing here").is_none());
        assert_eq!(tools.after("emo", false)[0].act, Act::Type("emoji ".into()));
    }

    #[test]
    fn a_window_is_told_where_to_go() {
        let found = tools().asked("window left half").unwrap();
        assert_eq!(titles(&found), ["Left half"]);
        let Act::Dispatch(commands) = &found[0].act else {
            panic!()
        };
        assert_eq!(commands[0]["x"], 0);
        assert_eq!(commands[0]["y"], 40);
        assert_eq!(commands[1]["width"], 500);
        assert_eq!(
            commands[1]["selector"],
            json!({"kind": "handle", "value": 7})
        );
        let mut none = Tools::default();
        assert_eq!(none.asked("window left").unwrap()[0].act, Act::Nothing);
    }

    #[test]
    fn a_programs_windows_are_hidden_and_shown_again() {
        let window = |id: u64, class: &str, used: bool, away: bool| {
            json!({"window_id": id, "class": class, "title": "One", "is_focused": used,
                "is_minimized": away})
        };
        let windows = json!([
            window(1, "mail", false, false),
            window(2, "editor", true, false),
            window(3, "editor", false, false),
            window(4, "mail", false, true),
        ]);
        let wm = json!({"monitors": [{"workspaces": [{"detailed_windows": windows}]}]});
        let mut tools = Tools::new(Setting::default(), String::new(), wm);
        let told = |found: &Found| -> Vec<(u64, bool)> {
            let Act::Dispatch(all) = &found.act else {
                panic!()
            };
            // (Each is a command the window manager knows.)
            all.iter()
                .map(|one| serde_json::from_value::<DispatchCommand>(one.clone()).unwrap())
                .map(|one| match one {
                    DispatchCommand::SetWindowMinimized {
                        selector: gevrek_model::command::WindowSelector::Handle(id),
                        enabled,
                    } => (id as u64, enabled),
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        let found = tools.asked("hide ").unwrap();
        assert_eq!(titles(&found), ["editor", "mail"]);
        assert_eq!(told(&found[0]), [(2, true), (3, true)]);
        assert_eq!(told(&found[1]), [(1, true)]);
        let found = tools.asked("show ").unwrap();
        assert_eq!(titles(&found), ["mail"]);
        assert_eq!(told(&found[0]), [(4, false)]);
        assert_eq!(
            Tools::default().asked("show ").unwrap()[0].act,
            Act::Nothing
        );
    }

    #[test]
    fn closing_every_other_window_leaves_the_one_in_use() {
        let all = tools().commands();
        let others = all
            .iter()
            .find(|one| one.title == "Close every other window")
            .unwrap();
        assert!(others.sure);
        let Act::Dispatch(commands) = &others.act else {
            panic!()
        };
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["selector"]["value"], 8);
    }

    #[test]
    fn a_snippet_asks_for_what_it_needs() {
        let mut tools = tools();
        assert_eq!(tools.after(";sig", false)[0].act, Act::Copy("Best".into()));
        assert_eq!(
            tools.asked("snip ;hi").unwrap()[0].act,
            Act::Type("snip ;hi ".into())
        );
        assert_eq!(
            tools.asked("snip ;hi Ada Lovelace").unwrap()[0].act,
            Act::Copy("Dear Ada Lovelace".into())
        );
        let Act::Do(Job::KeepSnippet(kept)) =
            tools.asked("snip add ;x My text").unwrap()[0].act.clone()
        else {
            panic!()
        };
        assert_eq!(
            (
                kept.keyword.as_str(),
                kept.name.as_str(),
                kept.text.as_str()
            ),
            (";x", "My text", "Hello There")
        );
    }

    #[test]
    fn a_script_is_run_once_it_has_what_it_needs() {
        let mut tools = tools();
        assert_eq!(
            tools.after("lights", false)[0].act,
            Act::Type("run Lights off ".into())
        );
        assert_eq!(tools.asked("run lights off").unwrap()[0].act, Act::Nothing);
        let found = tools.asked("run Lights off living room").unwrap();
        let Act::Do(Job::Script(_, arguments)) = &found[0].act else {
            panic!()
        };
        assert_eq!(arguments, &["living room"]);
    }

    #[test]
    fn a_sum_is_answered_without_a_launcher_too() {
        let asked = |typed: &str| ask(Setting::default(), Value::Null, typed, Duration::ZERO);
        assert_eq!(asked("20% off 150")[0].act, Act::Copy("120".to_string()));
        assert_eq!(asked("12*12")[0].title, "144");
    }

    #[test]
    fn two_windows_are_put_beside_each_other_and_go_back() {
        let mut tools = tools();
        let found = tools.asked("window beside").unwrap();
        assert_eq!(found.len(), 1);
        let Act::Dispatch(commands) = &found[0].act else {
            panic!()
        };
        let moved = commands
            .iter()
            .filter(|one| one["command"] == "move_window");
        let ids: Vec<u64> = moved
            .filter_map(|one| one["selector"]["value"].as_u64())
            .collect();
        assert_eq!(ids, [7, 8]);
        assert!(tools.asked("window beside nobody").unwrap().is_empty());
    }

    #[test]
    fn the_camera_is_switched_on_by_hand_and_its_codes_are_read() {
        let mut tools = tools();
        assert_eq!(tools.camera_asked("camera"), None);
        assert_eq!(tools.camera_asked("Camera logi "), Some("logi"));
        assert_eq!(tools.camera_asked("shots a"), None);
        let found = tools.asked("camera ").unwrap();
        assert_eq!(found[0].act, Act::Type("camera ".to_string()));
        let mut look = Look {
            names: vec!["One".to_string(), "Two".to_string()],
            on: Some(0),
            ..Default::default()
        };
        tools.looks(Some(look.clone()));
        assert!(tools.hear() && !tools.hear());
        assert_eq!(tools.asked("camera ").unwrap()[0].act, Act::Nothing);
        look.live = true;
        look.code = Some("https://example.com/a".to_string());
        tools.looks(Some(look.clone()));
        let found = tools.asked("camera ").unwrap();
        assert_eq!(
            titles(&found),
            ["Take a photo", "https://example.com/a", "Two"]
        );
        assert!(matches!(&found[1].act, Act::Open(_)));
        assert_eq!(found[2].act, Act::Type("camera Two ".to_string()));
        // Anything else in a code is only copied.
        look.code = Some("file:///etc/passwd".to_string());
        tools.looks(Some(look));
        let found = tools.asked("camera ").unwrap();
        assert!(matches!(&found[1].act, Act::Copy(_)));
        tools.setting.system = Some(a_system());
        tools.setting.photos = PathBuf::from("kept");
        let photo = Photo {
            width: 7,
            ..Default::default()
        };
        let Ok(Told::Say(_, place)) = Job::Photo(photo).run(&tools.setting) else {
            panic!("no photo");
        };
        assert!(place.starts_with("kept") && place.ends_with("7 wide"));
    }

    #[test]
    fn a_card_is_there_only_while_it_has_something_to_show() {
        let mut tools = tools();
        tools.setting.system = Some(a_system());
        tools.setting.online = false;
        let mut profile = LauncherProfile {
            cards_weather: "Oslo".to_string(),
            cards_shares: vec!["AAPL".to_string()],
            ..Default::default()
        };
        let begun = Instant::now();
        let playing = loop {
            tools.hear();
            // (Other tests may have a timer run.)
            let mut all = tools.cards(&profile, &[]);
            all.retain(|one| one.sign != Sign::Clock);
            if let Some(card) = all.pop() {
                assert!(all.is_empty(), "nothing is asked of other machines");
                break card;
            }
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(playing.title, "A Song");
        assert!(playing.detail.starts_with("A Band"), "{}", playing.detail);
        assert!(
            matches!(&playing.act, Act::Dispatch(all) if all[0]["action"] == "media_play_pause")
        );
        // What was copied is shown where that is asked for, and only then.
        let copied = [" ".to_string(), "two\nlines".to_string()];
        profile.cards = vec![LauncherCard::Clipboard];
        let all = tools.cards(&profile, &copied);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].act, Act::Copy("two\nlines".to_string()));
        profile.cards = vec![LauncherCard::Clipboard; 9];
        assert_eq!(tools.cards(&profile, &copied).len(), CARDS);
        profile.cards.clear();
        assert!(tools.cards(&profile, &copied).is_empty());
    }

    #[test]
    fn a_menu_a_program_draws_itself_is_opened_to_be_read() {
        let mut tools = tools();
        let drawn = |path: &[&str]| Pressed {
            kind: Pressed::DRAWN,
            path: path.iter().map(|one| one.to_string()).collect(),
            keys: String::new(),
        };
        tools.setting.system = Some(System {
            menu: |_| {
                let one = |name: &str| Pressed {
                    kind: Pressed::DRAWN,
                    path: vec![name.to_string()],
                    keys: String::new(),
                };
                vec![one("File"), one("Edit")]
            },
            within: |_, menu| {
                let title = menu.path[0].clone();
                Ok(vec![Pressed {
                    kind: Pressed::DRAWN,
                    path: vec![title, "Save".to_string()],
                    keys: "Ctrl+S".to_string(),
                }])
            },
            ..a_system()
        });
        // (A window no other test has: what was read is kept for all.)
        let window = json!({"window_id": 9_301, "title": "One", "is_focused": true,
            "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 200}});
        tools.wm = json!({"monitors": [{"workspaces": [{"detailed_windows": [window]}]}]});
        let found = waited(&mut tools, "menu file");
        assert_eq!(titles(&found), ["File"]);
        let Act::All(acts) = &found[0].act else {
            panic!("{found:?}");
        };
        let Act::Do(job @ Job::Within(..)) = &acts[1] else {
            panic!("{acts:?}");
        };
        let Ok(Told::Dispatch(command)) = job.clone().run(&tools.setting) else {
            panic!("the launcher does not come back");
        };
        assert_eq!(command["typed"], "menu File ");
        let found = waited(&mut tools, "menu File ");
        assert_eq!(titles(&found), ["Save", "File"]);
        assert!(found[0].detail.starts_with("File") && found[0].detail.ends_with("Ctrl+S"));
        let Act::All(acts) = &found[0].act else {
            panic!("{found:?}");
        };
        let Act::Do(Job::Press(_, one)) = &acts[1] else {
            panic!("{acts:?}");
        };
        assert_eq!(one.path, drawn(&["File", "Save"]).path);
        assert_eq!(
            titles(&waited(&mut tools, "menu ")),
            ["Save", "File", "Edit"]
        );
    }

    #[test]
    fn each_window_has_its_own_menus_and_programs_may_have_to_be_let_speak() {
        let mut tools = tools();
        let window = |id: u64, used| {
            json!({"window_id": id, "pid": 30 + id, "title": "One", "is_focused": used,
                "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 200}})
        };
        let wm = |used: u64| {
            let all = [window(1, used == 1), window(2, used == 2)];
            json!({"monitors": [{"workspaces": [{"detailed_windows": all}]}]})
        };
        tools.setting.system = Some(System {
            // (The second program is silent.)
            menu: |window| {
                let kind = if window.id == 2 { Pressed::ALLOW } else { 0 };
                vec![Pressed {
                    kind,
                    path: vec![format!("Item of {}", window.process)],
                    keys: String::new(),
                }]
            },
            ..a_system()
        });
        tools.wm = wm(1);
        assert_eq!(titles(&waited(&mut tools, "menu ")), ["Item of 31"]);
        assert!(waited(&mut tools, "menu other").is_empty());
        tools.wm = wm(2);
        // (Offered whatever is typed.)
        let found = waited(&mut tools, "menu other");
        assert_eq!(titles(&found), ["Item of 32"]);
        assert!(matches!(&found[0].act, Act::Do(Job::Press(..))));
    }

    /// A system that answers the same on every machine.
    fn a_system() -> System {
        System {
            devices: || {
                let one = |name: &str, on, by| Switched {
                    name: name.to_string(),
                    detail: String::new(),
                    on,
                    by,
                };
                vec![
                    one("Speakers", true, Switch::Output(1)),
                    one("Kopfh\u{f6}rer", false, Switch::Output(2)),
                    one("Mouse", false, Switch::Device("00".to_string(), true)),
                ]
            },
            switch: |switch| Err(format!("{switch:?}")),
            words: |picture| Ok(picture.len().to_string()),
            load: || vec![("Processor".to_string(), "5 %".to_string())],
            installed: || vec![("Tool".to_string(), String::new(), "un.exe".to_string())],
            take_off: |how| Err(how.to_string()),
            opens: |_| {
                let one = |id: &str, name: &str| (id.to_string(), name.to_string());
                vec![one("kate.desktop", "Kate"), one("vim.desktop", "Vim")]
            },
            open_in: |file, id| Ok(vec![id.to_string(), file.display().to_string()]),
            menu: |_| {
                vec![Pressed {
                    kind: 0,
                    path: vec!["File".to_string(), "Save".to_string()],
                    keys: "Ctrl+S".to_string(),
                }]
            },
            tabs: |_| Vec::new(),
            press: |_, _| Ok(()),
            within: |_, _| Ok(Vec::new()),
            photo: |photo, folder, _| Ok(folder.join(format!("{} wide", photo.width))),
            playing: || {
                Some(Playing {
                    title: "A Song".to_string(),
                    artist: "A Band".to_string(),
                    plays: false,
                })
            },
            program: |_| None,
            sessions: || {
                let one = |name: &str, windows: &[u32], shells: &[&str]| Session {
                    name: name.to_string(),
                    windows: windows.to_vec(),
                    shells: (1..)
                        .zip(shells)
                        .map(|(pane, words)| Shell {
                            pane,
                            words: words.to_string(),
                        })
                        .collect(),
                    ..Default::default()
                };
                Some(vec![
                    one("homework", &[], &["pwsh"]),
                    one("work", &[70], &["pwsh", "cargo test"]),
                    Session {
                        waits: Some("Deploy?".to_string()),
                        ..one("site", &[], &["deploy"])
                    },
                ])
            },
            is_session: |name| !name.is_empty() && !name.starts_with('-'),
            pane_window: |pane| match pane {
                2 => Ok(()),
                other => Err(other.to_string()),
            },
            show_session: |name| match name {
                "work" => Ok(Some(70)),
                _ => Err(name.to_string()),
            },
            note_workflow: |state, name| {
                let kept = Workflow {
                    name: name.to_string(),
                    layout: None,
                    windows: vec![Default::default(); state["count"].as_u64().unwrap() as usize],
                    extra: Default::default(),
                };
                Ok((kept, vec!["One is left out".to_string()]))
            },
            ready_workflow: |mut workflow| {
                workflow.windows.pop();
                (workflow, vec!["work".to_string()])
            },
        }
    }

    #[test]
    fn the_devices_are_listed_by_their_kind_and_the_one_in_use_is_marked() {
        let mut tools = tools();
        assert!(tools.asked("sound ").unwrap().is_empty());
        tools.setting.system = Some(a_system());
        // Workflows: kept, found, opened as they can be, and forgotten.
        let config = std::env::temp_dir().join(format!("gevrek-tool-flows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let before = std::mem::replace(&mut tools.setting.config, config.clone());
        let none = tools.asked("workflow ").unwrap();
        assert_eq!(titles(&none), ["There are no workflows yet"]);
        assert_eq!(
            tools.asked("workflow save a/b").unwrap()[0].act,
            Act::Nothing
        );
        let found = tools.asked("workflow save my site").unwrap();
        assert!(matches!(&found[0].act, Act::Do(Job::KeepWorkflow(name, _)) if name == "my site"));
        let state = Box::new(serde_json::json!({"count": 2}));
        let kept = Job::KeepWorkflow("my site".to_string(), state).run(&tools.setting);
        let says = "2 windows. One is left out".to_string();
        assert_eq!(kept, Ok(Told::Say("Workflow my site".to_string(), says)));
        let found = tools.asked("workflow site").unwrap();
        let open = Job::OpenWorkflow("my site".to_string());
        assert_eq!(found[0].act, Act::Do(open.clone()));
        let Ok(Told::Dispatch(command)) = open.run(&tools.setting) else {
            panic!()
        };
        assert_eq!(command["command"], "open_workflow");
        let windows = command.pointer("/workflow/windows").unwrap();
        assert_eq!(windows.as_array().unwrap().len(), 1);
        let Act::Do(forget) = found[0].more[0].1.clone() else {
            panic!()
        };
        forget.run(&tools.setting).unwrap();
        assert!(tools.asked("workflow site").unwrap()[0].act == Act::Nothing);
        std::fs::remove_dir_all(&config).unwrap();
        tools.setting.config = before;
        let found = waited(&mut tools, "sound ");
        assert_eq!(titles(&found), ["\u{2713} Speakers", "Kopfh\u{f6}rer"]);
        let found = tools.asked("sound kopfho").unwrap();
        let Act::Do(job) = found[0].act.clone() else {
            panic!()
        };
        let said = job.run(&tools.setting).unwrap_err();
        assert_eq!(said, "Output(2)");
        assert_eq!(titles(&tools.asked("bluetooth ").unwrap()), ["Mouse"]);
        // A menu's item is found by its way, and its window gets the
        // keyboard before it is pressed.
        let found = waited(&mut tools, "menu file save");
        assert_eq!(titles(&found), ["Save"]);
        assert!(found[0].detail.contains("Ctrl+S"));
        let Act::All(acts) = &found[0].act else {
            panic!()
        };
        assert!(matches!(&acts[0], Act::Dispatch(all) if all[0]["command"] == "focus_window"));
        assert!(matches!(&acts[1], Act::Do(Job::Press(window, _)) if window.id == 7));
        assert!(tools.asked("menu nothing").unwrap().is_empty());
        // Beacon's sessions: what waits first, then the one of that name.
        let found = tools.asked("beacon work").unwrap();
        assert_eq!(found[0].act, Act::Do(Job::Session("work".to_string())));
        let found = waited(&mut tools, "beacon ");
        assert_eq!(titles(&found), ["site", "homework", "work"]);
        assert_eq!(
            found[0].detail,
            "Open it again \u{b7} 1 shell \u{b7} waits for you: Deploy?"
        );
        assert_eq!(found[0].act, Act::Do(Job::Session("site".to_string())));
        let found = tools.asked("session work").unwrap();
        assert_eq!(titles(&found), ["work", "homework"]);
        // By what runs in it; and a name that is none yet makes one.
        let found = tools.asked("beacon cargo").unwrap();
        assert_eq!(
            titles(&found),
            ["work", "cargo test", "Make the session cargo"]
        );
        // What shares a window can have one of its own.
        assert!(found[1].detail.ends_with("a pane of work"));
        assert_eq!(found[1].act, Act::Do(Job::PaneWindow(2)));
        assert_eq!(Job::PaneWindow(2).run(&tools.setting), Ok(Told::Nothing));
        assert!(tools.asked("beacon --daemon").unwrap().is_empty());
        let made = Job::Session("cargo".to_string()).run(&tools.setting);
        assert_eq!(made, Err("cargo".to_string()));
        let shown = Job::Session("work".to_string()).run(&tools.setting);
        assert_eq!(shown, Ok(Told::Window(70)));
        let read = Job::Read(vec![0; 3].into()).run(&tools.setting);
        assert_eq!(read, Ok(Told::Copy("3".to_string())));
    }

    #[test]
    fn an_extension_asks_for_what_it_needs_and_what_is_used_goes_first() {
        let mut tools = tools();
        let pack = "schema = 1\nslug = \"a\"\ntitle = \"Work\"\n[[commands]]\nname = \"t\"\ntitle = \"Open ticket\"\nurl = \"https://t/{arg}\"\narg = \"Number\"\n[[commands]]\nname = \"b\"\ntitle = \"Open board\"\nurl = \"https://b\"\n";
        tools.packs = packs::read(pack, Path::new("x")).unwrap();
        let ticket = &tools.after("open", false)[0];
        assert_eq!(ticket.act, Act::Type("ext Open ticket ".into()));
        let found = tools.asked("ext open ticket 7 a").unwrap();
        assert_eq!(found[0].act, Act::Open("https://t/7%20a".into()));
        tools.chosen(&Act::Open("https://b".into()), "Open board");
        assert_eq!(tools.after("open", false)[0].title, "Open board");
    }

    #[test]
    fn an_emoji_that_is_used_often_goes_first_and_no_text_is_remembered() {
        let mut tools = tools();
        tools.chosen(&Act::Copy("\u{1f375}".into()), "Tea");
        let found = tools.asked("emoji ").unwrap();
        assert_eq!(found[0].act, Act::Copy("\u{1f375}".into()));
        tools.chosen(&Act::Copy("a password".into()), "a password");
        assert_eq!(tools.used.count("a password"), 0);
    }

    #[test]
    fn text_is_what_is_typed_or_else_what_was_copied() {
        let mut tools = tools();
        assert_eq!(
            tools.asked("text ").unwrap()[0].act,
            Act::Copy("HELLO THERE".into())
        );
        assert_eq!(
            tools.asked("text abc").unwrap()[0].act,
            Act::Copy("ABC".into())
        );
    }

    #[test]
    fn nothing_is_asked_of_other_machines_unless_they_may_be() {
        let mut tools = tools();
        for typed in ["weather oslo", "define calm"] {
            assert_eq!(tools.asked(typed).unwrap()[0].act, Act::Nothing);
        }
        assert!(tools
            .first("100 usd to eur", &ZonedDateTime::now())
            .is_empty());
        assert!(tools.first("$AAPL", &ZonedDateTime::now()).is_empty());
        assert!(!tools.pages.waits() && !tools.rates.waits() && !tools.days.waits());
    }

    #[test]
    fn a_page_is_asked_for_once_the_typing_rests() {
        let mut later: Later<u8> = Later::default();
        let (rest, lasts) = (Duration::from_millis(30), Duration::from_secs(9));
        assert!(later
            .get("os", rest, lasts, || panic!("too early"))
            .is_none());
        assert!(later
            .get("oslo", rest, lasts, || panic!("too early"))
            .is_none());
        std::thread::sleep(Duration::from_millis(40));
        assert!(later.get("oslo", rest, lasts, || Ok(7)).is_none());
        for _ in 0..200 {
            if later.hear() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            later.get("oslo", rest, lasts, || panic!("it is known")),
            Some(&Ok(7))
        );
        assert!(!later.waits());
    }

    #[test]
    fn an_address_that_is_whole_goes_first_and_a_name_after_the_programs() {
        let mut tools = tools();
        let now = ZonedDateTime::now();
        assert_eq!(
            tools.first("https://a.org/x", &now)[0].act,
            Act::Open("https://a.org/x".into())
        );
        assert!(tools.first("github.com", &now).is_empty());
        assert_eq!(
            tools.after("github.com", false)[0].act,
            Act::Open("https://github.com".into())
        );
    }

    #[test]
    fn how_long_it_lasted_is_said_shortly() {
        assert_eq!(lasted(Duration::from_millis(4_260)), "4.2 s");
        assert_eq!(lasted(Duration::from_millis(64_200)), "1:04.2");
        assert_eq!(lasted(Duration::from_secs(3_725)), "1:02:05");
    }

    #[test]
    fn a_file_is_opened_with_a_program_that_is_chosen() {
        let folder = std::env::temp_dir().join(format!("gevrek-with-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("my notes.txt");
        std::fs::write(&file, "x").unwrap();
        let mut tools = tools();
        tools.setting.system = Some(a_system());
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let typed = format!("with {} vi", file.display());
        let found = loop {
            tools.hear();
            let found = tools.asked(&typed).unwrap();
            if found[0].act != Act::Nothing {
                break found;
            }
            assert!(std::time::Instant::now() < until, "{found:?}");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Vim");
        let Act::Do(job) = found[0].act.clone() else {
            panic!("{found:?}");
        };
        let Told::Dispatch(command) = job.run(tools.setting()).unwrap() else {
            panic!("nothing is started");
        };
        assert_eq!(command["program"], "vim.desktop");
        assert_eq!(command["args"][0], file.display().to_string());
        // A name that is begun is completed.
        let found = tools.asked(&format!("with {}", folder.join("my").display()));
        let next = Act::Type(format!("with {} ", file.display()));
        assert_eq!(found.unwrap()[0].act, next);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_is_new_is_found_by_a_word() {
        let mut tools = Tools::default();
        assert!(!tools.asked("news ").unwrap().is_empty());
        let found = tools.asked("news 0.8.5 finger").unwrap();
        assert!(found[0].title.contains("finger"), "{found:?}");
    }

    #[test]
    fn emoji_are_put_together_and_found_by_their_name() {
        let config = std::env::temp_dir().join(format!("gevrek-row-{}", std::process::id()));
        let setting = Setting {
            config: config.clone(),
            ..Default::default()
        };
        let mut tools = Tools::new(setting.clone(), String::new(), Value::Null);
        let found = tools.asked("emoji add partying face").unwrap();
        let Act::Type(next) = &found[0].act else {
            panic!("{found:?}");
        };
        assert_eq!(next, "emoji add \u{1F973}, ");
        let found = tools
            .asked("emoji add \u{1F973}, fire = Good news")
            .unwrap();
        let Act::Do(job) = found[0].act.clone() else {
            panic!("{found:?}");
        };
        job.run(&setting).unwrap();
        let found = tools.asked("emoji news").unwrap();
        assert_eq!(found[0].title, "Good news");
        assert_eq!(found[0].act, Act::Copy("\u{1F973}\u{1F525}".to_string()));
        let many = format!("emoji add {}", "\u{1F525}".repeat(7));
        assert_eq!(tools.asked(&many).unwrap()[0].act, Act::Nothing);
        std::fs::remove_dir_all(&config).unwrap();
    }

    #[test]
    fn a_note_is_offered_as_it_is_typed_and_a_machine_that_is_not_known() {
        let mut tools = Tools::default();
        let found = tools.asked("note buy milk").unwrap();
        assert_eq!(found[0].act, Act::Do(Job::KeepNote("buy milk".to_string())));
        assert!(tools.asked("notes ").unwrap().is_empty());
        let found = tools.asked("ssh me@box").unwrap();
        assert_eq!(
            found.last().unwrap().act,
            Act::Do(Job::Connect("me@box".to_string()))
        );
        // Nothing that would be an option of ssh's.
        assert!(tools.asked("ssh -oProxyCommand=x").unwrap().is_empty());
    }

    #[test]
    fn an_answer_that_was_copied_is_found_again() {
        remember_sum("12 * 12", "144");
        let found = Tools::default().asked("sums 144").unwrap();
        assert_eq!(found[0].act, Act::Copy("144".to_string()));
    }

    #[test]
    fn snippets_of_another_program_are_taken_in_and_ones_own_words_stay() {
        let folder = std::env::temp_dir().join(format!("gevrek-import-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let setting = Setting {
            config: folder.clone(),
            ..Default::default()
        };
        let from = folder.join("theirs.csv");
        std::fs::write(&from, "name,text,keyword\nMine,theirs,;a\nNew,new,;b\n").unwrap();
        let own = Snippet {
            keyword: ";a".to_string(),
            name: "Mine".to_string(),
            text: "mine".to_string(),
        };
        Job::KeepSnippet(own).run(&setting).unwrap();
        for _ in 0..2 {
            Job::Import(from.clone(), String::new())
                .run(&setting)
                .unwrap();
        }
        let all = snippets::load(&snippets_file(&folder)).unwrap();
        let texts: Vec<_> = all.iter().map(|one| one.text.as_str()).collect();
        assert_eq!(texts, ["mine", "new"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A window manager with one display and two windows, the first in use.
    fn desk(x: i32) -> Value {
        json!({"monitors": [{
            "work_position": {"x": 0, "y": 0},
            "work_size": {"width": 1000, "height": 800},
            "workspaces": [{"detailed_windows": [
                {"window_id": 4_001, "class": "edit", "title": "a.txt", "is_focused": true,
                 "position": {"x": x, "y": 20}, "size": {"width": 300, "height": 200}},
                {"window_id": 4_002, "class": "mail", "title": "Inbox",
                 "position": {"x": 500, "y": 0}, "size": {"width": 400, "height": 400}},
            ]}],
        }]})
    }

    #[test]
    fn a_window_goes_back_to_where_it_stood() {
        let mut tools = Tools::new(Setting::default(), String::new(), desk(10));
        let half = tools.asked("window left half").unwrap().remove(0);
        assert_ne!(half.title, "As it was before");
        tools.chosen(&half.act, "Left half");
        let mut tools = Tools::new(Setting::default(), String::new(), desk(0));
        let back = tools.asked("window ").unwrap().remove(0);
        assert_eq!(back.title, "As it was before");
        let Act::Dispatch(commands) = back.act else {
            panic!("it moves the window");
        };
        assert_eq!(
            (&commands[0]["x"], &commands[0]["y"]),
            (&json!(10), &json!(20))
        );
    }

    #[test]
    fn a_layout_is_kept_under_a_name_and_a_program_is_quit_whole() {
        let folder = std::env::temp_dir().join(format!("gevrek-desk-{}", std::process::id()));
        let setting = Setting {
            config: folder.clone(),
            ..Default::default()
        };
        let mut tools = Tools::new(setting.clone(), String::new(), desk(10));
        assert_eq!(tools.asked("window layout").unwrap()[0].act, Act::Nothing);
        let Act::Do(job) = tools.asked("window save work").unwrap().remove(0).act else {
            panic!("it is kept");
        };
        job.run(&setting).unwrap();
        let mut tools = Tools::new(setting, String::new(), desk(700));
        let Act::Dispatch(commands) = tools.asked("window layout wo").unwrap().remove(0).act else {
            panic!("it moves the windows");
        };
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0]["x"], 10);
        let quit = tools.asked("quit mai").unwrap();
        assert_eq!(quit.len(), 1);
        assert_eq!(
            quit[0].act,
            Act::Dispatch(vec![
                json!({"command": "close_window", "selector": handle(4_002)})
            ])
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Ask again until it came.
    fn waited(tools: &mut Tools, typed: &str) -> Vec<Found> {
        let begun = Instant::now();
        loop {
            tools.hear();
            let found = tools.asked(typed).unwrap();
            if !found.iter().any(|one| one.title.starts_with("One moment")) {
                return found;
            }
            assert!(begun.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_agenda_and_the_people_are_read_from_their_folders() {
        let folder = std::env::temp_dir().join(format!("gevrek-days-{}", std::process::id()));
        let setting = Setting {
            config: folder.clone(),
            home: folder.clone(),
            ..Default::default()
        };
        for name in ["calendars", "contacts"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        let soon = ZonedDateTime::now()
            .checked_add(jiff::Span::new().hours(30))
            .unwrap();
        let event = format!(
            "BEGIN:VEVENT\nSUMMARY:Review\nDTSTART:{}\nLOCATION:https://meet.google.com/abc-defg-hij\nEND:VEVENT\n",
            soon.strftime("%Y%m%dT%H%M%S")
        );
        std::fs::write(folder.join("calendars").join("a.ics"), event).unwrap();
        let card = "BEGIN:VCARD\nFN:Ada Example\nEMAIL:ada@example.org\nEND:VCARD\n";
        std::fs::write(folder.join("contacts").join("a.vcf"), card).unwrap();
        let mut tools = Tools::new(setting, String::new(), Value::Null);
        let found = waited(&mut tools, "agenda review");
        assert_eq!(
            found[0].act,
            Act::Open("https://meet.google.com/abc-defg-hij".to_string())
        );
        let found = waited(&mut tools, "contact ada");
        assert_eq!(found[0].act, Act::Copy("ada@example.org".to_string()));
        let found = waited(&mut tools, "space ~");
        assert_eq!(found.len(), 2, "{found:?}");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
