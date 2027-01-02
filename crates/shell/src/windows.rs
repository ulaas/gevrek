//! The half of the shell of the systems where gevrek is a guest (Windows,
//! and macOS since it has a window manager too): the panel, the launcher,
//! gevrek's own notifications with their history, the on-screen display,
//! the power menu and the list of shortcuts. What is said of Windows below
//! is so on macOS too, unless it says otherwise; on macOS the system's
//! parts are `gevrek_system`'s macOS halves (some not there yet: the tray
//! is the menu bar's, what plays is not told, the volume is asked for
//! rather than heard of).
//!
//! The panel of each display is a surface of the host
//! (`gevrek_shellkit::host`) at the rectangle the window manager gives
//! for it. The window manager keeps that room free of the windows it
//! lays out, as it did for the bar of before, and gives
//! it back when no panel is on the screen; the surface itself keeps no
//! room (it is no application bar). So the room is taken off once and by
//! one program, a second gevrek on the machine (the desktop checks) moves
//! nobody else's windows, and the user's own reserved edges count as they
//! do for everything else the window manager lays out. What is given up:
//! a window Windows maximizes its own way lies under the panel (the window
//! manager maximizes its windows itself, into the room beside the panel,
//! so that is a window it does not manage), and the panel does not step
//! down for a fullscreen window (one the window manager made fullscreen
//! is put above it while it has the keyboard).
//!
//! The panel follows the window manager by its events: after one that
//! can change what a panel shows, the state is asked for, and a panel is
//! drawn again when what it shows is different. Nothing is asked on a
//! timer but for one look every half minute, for what has no event (the
//! window manager's notices; a taskbar that was moved).
//!
//! The launcher is the one of every system (`crate::launcher`) on a
//! surface in the middle of the display the pointer is on, with the
//! keyboard. It opens when the window manager says a key asked for it
//! (`shell.command`, as on Linux; `gevrek shell launcher` asks the same
//! way), and from its button on the panel. What differs from Linux:
//!
//! - an application is started here, as the Start menu starts it
//!   (`gevrek_system::apps::start`), not by the window manager running a
//!   command: a shortcut is no program with arguments;
//! - Windows lets no surface keep the keyboard from the windows, so a
//!   click elsewhere takes it away; the launcher then closes, as a menu
//!   does;
//! - the applications are read when the shell starts and again each time
//!   the launcher opens, on a thread of their own (asking the shell about
//!   every shortcut takes most of a second), and the icons likewise, one
//!   by one as their lines are first shown;
//! - what was copied (listed after a `:`) is kept by the shell itself
//!   while it runs (`gevrek_system::clipboard`): the system tells when the
//!   clipboard changes; it is not written down.
//!
//! Notifications are gevrek's own here: what the window manager has to
//! tell (its notices, each once when it arises) and what a command sends
//! (`gevrek notify`). The system's notifications stay in the system's
//! centre; gevrek does not take its place. They are the stack and the
//! cards of every system (`crate::notifications`), on a surface at the top
//! right of the display with the keyboard, under the panel, that never
//! takes the keyboard; the bell on the panel opens what arrived.
//!
//! The on-screen display says what a command asks it to (`gevrek shell
//! osd`), and how loud the sound is when that changes, whoever changed it
//! (the volume keys are the system's on Windows, and the system shows its
//! own display for them too; `desktop.shell.osd.volume: false` leaves it
//! to that one). The power menu's choices are the system's calls
//! (`gevrek_system::session`), and so are `lock` and `displays_off` asked
//! for by a key or a command. The list of shortcuts is shown when the
//! window manager asks for it (its key, `gevrek shortcuts`).

use crate::launcher::{self, Launcher};
use crate::osd::{self, Osd};
use crate::panel::{self, Notice, On, View};
use crate::power::{self, Choice};
use crate::{notifications, shortcuts};
use clap::Parser;
use gevrek_link::{Event, Link, Request};
use gevrek_model::settings::{PanelEdge, PanelModule, PanelProfile};
use gevrek_shellkit::host::place::Area;
use gevrek_shellkit::host::{Control, Shell, SurfaceId};
use gevrek_shellkit::{Edge, Flow, Keyboard, Level, Place};
use gevrek_system::session::{End, Outcome};
use gevrek_system::sound::{Device, Level as SoundLevel};
use gevrek_ui::theme::{self, icons};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "gevrek-shell", about = "gevrek's shell", version)]
struct Args {
    /// The window manager to listen to (default: this session's)
    #[arg(long)]
    address: Option<String>,
    /// Open the launcher at once (for trying it, and for checks)
    #[arg(long)]
    launcher: bool,
    /// Do not draw the panel (where another bar is used)
    #[arg(long)]
    no_panel: bool,
}

/// How often the state is asked for without an event to ask after.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// What reaches the shell from outside its surfaces.
enum Message {
    /// What beacon\'s panes do, asked for a key (`next_waiting`).
    Waiting(Vec<crate::programs::Program>),
    /// How far a dictation is.
    Dictation(gevrek_system::dictation::Step),
    /// The line to the window manager has news.
    Line,
    /// Time for the look that no event asks for.
    Look,
    /// Who uses the microphone, the camera, the screen is another now.
    Privacy(gevrek_system::privacy::InUse),
    /// Open the launcher, or put it away (`--launcher`).
    Launcher,
    /// The applications were read.
    Apps(Vec<gevrek_system::apps::App>),
    /// An icon was looked for: what shows icons is drawn again.
    Icon,
    /// What is heard is louder, quieter, muted or heard again.
    Sound(SoundLevel),
    /// The network the machine is on, read when the system said that
    /// something about it changed (and once at the start).
    Network(Option<gevrek_system::status::Network>),
    /// The pictures of the windows, for the window switcher.
    Thumbs(Vec<crate::switcher::Thumb>),
    /// The icons programs give the taskbar are others.
    Tray(Vec<gevrek_system::tray_host::Icon>),
    /// What programs show on their windows' buttons (by the window), as
    /// the tray's host heard it.
    Badges(Vec<(u64, gevrek_system::badges::Badge)>),
    /// The programs that play now.
    Sounding(Vec<crate::panel::Sound>),
    /// A picture of a window was taken, to be remembered for the
    /// overview of the workspaces.
    Pictured(u64, gevrek_system::pictures::Picture),
    /// No picture of the window could be taken (it is gone, minimised,
    /// or gave only an empty one).
    NoPicture(u64),
    /// How the wireless side stands (asked beside the shell: it takes
    /// its moment), and whether networks are being looked for.
    Wifi(Option<gevrek_system::wifi::Wifi>),
    WifiLooking(bool),
    /// How bluetooth stands.
    Bluetooth(Option<gevrek_system::bluetooth::Bluetooth>),
    /// What is playing is another piece, or plays, or no longer.
    Playing(Option<crate::media::Playing>),
    /// An application that was to be started beside the shell was not:
    /// what to tell the person.
    NotStarted(String),
    /// What one of the launcher's tools has to say.
    Tool(launcher::News),
    /// What a panel's later modules show is another (`extras`).
    Extra(crate::extras::News),
    /// What the sound has (its devices, the programs that play) is other
    /// than it was: read beside the shell while the control centre is
    /// open.
    Mixer(gevrek_system::sound::Mixer),
    /// The zones of the desktop have something to do: their backend has
    /// news, or their state is due to be written.
    Zones,
}

/// The pixels an application's icon is asked for at: twice what it is
/// drawn at, for a display at twice the scale.
const ICON: u32 = 64;

/// One panel on one display.
struct One {
    surface: SurfaceId,
    /// Where the window manager keeps its room.
    at: panel::Rect,
    /// How much deeper its surface is, for its shadow (`panel::overhang`):
    /// another, and it is made anew.
    overhang: u32,
    view: View,
}

/// What a panel can have open next to it.
#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Layouts,
    Notices,
    /// The devices to play on.
    Sound,
    /// The icons of the tray: all of them, and which stand on the panel.
    Tray,
    /// The windows a button of the taskbar stands for (by the first of
    /// them: another button's list is another menu).
    Windows(u64),
    /// What can be done with a window of the taskbar (the other button on
    /// its button), by the window.
    TaskActions(u64),
    /// The panel's own menu (the other button on the panel, where nothing
    /// stands): its settings, another edge, a panel more, this one gone.
    Panel,
    /// The month's calendar, under the clock.
    Calendar,
    /// Who uses the microphone, the camera and the screen.
    Privacy,
    /// The windows of other machines.
    RemoteWindows,
    /// What programs do.
    Programs,
    /// The system's own tools (the other button on the launcher's
    /// button): what the other button on Windows' Start button offers.
    Launcher,
}

/// What the surfaces share.
struct State {
    link: Link,
    /// Each panel on each display, by its key (`panel::key`: the window
    /// manager's name for the display, and the panel's id).
    panels: HashMap<String, One>,
    /// The menu of a panel that is open, which it is, and what tells that
    /// it still is (its drawing holds the other end).
    menu: Option<(SurfaceId, Menu, std::rc::Weak<()>)>,
    /// The panel the open menu was opened from (the rectangle the window
    /// manager keeps for it): what a line of the menu asks of the shell
    /// opens on that panel's display.
    menu_from: Option<panel::Rect>,
    /// A panel that asked the window manager for something of the
    /// shell's, and when: the shell's part of it (`shell.command`, which
    /// the window manager sends back) opens on that panel's display, not
    /// on the one with the keyboard. (A cell: the panel menus send with
    /// the state only to read.)
    asked_from: std::cell::Cell<Option<(panel::Rect, Instant)>>,
    /// The panels of the configuration.
    bars: Vec<PanelProfile>,
    /// Where the window manager keeps room for a panel, and what each
    /// display's panel shows, as of its last state.
    places: Vec<(String, panel::Rect)>,
    views: HashMap<String, View>,
    /// Each display whole, by its name, and its scale (for its corners).
    wholes: Vec<(String, panel::Rect, f32)>,
    /// The surfaces of each display's rounded corners, by its name, and
    /// where and how round they were made.
    screen_corners: HashMap<String, (panel::Rect, u32, Vec<SurfaceId>)>,
    /// The map of the space each display shows, by the display's name:
    /// where it was made, what it shows, and its surface.
    minimaps: HashMap<String, (Area, crate::minimap::Minimap, SurfaceId)>,
    /// The windows that state had.
    windows: std::collections::HashSet<u64>,
    notices: Rc<Vec<Notice>>,
    mode: String,
    /// The shell draws the panel (not with `--no-panel`).
    with_panel: bool,
    /// The name of this instance's panels (the end of their window class).
    name: String,
    /// The modules that were last said to be left out.
    said_left_out: Vec<PanelModule>,
    /// Whether the person is to be welcomed was asked (once a run).
    welcome_asked: bool,
    /// Whether a tutorial that was stopped left something was asked.
    tidy_asked: bool,
    /// The launcher, while it is open.
    launcher: Option<(SurfaceId, Launcher)>,
    /// The applications as they were last read, and whether they are
    /// being read now.
    apps: Vec<gevrek_system::apps::App>,
    reading_apps: bool,
    /// The windows that are open, to switch to from the launcher.
    open: Vec<launcher::Open>,
    icons: gevrek_system::icons::Cache,
    /// To hear from the threads that read.
    sender: gevrek_shellkit::host::Sender<Message>,
    settings: gevrek_ui::Settings,
    /// The colours the preferences' file asks for (high contrast takes
    /// their place while it is on), and what the configuration asks for:
    /// less movement, more contrast.
    own_preset: gevrek_ui::theme::Preset,
    asked_look: (bool, bool),
    accent: egui::Color32,
    /// The wallpaper's colour, where the window manager says the desktop
    /// has its accent from there.
    wallpaper_accent: Option<(u8, u8, u8)>,
    /// The theme's colours given to other programs
    /// (`desktop.appearance.theme.apply_to`).
    app_colours: gevrek_system::app_colours::Applier,
    /// The displays' rooms as of the window manager's last state.
    rooms: Vec<panel::Room>,
    /// What gevrek has told: what is shown now, and what arrived.
    notes: notifications::Stack,
    /// The corner they are shown in (`desktop.shell.notifications`).
    notes_corner: gevrek_model::settings::NotificationCorner,
    /// A sound when a notification arrives
    /// (`desktop.shell.notifications.sound`).
    notes_sound: bool,
    notes_surface: Option<SurfaceId>,
    /// The window manager's notices that were told as notifications (by
    /// what it knows them by): each is told once for as long as it holds.
    told: HashSet<String>,
    /// The order the person put the taskbar's buttons in, by window
    /// (kept while the shell runs).
    task_order: Vec<u64>,
    /// The programs pinned to the panels, and the taskbars' kept order.
    pins: RefCell<crate::pins::Board>,
    /// The window manager's state as it last said it (for a window a
    /// command names by its handle).
    wm: Option<serde_json::Value>,
    /// The machine is kept awake, as the launcher was told.
    awake: Option<gevrek_system::awake::Awake>,
    /// The modifiers held, as the window manager last told; those of the
    /// keys that go to the taskbar's buttons by their numbers; the
    /// taskbars' buttons by their numbers, as each panel drew them; and
    /// the panel whose taskbar has the keyboard.
    held: crate::pins::Held,
    number_keys: Vec<crate::pins::Held>,
    /// What the taskbars' buttons show besides their windows.
    lively: panel::Lively,
    numbers: RefCell<crate::pins::Numbers>,
    panel_keys: Option<String>,
    /// The panel whose modules are being placed on the panel itself, by
    /// its id.
    arranging: Option<String>,
    /// The hint of a window's button that is open, to be drawn again when
    /// the window's picture has been taken.
    task_hint: std::cell::Cell<Option<SurfaceId>>,
    /// The window whose picture a hint of its button waits for (it opens
    /// only with one), when that picture was asked for, and whether none
    /// could be taken.
    peek: std::cell::Cell<Option<(u64, Instant, bool)>>,
    /// The overview of the workspaces was opened at least once since the
    /// shell started: pictures of windows are taken as they get and lose
    /// the keyboard from then on, and not before.
    overview_used: bool,
    /// The panels a window lies on, by their keys, as of the last state:
    /// one that is out of sight while it is covered goes by this.
    covered: HashSet<String>,
    /// What the panels' later modules show: how busy the machine is,
    /// what each panel's own program wrote (by the panel's id), and the
    /// thread that looks at them while a panel shows them.
    load: Option<gevrek_system::status::Load>,
    gpu: Option<gevrek_system::gpu::Gpu>,
    /// How many windows of other machines are shown here.
    remote_windows: usize,
    /// What the panes of the terminal beacon do.
    beacon: Vec<crate::programs::Program>,
    /// The dictation that goes on.
    dictation: Option<gevrek_system::dictation::Dictation>,
    /// The way through what waits for the person.
    waiting_round: crate::programs::Round,
    /// What programs ask, on cards among the notifications.
    questions: crate::questions::Questions,
    custom: HashMap<String, crate::live::Said>,
    extras_watch: Option<crate::extras::Watch>,
    triggers: crate::triggers::Triggers,
    /// What the log last said the notifications show.
    said_notes: String,
    /// The notification centre, while it is open.
    centre: Option<SurfaceId>,
    /// The power menu: its surface, the choice that waits for its second
    /// press, and what went wrong with the last one.
    power: Option<(SurfaceId, Option<Choice>, String)>,
    /// What the on-screen display shows, and until when.
    osd: Option<(SurfaceId, Osd, Instant)>,
    /// The display it is on (its room), where that was known.
    osd_room: Option<Area>,
    /// How loud what is heard was when the system last told.
    heard: Option<SoundLevel>,
    /// What the panel shows of the machine: the sound (as the system
    /// tells it), the network (read when the system says it changed) and
    /// the battery (looked at with the look that no event asks for).
    system: panel::SystemView,
    /// A change of the volume is shown (`desktop.shell.osd.volume`).
    show_volume: bool,
    /// What was copied lately, kept for the launcher (after a `:`).
    clipboard: Option<gevrek_system::clipboard::Keeper>,
    /// The list of shortcuts, while it is open.
    shortcuts: Option<SurfaceId>,
    /// The keys of the configuration, once the window manager told it.
    keys: Option<Vec<gevrek_model::shortcuts::Shortcut>>,
    /// The icons programs give the taskbar, while the panel has a place
    /// for them (its `tray` module): who hears of them, and what they are.
    tray: Option<gevrek_system::tray_host::Host>,
    tray_items: Vec<crate::tray::Item>,
    /// Every icon programs gave, each with the name it is known by from
    /// one day to the next; and the names of those that stand on the panel
    /// (the others are in the list behind the tray's own button). An icon
    /// that is new is not on the panel.
    tray_all: Vec<(crate::tray::Item, String)>,
    tray_on_panel: HashSet<String>,
    /// The control centre, while it is open: its surface, what is held
    /// in it, and what the system's sound has (the devices to play on
    /// and to record from, the programs that play) as it was last read.
    control_centre: Option<(SurfaceId, crate::control::Held, gevrek_system::sound::Mixer)>,
    /// What is playing, as the system last said (asked while the control
    /// centre is open).
    playing: Option<crate::media::Playing>,
    /// The night light is switched on (as the configuration last said).
    night_light: bool,
    /// The tutorial, while it is taken: its card's surface, how far it
    /// is, and the practice windows it opened.
    /// The ring around what the tutorial's step is about: its four
    /// sides, each a surface, and what they are around now.
    ring: Option<([SurfaceId; 4], crate::tutoring::Around)>,
    /// The surface of the shell's own that the ring is around.
    ringed: Option<&'static str>,
    tutorial: Option<(
        SurfaceId,
        crate::tutoring::Tutoring,
        Vec<std::process::Child>,
    )>,
    /// The running configuration (the tutorial shows the keys it has),
    /// and the desktop as the window manager last said it stands.
    config: Option<Box<gevrek_model::Config>>,
    /// The revision of that configuration: a change the shell makes to it
    /// (a workspace's name, whose windows the taskbar has) is based on it.
    revision: u64,
    /// The box that asks for a workspace's new name, while it is open:
    /// the name the workspace has, what is typed, and what is wrong with
    /// that.
    rename: Option<(SurfaceId, String, String, String)>,
    /// The box a question is answered in by the keyboard.
    question_box: Option<SurfaceId>,
    facts: gevrek_tutorial::Facts,
    /// The wireless side and bluetooth, as they were last read for the
    /// control centre; the network that is being joined; and whether
    /// networks are being looked for.
    wifi: Option<gevrek_system::wifi::Wifi>,
    wifi_joining: Option<String>,
    wifi_looking: bool,
    bluetooth: Option<gevrek_system::bluetooth::Bluetooth>,
    /// The window switcher, while it is up.
    switcher: Option<(SurfaceId, crate::switcher::Switcher)>,
    /// The windows as the switcher offers them, as of the last state, and
    /// the order they last had the keyboard in.
    switch_to: Vec<crate::switcher::Entry>,
    used: crate::switcher::Used,
    /// The overview of every workspace, while it is up; the displays
    /// with their workspaces and windows as of the last state; the
    /// pictures of windows that are remembered for it; and the window
    /// that had the keyboard at the last state.
    overview: Option<(SurfaceId, crate::overview::Overview)>,
    spaces: Vec<crate::overview::Display>,
    pictures: crate::overview::Remembered,
    had_keyboard: Option<u64>,
    /// The zones of the desktop, once `desktop.zones.enabled` was set.
    zones: Option<crate::zones::surfaces::Running>,
}

pub fn run() -> anyhow::Result<()> {
    gevrek_logging::Logging::new("gevrek-shell", log::LevelFilter::Warn).init();
    gevrek_logging::numbers::keep();
    let args = Args::parse();
    // `gevrek stop` of another instance must not take this one for its own.
    gevrek_model::paths::claim_process("shell");
    // (The panel and the launcher answer while a build takes every core.)
    gevrek_system::priority::for_the_desktop("gevrek-shell");
    // Said at the start, so that whoever is about to ask for a lock in a
    // check can see first that this shell will not carry it out.
    if gevrek_system::session::is_dry_run() {
        log::warn!(
            "{} is set: nothing is asked of the session, and the displays stay on",
            gevrek_system::session::DRY_RUN
        );
    }
    let address = args
        .address
        .unwrap_or_else(|| gevrek_protocol::DEFAULT_WM_ENDPOINT.to_string());
    let shell: Shell<Message> = Shell::new()?;
    let sender = shell.sender();
    let link = Link::start(address, move || {
        sender.send(Message::Line);
    });
    let appearance = gevrek_model::paths::config_file()
        .parent()
        .map(|folder| folder.join("studio-appearance"))
        .unwrap_or_default();
    let state = Rc::new(RefCell::new(State {
        link,
        panels: HashMap::new(),
        menu: None,
        menu_from: None,
        asked_from: Default::default(),
        bars: Vec::new(),
        places: Vec::new(),
        views: HashMap::new(),
        wholes: Vec::new(),
        screen_corners: HashMap::new(),
        minimaps: HashMap::new(),
        windows: Default::default(),
        notices: Rc::new(Vec::new()),
        mode: String::new(),
        with_panel: !args.no_panel,
        name: gevrek_model::paths::panel_surface(&gevrek_model::paths::instance()),
        said_left_out: Vec::new(),
        welcome_asked: false,
        tidy_asked: false,
        launcher: None,
        apps: Vec::new(),
        reading_apps: false,
        open: Vec::new(),
        icons: {
            let found = shell.sender();
            gevrek_system::icons::Cache::new(move || {
                found.send(Message::Icon);
            })
        },
        sender: shell.sender(),
        settings: gevrek_ui::Settings::load(&appearance),
        own_preset: gevrek_ui::Settings::load(&appearance).preset,
        asked_look: (false, false),
        accent: egui::Color32::from_rgb(64, 224, 208),
        wallpaper_accent: None,
        app_colours: Default::default(),
        rooms: Vec::new(),
        notes: {
            // What arrived before the shell was started anew is still
            // to be looked at under the bell.
            let mut notes = notifications::Stack::default();
            if let Ok(written) = std::fs::read_to_string(notes_file()) {
                notes.remember(&written, Instant::now(), std::time::SystemTime::now());
            }
            notes
        },
        notes_corner: Default::default(),
        notes_sound: false,
        notes_surface: None,
        told: HashSet::new(),
        task_order: Vec::new(),
        pins: RefCell::new(crate::pins::Board::load()),
        wm: None,
        awake: None,
        held: Default::default(),
        number_keys: Vec::new(),
        lively: Default::default(),
        numbers: Default::default(),
        panel_keys: None,
        arranging: None,
        task_hint: std::cell::Cell::new(None),
        peek: std::cell::Cell::new(None),
        overview_used: false,
        covered: HashSet::new(),
        load: None,
        gpu: None,
        remote_windows: 0,
        beacon: Vec::new(),
        dictation: None,
        waiting_round: Default::default(),
        questions: Default::default(),
        custom: HashMap::new(),
        extras_watch: None,
        triggers: Default::default(),
        said_notes: String::new(),
        centre: None,
        power: None,
        osd: None,
        osd_room: None,
        heard: None,
        system: panel::SystemView {
            volume: gevrek_system::sound::level(Device::Speaker)
                .map(|level| (level.percent, level.muted)),
            battery: gevrek_system::status::battery(),
            // (Read on a thread of its own, below.)
            network: None,
            // (A laptop's panel; a desktop machine has none to set.)
            brightness: gevrek_system::brightness::read().map(|now| now.percent()),
            // (Looked at with the rest, below.)
            privacy: Default::default(),
        },
        show_volume: true,
        clipboard: {
            let keeper = gevrek_system::clipboard::start();
            if keeper.is_none() {
                log::warn!("what is copied is not kept for the launcher");
            }
            keeper
        },
        shortcuts: None,
        keys: None,
        control_centre: None,
        playing: None,
        night_light: false,
        ring: None,
        ringed: None,
        tutorial: None,
        config: None,
        revision: 0,
        rename: None,
        question_box: None,
        facts: gevrek_tutorial::Facts::default(),
        wifi: None,
        wifi_joining: None,
        wifi_looking: false,
        bluetooth: None,
        tray: None,
        tray_items: Vec::new(),
        tray_all: Vec::new(),
        tray_on_panel: read_tray_choice(),
        switcher: None,
        switch_to: Vec::new(),
        used: Default::default(),
        overview: None,
        spaces: Vec::new(),
        pictures: Default::default(),
        had_keyboard: None,
        zones: None,
    }));
    // The network: read once, and again each time the system says that
    // something about the machine's addresses changed. Nothing is asked
    // by the clock unless the system cannot be waited on.
    let network = shell.sender();
    std::thread::Builder::new()
        .name("gevrek-shell-network".to_string())
        .spawn(move || loop {
            if !network.send(Message::Network(gevrek_system::status::network())) {
                break;
            }
            if gevrek_system::status::wait_for_network_change() {
                // A change comes as several: read when they are over.
                std::thread::sleep(Duration::from_millis(700));
            } else {
                std::thread::sleep(LOOK_EVERY);
            }
        })?;
    // The system tells when what is heard changes; nothing is asked.
    let changed = shell.sender();
    if !gevrek_system::sound::watch(move |level| {
        changed.send(Message::Sound(level));
    }) {
        log::warn!("changes of the volume are not shown");
    }
    // Who uses the microphone, the camera, the screen: the system tells
    // when that changes.
    let told = shell.sender();
    if !gevrek_system::privacy::watch(move |in_use| told.send(Message::Privacy(in_use))) {
        log::warn!("who uses the microphone and the camera is not shown");
    }
    // The look that no event asks for. The thread ends with the shell.
    let again = shell.sender();
    std::thread::Builder::new()
        .name("gevrek-shell-look".to_string())
        .spawn(move || loop {
            std::thread::sleep(LOOK_EVERY);
            if !again.send(Message::Look) {
                break;
            }
        })?;
    // This shell is the one that runs the zones of the desktop: what is
    // asked of them through the window manager comes here. Told how they
    // are at once, which is: not there, until the configuration is read.
    {
        let state = state.borrow();
        state.link.host_zones();
        state.link.publish_zones(Default::default());
    }
    // The applications are there when the launcher is first asked for.
    read_apps(&state);
    {
        let sender = shell.sender();
        launcher::watch_timers(move |news| {
            sender.send(Message::Tool(news));
        });
    }
    // `--launcher` goes through the same door as the key does.
    if args.launcher {
        shell.sender().send(Message::Launcher);
    }
    shell.run(false, move |message, control| match message {
        Message::Line => take_in(&state, control),
        Message::Zones => zones_woken(&state, control),
        Message::Look => {
            let mut state = state.borrow_mut();
            state.link.send(Request::State);
            // The battery has no event here: looked at with the rest.
            let battery = gevrek_system::status::battery();
            // (Nor has the brightness, which the machine's own keys change.)
            let brightness = gevrek_system::brightness::read().map(|now| now.percent());
            if battery != state.system.battery || brightness != state.system.brightness {
                state.system.battery = battery;
                state.system.brightness = brightness;
                redraw_panels(&state, control);
                redraw_control_centre(&state, control);
            }
            // Nor have Windows' own settings for movement and contrast.
            if follow_look(&mut state) {
                control.redraw_all();
            }
        }
        Message::Privacy(in_use) => {
            let mut state = state.borrow_mut();
            if in_use != state.system.privacy {
                state.system.privacy = in_use;
                redraw_panels(&state, control);
            }
        }
        Message::Network(network) => {
            let mut state = state.borrow_mut();
            if network != state.system.network {
                state.system.network = network;
                redraw_panels(&state, control);
                redraw_control_centre(&state, control);
            }
        }
        Message::Wifi(wifi) => {
            let mut state = state.borrow_mut();
            state.wifi = wifi;
            state.wifi_joining = None;
            if let Some((id, ..)) = &state.control_centre {
                control.redraw(*id);
            }
        }
        Message::WifiLooking(looking) => {
            let mut state = state.borrow_mut();
            state.wifi_looking = looking;
            if let Some((id, ..)) = &state.control_centre {
                control.redraw(*id);
            }
        }
        Message::Bluetooth(bluetooth) => {
            let mut state = state.borrow_mut();
            state.bluetooth = bluetooth;
            if let Some((id, ..)) = &state.control_centre {
                control.redraw(*id);
            }
        }
        Message::Playing(playing) => {
            let mut state = state.borrow_mut();
            if state.playing != playing {
                state.playing = playing;
                // (A panel may show it too.)
                redraw_panels(&state, control);
            }
            if let Some((id, ..)) = &state.control_centre {
                control.redraw(*id);
            }
        }
        Message::NotStarted(problem) => tell(&state, "Not started", &problem, -1, control),
        Message::Tool(launcher::News::Say { title, text, stays }) => {
            tell(&state, &title, &text, if stays { 0 } else { -1 }, control)
        }
        Message::Tool(launcher::News::Copy(text)) => {
            if let Some(clipboard) = &state.borrow().clipboard {
                clipboard.put(&text);
            }
        }
        Message::Tool(launcher::News::Dispatch(command)) => {
            state.borrow().link.send(Request::Dispatch(command));
        }
        Message::Tool(launcher::News::Links(links, says)) => {
            let says = launcher::take_links(&mut *state.borrow_mut(), &links, says);
            tell(&state, "Taken in", &says, -1, control);
        }
        Message::Tool(launcher::News::Confetti) => {
            let (accent, still) = {
                let state = state.borrow();
                (state.accent, state.settings.reduce_motion)
            };
            if !still {
                let display = state.borrow().display_on(On::Keyboard);
                let begun = Instant::now();
                open_on(control, display, crate::confetti::place(), move |ui, _| {
                    match crate::confetti::draw(ui, begun, accent) {
                        true => Flow::Continue,
                        false => Flow::Close,
                    }
                });
            }
        }
        #[cfg(windows)]
        Message::Tool(launcher::News::Toggle) => toggle_launcher(&state, On::Keyboard, control),
        Message::Tool(launcher::News::PutAway) => {
            state.borrow_mut().notes.put_away();
            show_notes(&state, control);
        }
        Message::Waiting(panes) => next_waiting(&state, &panes, control),
        Message::Dictation(step) => dictation_step(&state, step, control),
        Message::Extra(news) => {
            let mut state = state.borrow_mut();
            match news {
                crate::extras::News::Load(load) => state.load = load,
                crate::extras::News::Gpu(gpu) => state.gpu = gpu,
                crate::extras::News::Remote(count) => state.remote_windows = count,
                crate::extras::News::Programs(panes) => state.beacon = panes,
                crate::extras::News::Custom(panel, Some(line)) => {
                    state.custom.insert(panel, line);
                }
                crate::extras::News::Custom(panel, None) => {
                    state.custom.remove(&panel);
                }
                // (Asked on the thread that tells it: `watch_extras`.)
                crate::extras::News::MediaDue => {}
            }
            redraw_panels(&state, control);
        }
        Message::Mixer(mixer) => {
            let mut state = state.borrow_mut();
            // (Not while a slider is held: the list must not move under it.)
            if let Some((id, held, kept)) = state.control_centre.as_mut() {
                if held.stream.is_none() && *kept != mixer {
                    *kept = mixer;
                    control.redraw(*id);
                }
            }
        }
        // (`--launcher`: as the key does, on the display with the keyboard.)
        Message::Launcher => toggle_launcher(&state, On::Keyboard, control),
        Message::Apps(apps) => {
            // Said aloud: reading them is the one piece of work the shell
            // does unasked after its start, and whoever measures what a
            // still shell costs has to know when it is over.
            log::info!("{} applications read", apps.len());
            let mut state = state.borrow_mut();
            state.reading_apps = false;
            // (Read again each time the launcher opens, and nearly
            // always the same: then nothing is put anew or drawn.)
            if state.apps != apps {
                state.apps = apps.clone();
                if let Some((surface, launcher)) = state.launcher.as_mut() {
                    launcher.set_apps(apps);
                    control.redraw(*surface);
                }
                // (The pinned programs by their names and pictures now.)
                redraw_panels(&state, control);
            }
        }
        Message::Icon => {
            if let Some((surface, _)) = &state.borrow().launcher {
                control.redraw(*surface);
            }
        }
        Message::Sound(level) => heard(&state, level, control),
        Message::Badges(all) => {
            let mut state = state.borrow_mut();
            state.lively.windows = all.into_iter().collect();
            redraw_panels(&state, control);
        }
        Message::Sounding(sounds) => {
            let mut state = state.borrow_mut();
            state.lively.sounds = sounds;
            redraw_panels(&state, control);
        }
        Message::Tray(icons) => {
            let mut state = state.borrow_mut();
            // (Only while they are wanted: the host may have just ended.)
            if state.tray.is_some() {
                // (What they say is the person's own, accounts and all: not
                // for the log a fault is told with.)
                log::debug!(
                    "the tray shows {} icons, {} with a picture",
                    icons.len(),
                    icons.iter().filter(|icon| icon.picture.is_some()).count()
                );
                log::trace!(
                    "the tray's icons say {:?}",
                    icons.iter().map(|icon| &icon.tip).collect::<Vec<_>>()
                );
                state.tray_all = icons
                    .into_iter()
                    .map(|icon| {
                        (
                            crate::tray::Item {
                                key: icon.key,
                                name: icon.name.clone(),
                                title: icon.tip.clone(),
                                hint: icon.tip,
                                picture: icon.picture,
                                stamp: icon.stamp,
                                // The menu is the program's own, on the other button.
                                menu_only: false,
                                passive: false,
                                attention: false,
                            },
                            icon.name,
                        )
                    })
                    .collect();
                tray_for_panel(&mut state);
                redraw_panels(&state, control);
                // (The list of them, when it is open, shows them too.)
                if let Some((menu, Menu::Tray, _)) = &state.menu {
                    control.redraw(*menu);
                }
            }
        }
        Message::Thumbs(thumbs) => {
            if let Some((id, switcher)) = state.borrow_mut().switcher.as_mut() {
                switcher.thumbs = thumbs.into_iter().map(|thumb| (thumb, None)).collect();
                control.redraw(*id);
            }
        }
        Message::NoPicture(window) => {
            let state = state.borrow();
            // The hint of its button waited for it: it shows the words
            // alone (`draw_panel`), not an empty picture.
            if let Some((waited, asked, _)) =
                state.peek.get().filter(|(waited, ..)| *waited == window)
            {
                state.peek.set(Some((waited, asked, true)));
                redraw_panels(&state, control);
            }
        }
        Message::Pictured(window, picture) => {
            let mut state = state.borrow_mut();
            state.pictures.keep(window, picture);
            // The hint of its button waited for it: it opens now.
            if state
                .peek
                .get()
                .is_some_and(|(waited, ..)| waited == window)
            {
                redraw_panels(&state, control);
            }
            // (The list of a program's windows with their pictures too.)
            if let Some((menu, _, alive)) = &state.menu {
                if alive.strong_count() > 0 && control.is_open(*menu) {
                    control.redraw(*menu);
                }
            }
            // (The hint of a window's button shows it too.)
            if let Some(hint) = state.task_hint.get() {
                if control.is_open(hint) {
                    control.redraw(hint);
                } else {
                    state.task_hint.set(None);
                }
            }
            if let Some((id, _)) = &state.overview {
                control.redraw(*id);
            }
        }
    })?;
    Ok(())
}

/// Read the applications again, away from the thread that draws; they
/// arrive as a message. Asked while they are being read, nothing more
/// happens.
fn read_apps(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    if state.reading_apps {
        return;
    }
    let sender = state.sender.clone();
    let started = std::thread::Builder::new()
        .name("gevrek-shell-apps".to_string())
        .spawn(move || {
            sender.send(Message::Apps(gevrek_system::apps::installed()));
        });
    match started {
        Ok(_) => state.reading_apps = true,
        Err(error) => log::warn!("the applications are not read: {error}"),
    }
}

use crate::tray_choice::{
    keep_tray_choice, read_tray_choice, tray_list_draw, tray_list_size, TrayAsk, TRAY_MORE,
};

/// The theme's colours given to the programs it names, as the
/// configuration and the wallpaper have them now.
fn give_colours(state: &mut State) {
    let Some(config) = &state.config else {
        return;
    };
    let theme = &config.desktop.appearance.theme;
    let colours = gevrek_model::app_colours::colours_of(theme, state.wallpaper_accent);
    let programs = theme.apply_to.clone();
    state.app_colours.want(colours, &programs);
}

/// What the panel shows of the tray (see `tray_choice::for_panel`).
fn tray_for_panel(state: &mut State) {
    let colour = state
        .bars
        .iter()
        .find(|bar| bar.enabled && bar.shows(PanelModule::Tray))
        .or(state.bars.first())
        .map_or((214, 220, 232), |bar| bar.text);
    state.tray_items = crate::tray_choice::for_panel(&state.tray_all, &state.tray_on_panel, colour);
}

/// The name of one of this instance's surfaces (the end of its window's
/// class): a second gevrek on the machine has surfaces of its own.
fn surface_name(base: &str) -> String {
    let instance = gevrek_model::paths::instance();
    if instance == gevrek_model::paths::MAIN_INSTANCE {
        base.to_string()
    } else {
        format!("{base}.{instance}")
    }
}

/// The colours and fonts of a surface's frame.
fn themed(
    state: &State,
    ui: &egui::Ui,
    fonts: &mut bool,
    area: gevrek_ui::fonts::Area,
) -> theme::Palette {
    let context = ui.ctx();
    if !*fonts {
        theme::install_fonts_for(context, &state.settings, area);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(context, &palette, &state.settings);
    palette
}

/// Whether a surface that is there for the keyboard has lost it (a click
/// on another window): it is then put away, as a menu is. Not before it
/// ever had the keyboard: it is drawn once before it hears that it has.
fn lost_keyboard(context: &egui::Context, had: &mut bool) -> bool {
    let has = context.input(|input| input.focused);
    *had |= has;
    *had && !has
}

/// Say something of gevrek's own as a notification. `stay_ms`: how long
/// it stays (0: until it is pressed; less: the usual time).
fn tell(state: &Rc<RefCell<State>>, title: &str, text: &str, stay_ms: i32, control: &mut Control) {
    note(state, "gevrek", title, text, stay_ms, control);
}

/// The same, of `from`: gevrek, or another machine.
fn note(
    state: &Rc<RefCell<State>>,
    from: &str,
    title: &str,
    text: &str,
    stay_ms: i32,
    control: &mut Control,
) {
    {
        let mut state = state.borrow_mut();
        // Heard, where that is set and the user is not to be left
        // undisturbed. (The setting was read on Linux alone.)
        let rule = state.notes.rule_for(&[from]);
        if notifications::is_heard(
            state.notes_sound,
            false,
            state.notes.quiet,
            notifications::Urgency::Normal,
            &rule,
        ) {
            gevrek_system::sound::play_event(None);
        }
        state.notes.tell(from, title, text, stay_ms, Instant::now());
        keep_notes(&state.notes);
        // (Not another machine's: it may show this one's, and they would go
        // round for ever.)
        let own = (from == "gevrek").then(|| state.triggers.notified(from, title, text));
        if let Some(command) = own.flatten() {
            state.link.send(Request::Dispatch(command));
        }
    }
    show_notes(state, control);
}

/// Where what arrived is written down, to be there after the shell was
/// started anew: with this instance's state.
fn notes_file() -> std::path::PathBuf {
    gevrek_model::paths::state_dir().join("notifications.json")
}

/// Write down what arrived (each time it is another).
fn keep_notes(notes: &notifications::Stack) {
    let file = notes_file();
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let written = notes.remembered(Instant::now(), std::time::SystemTime::now());
    if let Err(error) = std::fs::write(&file, written) {
        log::debug!("what arrived was not written down: {error}");
    }
}

/// How long a window's picture, asked for the peek of its button, is
/// waited for before it is asked for again (the pointer stays on it).
const PEEK_ASKED_AGAIN: Duration = Duration::from_secs(2);

/// How long after a panel asked the window manager for something of the
/// shell's the shell's part of it is still taken for that panel's. (The
/// window manager sends it back at once; later, it was a key's.)
const ASKED_FROM_PANEL: Duration = Duration::from_secs(2);

impl State {
    /// The room of the display a surface asked for `on` there opens in
    /// (`panel::room_on`).
    fn room_on(&self, on: On) -> Option<&panel::Room> {
        panel::room_on(&self.rooms, on)
    }

    /// That display, as a rectangle of the desktop it holds most of
    /// (`Control::open_on`).
    fn display_on(&self, on: On) -> Option<Area> {
        self.room_on(on)
            .map(|room| Area::new(room.work.0, room.work.1, room.work.2, room.work.3))
    }

    /// Tell the window manager that the next window to be tiled opens on
    /// the display asked for `on` (a program is started from there): else
    /// Windows opens it where its program last had one, and the window
    /// manager on the display with the keyboard.
    fn expect_window(&self, on: On) {
        if let Some(command) = self.expecting(on) {
            self.link.send(Request::Dispatch(command));
        }
    }

    /// The command for that (`None` while the display has no name).
    fn expecting(&self, on: On) -> Option<String> {
        let name = self.room_on(on).map(|room| room.name.as_str())?;
        (!name.is_empty())
            .then(|| serde_json::json!({"command": "expect_window", "output": name}).to_string())
    }

    /// A panel (at `at`) sends the window manager `command`: where that
    /// asks for something of the shell's, what the shell opens for it
    /// opens on the panel's display (`asked_on`).
    fn asking_from(&self, at: panel::Rect, command: &str) {
        if is_shell_command(command) {
            self.asked_from.set(Some((at, Instant::now())));
        }
    }

    /// Where what the window manager asks of the shell now opens: on the
    /// display of the panel it was pressed on a moment ago, else on the
    /// one with the keyboard (a key, a command from elsewhere). Asked once
    /// for each thing asked of the shell.
    fn asked_on(&self) -> On {
        match self.asked_from.take() {
            Some((at, when)) if when.elapsed() <= ASKED_FROM_PANEL => On::Panel(at),
            _ => On::Keyboard,
        }
    }
}

/// Whether a command for the window manager asks for something of the
/// shell's (which the window manager sends back to it).
fn is_shell_command(command: &str) -> bool {
    matches!(
        serde_json::from_str::<gevrek_model::command::DispatchCommand>(command),
        Ok(gevrek_model::command::DispatchCommand::Shell { .. })
    )
}

/// Open a surface on the display `display` is on, where that is known;
/// else where the host puts it (the display the pointer is on).
fn open_on(
    control: &mut Control,
    display: Option<Area>,
    place: Place,
    draw: impl FnMut(&mut egui::Ui, &mut Control) -> Flow + 'static,
) -> SurfaceId {
    match display {
        Some(display) => control.open_on(place, display, draw),
        None => control.open(place, draw),
    }
}

/// How far the notifications are from the edges of the room they are in,
/// in logical pixels.
const NOTES_GAP: i32 = 12;

/// Where the notifications' surface belongs for what is on the stack: at
/// the top right of the display with the keyboard, under its panel.
/// `None` while the window manager has not told of its displays.
fn notes_area(state: &State) -> Option<Area> {
    let room = state.room_on(On::Keyboard)?;
    let pixels = |logical: i32| gevrek_shellkit::host::place::pixels(logical, room.scale);
    let (x, y, width, height) = panel::corner_at(
        room,
        (
            pixels(notifications::NOTE_WIDTH as i32),
            pixels(notifications::height(&state.notes) as i32),
        ),
        pixels(NOTES_GAP),
        state.notes_corner,
    );
    Some(Area::new(x, y, width, height))
}

/// Say what the notifications show, when asked to
/// (`RUST_LOG=gevrek_shell=debug`) and it is another than before: the
/// desktop check reads it.
fn say_notes(state: &mut State) {
    if !log::log_enabled!(log::Level::Debug) {
        return;
    }
    let shown: Vec<&str> = state
        .notes
        .shown()
        .iter()
        .map(|note| note.summary.as_str())
        .collect();
    let now = serde_json::json!({"shown": shown, "waiting": state.notes.waiting()}).to_string();
    if state.said_notes != now {
        log::debug!("the notifications show {now}");
        state.said_notes = now;
    }
}

/// A program asks something (`gevrek confirm`): its card, and word that it is
/// there.
fn ask(state: &Rc<RefCell<State>>, fields: &[(String, String)], control: &mut Control) {
    {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let told = state
            .questions
            .asked(&mut state.notes, fields, Instant::now());
        if let Some(told) = told {
            state.link.send(Request::Dispatch(told));
        }
    }
    show_notes(state, control);
}

/// Bring the notifications' surface in line with the stack: open it,
/// give it the size for what is shown, draw it again.
fn show_notes(state: &Rc<RefCell<State>>, control: &mut Control) {
    let (surface, area, height, empty) = {
        let mut state = state.borrow_mut();
        say_notes(&mut state);
        (
            state.notes_surface,
            notes_area(&state),
            notifications::height(&state.notes),
            state.notes.is_empty(),
        )
    };
    match surface {
        Some(id) if control.is_open(id) => {
            if !empty {
                match area {
                    Some(area) => control.put_at(id, area),
                    None => control.resize(id, notifications::NOTE_WIDTH, height),
                }
            }
            control.redraw(id);
        }
        _ if empty => {}
        _ => {
            let place = Place {
                name: surface_name("gevrek-notifications"),
                edge: Edge::TopRight,
                level: Level::Overlay,
                width: notifications::NOTE_WIDTH,
                height,
                reserve: false,
                // A notification never takes the keyboard from a window.
                overhang: 0,
                keyboard: Keyboard::Never,
                margin: NOTES_GAP,
                output: None,
            };
            let shared = Rc::clone(state);
            let mut fonts = false;
            let draw = move |ui: &mut egui::Ui, control: &mut Control| {
                draw_notes(&shared, ui, control, &mut fonts)
            };
            let id = match area {
                Some(area) => control.open_at(place, area, draw),
                // Not told of the displays yet: where the host puts it.
                None => control.open(place, draw),
            };
            state.borrow_mut().notes_surface = Some(id);
        }
    }
}

/// Put what a notification says on the clipboard (its button on a card,
/// or in the list of what arrived).
fn copy_note(state: &State, id: u32) {
    if let (Some(words), Some(clipboard)) = (state.notes.words(id), &state.clipboard) {
        // (Which one, never what it says.)
        log::debug!("what notification {id} says is copied");
        clipboard.put(&words);
    }
}

fn draw_notes(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    control: &mut Control,
    fonts: &mut bool,
) -> Flow {
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    let state = &mut *state;
    let palette = themed(state, ui, fonts, gevrek_ui::fonts::Area::Notifications);
    let now = Instant::now();
    let before = state.notes.shown().len();
    {
        let is_there = gevrek_system::processes::is_running;
        state.questions.tidy(&mut state.notes, is_there);
    }
    // Those whose time is over go by themselves.
    state.notes.expire(now);
    let pressed = notifications::draw_cards(ui, &palette, &state.notes, state.clipboard.is_some());
    let dismissed = match pressed {
        // What one says, onto the clipboard: the card stays.
        Some(notifications::Pressed::Copy(id)) => {
            copy_note(state, id);
            false
        }
        Some(notifications::Pressed::Gone(id, key)) => {
            state.notes.remove(id);
            // A question's answer is told to who asked.
            if let Some(told) = state.questions.pressed(id, key.as_deref()) {
                state.link.send(Request::Dispatch(told));
            }
            true
        }
        None => false,
    };
    say_notes(state);
    if state.notes.is_empty() {
        state.notes_surface = None;
        return Flow::Close;
    }
    if state.notes.shown().len() != before || dismissed {
        if let Some(id) = state.notes_surface {
            match notes_area(state) {
                Some(area) => control.put_at(id, area),
                None => control.resize(
                    id,
                    notifications::NOTE_WIDTH,
                    notifications::height(&state.notes),
                ),
            }
        }
        context.request_repaint();
    }
    // (Who asked a question may go without a word.)
    if !state.questions.is_empty() {
        context.request_repaint_after(crate::questions::LOOK);
    }
    // Drawn again when the next one's time is over.
    if let Some(next) = state.notes.next_expiry() {
        context
            .request_repaint_after(next.saturating_duration_since(now) + Duration::from_millis(30));
    }
    Flow::Continue
}

/// The width of the notification centre, in logical pixels.
const CENTRE_WIDTH: u32 = 400;

/// Open the notification centre (what gevrek told, to look at again), or
/// close it when it is open. It has the keyboard while it is open, for
/// Escape; a click elsewhere puts it away.
fn toggle_centre(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    if let Some(id) = state.borrow_mut().centre.take() {
        if control.is_open(id) {
            log::debug!("the notification centre is closed: asked again");
            control.close(id);
            return;
        }
    }
    log::debug!("the notification centre is opened");
    // The cards are in the corner the centre opens in, and all of them
    // are in its list: they are put away.
    state.borrow_mut().notes.put_away();
    show_notes(state, control);
    let place = Place {
        name: surface_name("gevrek-notification-centre"),
        edge: Edge::Right,
        level: Level::Overlay,
        width: CENTRE_WIDTH,
        height: 0,
        reserve: false,
        // (It does not take the keyboard from the window that has it:
        // it has the keyboard when something in it is pressed.)
        overhang: 0,
        keyboard: Keyboard::OnDemand,
        margin: NOTES_GAP,
        output: None,
    };
    // Down the right side of the display it was asked for on (the panel's
    // whose bell was pressed, else the one with the keyboard), under its
    // panel; where the displays are not known, where the host puts it.
    let area = {
        let state = state.borrow();
        state.room_on(on).map(|room| {
            let pixels = |logical: i32| gevrek_shellkit::host::place::pixels(logical, room.scale);
            let (x, y, width, height) = panel::corner(
                room,
                (pixels(CENTRE_WIDTH as i32), i32::MAX / 2),
                pixels(NOTES_GAP),
            );
            Area::new(x, y, width, height)
        })
    };
    let shared = Rc::clone(state);
    let mut query = String::new();
    let mut fonts = false;
    let mut said = String::new();
    let draw = move |ui: &mut egui::Ui, control: &mut Control| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Notifications);
        let escape =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::coach::mark(
            ui.ctx(),
            (state.ringed == Some("gevrek-notification-centre")).then_some(state.accent),
        );
        let asked = notifications::draw_centre(
            ui,
            &palette,
            &state.notes,
            Instant::now(),
            &mut query,
            &crate::frost::Look::plain(),
            state.clipboard.is_some(),
        );
        if let Some(id) = asked.copy {
            copy_note(state, id);
        }
        if asked.quiet != state.notes.quiet {
            state.notes.quiet = asked.quiet;
            // The bell shows it.
            for one in state.panels.values() {
                control.redraw(one.surface);
            }
        }
        if let Some(id) = asked.forget_one {
            state.notes.forget_one(id);
            keep_notes(&state.notes);
            context.request_repaint();
        }
        if asked.forget {
            state.notes.forget_history();
            keep_notes(&state.notes);
            context.request_repaint();
        }
        // What it lists, and where its button to forget all of it is (in
        // the surface's own points): the desktop check reads it.
        if log::log_enabled!(log::Level::Debug) {
            let titles: Vec<&str> = state
                .notes
                .history()
                .iter()
                .map(|note| note.summary.as_str())
                .collect();
            let clear = asked.clear.map(|rect| [rect.center().x, rect.center().y]);
            let now = serde_json::json!({"titles": titles, "clear": clear}).to_string();
            if said != now {
                log::debug!("the history shows {now}");
                said = now;
            }
        }
        // (A press on a window or the desktop puts it away, whether or
        // not it ever had the keyboard. Losing the keyboard does not, as
        // with the control centre: `toggle_control` says why.)
        let elsewhere = state.centre.is_some_and(|own| control.pressed_outside(own));
        if escape || asked.close || elsewhere {
            state.centre = None;
            return Flow::Close;
        }
        Flow::Continue
    };
    let id = match area {
        Some(area) => control.open_at(place, area, draw),
        None => control.open(place, draw),
    };
    // (Beside the panels, not over them, where there is room.)
    control.keep_clear_of_panels(id);
    state.borrow_mut().centre = Some(id);
}

/// Ask the system for one of the session's ends, or to switch the
/// displays off, and say what came of it. With `GEVREK_POWER_DRY_RUN` set
/// in the shell's environment nothing is carried out (that is decided
/// where the system's calls are, `gevrek_system::session`): what would
/// have been is logged. For the desktop checks, which must never end or
/// darken the session they run in.
fn ask_system(end: End, words: &str) -> Result<(), String> {
    match gevrek_system::session::carry_out(end)? {
        Outcome::DryRun => log::warn!(
            "not carried out ({} is set): {words}",
            gevrek_system::session::DRY_RUN
        ),
        Outcome::CarriedOut => log::info!("the session is asked to: {words}"),
    }
    Ok(())
}

/// Carry out one of the power menu's choices by the system's call for it.
fn carry_out(choice: Choice) -> Result<(), String> {
    ask_system(choice.end(), choice.words())
}

/// Ask for a workspace's new name, in a small box on the display of the
/// panel whose tab was pressed. Enter gives the workspace of that display
/// the name as its title, and leaves the workspaces of that name on the
/// other displays as they are (`panel::renaming`): it is written into the
/// configuration, which the window manager takes in at once and has again
/// when it is started anew. A name that cannot be is said in the box,
/// which stays.
///
/// `place` is the display as the window manager and the configuration
/// name it, `name` what the workspace is known by there, `label` what it
/// is shown by now.
fn ask_workspace_name(
    state: &Rc<RefCell<State>>,
    control: &mut Control,
    on: On,
    place: gevrek_model::settings::DisplayRef,
    name: &str,
    label: &str,
) {
    if let Some((id, ..)) = state.borrow_mut().rename.take() {
        if control.is_open(id) {
            control.close(id);
        }
    }
    let surface = Place {
        name: surface_name("gevrek-rename"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: panel::RENAME_SIZE.0,
        height: panel::RENAME_SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        // (On the display of the panel whose tab was pressed, by the
        // room the window manager gives for it, `open_on`. Not by the
        // display's name: that is the window manager's name for it, and a
        // surface is put on a display by Windows' name; asked for by the
        // other, no box was made at all.)
        output: None,
    };
    let display = state.borrow().display_on(on);
    let key = name.to_string();
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut had_keyboard = false;
    let id = open_on(control, display, surface, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Panel);
        let Some((_, old, mut name, mut problem)) = state.rename.clone() else {
            return Flow::Close;
        };
        let mut close =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let before = name.clone();
        match panel::rename_box(ui, &palette, &old, &mut name, &problem) {
            Some(true) => match panel::renaming(state.config.as_deref(), &place, &key, &name) {
                panel::Renaming::Nothing => close = true,
                panel::Renaming::Refused(why) => problem = why,
                panel::Renaming::Apply(changed) => {
                    log::info!(
                        "workspace {key:?} of {} is shown as {:?} from now on",
                        place.name(),
                        name.trim()
                    );
                    apply_configuration(state, changed);
                    state
                        .link
                        .send(Request::StateAfter(Duration::from_millis(120)));
                    close = true;
                }
            },
            Some(false) => close = true,
            None => {
                if name != before {
                    problem.clear();
                }
            }
        }
        if close || lost_keyboard(&context, &mut had_keyboard) {
            state.rename = None;
            return Flow::Close;
        }
        if let Some(rename) = state.rename.as_mut() {
            rename.2 = name;
            rename.3 = problem;
        }
        Flow::Continue
    });
    state.borrow_mut().rename = Some((id, label.to_string(), label.to_string(), String::new()));
}

/// Give the window manager a configuration the shell changed (a
/// workspace's title, what the taskbar shows). It is the shell's own from
/// this moment, so that a second change made before the window manager
/// has answered builds on the first; the revision it answers with is
/// taken in `Event::Applied`, and a change it refuses is told and the
/// running configuration fetched again.
fn apply_configuration(state: &mut State, changed: Box<gevrek_model::Config>) {
    state.link.send(Request::Apply {
        config: changed.clone(),
        base_revision: state.revision,
        client_id: "gevrek-shell".to_string(),
    });
    launcher::remember_by(&changed.desktop.shell.launcher);
    keys_by(state, &changed.desktop.shell.launcher);
    state.config = Some(changed);
}

/// The running configuration is another: the zones of the desktop are
/// started, told, or put away, as it says (`desktop.zones.enabled`).
fn zones_configured(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    let Some((config, hide_icons)) = shared.config.as_ref().map(|config| {
        (
            config.desktop.zones.clone(),
            config.desktop.platform.windows.hide_desktop_icons,
        )
    }) else {
        return;
    };
    let sender = shared.sender.clone();
    let look = Rc::clone(state);
    let tell = shared.link.teller();
    crate::zones::surfaces::Running::configured(
        &mut shared.zones,
        &config,
        control,
        move || {
            sender.send(Message::Zones);
        },
        move || {
            Rc::new(move |ui: &egui::Ui, fonts: &mut bool| {
                let state = look.borrow();
                (
                    themed(&state, ui, fonts, gevrek_ui::fonts::Area::Zones),
                    state.settings.clone(),
                )
            })
        },
        // (Windows opens an item through its own shell; what the zones
        // ask of the window manager, as bringing a running program's
        // window forward, goes over the line.)
        || crate::zones::Starter {
            dispatch: Box::new(move |command| tell(Request::Dispatch(command))),
            terminal: String::new(),
        },
        // Explorer's own icons are put away while zones show, unless the
        // configuration leaves them alone.
        hide_icons,
    );
}

/// The zones asked to be looked at. What they changed of the
/// configuration (a zone made, renamed, rolled up) is written as the
/// shell writes any change of its own.
fn zones_woken(state: &Rc<RefCell<State>>, control: &mut Control) {
    let changed = {
        let state = state.borrow();
        let Some(zones) = &state.zones else {
            return;
        };
        let changed = zones.woken(control);
        zones.publish(&state.link);
        changed
    };
    let Some(changed) = changed else {
        return;
    };
    let mut state = state.borrow_mut();
    if let Some(mut config) = state.config.clone() {
        config.desktop.zones = changed;
        apply_configuration(&mut state, config);
    }
}

/// Open the power menu, or close it when it is open. It has the keyboard
/// while it is open; a click elsewhere puts it away.
fn toggle_power(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    if let Some((id, ..)) = state.borrow_mut().power.take() {
        if control.is_open(id) {
            log::debug!("the power menu is closed: asked again");
            control.close(id);
            return;
        }
    }
    log::debug!("the power menu is opened");
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    let place = Place {
        name: surface_name("gevrek-power"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: power::SIZE.0,
        height: power::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut had_keyboard = false;
    let mut said = String::new();
    let id = open_on(control, display, place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::ControlCentre);
        let Some((_, armed, problem)) = state.power.clone() else {
            return Flow::Close;
        };
        let mut close =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::coach::mark(
            ui.ctx(),
            (state.ringed == Some("gevrek-power")).then_some(state.accent),
        );
        let chosen = power::draw(ui, &palette, armed, &problem);
        // What it offers, and which choice waits for its second press:
        // the desktop check reads it.
        if log::log_enabled!(log::Level::Debug) {
            let entries: Vec<&str> = Choice::ALL.iter().map(|choice| choice.words()).collect();
            let now = serde_json::json!({
                "entries": entries,
                "armed": armed.map(Choice::words),
            })
            .to_string();
            if said != now {
                log::debug!("the power menu shows {now}");
                said = now;
            }
        }
        if let Some(choice) = chosen {
            match power::step(choice, armed) {
                power::Step::CarryOut(choice) => match carry_out(choice) {
                    Ok(()) => close = true,
                    Err(why) => {
                        if let Some(power) = state.power.as_mut() {
                            power.1 = None;
                            power.2 = why;
                        }
                    }
                },
                power::Step::Arm(choice) => {
                    if let Some(power) = state.power.as_mut() {
                        power.1 = Some(choice);
                        power.2.clear();
                    }
                }
            }
            context.request_repaint();
        }
        if close || lost_keyboard(&context, &mut had_keyboard) {
            state.power = None;
            return Flow::Close;
        }
        Flow::Continue
    });
    state.borrow_mut().power = Some((id, None, String::new()));
}

/// Say something near the bottom of the display for a moment.
/// To what waits for the person, or back (`ShellAction::NextWaiting`), with
/// what beacon's panes do now.
fn next_waiting(
    state: &Rc<RefCell<State>>,
    panes: &[crate::programs::Program],
    control: &mut Control,
) {
    use crate::programs::{self, Step};
    let step = {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let Some(wm) = state.wm.as_ref() else {
            return;
        };
        let programs = programs::all(Some(wm), panes);
        state.waiting_round.next(wm, &programs, Instant::now())
    };
    log::debug!("to what waits: {step:?}");
    let dispatch = |command| state.borrow().link.send(Request::Dispatch(command));
    match step {
        Step::To(place) => programs::go(&place, dispatch),
        Step::Back(window) => dispatch(crate::panel::go_to_window(window)),
        Step::Nothing => show_osd(
            state,
            Osd::words(icons::BELL, "Nothing waits for you"),
            On::Keyboard,
            control,
        ),
    }
}

/// The question that waits the longest, in a box that has the keyboard:
/// asked for by the key that goes to what waits. Whether there is one.
fn answer_question(state: &Rc<RefCell<State>>, control: &mut Control) -> bool {
    use crate::questions::{draw_box, InBox, LOOK};
    let Some((card, words)) = state.borrow().questions.first() else {
        return false;
    };
    if let Some(id) = state.borrow_mut().question_box.take() {
        if control.is_open(id) {
            control.close(id);
        }
    }
    let (width, height) = words.box_size();
    let surface = Place {
        name: surface_name("gevrek-question"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let display = state.borrow().display_on(On::Keyboard);
    let mut had_keyboard = false;
    let shared = Rc::clone(state);
    let (mut fonts, mut yes) = (false, false);
    let id = open_on(control, display, surface, move |ui, control| {
        let context = ui.ctx().clone();
        {
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Notifications);
            // (Answered on its card meanwhile, or nobody waits for it.)
            if !state.questions.waits(card) {
                state.question_box = None;
                return Flow::Close;
            }
            let (done, height) = draw_box(ui, &palette, &words, &mut yes);
            if let Some(id) = state.question_box {
                control.resize(id, width, height);
            }
            match done {
                Some(InBox::Answer(yes)) => {
                    state.notes.remove(card);
                    let told = state.questions.pressed(card, yes.then_some("yes"));
                    if let Some(told) = told {
                        state.link.send(Request::Dispatch(told));
                    }
                    state.question_box = None;
                }
                Some(InBox::Later) => {
                    state.question_box = None;
                    return Flow::Close;
                }
                None if lost_keyboard(&context, &mut had_keyboard) => {
                    state.question_box = None;
                    return Flow::Close;
                }
                None => {
                    context.request_repaint_after(LOOK);
                    return Flow::Continue;
                }
            }
        }
        // (Its card goes with it.)
        show_notes(&shared, control);
        Flow::Close
    });
    state.borrow_mut().question_box = Some(id);
    true
}

/// The key for it was pressed: beacon's panes are known while a panel shows
/// them, else beacon is asked first.
fn ask_next_waiting(state: &Rc<RefCell<State>>, control: &mut Control) {
    if answer_question(state, control) {
        return;
    }
    let known = {
        let state = state.borrow();
        let followed = state
            .extras_watch
            .as_ref()
            .is_some_and(|watch| watch.wanted().programs);
        followed.then(|| state.beacon.clone())
    };
    if let Some(panes) = known {
        return next_waiting(state, &panes, control);
    }
    let sender = state.borrow().sender.clone();
    crate::programs::ask(move |panes| {
        sender.send(Message::Waiting(panes));
    });
}

/// The key for it was pressed: listen, or write down what was heard.
fn dictate(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    if let Some(dictation) = &state.dictation {
        dictation.end();
        return;
    }
    let hearing = state
        .config
        .as_ref()
        .map(|config| osd::hearing(&config.desktop.shell.dictation))
        .unwrap_or_default();
    let sender = state.sender.clone();
    let tell = move |step| {
        sender.send(Message::Dictation(step));
    };
    state.dictation = Some(gevrek_system::dictation::Dictation::start(hearing, tell));
}

fn dictation_step(
    state: &Rc<RefCell<State>>,
    step: gevrek_system::dictation::Step,
    control: &mut Control,
) {
    if step.is_last() {
        state.borrow_mut().dictation = None;
    }
    if let gevrek_system::dictation::Step::Copy(text) = &step {
        if let Some(clipboard) = &state.borrow().clipboard {
            clipboard.put(text);
        }
    }
    match Osd::dictation(&step) {
        Some((osd, stay)) => show_osd_for(state, osd, stay, On::Keyboard, control),
        // (It was typed: what was said of it goes.)
        None => {
            if let Some((id, _, until)) = state.borrow_mut().osd.as_mut() {
                *until = Instant::now();
                control.redraw(*id);
            }
        }
    }
}

fn show_osd(state: &Rc<RefCell<State>>, osd: Osd, on: On, control: &mut Control) {
    show_osd_for(state, osd, osd::STAY, on, control);
}

fn show_osd_for(
    state: &Rc<RefCell<State>>,
    osd: Osd,
    stay: std::time::Duration,
    on: On,
    control: &mut Control,
) {
    let until = Instant::now() + stay;
    // Said when asked to: the desktop check reads it.
    log::debug!(
        "the on-screen display shows {}",
        serde_json::json!({"text": osd.text, "level": osd.level})
    );
    let display = state.borrow().display_on(on);
    let open = {
        let mut state = state.borrow_mut();
        let open = state
            .osd
            .as_ref()
            .map(|(id, ..)| *id)
            .filter(|id| control.is_open(*id));
        // Up on another display than this is for: it goes, and comes
        // again on this one.
        match open {
            Some(id) if display.is_some() && state.osd_room != display => {
                control.close(id);
                state.osd = None;
                None
            }
            open => open,
        }
    };
    match open {
        Some(id) => {
            state.borrow_mut().osd = Some((id, osd, until));
            control.redraw(id);
        }
        None => {
            let place = Place {
                name: surface_name("gevrek-osd"),
                edge: Edge::Bottom,
                level: Level::Overlay,
                width: osd::SIZE.0,
                height: osd::SIZE.1,
                reserve: false,
                overhang: 0,
                keyboard: Keyboard::Never,
                margin: osd::MARGIN,
                output: None,
            };
            let shared = Rc::clone(state);
            let mut fonts = false;
            let id = open_on(control, display, place, move |ui, _| {
                let context = ui.ctx().clone();
                let mut state = shared.borrow_mut();
                let state = &mut *state;
                let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Osd);
                let Some((_, osd, until)) = state.osd.clone() else {
                    return Flow::Close;
                };
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    state.osd = None;
                    return Flow::Close;
                }
                context.request_repaint_after(left + Duration::from_millis(20));
                osd::draw(ui, &palette, &osd);
                Flow::Continue
            });
            let mut state = state.borrow_mut();
            state.osd = Some((id, osd, until));
            state.osd_room = display;
        }
    }
}

/// The shell's own surfaces keep still, and take their high-contrast
/// colours, when the configuration asks for it or Windows' own settings
/// do ("Animation effects" off, a contrast theme). Returns whether the
/// look is another than before.
fn follow_look(state: &mut State) -> bool {
    let (reduce, contrast) = state.asked_look;
    let reduce_motion = reduce || gevrek_system::look::reduce_motion();
    let preset = if contrast || gevrek_system::look::high_contrast() {
        gevrek_ui::theme::Preset::HighContrastDark
    } else {
        state.own_preset
    };
    let changed = state.settings.reduce_motion != reduce_motion || state.settings.preset != preset;
    state.settings.reduce_motion = reduce_motion;
    state.settings.preset = preset;
    changed
}

/// Look at what the panels' later modules show (the machine's load, what
/// is playing, what a panel's own program writes) for as long as a panel
/// shows it, beside the shell; started anew when the panels want
/// something else of it, and not at all while they want nothing.
fn watch_extras(state: &mut State) {
    let Some(wanted) = panel::extras_to_watch(&state.bars, state.extras_watch.as_ref()) else {
        return;
    };
    // (What no panel's program writes any more is not shown any more.)
    state
        .custom
        .retain(|panel, _| wanted.custom.iter().any(|(id, _)| id == panel));
    if !wanted.load {
        state.load = None;
    }
    if !wanted.remote {
        state.remote_windows = 0;
    }
    if !wanted.programs {
        state.beacon = Vec::new();
    }
    if !wanted.gpu {
        state.gpu = None;
    }
    let sender = state.sender.clone();
    let mut said: Option<Option<crate::media::Playing>> = None;
    state.extras_watch = crate::extras::watch(wanted, move |news| {
        if news == crate::extras::News::MediaDue {
            // Asked here, beside the shell, and told when it is another.
            let now = crate::media::playing(said.as_ref().and_then(|before| before.as_ref()));
            if said.as_ref() != Some(&now) {
                said = Some(now.clone());
                sender.send(Message::Playing(now));
            }
        } else {
            sender.send(Message::Extra(news));
        }
    });
}

impl crate::panel_menus::PanelShell for State {
    fn settings(&self) -> &gevrek_ui::Settings {
        &self.settings
    }

    fn window_picture(&self, window: u64) -> Option<(u64, [usize; 2], &[u8])> {
        self.pictures.of(window).map(|(picture, stamp)| {
            (
                *stamp,
                [picture.width as usize, picture.height as usize],
                picture.rgba.as_slice(),
            )
        })
    }

    fn privacy_mark(&self) -> gevrek_model::settings::PrivacyMark {
        self.config
            .as_ref()
            .map(|config| config.desktop.shell.privacy.clone())
            .unwrap_or_default()
    }

    fn do_line(&self, doing: panel::Doing) {
        panel::carry_out_doing(
            doing,
            |command| self.link.send(Request::Dispatch(command)),
            start_pinned,
        );
    }

    fn take_window_pictures(&self, windows: Vec<(u64, String)>) {
        let sender = self.sender.clone();
        let _ = std::thread::Builder::new()
            .name("gevrek-shell-pictures".to_string())
            .spawn(move || {
                for (window, _) in windows {
                    if let Some(picture) = gevrek_system::pictures::of_window(window as isize, 420)
                    {
                        sender.send(Message::Pictured(window, picture));
                    }
                }
            });
    }

    fn accent(&self) -> egui::Color32 {
        self.accent
    }

    fn dispatch(&self, command: String) {
        // (A line of a panel's menu: what of it is the shell's comes back
        // to it, and opens on that panel's display.)
        if let Some(at) = self.menu_from {
            self.asking_from(at, &command);
        }
        self.link.send(Request::Dispatch(command));
    }

    fn bars(&self) -> &[PanelProfile] {
        &self.bars
    }

    fn arranging(&self) -> Option<&str> {
        self.arranging.as_deref()
    }

    fn set_arranging(&mut self, panel: Option<String>) {
        self.arranging = panel;
    }

    fn redraw_panels(&self, control: &mut Control) {
        redraw_panels(self, control);
    }

    fn change_configuration(
        &mut self,
        change: &mut dyn FnMut(&mut gevrek_model::config::Config) -> bool,
    ) {
        if let Some(mut changed) = self.config.clone() {
            if change(&mut changed) {
                apply_configuration(self, changed);
            }
        }
    }

    // (Asked here: the system tells how loud the new device is, `watch`.)
    fn output_chosen(&self, choose: Box<dyn FnOnce() -> bool + Send>) {
        choose();
    }
}

/// The control centre, where it is open, is drawn again: something it
/// shows is another. (It does not draw itself by the clock.)
fn redraw_control_centre(state: &State, control: &mut Control) {
    if let Some((id, ..)) = &state.control_centre {
        control.redraw(*id);
    }
}

/// Something asked of the pinned programs (the `pins` command, a line of
/// a taskbar button's menu): done, what is to be started started, and
/// what cannot be said.
fn pins_asked(shared: &Rc<RefCell<State>>, fields: &[(String, String)], control: &mut Control) {
    let Some(action) = crate::pins::asked_of(fields) else {
        return;
    };
    use gevrek_model::command::PinsAction;
    match &action {
        // The `index`-th button of the taskbar of the display in use.
        PinsAction::Activate { index, another, .. } => {
            let list = action.list().to_string();
            let activation = {
                let state = shared.borrow();
                let numbers = state.numbers.borrow();
                numbers
                    .of(&list)
                    .and_then(|(_, numbered)| panel::activated(numbered, *index, *another))
            };
            match activation {
                Some(panel::Activation::Go(window)) => {
                    shared
                        .borrow()
                        .link
                        .send(Request::Dispatch(panel::go_to_window(window)));
                }
                Some(panel::Activation::Start(program)) => {
                    let start = {
                        let state = shared.borrow();
                        let start = state
                            .pins
                            .borrow_mut()
                            .start_of(&list, &program, &state.apps);
                        start
                    };
                    match start {
                        Some(start) => {
                            start_pinned(start);
                            redraw_panels(&shared.borrow(), control);
                        }
                        None => log::info!("pins: {program:?} starts nothing"),
                    }
                }
                None => log::debug!("pins: the taskbar has no button {index} to go to"),
            }
            return;
        }
        // The keyboard to the taskbar.
        PinsAction::Keyboard { .. } => {
            let list = action.list().to_string();
            let panel = shared.borrow().numbers.borrow().keyboard_panel(&list);
            let Some(panel) = panel else {
                log::info!("pins: no taskbar shows the list {list:?} to give the keyboard to");
                return;
            };
            let mut state = shared.borrow_mut();
            if let Some(before) = state.panel_keys.take() {
                if let Some(one) = state.panels.get(&before) {
                    control.set_keyboard(one.surface, Keyboard::Never);
                }
            }
            if let Some(one) = state.panels.get(&panel) {
                control.set_keyboard(one.surface, Keyboard::Exclusive);
                state.panel_keys = Some(panel);
            }
            redraw_panels(&state, control);
            return;
        }
        _ => {}
    }
    let acted = {
        let state = shared.borrow();
        let acted = state
            .pins
            .borrow_mut()
            .act(&action, state.wm.as_ref(), &state.apps);
        acted
    };
    let mut refused = None;
    let start = crate::pins::after(
        acted,
        |why| refused = Some(why),
        || redraw_panels(&shared.borrow(), control),
    );
    if let Some(why) = refused {
        show_osd(
            shared,
            Osd::words(icons::PUSH_PIN, &why),
            On::Keyboard,
            control,
        );
    }
    if let Some(start) = start {
        start_pinned(start);
    }
}

/// The taskbar that has the keyboard gives it back to where it was.
fn leave_taskbar_keys(shared: &Rc<RefCell<State>>, control: &mut Control) {
    let mut state = shared.borrow_mut();
    if let Some(panel) = state.panel_keys.take() {
        if let Some(one) = state.panels.get(&panel) {
            control.set_keyboard(one.surface, Keyboard::Never);
        }
        redraw_panels(&state, control);
    }
}

/// Start what a pinned program starts, beside the shell (Windows takes
/// its time to find what a shortcut means). An installed program is
/// counted as the launcher counts it.
fn start_pinned(start: crate::pins::Start) {
    use crate::pins::Start;
    if let Start::App(app) = &start {
        let path = launcher::usage_file();
        launcher::Usage::load(&path).bump(&app.id, &path);
    }
    std::thread::spawn(move || {
        let (what, started) = match &start {
            Start::App(app) => (app.name.clone(), gevrek_system::apps::start(app)),
            Start::Command { exec, cwd } => match exec.split_first() {
                Some((program, arguments)) => (
                    program.clone(),
                    gevrek_system::apps::open(program, arguments, cwd.as_deref()),
                ),
                None => return,
            },
            Start::Open(place) => (place.clone(), gevrek_system::apps::open(place, &[], None)),
        };
        match started {
            Ok(Some(process)) => log::info!("pins: started {what} as process {process}"),
            Ok(None) => log::info!("pins: started {what}"),
            Err(error) => log::warn!("pins: {what} could not be started: {error}"),
        }
    });
}

/// Every panel is drawn again (what they all show is another).
fn redraw_panels(state: &State, control: &mut Control) {
    for one in state.panels.values() {
        control.redraw(one.surface);
    }
}

/// The panel's sound was pressed or the wheel turned over it: muted (or
/// heard again), louder or quieter. The panel says what came of it; the
/// on-screen display does not say it a second time.
fn panel_sound(state: &Rc<RefCell<State>>, ask: panel::SoundAsk, control: &mut Control) {
    use gevrek_system::sound;
    let level = match ask {
        panel::SoundAsk::Step(by) => sound::change(Device::Speaker, by),
        panel::SoundAsk::Mute => sound::toggle_mute(Device::Speaker),
    };
    let Some(level) = level else {
        return;
    };
    let mut state = state.borrow_mut();
    // The system tells of the change too: it is not shown for that.
    state.heard = Some(level);
    state.system.volume = Some((level.percent, level.muted));
    redraw_panels(&state, control);
}

/// What is heard is another volume than before, whoever changed it (the
/// keyboard's keys are the system's): shown, unless the configuration
/// leaves that to the system's own display.
fn heard(state: &Rc<RefCell<State>>, level: SoundLevel, control: &mut Control) {
    let show = {
        let mut state = state.borrow_mut();
        // The system may tell the same twice; and the first that is known
        // of it at all is no change.
        let known = state.heard.map(|known| (known.percent, known.muted));
        let changed = known
            .or(state.system.volume)
            .is_some_and(|known| known != (level.percent, level.muted));
        state.heard = Some(level);
        // The panel's sound says it too.
        let volume = Some((level.percent, level.muted));
        if state.system.volume != volume {
            state.system.volume = volume;
            redraw_panels(&state, control);
            redraw_control_centre(&state, control);
        }
        changed && state.show_volume
    };
    if show {
        show_osd(
            state,
            Osd::sound(Device::Speaker, Some(level)),
            On::Keyboard,
            control,
        );
    }
}

/// A shell action that changes the sound: done, and what came of it said.
fn sound_action(state: &Rc<RefCell<State>>, action: &str, on: On, control: &mut Control) {
    use gevrek_system::sound;
    let (device, level) = match action {
        "volume_up" => (Device::Speaker, sound::change(Device::Speaker, 5)),
        "volume_down" => (Device::Speaker, sound::change(Device::Speaker, -5)),
        "volume_mute" => (Device::Speaker, sound::toggle_mute(Device::Speaker)),
        _ => (Device::Microphone, sound::toggle_mute(Device::Microphone)),
    };
    if device == Device::Speaker && level.is_some() {
        // The system tells of the change too: it is not said twice.
        state.borrow_mut().heard = level;
    }
    show_osd(state, Osd::sound(device, level), on, control);
}

/// Open the list of shortcuts, or close it when it is open. It has the
/// keyboard while it is open, for the search and for Escape; a click
/// elsewhere puts it away.
fn toggle_shortcuts(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    if let Some(id) = state.borrow_mut().shortcuts.take() {
        if control.is_open(id) {
            log::debug!("the shortcut list is closed: asked again");
            control.close(id);
            return;
        }
    }
    log::debug!("the shortcut list is opened");
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    let place = Place {
        name: surface_name("gevrek-shortcuts"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: shortcuts::SIZE.0,
        height: shortcuts::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 24,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut had_keyboard = false;
    let mut typed = String::new();
    let mut said = String::new();
    let id = open_on(control, display, place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Dialogs);
        let escape =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        shortcuts::draw(ui, &palette, state.keys.as_deref(), &mut typed);
        // What is typed and how much of the list answers it: the desktop
        // check reads it.
        if log::log_enabled!(log::Level::Debug) {
            let counts = shortcuts::counts(state.keys.as_deref().unwrap_or_default(), &typed);
            let now = serde_json::json!({
                "typed": typed,
                "lines": counts.lines,
                "all": counts.all,
                "with_super": counts.with_super,
                "super_of_all": counts.super_of_all,
            })
            .to_string();
            if said != now {
                log::debug!("the shortcut list shows {now}");
                said = now;
            }
        }
        if escape || lost_keyboard(&context, &mut had_keyboard) {
            state.shortcuts = None;
            return Flow::Close;
        }
        Flow::Continue
    });
    state.borrow_mut().shortcuts = Some(id);
}

/// Something a key (or a command) asks of the shell. What it opens
/// opens `on` the display it was asked for on (`panel::On`).
fn shell_action(
    state: &Rc<RefCell<State>>,
    action: &str,
    fields: &[(String, String)],
    on: On,
    control: &mut Control,
) {
    let field = |wanted: &str| {
        fields
            .iter()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value.as_str())
    };
    match action {
        "launcher" => toggle_launcher(state, on, control),
        // (Programs share the screen here without the shell.)
        "share_other" => log::info!("what is shared is changed in the program that shares it"),
        "welcome" => crate::tutoring::open_welcome(state.borrow().link.teller()),
        "tutorial" => {
            let lesson = fields
                .iter()
                .find(|(name, _)| name == "lesson")
                .map(|(_, lesson)| lesson.clone());
            tutorial_start(state, lesson.as_deref(), control);
        }
        "keys_page" => {
            let state = state.borrow();
            let Some(config) = &state.config else {
                return;
            };
            let opened = gevrek_model::shortcuts::write_page(config)
                .and_then(|file| gevrek_system::apps::open(&file.display().to_string(), &[], None));
            if let Err(error) = opened {
                log::warn!("no page of keys: {error}");
            }
        }
        "tutorial_next" | "tutorial_back" | "tutorial_leave" => {
            let input = match action {
                "tutorial_next" => gevrek_tutorial::Input::Next,
                "tutorial_back" => gevrek_tutorial::Input::Back,
                _ => gevrek_tutorial::Input::Leave,
            };
            let mut state = state.borrow_mut();
            let state = &mut *state;
            let todo = state
                .tutorial
                .as_mut()
                .map(|(_, tutoring, _)| tutoring.pressed(input, Instant::now()))
                .unwrap_or_default();
            crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
        }
        "window_switcher" => toggle_switcher(state, on, control),
        gevrek_model::command::SHELL_WORKSPACE_OVERVIEW => toggle_overview(state, on, control),
        "notification_center" => toggle_centre(state, on, control),
        "power_menu" | "logout" => toggle_power(state, on, control),
        "control_center" => toggle_control(state, on, control),
        gevrek_model::command::SHELL_SHORTCUTS => toggle_shortcuts(state, on, control),
        // Something asked of the pinned programs.
        gevrek_model::command::SHELL_PINS => pins_asked(state, fields, control),
        // Said with a command (`gevrek notify`, `gevrek shell osd`).
        "notify" => note(
            state,
            field("from")
                .filter(|from| !from.is_empty())
                .unwrap_or("gevrek"),
            field("title").unwrap_or_default(),
            field("text").unwrap_or_default(),
            -1,
            control,
        ),
        "launch" => launch(
            state,
            field("text").unwrap_or_default(),
            field("run") == Some("true"),
            on,
            control,
        ),
        "osd" => show_osd(
            state,
            Osd::said(field("text").unwrap_or_default(), field("level")),
            on,
            control,
        ),
        "ask" => ask(state, fields, control),
        "next_waiting" => ask_next_waiting(state, control),
        "dictate" => dictate(state),
        "do_not_disturb" => {
            let quiet = {
                let mut state = state.borrow_mut();
                state.notes.quiet = !state.notes.quiet;
                for one in state.panels.values() {
                    control.redraw(one.surface);
                }
                state.notes.quiet
            };
            let said = if quiet {
                Osd::words(icons::BELL_SLASH, "Do not disturb")
            } else {
                Osd::words(icons::BELL, "Notifications are shown again")
            };
            show_osd(state, said, on, control);
        }
        "volume_up" | "volume_down" | "volume_mute" | "mic_mute" => {
            sound_action(state, action, on, control)
        }
        // The keys for what plays: passed on to whatever plays (the
        // window manager has them bound, so no player heard them).
        "media_play_pause" => crate::media::tell(crate::media::Ask::PlayPause),
        "media_next" => crate::media::tell(crate::media::Ask::Next),
        "media_previous" => crate::media::tell(crate::media::Ask::Previous),
        "media_stop" => crate::media::tell(crate::media::Ask::Stop),
        "brightness_up" | "brightness_down" => {
            let by = if action == "brightness_up" { 5 } else { -5 };
            if let Some(now) = gevrek_system::brightness::change(by) {
                let mut state = state.borrow_mut();
                state.system.brightness = Some(now.percent());
                redraw_panels(&state, control);
            }
        }
        // Pictures of the screen are the system's own on Windows: a part
        // of it by the system's tool for that, all of it and one window
        // by the keys the system has for them (the picture is where the
        // system puts it: the clipboard, or its tool, as it is set up).
        "screenshot_region" => {
            if let Err(error) = std::process::Command::new("explorer.exe")
                .arg("ms-screenclip:")
                .spawn()
            {
                tell(
                    state,
                    "No picture was taken",
                    &error.to_string(),
                    -1,
                    control,
                );
            }
        }
        "screenshot_screen" => gevrek_system::every_key::press(0x2C),
        "screenshot_window" => gevrek_system::every_key::press_chord(&[0x12, 0x2C]),
        // The system's own lock screen.
        "lock" => {
            if let Err(why) = carry_out(Choice::Lock) {
                tell(state, "The session was not locked", &why, -1, control);
            }
        }
        // The system's own command for it; the next key or movement
        // switches them on again.
        "displays_off" => {
            if let Err(why) = ask_system(End::DisplaysOff, "Displays off") {
                tell(
                    state,
                    "The displays were not switched off",
                    &why,
                    -1,
                    control,
                );
            }
        }
        other => log::debug!("gevrek-shell does not do {other} on Windows yet"),
    }
}

/// Open the control centre, or close it when it is open: the sound and
/// where it plays, the brightness, do not disturb, the night light, the
/// keys for what plays, the lock and the power menu. It has the keyboard
/// once something in it is pressed (Escape puts it away then); a press
/// elsewhere puts it away at any time.
///
/// Losing the keyboard does not put it away, unlike the surfaces that are
/// there for the keyboard. It stands beside the windows and can be given
/// the keyboard without being pressed: when the window in front steps
/// aside, even for a moment, Windows activates the next window that may
/// be activated, and that is this one, the topmost. A window that then
/// takes the keyboard back (a TeamViewer session in front, 2026-11-15)
/// closed it within half a second, with nothing pressed. A press elsewhere
/// is heard by itself (`Control::pressed_outside`). The notification
/// centre is the same.
///
/// What Linux has there and Windows not: what is playing by its name (the
/// keys for it are there), the power profiles, bluetooth, and a recording
/// of the screen.
///
/// What the sound has (the devices, the programs that play) is read as
/// it opens, after each thing asked of it, and every few seconds while
/// it is open: a program that begins to play comes into the list.
fn toggle_control(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    if let Some((id, _, _)) = state.borrow_mut().control_centre.take() {
        if control.is_open(id) {
            log::debug!("the control centre is closed: asked again");
            control.close(id);
            return;
        }
    }
    log::debug!("the control centre is opened");
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    let place = Place {
        name: surface_name("gevrek-control-centre"),
        edge: Edge::Right,
        level: Level::Overlay,
        width: crate::control::WIDTH,
        height: 0,
        reserve: false,
        // (It does not take the keyboard from the window that has it:
        // it has the keyboard when something in it is pressed.)
        overhang: 0,
        keyboard: Keyboard::OnDemand,
        margin: 12,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    // What is playing is asked beside the shell, once a second for as
    // long as the control centre is open (its drawing holds `open`; when
    // it is put away, nobody does, and the asking ends).
    let open = std::sync::Arc::new(());
    {
        let (still_open, sender) = (
            std::sync::Arc::downgrade(&open),
            state.borrow().sender.clone(),
        );
        let mut said = state.borrow().playing.clone();
        std::thread::spawn(move || {
            let mut first = true;
            // What the sound has is read here too, every third second,
            // and told when it is other than it was. (It was read by the
            // thread that draws, between two frames, and the control
            // centre drew itself four times a second to come by it.)
            let mut mixer: Option<gevrek_system::sound::Mixer> = None;
            let mut round = 0u32;
            while still_open.upgrade().is_some() {
                let now = crate::media::playing(said.as_ref());
                if first || now != said {
                    said = now.clone();
                    sender.send(Message::Playing(now));
                }
                if round % 3 == 2 {
                    let read = gevrek_system::sound::mixer();
                    if mixer.as_ref() != Some(&read) {
                        mixer = Some(read.clone());
                        sender.send(Message::Mixer(read));
                    }
                }
                round = round.wrapping_add(1);
                first = false;
                std::thread::sleep(Duration::from_millis(1000));
            }
        });
    }
    let id = open_on(control, display, place, move |ui, control| {
        let _open = &open;
        let context = ui.ctx().clone();
        let asked = {
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::ControlCentre);
            let escape = context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let mixer = state
                .control_centre
                .as_ref()
                .map(|(_, _, mixer)| mixer.clone())
                .unwrap_or_default();
            let facts = crate::control::Facts {
                volume: state.system.volume,
                outputs: mixer.outputs,
                inputs: mixer.inputs,
                streams: mixer.streams,
                brightness: state.system.brightness,
                quiet: state.notes.quiet,
                night_light: state.night_light,
                recording: false,
                profiles: None,
                network: state.system.network.clone(),
                playing: state.playing.clone(),
                bluetooth: state.bluetooth.clone(),
                wifi: state.wifi.clone(),
                joining: state.wifi_joining.clone(),
                wifi_looking: state.wifi_looking,
            };
            let Some((_, held, _)) = state.control_centre.as_mut() else {
                return Flow::Close;
            };
            crate::coach::mark(
                ui.ctx(),
                (state.ringed == Some("gevrek-control-centre")).then_some(state.accent),
            );
            let mut asked =
                crate::control::draw(ui, &palette, &facts, held, &crate::frost::Look::plain());
            // (A press on a window or the desktop puts it away, whether
            // or not it ever had the keyboard. Losing the keyboard does
            // not: see above.)
            let elsewhere = state
                .control_centre
                .as_ref()
                .is_some_and(|(own, ..)| control.pressed_outside(*own));
            if escape || elsewhere {
                asked.push(crate::control::Ask::Close);
            }
            asked
        };
        let mut close = false;
        let mut then: Option<&str> = None;
        for ask in asked {
            use crate::control::Ask;
            use gevrek_system::sound;
            match ask {
                Ask::Close => close = true,
                // (The system tells how loud it is afterwards: `heard`.)
                Ask::Volume(step) => {
                    let level = sound::change(Device::Speaker, step);
                    let mut state = shared.borrow_mut();
                    if let Some(level) = level {
                        state.heard = Some(level);
                        state.system.volume = Some((level.percent, level.muted));
                        redraw_panels(&state, control);
                    }
                }
                Ask::Mute => {
                    let level = sound::toggle_mute(Device::Speaker);
                    let mut state = shared.borrow_mut();
                    if let Some(level) = level {
                        state.heard = Some(level);
                        state.system.volume = Some((level.percent, level.muted));
                        redraw_panels(&state, control);
                    }
                }
                Ask::Output(_) | Ask::Input(_) | Ask::Stream(..) | Ask::StreamMute(_) => {
                    let (what, done) = match ask {
                        Ask::Output(device) => ("to play on", sound::choose_output(device)),
                        Ask::Input(device) => ("to record from", sound::choose_input(device)),
                        Ask::Stream(program, percent) => {
                            ("a program plays at", sound::set_stream(program, percent))
                        }
                        Ask::StreamMute(program) => {
                            ("a program is heard by", sound::toggle_stream_mute(program))
                        }
                        _ => ("", true),
                    };
                    if !done {
                        log::warn!("the sound {what} was not changed");
                    }
                    let mixer = sound::mixer();
                    if let Some((_, _, kept)) = shared.borrow_mut().control_centre.as_mut() {
                        *kept = mixer;
                    }
                }
                Ask::Brightness(step) => {
                    if let Some(now) = gevrek_system::brightness::change(step) {
                        let mut state = shared.borrow_mut();
                        state.system.brightness = Some(now.percent());
                        redraw_panels(&state, control);
                    }
                }
                Ask::Quiet(quiet) => {
                    let mut state = shared.borrow_mut();
                    state.notes.quiet = quiet;
                    redraw_panels(&state, control);
                }
                Ask::NightLight => {
                    let mut state = shared.borrow_mut();
                    // (Shown at once; the configuration says the same
                    // when it comes.)
                    state.night_light = !state.night_light;
                    let command = serde_json::json!({"command": "shell", "action": "night_light"});
                    state.link.send(Request::Dispatch(command.to_string()));
                }
                Ask::Media(what) => {
                    crate::media::tell(what);
                    // (Shown at once; the system says the same when it
                    // has followed.)
                    if what == crate::media::Ask::PlayPause {
                        let mut state = shared.borrow_mut();
                        if let Some(playing) = state.playing.as_mut() {
                            playing.playing = !playing.playing;
                        }
                    }
                }
                Ask::Settings(page) => {
                    close = true;
                    crate::control::open_studio(page);
                }
                Ask::Lock => {
                    close = true;
                    then = Some("lock");
                }
                Ask::PowerMenu => {
                    close = true;
                    then = Some("power_menu");
                }
                // Not there on Windows; said, so that the button is no lie.
                Ask::Record => then = Some("record"),
                // The radios and the networks: asked beside the shell,
                // what came of it is told when it is known.
                Ask::Wifi(on) => {
                    let sender = shared.borrow().sender.clone();
                    std::thread::spawn(move || {
                        gevrek_system::wifi::set_enabled(on);
                        if on {
                            // (A radio that has just come on has heard
                            // nothing yet.)
                            look_for_networks(&sender);
                        } else {
                            sender.send(Message::Wifi(gevrek_system::wifi::read()));
                        }
                        sender.send(Message::Network(gevrek_system::status::network()));
                    });
                }
                Ask::WifiJoin {
                    name,
                    known,
                    password,
                } => {
                    let sender = {
                        let mut state = shared.borrow_mut();
                        state.wifi_joining = Some(name.clone());
                        state.sender.clone()
                    };
                    std::thread::spawn(move || {
                        if !gevrek_system::wifi::join(&name, known, password.as_deref()) {
                            log::warn!("the wireless network {name} was not joined");
                        }
                        sender.send(Message::Wifi(gevrek_system::wifi::read()));
                        sender.send(Message::Network(gevrek_system::status::network()));
                    });
                    context.request_repaint();
                }
                Ask::Bluetooth(on) => {
                    let sender = shared.borrow().sender.clone();
                    std::thread::spawn(move || {
                        gevrek_system::bluetooth::set_power(on);
                        // (The radio takes a moment to follow: told as
                        // it stands until it has.)
                        for _ in 0..12 {
                            let now = gevrek_system::bluetooth::read();
                            let there = now.as_ref().is_none_or(|radio| radio.powered == on);
                            sender.send(Message::Bluetooth(now));
                            if there {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    });
                }
                // (Windows lets no program connect a device or let it
                // go: its own page does, and that is opened.)
                Ask::BluetoothDevice(..) => {
                    close = true;
                    if let Err(error) = std::process::Command::new("explorer.exe")
                        .arg("ms-settings:bluetooth")
                        .spawn()
                    {
                        log::warn!("Windows' bluetooth page was not opened: {error}");
                    }
                }
                Ask::Profile(_) => {}
            }
        }
        match then {
            Some("record") => tell(
                &shared,
                "Recording the screen",
                "gevrek does not record the screen on Windows yet.",
                -1,
                control,
            ),
            // (Opened on the display the control centre is on.)
            Some(action) => shell_action(&shared, action, &[], on, control),
            None => {}
        }
        if close {
            shared.borrow_mut().control_centre = None;
            return Flow::Close;
        }
        // (Drawn again when something it shows is another: each of
        // those comes as a message. Nothing is drawn by the clock.)
        Flow::Continue
    });
    // (What the sound has is asked of the system as it opens.)
    let mixer = gevrek_system::sound::mixer();
    // How bluetooth and the wireless side stand is asked beside the
    // shell: it takes its moment, and what was last known is shown
    // until it comes.
    let sender = state.borrow().sender.clone();
    std::thread::spawn(move || {
        sender.send(Message::Bluetooth(gevrek_system::bluetooth::read()));
        let wifi = gevrek_system::wifi::read();
        let none_heard = wifi
            .as_ref()
            .is_some_and(|wifi| wifi.enabled && wifi.networks.is_empty());
        sender.send(Message::Wifi(wifi));
        if none_heard {
            look_for_networks(&sender);
        }
    });
    // (Beside the panels, not over them, where there is room.)
    control.keep_clear_of_panels(id);
    state.borrow_mut().control_centre = Some((id, crate::control::Held::default(), mixer));
}

/// Begin the tutorial (with this lesson, or the one to take next), or
/// nothing when it is taken already: its card comes up at the bottom of
/// the display, over everything, and never has the keyboard.
fn tutorial_start(state: &Rc<RefCell<State>>, lesson: Option<&str>, control: &mut Control) {
    if state.borrow().tutorial.is_some() {
        let mut state = state.borrow_mut();
        let todo = match (&mut state.tutorial, lesson) {
            (Some((_, tutoring, _)), Some(lesson)) => tutoring.take_instead(lesson, Instant::now()),
            _ => Vec::new(),
        };
        let state = &mut *state;
        crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
        return;
    }
    let now = Instant::now();
    let begun = crate::tutoring::Tutoring::begin(
        lesson,
        gevrek_tutorial::progress::file(),
        &state.borrow().facts,
        now,
    );
    let Some((tutoring, todo)) = begun else {
        log::warn!("the tutorial has no lesson to take");
        return;
    };
    log::info!(
        "the tutorial begins with the lesson {}",
        tutoring.lesson().id
    );
    // (On the display with the keyboard, where the lesson is done.)
    let display = state.borrow().display_on(On::Keyboard);
    let place = Place {
        name: surface_name("gevrek-coach"),
        edge: Edge::Bottom,
        level: Level::Overlay,
        width: crate::coach::SIZE.0,
        height: crate::coach::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Never,
        margin: crate::tutoring::CARD_MARGIN as i32,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let id = open_on(control, display, place, move |ui, control| {
        use crate::tutoring::Shown;
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Dialogs);
        let now = Instant::now();
        // The desktop as it stands, with the shell's own surfaces that
        // are up (they come and go without a word from the window
        // manager).
        let mut facts = state.facts.clone();
        if state.launcher.is_some() {
            facts.surfaces.push("gevrek-launcher".to_string());
        }
        if state.control_centre.is_some() {
            facts.surfaces.push("gevrek-control-centre".to_string());
        }
        if state.centre.is_some() {
            facts
                .surfaces
                .push("gevrek-notification-centre".to_string());
        }
        if state.power.is_some() {
            facts.surfaces.push("gevrek-power".to_string());
        }
        let still = state.settings.reduce_motion;
        let accent = state.accent;
        // (The panel of the display the tutorial is on: the first there
        // is, where that display is not known among them.)
        let panel = state
            .places
            .iter()
            .find(|(key, _)| panel::key_display(key) == facts.display)
            .or(state.places.first())
            .map(|(_, at)| *at);
        let Some((_, tutoring, _)) = state.tutorial.as_mut() else {
            put_ring(&mut state.ring, None, accent, control);
            return Flow::Close;
        };
        let mut todo = tutoring.facts(facts.clone(), now);
        todo.extend(tutoring.tick(now));
        // The ring around what the step that waits is about.
        let around = crate::tutoring::ring_around(tutoring.spot(), &facts, panel);
        put_ring(&mut state.ring, around, accent, control);
        // One of the shell's own surfaces draws its ring itself.
        let ringed = crate::tutoring::ringed(tutoring.spot(), false);
        if std::mem::replace(&mut state.ringed, ringed) != ringed {
            let (launcher, control_centre, centre, power) = (
                state.launcher.as_ref().map(|(id, _)| *id),
                state.control_centre.as_ref().map(|(id, ..)| *id),
                state.centre,
                state.power.as_ref().map(|(id, ..)| *id),
            );
            for id in [launcher, control_centre, centre, power]
                .into_iter()
                .flatten()
            {
                control.redraw(id);
            }
        }
        let pressed = match tutoring.shown(now) {
            Shown::Setting(lesson) => crate::coach::draw_setting(ui, &palette, lesson),
            Shown::Step {
                lesson,
                at,
                step,
                state: step_state,
                help,
                paused,
                only_shown,
            } => {
                let keys = match (step.act, state.config.as_deref()) {
                    (gevrek_tutorial::lessons::Act::Command(command), Some(config)) => {
                        gevrek_tutorial::keys_for(config, command)
                    }
                    _ => Vec::new(),
                };
                crate::coach::draw(
                    ui,
                    &palette,
                    &crate::coach::View {
                        lesson,
                        at,
                        step,
                        keys,
                        state: step_state,
                        help,
                        paused,
                        still,
                        only_shown,
                    },
                )
            }
            Shown::Between { done, next, count } => {
                crate::coach::draw_between(ui, &palette, done, next, count)
            }
        };
        for input in pressed {
            todo.extend(tutoring.pressed(input, now));
        }
        crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
        if state.tutorial.is_none() {
            put_ring(&mut state.ring, None, accent, control);
            return Flow::Close;
        }
        // (Looked at again a few times a second: a step is done, help
        // comes, by time and by what the window manager says.)
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        Flow::Continue
    });
    let mut state = state.borrow_mut();
    let state = &mut *state;
    state.tutorial = Some((id, tutoring, Vec::new()));
    crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
}

/// The ring is around `around` (none: there is no ring): its four sides
/// are opened where there were none, put where they belong where it is
/// around something else, and closed where there is nothing to be around.
/// Each side is a thin surface of the accent's colour (one surface as
/// large as the display would be black on Windows unless the graphics
/// device draws with DirectX 12).
fn put_ring(
    ring: &mut Option<([SurfaceId; 4], crate::tutoring::Around)>,
    around: Option<crate::tutoring::Around>,
    accent: egui::Color32,
    control: &mut Control,
) {
    let area = |(x, y, width, height): crate::tutoring::Around| Area::new(x, y, width, height);
    match (ring.as_mut(), around) {
        (None, None) => {}
        (Some((sides, _)), None) => {
            for side in sides.iter() {
                if control.is_open(*side) {
                    control.close(*side);
                }
            }
            *ring = None;
        }
        (Some((sides, at)), Some(around)) => {
            if *at != around {
                *at = around;
                for (side, place) in sides.iter().zip(crate::tutoring::ring_sides(around)) {
                    control.put_at(*side, area(place));
                }
            }
        }
        (None, Some(around)) => {
            let sides = crate::tutoring::ring_sides(around).map(|side| {
                let place = Place {
                    name: surface_name("gevrek-ring"),
                    edge: Edge::Top,
                    level: Level::Overlay,
                    width: side.2.max(1) as u32,
                    height: side.3.max(1) as u32,
                    reserve: false,
                    overhang: 0,
                    keyboard: Keyboard::Never,
                    margin: 0,
                    output: None,
                };
                control.open_at(place, area(side), move |ui, _| {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, accent);
                    Flow::Continue
                })
            });
            *ring = Some((sides, around));
        }
    }
}

/// Ask the system to look for wireless networks and tell how the wireless
/// side stands until some are heard (a radio that has just come on has
/// none at first), for a dozen seconds at most.
fn look_for_networks(sender: &gevrek_shellkit::host::Sender<Message>) {
    sender.send(Message::WifiLooking(true));
    gevrek_system::wifi::rescan();
    for round in 0..8 {
        let now = gevrek_system::wifi::read();
        let done = now
            .as_ref()
            .is_none_or(|wifi| !wifi.enabled || !wifi.networks.is_empty());
        sender.send(Message::Wifi(now));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(1500));
        // (Asked again half way: the first asking may have come before
        // the radio was ready to look.)
        if round == 3 {
            gevrek_system::wifi::rescan();
        }
    }
    sender.send(Message::WifiLooking(false));
}

/// The window switcher on its key: up, or (its key again while it is up:
/// the key is the window manager's, the surface never sees it) on to the
/// next window. While the key's modifier is held it stays, and letting go
/// shows the window the choice is on; asked for without one (a command),
/// it stays until Enter, a click or Escape.
fn toggle_switcher(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    let open = {
        let mut state = state.borrow_mut();
        match state.switcher.as_mut() {
            Some((id, switcher)) if control.is_open(*id) => {
                // (With Shift held: back.)
                switcher.step(if gevrek_system::every_key::shift_held() {
                    -1
                } else {
                    1
                });
                Some(*id)
            }
            _ => None,
        }
    };
    if let Some(id) = open {
        control.redraw(id);
        return;
    }
    log::debug!("the switcher is opened");
    let entries = {
        let state = state.borrow();
        state.used.order(state.switch_to.clone())
    };
    let (width, height) = crate::switcher::size(entries.len());
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    let place = Place {
        name: surface_name("gevrek-switcher"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut had_keyboard = false;
    let mut said = String::new();
    let id = open_on(control, display, place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Switcher);
        let Some((_, switcher)) = state.switcher.as_mut() else {
            return Flow::Close;
        };
        // (No icons here: a window's class is no application's name on
        // Windows. The line shows a letter, and the picture the window.)
        let asked = crate::switcher::draw_held(
            ui,
            &palette,
            switcher,
            &mut |_, _| None,
            Some(gevrek_system::every_key::modifier_held()),
        );
        // Said when asked to: the desktop check reads which window the
        // choice is on before it lets go.
        if log::log_enabled!(log::Level::Debug) {
            let chosen = switcher.current();
            let now = serde_json::json!({
                "windows": switcher.entries.len(),
                "chosen": chosen.map(|entry| entry.id),
                "title": chosen.map(|entry| entry.title.clone()),
                "pictures": switcher.thumbs.iter().filter(|(thumb, _)| thumb.width > 0).count(),
            })
            .to_string();
            if said != now {
                log::debug!("the switcher shows {now}");
                said = now;
            }
        }
        if let Some(window) = asked.go {
            let command = serde_json::json!({
                "command": "focus_window",
                "selector": {"kind": "handle", "value": window},
            });
            state.link.send(Request::Dispatch(command.to_string()));
        }
        // A click elsewhere takes the keyboard: put away, as the launcher.
        if asked.close || lost_keyboard(&context, &mut had_keyboard) {
            state.switcher = None;
            return Flow::Close;
        }
        Flow::Continue
    });
    // The pictures of the windows, taken beside the switcher: it is up at
    // once, and shows them when they are there. In the order of the
    // windows' numbers (windows of one title are told apart by it).
    let mut wanted: Vec<(u64, String, String)> = entries
        .iter()
        .map(|entry| (entry.id, entry.title.clone(), entry.class.clone()))
        .collect();
    wanted.sort_by_key(|(id, _, _)| *id);
    let sender = {
        let mut state = state.borrow_mut();
        state.switcher = Some((id, crate::switcher::Switcher::new(entries)));
        state.sender.clone()
    };
    let _ = std::thread::Builder::new()
        .name("gevrek-shell-thumbs".to_string())
        .spawn(move || {
            let thumbs = wanted
                .into_iter()
                .map(|(id, title, app_id)| {
                    let picture = gevrek_system::pictures::of_window(id as isize, 640);
                    let (width, height, rgba) = picture
                        .map(|picture| (picture.width, picture.height, picture.rgba))
                        .unwrap_or_default();
                    crate::switcher::Thumb {
                        title,
                        app_id,
                        width,
                        height,
                        rgba,
                    }
                })
                .collect();
            sender.send(Message::Thumbs(thumbs));
        });
}

/// Take pictures of windows, away from the thread that draws (a window
/// draws itself into memory for it, which takes as long as the window
/// takes), `after` a moment where the window has only just come into
/// sight. A window whose picture was taken a moment ago is left out.
fn take_pictures(state: &mut State, windows: Vec<u64>, after: Duration) {
    let now = Instant::now();
    let wanted: Vec<u64> = windows
        .into_iter()
        .filter(|window| state.pictures.wants(*window, now))
        .collect();
    if wanted.is_empty() {
        return;
    }
    let sender = state.sender.clone();
    let _ = std::thread::Builder::new()
        .name("gevrek-shell-pictures".to_string())
        .spawn(move || {
            std::thread::sleep(after);
            for window in wanted {
                if let Some(picture) = gevrek_system::pictures::of_window(window as isize, 420) {
                    sender.send(Message::Pictured(window, picture));
                }
            }
        });
}

/// The overview of every workspace (`workspace_overview`): up, or put
/// away when it is up. Every display's workspaces in miniature, each
/// window in its place with the picture that is remembered of it; a
/// press or the keys go to a workspace or a window (`overview.rs`).
fn toggle_overview(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    if let Some((id, _)) = state.borrow_mut().overview.take() {
        if control.is_open(id) {
            log::debug!("the overview is closed: asked again");
            control.close(id);
            return;
        }
    }
    log::debug!("the overview is opened");
    let (size, in_sight) = {
        let state = state.borrow();
        // (As large as what it shows, within the display it opens on.)
        let room = state.room_on(on).map_or((1600.0, 900.0), |room| {
            let scale = room.scale.max(0.5);
            (room.work.2 as f32 / scale, room.work.3 as f32 / scale)
        });
        (
            crate::overview::Overview::size(&state.spaces, room),
            crate::overview::in_sight(&state.spaces),
        )
    };
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    let place = Place {
        name: surface_name("gevrek-overview"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: size.0,
        height: size.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut had_keyboard = false;
    let mut said = String::new();
    let id = open_on(control, display, place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Switcher);
        let Some((_, overview)) = state.overview.as_mut() else {
            return Flow::Close;
        };
        let asked = overview.draw(ui, &palette, &state.spaces, &state.pictures);
        // Said when asked to: what it shows, for the desktop check.
        if log::log_enabled!(log::Level::Debug) {
            let now = serde_json::json!({
                "displays": state.spaces.len(),
                "workspaces": state
                    .spaces
                    .iter()
                    .flat_map(|display| &display.spaces)
                    .map(|space| space.name.clone())
                    .collect::<Vec<_>>(),
                "windows": state
                    .spaces
                    .iter()
                    .flat_map(|display| &display.spaces)
                    .map(|space| space.panes.len())
                    .sum::<usize>(),
                "pictures": state
                    .spaces
                    .iter()
                    .flat_map(|display| &display.spaces)
                    .flat_map(|space| &space.panes)
                    .filter(|pane| state.pictures.of(pane.id).is_some())
                    .count(),
            })
            .to_string();
            if said != now {
                log::debug!("the overview shows {now}");
                said = now;
            }
        }
        if let Some(go) = &asked.go {
            state.link.send(Request::Dispatch(go.command()));
        }
        // A click elsewhere takes the keyboard: put away, as the launcher.
        if asked.close || asked.go.is_some() || lost_keyboard(&context, &mut had_keyboard) {
            state.overview = None;
            return Flow::Close;
        }
        Flow::Continue
    });
    let mut state = state.borrow_mut();
    state.overview = Some((id, Default::default()));
    state.overview_used = true;
    // What is in sight is taken a picture of now: as it is.
    take_pictures(&mut state, in_sight, Duration::ZERO);
    state.link.send(Request::State);
}

/// Do what one of the launcher's tools said.
fn carry_out_act(
    state: &mut State,
    act: Option<gevrek_launch::tools::Act>,
    setting: gevrek_launch::tools::Setting,
) {
    use gevrek_launch::tools::Act;
    let say = |title: &str, text: String| {
        state.sender.send(Message::Tool(launcher::News::Say {
            title: title.to_string(),
            text,
            stays: false,
        }));
    };
    match act {
        Some(Act::Dispatch(commands)) => {
            for command in commands {
                state.link.send(Request::Dispatch(command.to_string()));
            }
        }
        Some(Act::End(end)) => {
            let choice = match end {
                "sleep" => Choice::Suspend,
                "restart" => Choice::Restart,
                _ => Choice::ShutDown,
            };
            if let Err(why) = carry_out(choice) {
                say(choice.words(), why);
            }
        }
        Some(Act::Awake) => {
            if state.awake.take().is_some() {
                say("Keep awake", "The machine may sleep again".to_string());
                return;
            }
            match gevrek_system::awake::keep() {
                Ok(awake) => {
                    say(
                        "Keep awake",
                        "No sleep and no dark display, until you choose it again".to_string(),
                    );
                    state.awake = Some(awake);
                }
                Err(why) => say("Keep awake", why),
            }
        }
        Some(Act::Forget(text)) => {
            if let Some(clipboard) = &state.clipboard {
                clipboard.forget(text.as_deref());
                if text.is_none() {
                    gevrek_system::copied_pictures::forget(None);
                }
            }
        }
        Some(Act::Plain(text)) => {
            if let Some(clipboard) = &state.clipboard {
                clipboard.put_plain(&text);
            }
        }
        Some(Act::Picture(id)) => {
            let picture = gevrek_system::copied_pictures::of(id);
            if let (Some(clipboard), Some(picture)) = (&state.clipboard, picture) {
                clipboard.put_picture(picture.png);
            }
        }
        Some(Act::ForgetPicture(id)) => gevrek_system::copied_pictures::forget(Some(id)),
        Some(Act::ReadScreen) => {
            let sender = state.sender.clone();
            launcher::read_next_picture(setting, move |news| {
                sender.send(Message::Tool(news));
            });
            let region = serde_json::json!({"command": "shell", "action": "screenshot_region"});
            state.link.send(Request::Dispatch(region.to_string()));
        }
        Some(Act::All(acts)) => {
            for act in acts {
                carry_out_act(state, Some(act), setting.clone());
            }
        }
        Some(Act::Confetti) => {
            state.sender.send(Message::Tool(launcher::News::Confetti));
        }
        Some(Act::PutAway) => {
            state.sender.send(Message::Tool(launcher::News::PutAway));
        }
        #[cfg(windows)]
        Some(Act::PickColour) => {
            let sender = state.sender.clone();
            launcher::pick_colour(move |news| {
                sender.send(Message::Tool(news));
            });
        }
        Some(Act::Do(job)) => {
            let sender = state.sender.clone();
            launcher::work(job, setting, move |news| {
                sender.send(Message::Tool(news));
            });
        }
        // (The rest are a line's own: `Entry::does`.)
        _ => {}
    }
}

/// Carry out the line of the launcher that was chosen. `expect` tells the
/// window manager where a window that comes of it is to open.
fn run_line(
    state: &mut State,
    asked: launcher::Asked,
    setting: gevrek_launch::tools::Setting,
    expect: Option<&str>,
) {
    let Some(entry) = asked.run else {
        return;
    };
    let app = entry.app.as_deref();
    let app = app.and_then(|id| state.apps.iter().find(|app| app.id == id).cloned());
    let app = app.as_ref();
    let elevated = asked.elevated;
    // (A program started here opens its window on the display
    // the launcher is on.)
    if let (None, Some(_), Some(expect)) = (&entry.copy, app, expect) {
        state.link.send(Request::Dispatch(expect.to_string()));
    }
    match (&entry.copy, app) {
        // What one of the tools does.
        (None, None) if entry.act.is_some() => carry_out_act(state, entry.act.clone(), setting),
        // With an administrator's rights: Windows asks first.
        // (Started beside the shell: Windows takes its time to
        // find what a shortcut means, and waits for its question
        // to be answered, and the panel and everything else the
        // shell draws stood still for as long.)
        (None, Some(app)) if elevated => {
            let (app, sender) = (app.clone(), state.sender.clone());
            std::thread::spawn(move || {
                match gevrek_system::apps::start_elevated(&app) {
                    Ok(_) => log::info!("started {} as administrator", app.name),
                    // (1223: the person said no to Windows' question.)
                    Err(error) if error.raw_os_error() == Some(1223) => {
                        log::info!(
                            "{} was not started: the question was answered with no",
                            app.name
                        )
                    }
                    Err(error) => {
                        log::warn!(
                            "{} could not be started as administrator: {error}",
                            app.name
                        );
                        sender.send(Message::NotStarted(format!(
                            "{} could not be started as administrator. An application from the Store cannot be.",
                            app.name
                        )));
                    }
                }
            });
        }
        // A text that was copied before: on the clipboard again.
        (Some(text), _) => {
            if let Some(clipboard) = &state.clipboard {
                clipboard.put(text);
            }
        }
        (None, Some(app)) => {
            let app = app.clone();
            std::thread::spawn(move || match gevrek_system::apps::start(&app) {
                Ok(Some(process)) => {
                    log::info!("started {} as process {process}", app.name)
                }
                Ok(None) => log::info!("started {}", app.name),
                Err(error) => log::warn!("{} could not be started: {error}", app.name),
            });
        }
        // A program of another machine: its window comes here.
        (None, None) if entry.remote.is_some() => {
            let sender = state.sender.clone();
            if let Some((machine, program)) = entry.remote.clone() {
                crate::remote_windows::start(machine, program, move |why| {
                    log::warn!("{why}");
                    sender.send(Message::NotStarted(why));
                });
            }
        }
        (None, None) => match &entry.open {
            // A link, in the browser.
            Some(address) => start_pinned(crate::pins::Start::Open(address.clone())),
            None => state
                .link
                .send(Request::Dispatch(entry.command.to_string())),
        },
    }
    if asked.paste {
        let sender = state.sender.clone();
        launcher::paste_soon(move |news| {
            sender.send(Message::Tool(news));
        });
    }
    if let Some(app) = &entry.app {
        let path = launcher::usage_file();
        launcher::Usage::load(&path).bump_for(app, &asked.typed, &path);
    }
}

/// The launcher as it opens: with the programs, the windows, what was
/// copied, and the tools.
fn make_launcher(state: &State) -> Launcher {
    let profile = state
        .config
        .as_ref()
        .map(|config| config.desktop.shell.launcher.clone())
        .unwrap_or_default();
    let gap = state
        .config
        .as_ref()
        .map_or(0, |config| config.desktop.layouts.gaps_in);
    // Applications are started here, none in a terminal: no word for one.
    Launcher::new(state.apps.clone(), "")
        .configured(profile)
        .with_machines(crate::remote_windows::Programs::of_known_machines())
        .with(
            state.open.clone(),
            launcher::Usage::load(&launcher::usage_file()),
        )
        // What was copied lately, after a `:`.
        .with_copied(
            state
                .clipboard
                .as_ref()
                .map(|clipboard| clipboard.copied())
                .unwrap_or_default(),
        )
        .with_tools(state.wm.as_ref(), gap, "")
        .with_ways(state.config.as_ref().unwrap_or(&Default::default()))
        .still(state.settings.reduce_motion)
}

/// The launcher with a text in it; `run`: the line that text finds first
/// is carried out at once, and the launcher is not seen.
fn launch(state: &Rc<RefCell<State>>, typed: &str, run: bool, on: On, control: &mut Control) {
    if run {
        let mut held = state.borrow_mut();
        let mut launcher = make_launcher(&held);
        if let Some(asked) = launcher.first_of(typed) {
            let expect = held.expecting(on);
            let setting = launcher.setting();
            run_line(&mut held, asked, setting, expect.as_deref());
            return;
        }
    }
    // (One that is open is another: it is put away first.)
    let open = state.borrow_mut().launcher.take();
    if let Some((id, _)) = open {
        if control.is_open(id) {
            control.close(id);
        }
    }
    open_launcher(state, typed.to_string(), on, control);
}

/// What the keyboard does besides its keys, as the launcher's settings say.
#[cfg(windows)]
fn keys_by(state: &State, profile: &gevrek_model::settings::LauncherProfile) {
    let sender = state.sender.clone();
    launcher::keys_by(profile, move || {
        sender.send(Message::Tool(launcher::News::Toggle));
    });
}
#[cfg(not(windows))]
fn keys_by(_: &State, _: &gevrek_model::settings::LauncherProfile) {}

/// Open the launcher, or close it when it is open.
fn toggle_launcher(state: &Rc<RefCell<State>>, on: On, control: &mut Control) {
    let open = state.borrow_mut().launcher.take();
    if let Some((id, _)) = open {
        // One the host closed itself (its display went) is not open:
        // asked for, the launcher then opens.
        if control.is_open(id) {
            log::debug!("the launcher is closed: asked again");
            control.close(id);
            return;
        }
    }
    open_launcher(state, String::new(), on, control);
}

fn open_launcher(state: &Rc<RefCell<State>>, typed: String, on: On, control: &mut Control) {
    log::debug!("the launcher is opened");
    // On the display it was asked for on (`panel::On`).
    let display = state.borrow().display_on(on);
    // (What tells the window manager that a program started from it opens
    // its window there: `State::expect_window`.)
    let expect = state.borrow().expecting(on);
    let place = Place {
        name: surface_name("gevrek-launcher"),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: launcher::SIZE.0,
        height: launcher::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    // The icons this surface has as pictures of its own, by name.
    let mut pictures: HashMap<String, egui::TextureHandle> = HashMap::new();
    let mut had_keyboard = false;
    let mut said = String::new();
    let mut dragging = false;
    let id = open_on(control, display, place, move |ui, control| {
        let context = ui.ctx().clone();
        let mut held = shared.borrow_mut();
        let state = &mut *held;
        // What could not be done, where something could not: said as a
        // notification once the launcher is put away.
        if !fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Launcher);
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        // Programs' icons in one colour, where it says.
        let tint = state
            .config
            .as_ref()
            .map(|config| &config.desktop.shell.icon_tint)
            .filter(|tint| tint.enabled && tint.launcher)
            .map(|tint| {
                tint.colour.map_or(palette.text, |(red, green, blue)| {
                    egui::Color32::from_rgb(red, green, blue)
                })
            });
        let Some((_, launcher)) = state.launcher.as_mut() else {
            return Flow::Close;
        };
        launcher.tint = tint;
        let grey = tint.is_some();
        crate::coach::mark(
            ui.ctx(),
            (state.ringed == Some("gevrek-launcher")).then_some(state.accent),
        );
        let icons = &mut state.icons;
        let hint = "Apps, sums, the web    / for all that can be typed    Ctrl+Enter as admin";
        let asked = launcher::draw(ui, &palette, launcher, hint, &mut |context, entry| {
            // (Grey where they are drawn in one colour.)
            let key = if grey {
                format!("{}#grey", entry.icon)
            } else {
                entry.icon.clone()
            };
            if let Some(picture) = pictures.get(&key) {
                return Some(picture.clone());
            }
            // Not there yet: the line shows a letter, and is drawn again
            // when the icon was found.
            crate::patience::waited(context, || icons.answer(&entry.icon, ICON).map(|_| ()));
            let found = icons.get(&entry.icon, ICON)?;
            let pixels = if grey {
                crate::panel::greyed(&found.pixels)
            } else {
                found.pixels.clone()
            };
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [found.width as usize, found.height as usize],
                &pixels,
            );
            let picture = context.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
            pictures.insert(key, picture.clone());
            Some(picture)
        });
        // Said when asked to (`RUST_LOG=gevrek_shell=debug`), each time
        // it is another: what is typed, how many lines answer, and the
        // line Enter would choose. The desktop check reads it before it
        // presses Enter, so that it starts nothing but what it means to.
        if log::log_enabled!(log::Level::Debug) {
            let entries = launcher.entries();
            let chosen = entries.get(launcher.chosen).map(|entry| {
                serde_json::json!({
                    "title": entry.title,
                    "app": entry.app,
                    "command": entry.command,
                })
            });
            let now = serde_json::json!({
                "typed": launcher.typed,
                "lines": entries.len(),
                "chosen": chosen,
            })
            .to_string();
            if said != now {
                log::debug!("the launcher shows {now}");
                said = now;
            }
        }
        // The keyboard went to another window (a click elsewhere): the
        // launcher is put away, as a menu is. Not before it ever had the
        // keyboard: it is drawn once before it hears that it has.
        let has_keyboard = context.input(|input| input.focused);
        had_keyboard |= has_keyboard;
        let mut close = asked.close || (had_keyboard && !has_keyboard && !dragging);
        // A file dragged out of it: it stays until that is over.
        let own = state.launcher.as_ref().map(|(own, _)| *own);
        if let Some(own) = own {
            if let Some(file) = &asked.drag {
                let scale = context.pixels_per_point();
                control.start_drag(own, launcher::drag_of(file, &palette, scale));
                dragging = true;
            }
            if let Some(taken) = launcher::drag_ended(&control.drag_events(own)) {
                dragging = false;
                close |= taken || !has_keyboard;
            }
        }
        let Some((_, launcher)) = state.launcher.as_mut() else {
            return Flow::Close;
        };
        if asked.run.is_some() {
            let setting = launcher.setting();
            run_line(state, asked, setting, expect.as_deref());
            close = true;
        }
        if close {
            state.launcher = None;
            drop(held);
            return Flow::Close;
        }
        Flow::Continue
    });
    {
        let mut state = state.borrow_mut();
        let mut launcher = make_launcher(&state);
        launcher.typed = typed;
        if launcher.is_private() {
            control.exclude_from_capture(id, true);
        }
        state.launcher = Some((id, launcher));
    }
    // What was installed since is there the next time, or in a moment.
    read_apps(state);
}

/// How long a notice of the window manager stays as a notification, in
/// milliseconds; its mark on the panel stays for as long as it holds.
const NOTICE_STAY_MS: i32 = 12_000;

/// What the window manager said since the last time.
fn take_in(state: &Rc<RefCell<State>>, control: &mut Control) {
    // What was asked of the zones (a key, `gevrek zones ...`).
    let asked = state.borrow().link.poll_zones();
    for heard in asked {
        if let gevrek_link::ZonesHeard::Asked(ask) = heard {
            let state = state.borrow();
            crate::zones::surfaces::asked(&state.zones, &state.link, ask);
        }
    }
    let events = state.borrow().link.poll();
    for event in events {
        match &event {
            Event::Runtime { kind, window, .. } => log::trace!("heard {kind} {window:?}"),
            Event::Log { .. } => log::trace!("heard a line of the log"),
            Event::Connected(peer) => log::debug!(
                "connected to the window manager {} at {} ({}, {})",
                peer.version,
                peer.address,
                peer.backend,
                peer.platform
            ),
            _ => {}
        }
        // The tutorial hears which commands were carried out: some of
        // what it teaches leaves nothing else to look at.
        if let Event::Runtime { kind, fields, .. } = &event {
            if kind == "dispatch.succeeded" {
                let name = fields
                    .iter()
                    .find(|(name, _)| name == "payload")
                    .and_then(|(_, payload)| {
                        serde_json::from_str::<serde_json::Value>(payload).ok()
                    })
                    .and_then(|payload| payload["command"].as_str().map(str::to_string));
                if let Some(name) = name {
                    let mut state = state.borrow_mut();
                    let state = &mut *state;
                    let todo = state
                        .tutorial
                        .as_mut()
                        .map(|(_, tutoring, _)| tutoring.carried_out(&name, Instant::now()))
                        .unwrap_or_default();
                    crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
                }
            }
        }
        match event {
            // A key bound to something of the shell's was pressed.
            // The modifiers held are others: the taskbars' numbers shown
            // while the keys that go to their buttons are held.
            Event::Runtime { kind, fields, .. } if kind == "keys.held" => {
                let mut state = state.borrow_mut();
                let before = state.number_keys.contains(&state.held);
                state.held = crate::pins::held_of(&fields);
                if before != state.number_keys.contains(&state.held) {
                    redraw_panels(&state, control);
                }
            }
            Event::Runtime { kind, fields, .. } if kind == "shell.command" => {
                let action = fields
                    .iter()
                    .find(|(name, _)| name == "action")
                    .map(|(_, value)| value.as_str());
                log::debug!(
                    "the window manager asks the shell for {}",
                    action.unwrap_or("nothing")
                );
                if let Some(action) = action {
                    // (On the display of the panel it was pressed on, if
                    // one asked for it; else on the one with the keyboard.)
                    let on = state.borrow().asked_on();
                    shell_action(state, action, &fields, on, control);
                }
            }
            Event::Configuration(config, revision) => {
                log::debug!("the configuration of revision {revision} is taken in");
                {
                    let mut state = state.borrow_mut();
                    state.revision = revision;
                    // (The colour around the focused window as it is
                    // drawn: the theme's, where the theme gives it. The
                    // wallpaper's colour, where the window manager says
                    // the desktop has it, comes first.)
                    let (red, green, blue) = state
                        .wallpaper_accent
                        .map(|colour| {
                            gevrek_model::app_colours::accent_for_wallpaper(
                                &config.desktop.appearance.theme,
                                colour,
                            )
                        })
                        .unwrap_or_else(|| {
                            gevrek_model::theme::accent_of(&config.desktop.appearance, None)
                        });
                    state.accent = egui::Color32::from_rgb(red, green, blue);
                    state.asked_look = (
                        config.desktop.animations.reduce_motion,
                        config.desktop.appearance.high_contrast,
                    );
                    state.settings.animation_speed = config.desktop.animations.speed;
                    state.number_keys = crate::pins::number_keys(&config.desktop.bindings);
                    follow_look(&mut state);
                    let tell = state.link.teller();
                    crate::tutoring::welcome_if_due(&config, &mut state.welcome_asked, tell);
                    crate::tutoring::tell_news_once(state.link.teller());
                    let bars = config.desktop.shell.panels.clone();
                    // Said once for each set of them, where the user
                    // looks when something is not there: the log.
                    let out = panel::left_out(&bars);
                    if out != state.said_left_out {
                        if !out.is_empty() {
                            log::warn!(
                                "the panel's modules {out:?} are not drawn: gevrek-shell does not have what they open on Windows yet"
                            );
                        }
                        state.said_left_out = out;
                    }
                    state.bars = bars;
                    watch_extras(&mut state);
                    let tell = state.link.teller();
                    state
                        .triggers
                        .follow(&config, move |command| tell(Request::Dispatch(command)));
                    state.keys = Some(gevrek_model::shortcuts::shortcuts_of(&config));
                    launcher::remember_by(&config.desktop.shell.launcher);
                    keys_by(&state, &config.desktop.shell.launcher);
                    state.config = Some(config.clone());
                    give_colours(&mut state);
                    state.night_light = config.desktop.night_light.enabled;
                    state.show_volume = config.desktop.shell.osd.volume;
                    // Notifications: where, how many at once, how long.
                    let notes = &config.desktop.shell.notifications;
                    state.notes.configure(notes);
                    state.notes_corner = notes.corner;
                    state.notes_sound = notes.sound;
                    // (The displays' corners as rounded as it says now.)
                    sync_screen_corners(&mut state, control);
                    state.link.send(Request::State);
                    // The look may be another.
                    for one in state.panels.values() {
                        control.redraw(one.surface);
                    }
                    if let Some((surface, _)) = &state.launcher {
                        control.redraw(*surface);
                    }
                    if let Some(surface) = state.shortcuts {
                        control.redraw(surface);
                    }
                }
                sync_panels(state, control);
                sync_minimaps(state, control);
                zones_configured(state, control);
            }
            Event::State(wm) => {
                let arisen = {
                    let mut state = state.borrow_mut();
                    let state = &mut *state;
                    // The zones are on the displays the state names.
                    if let Some(zones) = &state.zones {
                        zones.told(&wm);
                    }
                    state.facts = gevrek_tutorial::Facts::of(&wm);
                    state.wm = Some(wm.clone());
                    crate::tutoring::tidy_after_a_stop(
                        &wm,
                        &mut state.tidy_asked,
                        state.link.teller(),
                    );
                    if let Some((surface, ..)) = &state.tutorial {
                        control.redraw(*surface);
                    }
                    state.places = panel::places(&wm);
                    let covered: HashSet<String> = state
                        .places
                        .iter()
                        .filter(|(key, at)| {
                            let shell = state.config.as_ref().map(|config| &config.desktop.shell);
                            let hide = shell
                                .and_then(|shell| shell.panel_of(panel::key_panel(key)))
                                .map_or_else(Default::default, |panel| panel.hide);
                            panel::in_the_way(&wm, panel::key_display(key), *at, hide)
                        })
                        .map(|(key, _)| key.clone())
                        .collect();
                    if covered != state.covered {
                        state.covered = covered;
                        // (A panel that hides while it is covered looks
                        // whether it still is.)
                        for one in state.panels.values() {
                            control.redraw(one.surface);
                        }
                    }
                    // The accent the desktop has from its wallpaper.
                    let from_wallpaper = panel::accent(&wm);
                    if from_wallpaper != state.wallpaper_accent {
                        state.wallpaper_accent = from_wallpaper;
                        let own = state.config.as_ref().map(|config| {
                            gevrek_model::theme::accent_of(&config.desktop.appearance, None)
                        });
                        let shown = from_wallpaper.map(|colour| match &state.config {
                            Some(config) => gevrek_model::app_colours::accent_for_wallpaper(
                                &config.desktop.appearance.theme,
                                colour,
                            ),
                            None => colour,
                        });
                        if let Some((red, green, blue)) = shown.or(own) {
                            state.accent = egui::Color32::from_rgb(red, green, blue);
                        }
                        give_colours(state);
                        control.redraw_all();
                    }
                    state.rooms = panel::rooms(&wm);
                    let wholes = crate::screen_corners::wholes(&wm);
                    if wholes != state.wholes {
                        state.wholes = wholes;
                        sync_screen_corners(state, control);
                    }
                    state.windows = panel::windows(&wm);
                    state.open = launcher::open_windows(&wm);
                    state.switch_to = crate::switcher::entries(&wm);
                    if let Some(window) = crate::switcher::with_keyboard(&wm) {
                        state.used.note(window);
                    }
                    // For the overview of the workspaces: what is where,
                    // and a picture of a window as it gets and as it
                    // loses the keyboard (it is in sight then; put away,
                    // nobody draws it).
                    state.spaces = crate::overview::displays(&wm);
                    let there: Vec<u64> = state
                        .spaces
                        .iter()
                        .flat_map(|display| &display.spaces)
                        .flat_map(|space| &space.panes)
                        .map(|pane| pane.id)
                        .collect();
                    state.pictures.only(&there);
                    let keyboard = crate::switcher::with_keyboard(&wm);
                    if keyboard != state.had_keyboard {
                        let before = std::mem::replace(&mut state.had_keyboard, keyboard);
                        // (Only for a person who looks at the overview:
                        // each of these has a program draw its whole
                        // window into memory, at every change of the
                        // keyboard's window, for pictures nobody saw.
                        // The first overview has those of what is in
                        // sight then; from there on, as before.)
                        if state.overview_used {
                            take_pictures(state, before.into_iter().collect(), Duration::ZERO);
                            take_pictures(
                                state,
                                keyboard.into_iter().collect(),
                                Duration::from_millis(500),
                            );
                        }
                    }
                    if let Some((surface, _)) = &state.overview {
                        control.redraw(*surface);
                    }
                    // (What closed is not in the person's order of the
                    // taskbar's buttons any more.)
                    let there = state.windows.clone();
                    state.task_order.retain(|window| there.contains(window));
                    state.views = panel::displays(&wm)
                        .into_iter()
                        .enumerate()
                        .map(|(index, (name, monitor))| {
                            (name, panel::view_at(monitor, Some(index)))
                        })
                        .collect();
                    // What every panel shows.
                    let notices = panel::notices(&wm);
                    // A notice that has arisen is told as a notification
                    // too; its mark on the panel stays while it holds.
                    let arisen = panel::arisen(&notices, &mut state.told);
                    let mode = panel::mode(&wm).to_string();
                    let all = *state.notices != notices || state.mode != mode;
                    if *state.notices != notices {
                        state.notices = Rc::new(notices);
                    }
                    if state.mode != mode {
                        // (Said when asked to: a check reads it.)
                        log::debug!("the panel is told the keys' mode {mode:?}");
                    }
                    state.mode = mode;
                    // Drawn again only where something is different.
                    for (key, one) in &mut state.panels {
                        let view = state
                            .views
                            .get(panel::key_display(key))
                            .cloned()
                            .unwrap_or_default();
                        if all || one.view != view {
                            one.view = view;
                            control.redraw(one.surface);
                        }
                    }
                    arisen
                };
                sync_panels(state, control);
                sync_minimaps(state, control);
                for notice in arisen {
                    // Longer than the usual: there is more to read.
                    tell(state, &notice.title, &notice.text, NOTICE_STAY_MS, control);
                }
            }
            Event::Runtime { kind, window, .. }
                if panel::concerns(&kind, window, &state.borrow().windows) =>
            {
                // (Told many times a second where a program makes little
                // windows; the asking comes together.)
                log::trace!("asking for the state after {kind}");
                let state = state.borrow();
                state.link.send(Request::State);
                // What the window manager reports follows an event by a
                // tick: asked at once, the answer can be the old one.
                // (Not of a canvas: that is told from what is reported.)
                if kind != "layout.canvas_changed" {
                    state
                        .link
                        .send(Request::StateAfter(Duration::from_millis(180)));
                }
            }
            // The look follows the configuration.
            Event::Changed { .. } => state.borrow().link.send(Request::Fetch),
            // What the shell itself changed is what runs, from this
            // revision on.
            // And what it made of the state is asked for at once (the
            // window manager publishes it before it answers).
            Event::Applied(revision) => {
                let mut state = state.borrow_mut();
                state.revision = revision;
                state.link.send(Request::State);
            }
            // A change of the shell's that was not taken: said, and what
            // runs is fetched again.
            Event::Conflict(why) | Event::ApplyFailed(why) => {
                log::warn!("a change of the shell's was not kept: {why}");
                state.borrow().link.send(Request::Fetch);
                tell(state, "The change was not kept", &why, -1, control);
            }
            // A command of the shell's that the window manager could not
            // carry out: said, not swallowed.
            Event::Dispatched {
                command,
                error: Some(error),
            } => {
                let tried = state
                    .borrow()
                    .tutorial
                    .as_ref()
                    .is_some_and(|(_, tutoring, _)| tutoring.only_tries(&command));
                if tried {
                    return;
                }
                log::warn!("the window manager did not carry out {command}: {error}");
                tell(state, "That did not work", &error, -1, control);
            }
            // No window manager: nobody keeps the panel's room, and there
            // is nothing to show. The panels are back when it is.
            Event::Disconnected(why) => {
                log::debug!("the line to the window manager is down: {why}");
                {
                    let mut state = state.borrow_mut();
                    state.places.clear();
                    state.rooms.clear();
                    state.views.clear();
                    state.windows.clear();
                    for (_, (_, _, surface)) in state.minimaps.drain() {
                        control.close(surface);
                    }
                }
                sync_panels(state, control);
            }
            _ => {}
        }
    }
}

/// Bring the maps of the spaces in line with the window manager's state and
/// the configuration (`desktop.shell.space_map`).
fn sync_minimaps(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    let mut wanted = HashMap::new();
    let mut surface_of = None;
    if let (Some(config), Some(wm)) = (&shared.config, &shared.wm) {
        let profile = &config.desktop.shell.space_map;
        surface_of = Some(crate::minimap::place_of(profile, None));
        for (name, monitor) in panel::displays(wm) {
            let alone = serde_json::json!({ "monitors": [monitor] });
            let (Some(seen), Some(room)) = (
                crate::minimap::of(monitor, profile),
                panel::rooms(&alone).into_iter().next(),
            ) else {
                continue;
            };
            let pixels = |points: i32| gevrek_shellkit::host::place::pixels(points, room.scale);
            let (width, height) = crate::minimap::size(profile);
            use gevrek_model::settings::{NotificationCorner as Corner, ScreenCorner};
            let (x, y, width, height) = panel::corner_at(
                &room,
                (pixels(width as i32), pixels(height as i32)),
                pixels(crate::minimap::GAP),
                match profile.corner {
                    ScreenCorner::TopLeft => Corner::TopLeft,
                    ScreenCorner::TopRight => Corner::TopRight,
                    ScreenCorner::BottomLeft => Corner::BottomLeft,
                    ScreenCorner::BottomRight => Corner::BottomRight,
                },
            );
            wanted.insert(name, (Area::new(x, y, width, height), seen));
        }
    }
    shared.minimaps.retain(|name, (area, seen, surface)| {
        let stays = match wanted.get(name) {
            Some((at, now)) if at == area && control.is_open(*surface) => {
                if now != seen {
                    *seen = now.clone();
                    control.redraw(*surface);
                }
                true
            }
            _ => false,
        };
        if stays {
            wanted.remove(name);
        } else {
            control.close(*surface);
        }
        stays
    });
    let Some(place) = surface_of else {
        return;
    };
    for (name, (area, seen)) in wanted {
        let mut place = place.clone();
        place.name = surface_name(&place.name);
        let drawn = Rc::clone(state);
        let (own, mut fonts, mut reach) = (name.clone(), false, None);
        let surface = control.open_at(place, area, move |ui, control| {
            let mut state = drawn.borrow_mut();
            let state = &mut *state;
            let palette = themed(state, ui, &mut fonts, gevrek_ui::fonts::Area::Panel);
            let Some((_, seen, surface)) = state.minimaps.get(&own) else {
                return Flow::Close;
            };
            let (card, pressed) = crate::minimap::draw(ui, &palette, seen);
            if reach != Some(card) {
                reach = Some(card);
                control.reach(*surface, vec![card]);
            }
            if let Some(window) = pressed {
                let go = crate::minimap::goes_to(window);
                state.link.send(Request::Dispatch(go));
            }
            Flow::Continue
        });
        log::debug!("the map of the space on {name} is shown");
        shared.minimaps.insert(name, (area, seen, surface));
    }
}

/// Bring the displays' rounded corners in line with the configuration
/// (`desktop.shell.screen_corners`) and the displays: four small
/// surfaces at each display's corners, made anew when it moved or the
/// radius changed, closed when it went or none is asked.
fn sync_screen_corners(state: &mut State, control: &mut Control) {
    let radius = state.config.as_ref().map_or(0, |config| {
        crate::screen_corners::radius_of(&config.desktop.shell)
    });
    let wanted: Vec<(String, panel::Rect, f32)> = if radius == 0 {
        Vec::new()
    } else {
        state.wholes.clone()
    };
    state
        .screen_corners
        .retain(|name, (whole, made, surfaces)| {
            let same = wanted
                .iter()
                .any(|(wanted, at, _)| wanted == name && at == whole && *made == radius);
            if !same {
                for surface in surfaces.iter() {
                    control.close(*surface);
                }
            }
            same
        });
    for (name, whole, scale) in wanted {
        if state.screen_corners.contains_key(&name) {
            continue;
        }
        let side = gevrek_shellkit::host::place::pixels(radius as i32, scale);
        let surfaces = crate::screen_corners::CORNERS
            .iter()
            .map(|corner| {
                let corner = *corner;
                let (x, y, width, height) = crate::screen_corners::square_at(whole, corner, side);
                let mut place = crate::screen_corners::place_of(corner, radius, None);
                place.name = surface_name(&place.name);
                control.open_at(place, Area::new(x, y, width, height), move |ui, _| {
                    crate::screen_corners::draw(ui, corner);
                    Flow::Continue
                })
            })
            .collect();
        log::debug!("the corners of {name} are rounded, {radius} points");
        state.screen_corners.insert(name, (whole, radius, surfaces));
    }
}

/// Bring the panels in line with the window manager's state and the
/// configuration: one on each display the window manager keeps room on
/// while the panel is switched on, at that room.
fn sync_panels(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    let bars = shared.bars.clone();
    // The panel of a key, as the configuration has it, where it is on the
    // key's display.
    let bar_of = |views: &HashMap<String, View>, key: &str| -> Option<PanelProfile> {
        let display = panel::key_display(key);
        let place = views
            .get(display)
            .map(|view| view.place.clone())
            .unwrap_or_else(|| gevrek_model::settings::DisplayRef::named(display));
        panel::bar_on(&bars, panel::key_panel(key), display, &place).cloned()
    };
    let wanted: Vec<(String, panel::Rect)> = if shared.with_panel {
        // (Not one the configuration does not put on that display.)
        shared
            .places
            .iter()
            .filter(|(key, _)| bar_of(&shared.views, key).is_some())
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    // The icons programs give the taskbar are heard of while a panel has
    // a place for them, and no longer.
    // (And what programs show on their windows' buttons, heard by the
    // same host, while a panel has a taskbar.)
    let with_tray = wanted.iter().any(|(key, _)| {
        bar_of(&shared.views, key)
            .is_some_and(|bar| bar.shows(PanelModule::Tray) || bar.shows(PanelModule::Taskbar))
    });
    // (Which programs play: for the taskbar's buttons.)
    let with_taskbar = wanted.iter().any(|(key, _)| {
        bar_of(&shared.views, key).is_some_and(|bar| bar.shows(PanelModule::Taskbar))
    });
    let sounding = shared.sender.clone();
    crate::lively::watch_sounds(with_taskbar, move |sounds| {
        sounding.send(Message::Sounding(sounds));
    });
    if with_tray && shared.tray.is_none() {
        let sender = shared.sender.clone();
        let badges = shared.sender.clone();
        shared.tray = gevrek_system::tray_host::Host::start(
            move |icons| {
                sender.send(Message::Tray(icons));
            },
            move |all| {
                badges.send(Message::Badges(all));
            },
        );
        if shared.tray.is_none() {
            #[cfg(windows)]
            log::warn!(
                "the tray's icons are not shown: Windows gave no window to hear of them with"
            );
            #[cfg(target_os = "macos")]
            log::info!("the tray's icons are not shown: on macOS they are the menu bar's");
        }
    } else if !with_tray && shared.tray.is_some() {
        log::debug!("the tray's icons are no longer heard of: no panel shows them");
        shared.tray = None;
        shared.tray_items.clear();
        shared.tray_all.clear();
    }
    // A panel the host closed itself (its display went) is not open; one
    // whose shadow wants other room is made anew.
    let shadow = shared
        .config
        .as_ref()
        .map(|config| config.desktop.shell.shadow.clone());
    let views = shared.views.clone();
    shared.panels.retain(|key, one| {
        let same = bar_of(&views, key)
            .is_none_or(|bar| panel::overhang(&bar, shadow.as_ref()) == one.overhang);
        if !same {
            control.close(one.surface);
        }
        same && control.is_open(one.surface)
    });
    let open: Vec<(String, panel::Rect)> = shared
        .panels
        .iter()
        .map(|(name, one)| (name.clone(), one.at))
        .collect();
    let plan = panel::plan(&open, &wanted);
    for name in plan.close {
        if let Some(one) = shared.panels.remove(&name) {
            log::debug!("the panel of {name} is closed: the display is to have none, or is gone");
            control.close(one.surface);
        }
        shared.numbers.borrow_mut().forget(&name);
        if shared.panel_keys.as_deref() == Some(name.as_str()) {
            shared.panel_keys = None;
        }
    }
    let area = |(x, y, width, height): panel::Rect| Area::new(x, y, width, height);
    for (name, at) in plan.put {
        if let Some(one) = shared.panels.get_mut(&name) {
            one.at = at;
            control.put_at(one.surface, area(at));
        }
    }
    for (name, at) in plan.open {
        let Some(bar) = bar_of(&shared.views, &name) else {
            continue;
        };
        log::debug!(
            "the panel {:?} is opened on {} at {at:?}",
            bar.id,
            panel::key_display(&name)
        );
        // The rectangle is the window manager's; of the place only the
        // name, the level and the keyboard count (`Control::open_at`).
        let place = Place {
            name: shared.name.clone(),
            edge: match bar.edge {
                PanelEdge::Top => Edge::Top,
                PanelEdge::Bottom => Edge::Bottom,
                PanelEdge::Left => Edge::Left,
                PanelEdge::Right => Edge::Right,
            },
            level: Level::Above,
            width: 0,
            height: at.3.max(1) as u32,
            // The window manager keeps the room.
            reserve: false,
            // Deeper than its room by its shadow (the room is the window
            // manager's, `at`).
            overhang: panel::overhang(&bar, shadow.as_ref()),
            // A click on the panel leaves the keyboard where it is.
            keyboard: Keyboard::Never,
            margin: 0,
            output: None,
        };
        let drawn = Rc::clone(state);
        let display = name.clone();
        let mut fonts = false;
        let mut wheel = crate::panel::Wheel::default();
        // Its hint, from frame to frame.
        let mut hints = crate::panel::Hints::default();
        // Whether it is out of sight (and its window a strip at the
        // display's edge), and what is soft behind it.
        let mut hiding = crate::panel::Hiding::default();
        let mut put_away = false;
        let mut soft: Vec<gevrek_shellkit::look::BlurRegion> = Vec::new();
        // What other programs drag over it (to be pinned).
        let mut drops = crate::pins::Drops::default();
        let surface = control.open_at(place, area(at), move |ui, control| {
            draw_panel(
                &drawn,
                &display,
                ui,
                &mut fonts,
                &mut wheel,
                &mut hints,
                (&mut hiding, &mut put_away, &mut soft),
                &mut drops,
                control,
            )
        });
        control.accept_drops(surface, Some(crate::pins::PANEL_DROPS));
        let view = shared
            .views
            .get(panel::key_display(&name))
            .cloned()
            .unwrap_or_default();
        let overhang = panel::overhang(&bar, shadow.as_ref());
        shared.panels.insert(
            name,
            One {
                surface,
                at,
                overhang,
                view,
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_panel(
    shared: &Rc<RefCell<State>>,
    key: &str,
    ui: &mut egui::Ui,
    fonts: &mut bool,
    wheel: &mut crate::panel::Wheel,
    hints: &mut crate::panel::Hints<SurfaceId>,
    (hiding, put_away, soft): (
        &mut crate::panel::Hiding,
        &mut bool,
        &mut Vec<gevrek_shellkit::look::BlurRegion>,
    ),
    drops: &mut crate::pins::Drops,
    control: &mut Control,
) -> Flow {
    let context = ui.ctx().clone();
    let state = shared.borrow();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
        *fonts = true;
    }
    let display = panel::key_display(key);
    let Some(one) = state.panels.get(key) else {
        return Flow::Continue;
    };
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let (surface, view) = (one.surface, one.view.clone());
    // What is pressed here opens on this panel's display, whichever has
    // the keyboard (`panel::On`).
    let here = On::Panel(one.at);
    // This panel as the configuration has it now. (Taken off this
    // display meanwhile: its surface is closed at the next state.)
    let Some(bar) = panel::bar_on(&state.bars, panel::key_panel(key), display, &view.place) else {
        return Flow::Continue;
    };
    let panel_id = bar.id.clone();
    let pins_list = panel::pins_list(bar, display);
    // The programs pinned to it, its windows' programs, and the order the
    // person put its buttons in. (Pins another wrote meanwhile: every
    // panel is drawn again.)
    let mut view = view;
    let (pinned, order) = {
        let mut board = state.pins.borrow_mut();
        if board.fresh() {
            redraw_panels(&state, control);
        }
        board.mark(&mut view.tasks, &state.apps);
        board.mark(&mut view.all_tasks, &state.apps);
        view.tasks = crate::pins::in_order(
            std::mem::take(&mut view.tasks),
            board.order(),
            &state.task_order,
        );
        view.all_tasks = crate::pins::in_order(
            std::mem::take(&mut view.all_tasks),
            board.order(),
            &state.task_order,
        );
        // (A program started from its pin whose window came is no longer
        // shown starting; while one is, the panel looks again.)
        if board.settle(&view.all_tasks) {
            redraw_panels(&state, control);
        }
        if board.anything_starting() {
            context.request_repaint_after(std::time::Duration::from_secs(1));
        }
        (board.shown(&pins_list, &state.apps), board.order().to_vec())
    };
    let numbers = state.number_keys.contains(&state.held);
    let keys = state.panel_keys.as_deref() == Some(key);
    let mixed = bar.running == gevrek_model::settings::RunningPlace::Mixed;
    let pins_locked = state.pins.borrow().locked(&pins_list);
    // What another program drags over the panel, or let go on it.
    let dropped = drops.take(control.drag_events(surface));
    let drop_over = drops.over;
    // A panel that is out of sight at times: in sight while the pointer
    // is on it or a menu of a panel is open, and for a while after; out
    // of sight, its window is a strip at the display's edge that the
    // pointer comes to, and nothing is drawn on it.
    {
        let menu_open = state
            .menu
            .as_ref()
            .is_some_and(|(id, _, alive)| alive.strong_count() > 0 && control.is_open(*id));
        let held = context.input(|input| input.pointer.has_pointer()) || menu_open;
        // Over everything, full-screen windows too, while a menu of a
        // panel or the control centre is open; back after.
        let raise = menu_open
            || state
                .control_centre
                .as_ref()
                .is_some_and(|(id, ..)| control.is_open(*id));
        if raise != hiding.raised {
            hiding.raised = raise;
            control.set_level(surface, if raise { Level::Overlay } else { Level::Above });
        }
        hiding.speed = Some(state.settings.animation_speed);
        let (in_sight, again) = hiding.step(
            bar.hide,
            state.covered.contains(key),
            held,
            state.settings.reduce_motion,
            std::time::Instant::now(),
        );
        if let Some(again) = again {
            context.request_repaint_after(again);
        }
        let (x, y, width, height) = one.at;
        if !in_sight {
            if !*put_away {
                let strip = (panel::HIDDEN_STRIP * context.pixels_per_point()).round() as i32;
                let (x, y, width, height) =
                    panel::hidden_place((x, y, width, height), bar.edge, strip);
                control.put_at(surface, Area::new(x, y, width, height));
                *put_away = true;
                log::debug!("the panel {panel_id:?} of {display} goes out of sight");
            }
            // (The pointer reaches the strip, not the room beyond it the
            // shadow would have.)
            control.reach(
                surface,
                vec![panel::hidden_reach(context.content_rect(), bar.edge)],
            );
            panel::draw_nothing(ui);
            return Flow::Continue;
        }
        if *put_away {
            control.put_at(surface, Area::new(x, y, width, height));
            *put_away = false;
            log::debug!("the panel {panel_id:?} of {display} is back in sight");
        }
    }
    let asked = panel::draw(
        ui,
        &panel::Shown {
            bar,
            shadow: state
                .config
                .as_ref()
                .map(|config| &config.desktop.shell.shadow),
            icon_tint: state
                .config
                .as_ref()
                .map(|config| &config.desktop.shell.icon_tint)
                .filter(|tint| tint.enabled),
            view: &view,
            accent: state.accent,
            quiet: state.notes.quiet,
            notices: state.notices.len(),
            mode: &state.mode,
            recording: false,
            privacy: state
                .config
                .as_ref()
                .map(|config| &config.desktop.shell.privacy)
                .filter(|mark| mark.enabled),
            sharing: false,
            output: key,
            // (Empty unless the panel has a place for them: Windows has
            // its own tray, on its taskbar.)
            tray: &state.tray_items,
            system: &state.system,
            keyboard: None,
            extras: &panel::Extras {
                remote: state.remote_windows,
                programs: crate::programs::all(state.wm.as_ref(), &state.beacon),
                ..panel::extras_of(
                    state.load,
                    state.gpu,
                    state
                        .playing
                        .as_ref()
                        .map(|playing| (playing.line(), playing.playing)),
                    &state.custom,
                    &panel_id,
                )
            },
            slide: hiding.slide(std::time::Instant::now()),
            editing: state.arranging.as_deref() == Some(panel_id.as_str()),
            pins: &pinned,
            order: &order,
            pins_locked,
            drop_over,
            numbers,
            keys,
            lively: &state.lively,
        },
        Some(wheel),
    );
    state
        .numbers
        .borrow_mut()
        .drew(key, &pins_list, view.focused, asked.numbered.clone());
    // What is playing was pressed; the panel's own words were; the middle
    // button on a window's button closes the window.
    panel::carry_out(&asked, bar, |command| {
        state.link.send(Request::Dispatch(command));
    });
    // The pointer reaches what is drawn: the room beyond it that its
    // shadow is drawn on lets it through to the windows.
    if !asked.reach.is_empty() {
        control.reach(surface, asked.reach.clone());
    }
    // What is behind the panel is shown soft, where it is to be and the
    // system can do it (told when it is other parts than before).
    {
        let wanted = panel::soft_parts(bar, &asked.reach, control.blur_available());
        if wanted != *soft {
            control.set_blur_regions(surface, &wanted);
            *soft = wanted;
        }
    }
    // The word about what the pointer rests on, on a surface of its own
    // that the pointer goes through: under the panel, over it when the
    // panel is at the bottom, beside it when it goes down a side.
    {
        use crate::panel::HintStep;
        let wanted = asked.hint.as_ref().map(|(_, words)| words.as_str());
        match hints.step(wanted, std::time::Instant::now()) {
            HintStep::Nothing => {}
            HintStep::Close(hint) => control.close(hint),
            HintStep::Wait(long) => context.request_repaint_after(long),
            HintStep::Open(before) => {
                if let Some(hint) = before {
                    control.close(hint);
                }
                // The hint of a window's button has the window's picture
                // over its title (a peek): taken now, beside the shell. It
                // opens only once there is a picture: until then nothing
                // is shown (no empty peek), and when none can be taken,
                // the window's words alone.
                let peek = asked.hint.as_ref().and_then(|(anchor, _)| {
                    asked
                        .over_task
                        .filter(|(button, _)| button == anchor)
                        .map(|(_, window)| window)
                });
                let mut waits = false;
                if let Some(window) = peek {
                    let now = std::time::Instant::now();
                    let known = state.peek.get().filter(|(waited, ..)| *waited == window);
                    // (Asked once for each time the pointer comes to it,
                    // not on every frame it waits in.)
                    if known.is_none_or(|(_, asked, _)| {
                        now.saturating_duration_since(asked) > PEEK_ASKED_AGAIN
                    }) {
                        state.peek.set(Some((window, now, false)));
                        let sender = state.sender.clone();
                        let _ = std::thread::Builder::new()
                            .name("gevrek-shell-pictures".to_string())
                            .spawn(move || {
                                match gevrek_system::pictures::of_window(window as isize, 420) {
                                    Some(picture) => {
                                        sender.send(Message::Pictured(window, picture))
                                    }
                                    None => sender.send(Message::NoPicture(window)),
                                }
                            });
                    }
                    let failed = state
                        .peek
                        .get()
                        .is_some_and(|(waited, _, failed)| waited == window && failed);
                    if state.pictures.of(window).is_none() && !failed {
                        if let Some((_, words)) = &asked.hint {
                            hints.not_yet(words, now);
                        }
                        waits = true;
                    }
                }
                if let (Some((anchor, words)), false) = (asked.hint.clone(), waits) {
                    // (Only with a picture to show.)
                    let of_window = peek.filter(|window| state.pictures.of(*window).is_some());
                    let size = match of_window {
                        Some(_) => panel::task_hint_size(ui, &words),
                        None => panel::hint_size(ui, &words),
                    };
                    let pictured = Rc::clone(shared);
                    let mut shown_picture: Option<(u64, egui::TextureHandle)> = None;
                    let look = bar.clone();
                    let said = words.clone();
                    let mut fonts = false;
                    let settings = state.settings.clone();
                    let beside = bar.edge.is_upright();
                    // The hint lies outside the panel, however small what
                    // it is about is: its rectangle is as deep as the panel
                    // (the surface is the panel here).
                    let whole = context.content_rect();
                    let anchor = if beside {
                        egui::Rect::from_x_y_ranges(whole.x_range(), anchor.y_range())
                    } else {
                        egui::Rect::from_x_y_ranges(anchor.x_range(), whole.y_range())
                    };
                    log::debug!("the panel of {display} shows the hint {words:?}");
                    let hint = control.hint(surface, anchor, size, beside, move |ui, _| {
                        if !fonts {
                            theme::install_fonts_for(
                                ui.ctx(),
                                &settings,
                                gevrek_ui::fonts::Area::Panel,
                            );
                            fonts = true;
                        }
                        let Some(window) = of_window else {
                            panel::draw_hint(ui, &look, &said);
                            return Flow::Continue;
                        };
                        // (The picture as it is remembered now: made into
                        // one to draw when it is another than before.)
                        if let Ok(state) = pictured.try_borrow() {
                            if let Some((picture, stamp)) = state.pictures.of(window) {
                                if shown_picture.as_ref().map(|(known, _)| *known) != Some(*stamp) {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [picture.width as usize, picture.height as usize],
                                        &picture.rgba,
                                    );
                                    shown_picture = Some((
                                        *stamp,
                                        ui.ctx().load_texture(
                                            format!("task-{window}"),
                                            image,
                                            egui::TextureOptions::LINEAR,
                                        ),
                                    ));
                                }
                            }
                        }
                        panel::draw_task_hint(
                            ui,
                            &look,
                            &said,
                            shown_picture.as_ref().map(|(_, picture)| picture),
                        );
                        Flow::Continue
                    });
                    if of_window.is_some() {
                        state.task_hint.set(Some(hint));
                    }
                    hints.shown = Some((hint, words));
                }
            }
        }
    }
    // An icon of the tray was pressed: its program is told, as the
    // taskbar tells it (the menu is the program's own).
    // (The tray's own button opens the list of all icons, below.)
    let tray_list = asked
        .tray
        .as_ref()
        .filter(|(key, _, _)| key == TRAY_MORE)
        .map(|(_, _, anchor)| *anchor);
    if let (Some((key, menu, _)), Some(host), None) = (&asked.tray, &state.tray, tray_list) {
        use gevrek_system::tray_host::Press;
        host.press(key, if *menu { Press::Menu } else { Press::Main });
    }
    if let Some(id) = asked.go {
        state.link.send(Request::Dispatch(
            serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": id}})
                .to_string(),
        ));
    }
    // What presses and the wheel were set to do (`presses`).
    // (What of it is the shell's comes back to it, and opens here.)
    for command in &asked.run {
        if let On::Panel(at) = here {
            state.asking_from(at, command);
        }
        state.link.send(Request::Dispatch(command.clone()));
    }
    // By the display and the workspace's name, not by its place among
    // the tabs: a place that is stale by the time the window manager
    // hears of it would name another workspace, or make one.
    if let Some(command) = asked.show.and_then(|index| panel::show_tab(&view, index)) {
        state.link.send(Request::Dispatch(command));
    }
    // (Open as the host has it, too: a menu the host put away for a press
    // elsewhere or for Escape is closed before its drawing is let go of,
    // and the next press on its button is to open it, not to close it.)
    let open = state
        .menu
        .as_ref()
        .filter(|(id, _, alive)| alive.strong_count() > 0 && control.is_open(*id))
        .map(|(id, which, _)| (*id, *which));
    let notices = Rc::clone(&state.notices);
    let with_pictures = bar.task_press == gevrek_model::settings::TaskPress::Pictures;
    drop(state);
    // The taskbar's own button: whose windows it has. Kept in the
    // configuration, so it is the same after gevrek is started again.
    if let Some(all) = asked.all_tasks {
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if let Some(bar) = state.bars.iter_mut().find(|bar| bar.is(&panel_id)) {
            // (At once here; the configuration that comes back says the same.)
            bar.tasks_of_all_workspaces = all;
        }
        if let Some(mut changed) = state.config.clone() {
            if let Some(bar) = changed.desktop.shell.panel_of_mut(&panel_id) {
                bar.tasks_of_all_workspaces = all;
            }
            apply_configuration(state, changed);
        }
        redraw_panels(state, control);
    }
    // A module was taken and put down elsewhere on the panel, or onto
    // another (it joins that one's group): kept in the configuration.
    let placed = asked
        .module_moved
        .map(|moved| (moved, false))
        .or(asked.module_grouped.map(|grouped| (grouped, true)));
    if let Some(((from, to), onto)) = placed {
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if let Some(mut changed) = state.config.clone() {
            let moved = changed
                .desktop
                .shell
                .panel_of_mut(&panel_id)
                .is_some_and(|own| {
                    if onto {
                        own.group_onto(from, to)
                    } else {
                        own.move_module(from, to)
                    }
                });
            if moved {
                // (At once here; the configuration that comes back says
                // the same.)
                state.bars = changed.desktop.shell.panels.clone();
                apply_configuration(state, changed);
                redraw_panels(state, control);
            }
        }
    }
    // A button of the taskbar was put down on another's place: the order
    // is the person's from here on, on every panel (the pins' in their
    // file, the programs' kept too).
    if let Some((moved, onto)) = &asked.slot_moved {
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let moved = state.pins.get_mut().moved(
            &pins_list,
            mixed,
            &asked.slots,
            moved,
            onto,
            &mut state.task_order,
        );
        if moved {
            redraw_panels(state, control);
        }
    }
    // What another program dragged over the panel: whether it can be
    // dropped here, or, let go, pinned where the place opened.
    if drop_over.is_some() {
        control.answer_drag(surface, drops.answer(asked.pin_drop.is_some()));
    }
    if let Some((_, said)) = dropped {
        drops.over = None;
        let state = shared.borrow();
        if let Some(place) = &asked.pin_drop {
            let pinned = state.pins.borrow_mut().dropped(
                &pins_list,
                place.before.as_deref(),
                &said,
                &state.apps,
            );
            log::info!("pins: {said:?} dropped on the panel of {display}: pinned {pinned}");
        }
        redraw_panels(&state, control);
    }
    // A window's button was put down among the pins: its program is
    // pinned there. A pin let go off the panel is taken off.
    let mut changed = Vec::new();
    if let Some((window, place)) = &asked.window_pinned {
        let at = shared
            .borrow()
            .pins
            .borrow()
            .place_before(&pins_list, place.before.as_deref());
        changed.push(gevrek_model::command::PinsAction::PinWindow {
            window: *window,
            list: Some(pins_list.clone()),
            at,
        });
    }
    if let Some(pin) = &asked.unpin {
        changed.push(gevrek_model::command::PinsAction::Unpin {
            pin: pin.clone(),
            list: Some(pins_list.clone()),
        });
    }
    for action in changed {
        let acted = {
            let state = shared.borrow();
            let acted = state
                .pins
                .borrow_mut()
                .act(&action, state.wm.as_ref(), &state.apps);
            acted
        };
        let mut refused = None;
        crate::pins::after(
            acted,
            |why| refused = Some(why),
            || redraw_panels(&shared.borrow(), control),
        );
        if let Some(why) = refused {
            show_osd(shared, Osd::words(icons::PUSH_PIN, &why), here, control);
        }
    }
    // The taskbar gives the keyboard back.
    if asked.leave_keys && keys {
        leave_taskbar_keys(shared, control);
    }
    // A pinned program was pressed: started.
    if let Some(key) = &asked.open_pin {
        let start = {
            let state = shared.borrow();
            let start = state
                .pins
                .borrow_mut()
                .start_of(&pins_list, key, &state.apps);
            start
        };
        match start {
            Some(start) => {
                // (Its window opens on this panel's display.)
                shared.borrow().expect_window(here);
                start_pinned(start)
            }
            None => log::info!("pins: {key:?} starts nothing"),
        }
    }
    // A right-click on a workspace's tab: its new name is asked for.
    if let Some(tab) = asked.rename.and_then(|index| view.tabs.get(index)) {
        ask_workspace_name(
            shared,
            control,
            here,
            view.place.clone(),
            &tab.name,
            &tab.label,
        );
    }
    if asked.sound.is_some() || asked.show.is_some() {
        log::debug!(
            "the panel of {display} is asked: sound {:?}, workspace {:?} (the pointer over the sound: {})",
            asked.sound,
            asked.show,
            asked.over_sound
        );
    }
    if let Some(ask) = asked.sound {
        panel_sound(shared, ask, control);
    }
    // The wheel over the brightness.
    if let Some(by) = asked.brightness {
        if let Some(now) = gevrek_system::brightness::change(by) {
            let mut state = shared.borrow_mut();
            state.system.brightness = Some(now.percent());
            redraw_panels(&state, control);
        }
    }
    match asked.pressed {
        Some(PanelModule::Launcher) => toggle_launcher(shared, here, control),
        Some(PanelModule::Notifications) => toggle_centre(shared, here, control),
        Some(PanelModule::Power) => toggle_power(shared, here, control),
        Some(PanelModule::ControlCentre) => toggle_control(shared, here, control),
        _ => {}
    }
    let wanted = asked
        .layout_menu
        .map(|anchor| (Menu::Layouts, anchor))
        .or(asked.notices.map(|anchor| (Menu::Notices, anchor)))
        .or(asked.sound_menu.map(|anchor| (Menu::Sound, anchor)))
        .or(tray_list.map(|anchor| (Menu::Tray, anchor)))
        .or(asked.task_menu.as_ref().map(|(anchor, windows)| {
            (
                Menu::Windows(windows.first().copied().unwrap_or(0)),
                *anchor,
            )
        }))
        .or(asked
            .task_actions
            .as_ref()
            .map(|(anchor, target)| (Menu::TaskActions(target.menu_key()), *anchor)))
        .or(asked.panel_menu.map(|anchor| (Menu::Panel, anchor)))
        .or(asked.calendar.map(|anchor| (Menu::Calendar, anchor)))
        .or(asked.privacy_menu.map(|anchor| (Menu::Privacy, anchor)))
        .or(asked
            .remote_menu
            .map(|anchor| (Menu::RemoteWindows, anchor)))
        .or(asked.programs_menu.map(|anchor| (Menu::Programs, anchor)))
        .or(asked.launcher_menu.map(|anchor| (Menu::Launcher, anchor)));
    // Another workspace is asked for: the menu was for this one.
    if let (Some((id, _)), true, None) = (open, asked.show.is_some(), wanted) {
        control.close(id);
        shared.borrow_mut().menu = None;
    }
    let Some((which, anchor)) = wanted else {
        return Flow::Continue;
    };
    if let Some((id, was)) = open {
        control.close(id);
        shared.borrow_mut().menu = None;
        // A second press on the button puts its menu away.
        if was == which {
            return Flow::Continue;
        }
    }
    let alive = Rc::new(());
    let held = Rc::clone(&alive);
    let state = Rc::clone(shared);
    let mut fonts = false;
    let themed = move |ui: &mut egui::Ui, fonts: &mut bool| {
        let context = ui.ctx().clone();
        let shared = state.borrow();
        if !*fonts {
            theme::install_fonts_for(&context, &shared.settings, gevrek_ui::fonts::Area::Panel);
            *fonts = true;
        }
        let palette = shared.settings.resolve(egui::Theme::Dark, shared.accent);
        theme::apply(&context, &palette, &shared.settings);
        palette
    };
    let menu = match which {
        // The menus that are the same on every system (`panel_menus`).
        Menu::Layouts
        | Menu::Notices
        | Menu::Sound
        | Menu::Windows(_)
        | Menu::TaskActions(_)
        | Menu::Calendar
        | Menu::Privacy
        | Menu::RemoteWindows
        | Menu::Programs
        | Menu::Launcher
        | Menu::Panel => {
            let kind = match which {
                // (The system's list as it is now: read as the menu opens.)
                Menu::Launcher => crate::panel_menus::Menu::TaskActions(panel::quick_link_lines(
                    &gevrek_system::start_menu::quick_links(),
                )),
                Menu::Layouts => crate::panel_menus::Menu::Layouts {
                    current: if view.floating {
                        String::new()
                    } else {
                        view.layout.clone()
                    },
                    // Where the display shows another workspace than the
                    // one with the keyboard, the choice is for the one
                    // shown here: that one gets the keyboard first.
                    first: (!view.focused)
                        .then(|| view.tabs.iter().position(|tab| tab.shown))
                        .flatten()
                        .and_then(|index| panel::show_tab(&view, index)),
                },
                Menu::Notices => crate::panel_menus::Menu::Notices(notices),
                Menu::Sound => crate::panel_menus::Menu::Sound,
                Menu::Windows(_) => {
                    // The windows as they are now; a press on one goes to it.
                    let listed = asked
                        .task_menu
                        .as_ref()
                        .map(|(_, windows)| windows.as_slice());
                    let tasks = panel::tasks_of_ids(&view, listed.unwrap_or_default());
                    if tasks.is_empty() {
                        return Flow::Continue;
                    }
                    crate::panel_menus::Menu::Windows(tasks, with_pictures)
                }
                Menu::TaskActions(_) => {
                    // What it stands for as it is now, and what each line
                    // sends.
                    let lines = asked.task_actions.as_ref().and_then(|(_, target)| {
                        let playing_now = shared.borrow().playing.clone();
                        let playing = crate::media::playing(playing_now.as_ref()).map(|playing| {
                            (playing.player.clone(), playing.line(), playing.playing)
                        });
                        let mut jump = panel::jump_of(
                            &view,
                            target,
                            asked.task_extra.as_ref(),
                            &shared.borrow().apps,
                            playing,
                        );
                        jump.own_list = shared.borrow().pins.borrow().pins().is_own(&pins_list);
                        panel::task_lines(&view, target, &pinned, &pins_list, pins_locked, &jump)
                    });
                    let Some(lines) = lines else {
                        return Flow::Continue;
                    };
                    crate::panel_menus::Menu::TaskActions(lines)
                }
                Menu::Calendar => crate::panel_menus::Menu::Calendar,
                Menu::RemoteWindows => crate::panel_menus::Menu::RemoteWindows,
                Menu::Programs => {
                    let state = shared.borrow();
                    crate::panel_menus::Menu::Programs(crate::programs::all(
                        state.wm.as_ref(),
                        &state.beacon,
                    ))
                }
                Menu::Privacy => crate::panel_menus::Menu::Privacy(panel::in_use_shown(
                    &shared.borrow().system.privacy,
                    false,
                )),
                // (This panel as it is now.)
                Menu::Panel | Menu::Tray => {
                    let own = shared
                        .borrow()
                        .bars
                        .iter()
                        .find(|bar| bar.is(&panel_id))
                        .cloned();
                    let Some(own) = own else {
                        return Flow::Continue;
                    };
                    crate::panel_menus::Menu::Panel(Box::new(own))
                }
            };
            match crate::panel_menus::open(shared, surface, anchor, kind, held, control) {
                Some(menu) => menu,
                None => return Flow::Continue,
            }
        }
        Menu::Tray => {
            let count = shared.borrow().tray_all.len();
            let line = Rc::clone(shared);
            // The pictures this list has made of the icons, by their keys.
            let mut pictures: HashMap<String, (u64, egui::TextureHandle)> = HashMap::new();
            control.popup(
                surface,
                anchor,
                tray_list_size(count),
                move |ui, control| {
                    let _held = &held;
                    let palette = themed(ui, &mut fonts);
                    let mut state = line.borrow_mut();
                    let state = &mut *state;
                    match tray_list_draw(
                        ui,
                        &palette,
                        &state.tray_all,
                        &state.tray_on_panel,
                        &mut pictures,
                    ) {
                        TrayAsk::Nothing => Flow::Continue,
                        // On the panel, or off it: kept, and the panels drawn again.
                        TrayAsk::Stand(name, on) => {
                            if on {
                                state.tray_on_panel.insert(name);
                            } else {
                                state.tray_on_panel.remove(&name);
                            }
                            keep_tray_choice(&state.tray_on_panel);
                            tray_for_panel(state);
                            redraw_panels(state, control);
                            Flow::Continue
                        }
                        // Pressed in the list as on the panel.
                        TrayAsk::Press(key, menu) => {
                            use gevrek_system::tray_host::Press;
                            if let Some(host) = &state.tray {
                                host.press(&key, if menu { Press::Menu } else { Press::Main });
                            }
                            Flow::Close
                        }
                    }
                },
            )
        }
    };
    {
        let mut state = shared.borrow_mut();
        state.menu = Some((menu, which, Rc::downgrade(&alive)));
        // (What a line of it asks of the shell opens on this display.)
        state.menu_from = match here {
            On::Panel(at) => Some(at),
            On::Keyboard => None,
        };
    }
    Flow::Continue
}
