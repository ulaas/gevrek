use crate::launcher::Launcher;
use crate::notifications::{FromBus, Gone, Pressed, Stack, ToBus};
use crate::osd::Osd;
use clap::Parser;
use gevrek_link::{Event, Link, Request};
use gevrek_model::settings::PanelModule;
use gevrek_shellkit::layer::{Control, Shell, SurfaceId};
use gevrek_shellkit::{Edge, Flow, Keyboard, Level, Place};
use gevrek_ui::theme::{self, icons};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

mod asking;
mod launching;
mod panels;
mod pictures;
mod pins;
mod sharing;
mod surfaces;
mod told;
mod tour;
mod zones_here;

use asking::*;
use launching::*;
use panels::*;
use pictures::*;
use pins::*;
use sharing::*;
use surfaces::*;
use told::*;
use tour::*;
use zones_here::*;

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

/// What reaches the shell from outside its surfaces.
enum Message {
    /// What beacon\'s panes do, asked for a key (`next_waiting`).
    Waiting(Vec<crate::programs::Program>),
    /// How far a dictation is.
    Dictation(gevrek_system::dictation::Step),
    /// The line to the window manager has news.
    Line,
    /// The zones of the desktop have something to do: their backend
    /// has news, or their state is due to be written.
    Zones,
    /// A program sent a notification, or took one back.
    Bus(FromBus),
    /// polkit asks for the user's word, or takes a request back.
    Agent(crate::polkit::FromAgent),
    /// The system's check of the user for a request (known by its
    /// cookie) has ended: what polkit's helper said, and whether it
    /// was the check beside the first (`Auth::beside`).
    Verdict(String, bool, crate::polkit::Verdict),
    /// The system's check asks the user something for a request:
    /// its question, whether what is typed may be seen, and where
    /// the answer goes (`None`: the user took the request back).
    AuthAsks {
        cookie: String,
        question: String,
        seen: bool,
        answer: std::sync::mpsc::Sender<Option<String>>,
    },
    /// The system's check says something for a request (a finger to
    /// be put on a reader, a mistake).
    AuthSays {
        cookie: String,
        text: String,
    },
    /// A request was refused on the screen: show the next that waits.
    NextRequest,
    /// The tray's icons changed, or a menu that was asked for is there.
    Tray(crate::tray::FromTray),
    /// The sound, the battery or the network is another than it was.
    System(crate::panel::SystemView),
    /// An application asks something through the portal.
    Portal(crate::portal::Asked),
    /// The pictures of the windows, for the switcher.
    Thumbs(Vec<crate::thumbs::Thumb>),
    /// The devices to play on, read again for the control centre.
    Mixer(gevrek_system::sound::Mixer),
    /// An icon that was looked for is there (or there is none): what
    /// shows icons is drawn again.
    Icon,
    /// A program of another machine did not start, and why.
    NotStarted(String),
    /// What one of the launcher's tools has to say.
    Tool(crate::launcher::News),
    /// What a panel's later modules show is another (`extras`).
    Extra(crate::extras::News),
    /// What is playing, as a panel shows it: one line of it, and
    /// whether it plays now.
    PanelPlaying(Option<(String, bool)>),
    /// The programs that play now (for the taskbar's buttons).
    Sounding(Vec<crate::panel::Sound>),
    /// What a program said of its button on the bus.
    LauncherEntry(crate::lively::EntryNews),
    /// Something else is to be chosen for a sharing to show.
    ShareOther,
    /// A stream of a session (which of them) has pictures of this size
    /// from now on.
    ShareSize(String, usize, (u32, u32)),
    /// A picture of a window was taken for the hint of its button on
    /// the taskbar.
    Preview(u64, crate::thumbs::Thumb),
    Wifi(Option<gevrek_system::wifi::Wifi>),
    /// The system is being asked for the wireless networks in reach
    /// (or no longer is).
    WifiLooking(bool),
    /// What a player has on, read for the control centre.
    Playing(Option<crate::media::Playing>),
    /// The machine's power profiles, read again after one was chosen.
    Profiles(Option<gevrek_system::power_profile::Profiles>),
    /// A recording has ended: its file and how many pictures it has,
    /// or why it broke off.
    Recorded(Result<(std::path::PathBuf, u64), String>),
    /// What was shared with an application is there no more (its
    /// window was closed, its display taken away): the session's name.
    ShareEnded(String),
    /// The machine is about to sleep: the screen is to be locked.
    LockForSleep,
    /// Bluetooth, read again for the control centre.
    Bluetooth(Option<gevrek_system::bluetooth::Bluetooth>),
    /// The wallpaper, blurred, for the frosted surfaces: the file it
    /// was read from, and the picture (none: it could not be read).
    Frost(std::path::PathBuf, Option<egui::ColorImage>),
    /// The display as it was when a frosted surface was opened,
    /// blurred (none: no picture of it could be had).
    Scene(u64, Option<egui::ColorImage>),
}

/// A request to share the screen that is on the screen: the user
/// chooses what, or refuses.
/// What a part of the frozen picture of a display is chosen for.
#[derive(Default)]
enum RegionFor {
    /// Kept as a screenshot (the key's).
    #[default]
    Keep,
    /// Filmed from then on.
    Film,
    /// Written to a file for the application that asked through the
    /// portal; a press without a drag takes the whole display.
    Picture(async_channel::Sender<Option<std::path::PathBuf>>),
    /// Not a part but one place: its colour, for the application
    /// that asked.
    Colour(async_channel::Sender<Option<(f64, f64, f64)>>),
}

/// What is shared for a session of the portal.
struct Sharing {
    /// What its application asked for.
    ask: crate::portal::ShareAsk,
    casts: Vec<crate::screencast::Cast>,
}

/// The chooser is open to change what a sharing shows.
struct ShareChange {
    /// Every stream there is: its session, and which of it.
    streams: Vec<(String, usize)>,
    /// The one that is changed.
    at: usize,
    /// Everything there is to show, whatever this stream may show.
    all: Vec<crate::screencast::Source>,
}

struct Share {
    surface: SurfaceId,
    /// Something that is shared already is changed; else an
    /// application waits for the answer.
    change: Option<ShareChange>,
    ask: crate::portal::ShareAsk,
    sources: Vec<crate::screencast::Source>,
    /// The previews, given to the drawing once each.
    pictures: Vec<Option<egui::TextureHandle>>,
    chosen: usize,
    /// The cards that are marked, where more than one may be shared.
    marked: std::collections::BTreeSet<usize>,
    /// The choice is to be remembered for the application.
    remember: bool,
    problem: String,
}

/// A request for the user's word that is on the screen.
struct Auth {
    surface: SurfaceId,
    ask: crate::polkit::Ask,
    /// The checks that run for it, which end with it.
    checks: crate::polkit::Checks,
    /// What is typed into the field.
    password: String,
    /// The system's check is at work and asks nothing at the moment.
    checking: bool,
    /// What the system's check asks now: its question, whether what
    /// is typed may be seen, and where the answer goes.
    asked: Option<(String, bool, std::sync::mpsc::Sender<Option<String>>)>,
    /// The first check runs: the one that is begun with the dialog.
    first: bool,
    /// A second check runs, with a password that was typed while the
    /// first waited for something else (a finger).
    beside: bool,
    /// The system's check asked the user something since it was
    /// last begun (one that says no without asking is not begun
    /// again by itself: it would say no for ever).
    was_asked: bool,
    /// What the system's check said last (a finger to be put on a
    /// reader).
    said: String,
    /// What went wrong with the last try.
    problem: String,
}

impl Auth {
    /// The first check is at something that is not typed (a finger, a
    /// key to be touched, whether it says so or not) and asked nothing
    /// yet: a password may be given meanwhile, to a check beside it.
    fn may_go_beside(&self) -> bool {
        self.first && !self.beside && !self.was_asked && self.asked.is_none()
    }
}

/// What a panel can open below itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Layouts,
    Notices,
    Tray,
    /// The list of every icon of the tray, under the tray's button.
    TrayList,
    Sound,
    /// The windows a button of the taskbar stands for (by the first
    /// of them: another button's list is another menu).
    Windows(u64),
    /// What can be done with a window of the taskbar (the other
    /// button on its button), by the window.
    TaskActions(u64),
    /// The panel's own menu (the other button on the panel, where
    /// nothing stands): its settings, another edge, a panel more,
    /// this one gone.
    Panel,
    /// The month's calendar, under the clock.
    Calendar,
    /// Who uses the microphone, the camera and the screen.
    Privacy,
    /// The windows of other machines.
    RemoteWindows,
    /// What programs do.
    Programs,
}

/// What the surfaces share.
struct State {
    link: Link,
    launcher: Option<(SurfaceId, Launcher)>,
    /// The window switcher, while it is up.
    switcher: Option<(SurfaceId, crate::switcher::Switcher)>,
    /// The icons of applications, looked for on a thread of their
    /// own and kept for as long as the shell runs: the launcher and
    /// the switcher looked for theirs, and made pictures of them,
    /// between two frames, each time they were opened.
    icons: gevrek_system::icons::Cache,
    /// The windows in the order they last had the keyboard.
    used: crate::switcher::Used,
    /// Each panel on each display, by its key (`panel::key`: the
    /// display's name and the panel's id), and what each one's place
    /// was made from.
    panels: std::collections::HashMap<String, SurfaceId>,
    /// The surfaces of each display's rounded corners, by its name,
    /// and how round they were made.
    screen_corners: std::collections::HashMap<String, (u32, Vec<SurfaceId>)>,
    /// The map of the space each display shows, by the display's name:
    /// how wide it was made, what it shows, and its surface.
    minimaps: std::collections::HashMap<String, (u32, crate::minimap::Minimap, SurfaceId)>,
    /// What keeps the rows beside a display's notch free where no
    /// panel stands there, by its name, and how high it was made.
    notch_strips: std::collections::HashMap<String, (u32, SurfaceId)>,
    panel_made:
        std::collections::HashMap<String, (gevrek_model::settings::PanelEdge, u32, u32, bool, u32)>,
    /// The menu of a panel that is open, which one it is, and what
    /// tells that it still is (its drawing holds the other end).
    menu: Option<(SurfaceId, Menu, std::rc::Weak<()>)>,
    /// The display (by its name) of the panel the open menu was
    /// opened from: what a line of it asks of the shell opens there.
    menu_from: Option<String>,
    /// A panel's display that asked the window manager for something
    /// of the shell's, and when: the shell's part of it, which the
    /// window manager sends back, opens there (`asked_output`).
    asked_from: std::cell::RefCell<Option<(String, Instant)>>,
    /// The panels of the configuration.
    bars: Vec<gevrek_model::settings::PanelProfile>,
    /// What each display's panels showed as of the last state, and
    /// what all panels show (how many notices, the keys' mode, the
    /// keyboard's layout): a panel is drawn again when its own is
    /// another.
    panel_views: std::collections::HashMap<String, crate::panel::View>,
    /// The panels a window lies on, by their keys, as of the last
    /// state: one that is out of sight while it is covered goes by
    /// this.
    covered: std::collections::HashSet<String>,
    /// The order the person put the taskbar's buttons in, by window
    /// (kept while the shell runs).
    task_order: Vec<u64>,
    /// The programs pinned to the panels, and the taskbars' kept
    /// order.
    pins: RefCell<crate::pins::Board>,
    /// The modifiers held, as the window manager last told; the
    /// taskbars' buttons by their numbers, as each panel drew them;
    /// and the panel whose taskbar has the keyboard.
    held: crate::pins::Held,
    numbers: RefCell<crate::pins::Numbers>,
    /// What the taskbars' buttons show besides their windows, and what
    /// programs said of their buttons on the bus.
    lively: crate::panel::Lively,
    entries: crate::lively::Entries,
    panel_keys: Option<String>,
    /// The panel whose modules are being placed on the panel itself,
    /// by its id.
    arranging: Option<String>,
    /// The pictures taken of windows for the hints of their buttons,
    /// each with a number that is another for another picture; and
    /// the hint that is open, to be drawn again when its picture came.
    previews: std::collections::HashMap<u64, (u64, crate::thumbs::Thumb)>,
    previews_taken: u64,
    task_hint: std::cell::Cell<Option<SurfaceId>>,
    /// What the panels' later modules show: how busy the machine is,
    /// what is playing (for a panel), what each panel's own program
    /// wrote (by the panel's id), and the thread that looks at them
    /// while a panel shows them.
    load: Option<gevrek_system::status::Load>,
    gpu: Option<gevrek_system::gpu::Gpu>,
    /// How many windows of other machines are shown here.
    remote_windows: usize,
    /// What the panes of the terminal beacon do.
    beacon: Vec<crate::programs::Program>,
    /// The way through what waits for the person.
    waiting_round: crate::programs::Round,
    /// What programs ask, on cards among the notifications.
    questions: crate::questions::Questions,
    panel_playing: Option<(String, bool)>,
    custom: std::collections::HashMap<String, crate::live::Said>,
    extras_watch: Option<crate::extras::Watch>,
    triggers: crate::triggers::Triggers,
    extras_sender: Option<gevrek_shellkit::host::Sender<Message>>,
    panel_shows: Option<(usize, String, Option<crate::panel::KeyboardLayout>)>,
    /// The tray, while the shell is it; its icons; and the icon whose
    /// menu was asked of its program and is waited for: on which
    /// display's panel, and next to which rectangle there.
    tray: Option<crate::tray::Tray>,
    /// The program that carries icons of the older kind over to the
    /// tray, while it runs (`desktop.shell.panel.older_tray_icons`).
    older_icons: Option<crate::tray::Older>,
    tray_items: Rc<Vec<crate::tray::Item>>,
    tray_wait: Option<(String, String, egui::Rect)>,
    /// The menu of a tray's icon that is open: whose it is, and the
    /// menu, which is put anew when its program fills a submenu.
    tray_menu: Option<(String, Rc<RefCell<crate::tray::Node>>)>,
    /// Every icon of the tray with its lasting name, and the names
    /// of those the person put on the panel (`tray_choice`).
    tray_all: Vec<(crate::tray::Item, String)>,
    tray_on_panel: std::collections::HashSet<String>,
    /// The sound, the battery and the network, as last looked at.
    system: Rc<crate::panel::SystemView>,
    outputs: Vec<String>,
    /// What the window manager has now.
    wm: Option<serde_json::Value>,
    /// The windows that state lists: what happens to another one is
    /// no reason to ask for the state again.
    windows: std::collections::HashSet<u64>,
    /// What the window manager has to tell, and which of it was told
    /// as a notification when it arose.
    notices: Rc<Vec<crate::panel::Notice>>,
    told: std::collections::HashSet<String>,
    /// The keys' mode when it is not the usual one.
    mode: String,
    /// The shell draws the panel (not with `--no-panel`).
    with_panel: bool,
    /// The keeper of the clipboard, where the compositor lets one be.
    clipboard: Option<crate::clipboard::Clipboard>,
    /// gevrek's portal backend, while it answers on the bus.
    portal: Option<crate::portal::Portal>,
    /// The notifications that came through the portal, by the key
    /// their application knows them by: to replace and to withdraw.
    portal_notes: std::collections::HashMap<String, u32>,
    /// The same by their number: the application, its name for the
    /// notification, and what a press on it is in its words.
    portal_ids: std::collections::HashMap<u32, (String, String, Option<String>)>,
    /// The installed applications, kept between two openings of
    /// the launcher.
    apps: gevrek_system::apps::Kept,
    /// The film of a display that is being taken.
    recording: Option<crate::record::Recording>,
    /// What is shared with applications, by the portal's session.
    casts: std::collections::BTreeMap<String, Sharing>,
    /// The chooser of what to share, while it is shown.
    share: Option<Share>,
    /// An application asks to control the desktop, and the user has
    /// not said yet: the question's surface, and the request.
    control_ask: Option<(SurfaceId, crate::portal::ControlAsk)>,
    /// An application asks for shortcuts, and the user has not said
    /// yet: the question's surface, the request, and what is to
    /// become of each.
    shortcut_ask: Option<(
        SurfaceId,
        crate::portal::ShortcutsAsk,
        crate::app_shortcuts::Planned,
    )>,
    /// The configuration the window manager runs, as it last came,
    /// with its revision.
    running: Option<(gevrek_model::config::Config, u64)>,
    /// Keeps the screen awake while an application asks through the
    /// portal; made when the first one asks.
    awake: Option<crate::inhibit::Awake>,
    /// The launcher was told to keep the machine awake.
    kept_awake: bool,
    /// A wallpaper an application asked for, until the running
    /// configuration has come to be changed.
    wanted_wallpaper: Option<std::path::PathBuf>,
    /// Whether the person is to be welcomed was asked (once a run).
    welcome_asked: bool,
    /// Whether a tutorial that was stopped left something was asked.
    tidy_asked: bool,
    /// The tutorial, while it is taken: its card's surface, how far
    /// it is, and its practice windows.
    tutorial: Option<(
        SurfaceId,
        crate::tutoring::Tutoring,
        Vec<std::process::Child>,
    )>,
    /// The ring around what a step of the tutorial is about, while
    /// there is one: its surface (the whole of a display, which the
    /// pointer goes through), the display it is on, and where the
    /// ring is on it.
    ring: Option<Ring>,
    /// The surface of the shell's own that the ring is around.
    ringed: Option<&'static str>,
    /// What the tutorial knows of the desktop.
    facts: gevrek_tutorial::Facts,
    /// The request for a password that is shown, and those waiting.
    auth: Option<Auth>,
    auth_waiting: Vec<crate::polkit::Ask>,
    /// The agent's connection to the system's bus, kept while it serves.
    _agent: Option<zbus::Connection>,
    /// To hand a verdict from the checking thread back to the shell.
    verdicts: Option<gevrek_shellkit::layer::Sender<Message>>,
    /// A picture of a display that a part is being chosen of: its
    /// surface, the picture, and where the drag began.
    region: Option<(
        SurfaceId,
        Rc<crate::screenshot::Picture>,
        Option<egui::Pos2>,
    )>,
    /// What the part that is being chosen is for; and the display
    /// it is chosen on.
    region_for: RegionFor,
    region_output: Option<String>,
    /// The notification centre, while it is open.
    centre: Option<(SurfaceId, crate::frost::Coming)>,
    /// The control centre, while it is up: its surface, its sliders
    /// while they are held, the devices to play on, and how far it
    /// has come (or gone).
    control_centre: Option<(
        SurfaceId,
        crate::control::Held,
        gevrek_system::sound::Mixer,
        crate::frost::Coming,
    )>,
    /// Bluetooth, as read for the control centre.
    bluetooth: Option<gevrek_system::bluetooth::Bluetooth>,
    /// The wireless networks, as read for the control centre, and
    /// the one that is being joined.
    wifi: Option<gevrek_system::wifi::Wifi>,
    wifi_joining: Option<String>,
    wifi_looking: bool,
    /// The look of the larger surfaces: frosted glass or plain.
    glass: gevrek_model::settings::GlassProfile,
    /// They slide and fade (the desktop's animations are on).
    moving: bool,
    /// The wallpaper blurred, for the glass: a number that is another
    /// for another picture, and the picture.
    frost: Option<(u64, std::sync::Arc<egui::ColorImage>)>,
    /// The wallpaper's file the glass was read from, or is being.
    frost_of: Option<std::path::PathBuf>,
    /// The display as it was when the frosted surface that is open
    /// was opened, blurred: what its glass shows, with the windows.
    frost_scene: Option<(u64, std::sync::Arc<egui::ColorImage>)>,
    /// The number of the last such picture that was asked for.
    frost_asked: u64,
    /// What a player has on, as read for the control centre.
    playing: Option<crate::media::Playing>,
    /// The machine's power profiles, as read when the control centre
    /// came up and after one was chosen there.
    power_profiles: Option<gevrek_system::power_profile::Profiles>,
    /// The night light is switched on (the configuration says so).
    night_light: bool,
    /// The power menu: its surface, the choice that waits for its
    /// second press, and what went wrong with the last one.
    power: Option<(SurfaceId, Option<crate::power::Choice>, String)>,
    /// The box that asks for a workspace's new name while it is
    /// open: its surface, the workspace's name, what is typed, and
    /// what is wrong with it.
    rename: Option<(SurfaceId, String, String, String)>,
    /// The box a question is answered in by the keyboard.
    question_box: Option<SurfaceId>,
    /// What the on-screen display shows, and until when.
    osd: Option<(SurfaceId, Osd, Instant)>,
    notes: Stack,
    notes_surface: Option<SurfaceId>,
    /// The corner notifications are shown in.
    notes_corner: gevrek_model::settings::NotificationCorner,
    /// A sound when a notification arrives.
    notes_sound: bool,
    /// Where pictures of the screen go.
    screenshots: gevrek_model::settings::ScreenshotsProfile,
    /// What writes down what is said, and the dictation that goes on.
    hearing: gevrek_system::dictation::Hearing,
    dictation: Option<gevrek_system::dictation::Dictation>,
    /// A change of the volume is shown (`desktop.shell.osd.volume`).
    show_volume: bool,
    /// The configuration asks for the lock before sleep.
    lock_before_sleep: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// To tell the senders of notifications what became of them.
    to_bus: Option<std::sync::mpsc::Sender<ToBus>>,
    settings: gevrek_ui::Settings,
    accent: egui::Color32,
    /// The configuration's own accent, and the wallpaper's where the
    /// desktop takes its accent from that.
    own_accent: egui::Color32,
    /// The colours the preferences' file asks for (the desktop's high
    /// contrast takes their place while it is on).
    own_preset: gevrek_ui::theme::Preset,
    wallpaper_accent: Option<egui::Color32>,
    /// The theme's colours given to other programs
    /// (`desktop.appearance.theme.apply_to`).
    app_colours: gevrek_system::app_colours::Applier,
    terminal: String,
    /// The zones of the desktop, once `desktop.zones.enabled` was set.
    zones: Option<crate::zones::surfaces::Running>,
}

pub fn run() -> anyhow::Result<()> {
    // The message-bus library tells of every message it reads at the
    // level other things tell of what they do at: a session's log had
    // a screenful a second of it. Unless it is asked for by name.
    gevrek_logging::Logging::new("gevrek-shell", log::LevelFilter::Warn)
        .quiet("zbus", log::LevelFilter::Warn)
        .init();
    gevrek_logging::numbers::keep();
    let args = Args::parse();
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
        launcher: None,
        switcher: None,
        used: Default::default(),
        panels: Default::default(),
        panel_made: Default::default(),
        screen_corners: Default::default(),
        minimaps: Default::default(),
        notch_strips: Default::default(),
        menu: None,
        menu_from: None,
        asked_from: Default::default(),
        bars: Vec::new(),
        panel_views: Default::default(),
        covered: Default::default(),
        task_order: Vec::new(),
        pins: RefCell::new(crate::pins::Board::load()),
        held: Default::default(),
        numbers: Default::default(),
        lively: Default::default(),
        entries: Default::default(),
        panel_keys: None,
        arranging: None,
        previews: Default::default(),
        previews_taken: 0,
        task_hint: std::cell::Cell::new(None),
        load: None,
        gpu: None,
        remote_windows: 0,
        beacon: Vec::new(),
        waiting_round: Default::default(),
        questions: Default::default(),
        panel_playing: None,
        custom: Default::default(),
        extras_watch: None,
        triggers: Default::default(),
        extras_sender: Some(shell.sender()),
        panel_shows: None,
        tray: None,
        tray_items: Rc::new(Vec::new()),
        tray_wait: None,
        older_icons: None,
        icons: {
            let found = shell.sender();
            gevrek_system::icons::Cache::new(move || {
                found.send(Message::Icon);
            })
        },
        tray_menu: None,
        tray_all: Vec::new(),
        tray_on_panel: crate::tray_choice::read_tray_choice(),
        system: Rc::new(Default::default()),
        outputs: Vec::new(),
        wm: None,
        windows: Default::default(),
        notices: Rc::new(Vec::new()),
        told: Default::default(),
        mode: String::new(),
        with_panel: !args.no_panel,
        clipboard: None,
        portal: None,
        portal_notes: Default::default(),
        portal_ids: Default::default(),
        wanted_wallpaper: None,
        welcome_asked: false,
        tidy_asked: false,
        tutorial: None,
        ring: None,
        ringed: None,
        facts: gevrek_tutorial::Facts::default(),
        awake: None,
        kept_awake: false,
        recording: None,
        region_for: RegionFor::Keep,
        region_output: None,
        casts: Default::default(),
        share: None,
        control_ask: None,
        shortcut_ask: None,
        running: None,
        apps: Default::default(),
        auth: None,
        auth_waiting: Vec::new(),
        _agent: None,
        verdicts: None,
        centre: None,
        control_centre: None,
        power_profiles: None,
        playing: None,
        bluetooth: None,
        wifi: None,
        wifi_joining: None,
        wifi_looking: false,
        glass: Default::default(),
        moving: true,
        frost: None,
        frost_of: None,
        frost_scene: None,
        frost_asked: 0,
        night_light: false,
        region: None,
        power: None,
        rename: None,
        question_box: None,
        osd: None,
        notes: Stack::default(),
        notes_surface: None,
        notes_corner: Default::default(),
        notes_sound: false,
        screenshots: Default::default(),
        hearing: Default::default(),
        dictation: None,
        show_volume: true,
        lock_before_sleep: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        to_bus: None,
        settings: gevrek_ui::Settings::load(&appearance),
        accent: egui::Color32::from_rgb(64, 224, 208),
        own_accent: egui::Color32::from_rgb(64, 224, 208),
        own_preset: gevrek_ui::Settings::load(&appearance).preset,
        wallpaper_accent: None,
        app_colours: Default::default(),
        terminal: gevrek_system::apps::terminal(),
        zones: None,
    }));
    // The notification service; without the session's bus, or when
    // another service has the name, the shell runs without it.
    let bus_sender = shell.sender();
    match crate::notifications::serve(move |message| {
        bus_sender.send(Message::Bus(message));
    }) {
        Ok(to_bus) => {
            log::debug!("the shell is the notification service");
            state.borrow_mut().to_bus = Some(to_bus)
        }
        Err(error) => log::warn!("no notifications: {error}"),
    }
    // What is copied is kept when its program closes, and remembered.
    match crate::clipboard::start() {
        Ok(clipboard) => {
            log::debug!("the clipboard is kept");
            state.borrow_mut().clipboard = Some(clipboard)
        }
        Err(error) => log::warn!("the clipboard is not kept: {error}"),
    }
    // The portal backend: what applications are told of the look.
    {
        let mut shared = state.borrow_mut();
        let look = look_of(&shared);
        let portal_sender = shell.sender();
        match crate::portal::Portal::serve(look, move |asked| {
            portal_sender.send(Message::Portal(asked));
        }) {
            Ok(portal) => {
                log::debug!("the shell is the portal backend");
                shared.portal = Some(portal)
            }
            Err(error) => log::warn!("no portal backend: {error}"),
        }
    }
    // The authentication agent; without polkit, or when the session
    // has an agent already, the shell runs without being it.
    let agent_sender = shell.sender();
    match crate::polkit::serve(move |message| {
        agent_sender.send(Message::Agent(message));
    }) {
        Ok(connection) => {
            log::debug!("the shell is the authentication agent");
            state.borrow_mut()._agent = Some(connection)
        }
        Err(error) => log::warn!("not the authentication agent: {error}"),
    }
    // The tray; without the session's bus, or when another tray is
    // there, the shell runs without being it.
    if !args.no_panel {
        let tray_sender = shell.sender();
        match crate::tray::serve(move |message| {
            tray_sender.send(Message::Tray(message));
        }) {
            Ok(tray) => {
                log::debug!("the shell is the tray");
                state.borrow_mut().tray = Some(tray)
            }
            Err(error) => log::warn!("no tray: {error}"),
        }
    }
    // The sound, the battery and the network for the panel: looked at
    // every few seconds off the drawing thread (asking costs the start
    // of a program), and told when something is another than it was.
    if !args.no_panel {
        let system_sender = shell.sender();
        // (The network is asked of a program that has to be started:
        // only when NetworkManager says that something happened, and
        // once a minute for what it did not say. It was asked every
        // three seconds for the life of the shell.)
        let (network_changed, network_news) = std::sync::mpsc::channel::<()>();
        let told = gevrek_system::status::watch_network(move || {
            let _ = network_changed.send(());
        });
        std::thread::spawn(move || {
            let network_every = if told {
                std::time::Duration::from_secs(60)
            } else {
                std::time::Duration::from_secs(3)
            };
            let mut known: Option<crate::panel::SystemView> = None;
            let mut network_read: Option<std::time::Instant> = None;
            loop {
                // (A burst of lines is one change.)
                let mut news = false;
                while network_news.try_recv().is_ok() {
                    news = true;
                }
                let network_due =
                    news || network_read.is_none_or(|at| at.elapsed() >= network_every);
                let now =
                    crate::panel::SystemView::read_with(known.as_ref().filter(|_| !network_due));
                if network_due {
                    network_read = Some(std::time::Instant::now());
                }
                if known.as_ref() != Some(&now) {
                    known = Some(now.clone());
                    system_sender.send(Message::System(now));
                }
                // The rest (the sound, the battery, the brightness)
                // costs no program: every three seconds, or at once
                // when the network has news.
                let _ = network_news.recv_timeout(std::time::Duration::from_secs(3));
                if told {
                    // (What it says comes a moment before it is so.)
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        });
    }
    // The screen is locked before the machine sleeps (where logind
    // says when that is, and the configuration wants it).
    {
        let sleep_sender = shell.sender();
        let wanted = std::sync::Arc::clone(&state.borrow().lock_before_sleep);
        match crate::sleep::watch(wanted, move || {
            sleep_sender.send(Message::LockForSleep);
        }) {
            Ok(()) => log::debug!("the shell hears when the machine is about to sleep"),
            Err(error) => log::info!("not locking before sleep: {error}"),
        }
    }
    state.borrow_mut().verdicts = Some(shell.sender());
    // What programs say of their buttons on the bus, from the start
    // (a count said before a panel is there is kept for it).
    {
        let sender = shell.sender();
        crate::lively::watch_launcher_entries(move |news| {
            sender.send(Message::LauncherEntry(news));
        });
    }
    // This shell is the one that runs the zones of the desktop: what
    // is asked of them through the window manager comes here. Told
    // how they are at once, which is: not there, until the
    // configuration is read.
    {
        let state = state.borrow();
        state.link.host_zones();
        state.link.publish_zones(Default::default());
    }
    {
        let sender = shell.sender();
        crate::launcher::watch_timers(move |news| {
            sender.send(Message::Tool(news));
        });
    }
    // `--launcher` goes through the same door as the key does.
    let mut open_first = args.launcher;
    if open_first {
        shell.sender().send(Message::Line);
    }
    let listening = Rc::clone(&state);
    let displays = Rc::clone(&state);
    shell.run_with_outputs(
        false,
        move |message, control| {
            if std::mem::take(&mut open_first) {
                let on = keyboard_output(&listening.borrow());
                toggle_launcher(&listening, on, control);
            }
            match message {
                Message::Line => take_in(&listening, control),
                Message::Zones => zones_woken(&listening, control),
                Message::Bus(message) => from_bus(&listening, message, control),
                Message::Agent(message) => from_agent(&listening, message, control),
                Message::Portal(asked) => from_portal(&listening, asked, control),
                Message::ShareOther => open_share_other(&listening, control),
                Message::ShareSize(session, which, size) => {
                    let mut state = listening.borrow_mut();
                    let state = &mut *state;
                    let cast = state
                        .casts
                        .get_mut(&session)
                        .and_then(|sharing| sharing.casts.get_mut(which));
                    if let Some(cast) = cast {
                        cast.size = size;
                        if let Some(portal) = &state.portal {
                            let output = match &cast.what {
                                crate::screencast::What::Output(name) => Some(name.clone()),
                                crate::screencast::What::Window(_) => None,
                            };
                            portal.share_shows(&session, cast.node, output, size);
                        }
                    }
                }
                Message::ShareEnded(session) => {
                    let mut state = listening.borrow_mut();
                    if state.casts.remove(&session).is_some() {
                        log::debug!("a sharing of the screen ended");
                        if let Some(portal) = &state.portal {
                            portal.share_closed(&session);
                        }
                    }
                }
                Message::Recorded(result) => match result {
                    Ok((file, pictures)) => {
                        log::debug!(
                            "the recording is written to {} ({pictures} pictures)",
                            file.display()
                        );
                        tell(
                            &listening,
                            "Recording saved",
                            &format!(
                                "{} ({} s)",
                                file.display(),
                                pictures / u64::from(crate::record::RATE)
                            ),
                            control,
                        )
                    }
                    Err(why) => {
                        log::warn!("the recording was not saved: {why}");
                        tell(&listening, "The recording was not saved", &why, control)
                    }
                },
                Message::Playing(playing) => {
                    let mut state = listening.borrow_mut();
                    state.playing = playing;
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                }
                Message::Profiles(profiles) => {
                    let mut state = listening.borrow_mut();
                    state.power_profiles = profiles;
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                }
                Message::Wifi(wifi) => {
                    let mut state = listening.borrow_mut();
                    state.wifi = wifi;
                    state.wifi_joining = None;
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                }
                Message::WifiLooking(looking) => {
                    let mut state = listening.borrow_mut();
                    state.wifi_looking = looking;
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                }
                Message::Bluetooth(bluetooth) => {
                    let mut state = listening.borrow_mut();
                    state.bluetooth = bluetooth;
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                }
                Message::Frost(file, picture) => {
                    let mut state = listening.borrow_mut();
                    // (Of the wallpaper that is wanted now, not of
                    // one that was changed again meanwhile.)
                    if state.frost_of.as_ref() == Some(&file) {
                        let stamp = state.frost.as_ref().map_or(1, |(stamp, _)| stamp + 1);
                        state.frost = picture.map(|picture| (stamp, std::sync::Arc::new(picture)));
                        control.redraw_all();
                    }
                }
                Message::Scene(asked, picture) => {
                    let mut state = listening.borrow_mut();
                    // (Of the surface that is open now, not of one
                    // that was closed and opened again meanwhile.)
                    if state.frost_asked == asked {
                        state.frost_scene = picture
                            .map(|picture| (1_000_000 + asked, std::sync::Arc::new(picture)));
                        control.redraw_all();
                    }
                }
                Message::NotStarted(problem) => tell(&listening, "Not started", &problem, control),
                Message::Tool(crate::launcher::News::Say { title, text, stays }) => tell_for(
                    &listening,
                    &title,
                    &text,
                    if stays { 0 } else { -1 },
                    control,
                ),
                Message::Tool(crate::launcher::News::Copy(text)) => {
                    if let Some(clipboard) = &listening.borrow().clipboard {
                        clipboard.put(&text);
                    }
                }
                Message::Tool(crate::launcher::News::Dispatch(command)) => {
                    listening.borrow().link.send(Request::Dispatch(command));
                }
                Message::Tool(crate::launcher::News::Links(links, says)) => {
                    let says =
                        crate::launcher::take_links(&mut *listening.borrow_mut(), &links, says);
                    tell(&listening, "Taken in", &says, control);
                }
                Message::Tool(crate::launcher::News::Confetti) => {
                    throw_confetti(&listening, control)
                }
                Message::Tool(crate::launcher::News::PutAway) => {
                    put_notes_away(&listening);
                    show_notes(&listening, control);
                }
                Message::Waiting(panes) => next_waiting(&listening, &panes, control),
                Message::Dictation(step) => dictation_step(&listening, step, control),
                Message::Extra(news) => {
                    let mut state = listening.borrow_mut();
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
                        // What is playing, asked on the thread that
                        // tells it, comes as a line (`watch_extras`).
                        crate::extras::News::MediaDue => {}
                    }
                    for id in state.panels.values() {
                        control.redraw(*id);
                    }
                }
                Message::Preview(window, picture) => {
                    let mut state = listening.borrow_mut();
                    state.previews_taken += 1;
                    let stamp = state.previews_taken;
                    // (A few of them: what the pointer passed lately,
                    // and the windows of a list of them.)
                    if state.previews.len() >= 48 {
                        state.previews.clear();
                    }
                    state.previews.insert(window, (stamp, picture));
                    if let Some(hint) = state.task_hint.get() {
                        control.redraw(hint);
                    }
                    if let Some((menu, _, alive)) = &state.menu {
                        if alive.strong_count() > 0 {
                            control.redraw(*menu);
                        }
                    }
                }
                Message::Sounding(sounds) => {
                    let mut state = listening.borrow_mut();
                    state.lively.sounds = sounds;
                    for id in state.panels.values() {
                        control.redraw(*id);
                    }
                }
                Message::LauncherEntry(news) => {
                    let mut state = listening.borrow_mut();
                    if let Some(badges) = state.entries.take(news) {
                        state.lively.programs = badges;
                        for id in state.panels.values() {
                            control.redraw(*id);
                        }
                    }
                }
                Message::PanelPlaying(playing) => {
                    let mut state = listening.borrow_mut();
                    if state.panel_playing != playing {
                        state.panel_playing = playing;
                        for id in state.panels.values() {
                            control.redraw(*id);
                        }
                    }
                }
                Message::Icon => {
                    let state = listening.borrow();
                    if let Some((id, _)) = &state.launcher {
                        control.redraw(*id);
                    }
                    if let Some((id, _)) = &state.switcher {
                        control.redraw(*id);
                    }
                }
                Message::Mixer(mixer) => {
                    let mut state = listening.borrow_mut();
                    if let Some((id, _, known, _)) = state.control_centre.as_mut() {
                        *known = mixer;
                        control.redraw(*id);
                    }
                }
                Message::Thumbs(thumbs) => {
                    let mut state = listening.borrow_mut();
                    if let Some((id, switcher)) = state.switcher.as_mut() {
                        switcher.thumbs = thumbs.into_iter().map(|thumb| (thumb, None)).collect();
                        control.redraw(*id);
                    }
                }
                Message::Verdict(cookie, beside, verdict) => {
                    auth_verdict(&listening, &cookie, beside, verdict, control)
                }
                Message::AuthAsks {
                    cookie,
                    question,
                    seen,
                    answer,
                } => {
                    let mut state = listening.borrow_mut();
                    match state.auth.as_mut().filter(|auth| auth.ask.cookie == cookie) {
                        Some(auth) => {
                            auth.asked = Some((question, seen, answer));
                            auth.was_asked = true;
                            auth.checking = false;
                            // (What is being typed blindly while a
                            // finger was waited for is kept: the
                            // wait may end in the middle of it.)
                            if seen {
                                auth.password.clear();
                            }
                            control.redraw(auth.surface);
                        }
                        // (A request that is not on the screen any
                        // more: taken back.)
                        None => {
                            log::debug!("polkit asked about a request that is not shown any more");
                            let _ = answer.send(None);
                        }
                    }
                }
                Message::AuthSays { cookie, text } => {
                    let mut state = listening.borrow_mut();
                    if let Some(auth) = state.auth.as_mut().filter(|auth| auth.ask.cookie == cookie)
                    {
                        auth.said = text;
                        control.redraw(auth.surface);
                    }
                }
                Message::NextRequest => next_auth(&listening, control),
                Message::Tray(message) => from_tray(&listening, message, control),
                Message::LockForSleep => {
                    log::debug!("the machine is about to sleep: the screen is locked first");
                    let command = serde_json::json!({"command": "shell", "action": "lock"});
                    listening
                        .borrow()
                        .link
                        .send(Request::Dispatch(command.to_string()));
                }
                Message::System(system) => {
                    let mut state = listening.borrow_mut();
                    state.system = Rc::new(system);
                    if let Some((id, ..)) = &state.control_centre {
                        control.redraw(*id);
                    }
                    for id in state.panels.values() {
                        control.redraw(*id);
                    }
                }
            }
        },
        move |names, control| {
            log::debug!("the displays are {names:?}");
            displays.borrow_mut().outputs = names.to_vec();
            sync_panels(&displays, control);
        },
    )?;
    Ok(())
}

/// What applications are told of the desktop's look: dark or light as
/// gevrek's own programs are, and the colour around the focused window.
/// The accent the wallpaper gives, as the desktop shows it (a
/// palette made from the wallpaper has an accent of its own).
fn shown_wallpaper_accent(state: &State) -> Option<egui::Color32> {
    let colour = state.wallpaper_accent?;
    let Some((config, _)) = &state.running else {
        return Some(colour);
    };
    let (red, green, blue) = gevrek_model::app_colours::accent_for_wallpaper(
        &config.desktop.appearance.theme,
        (colour.r(), colour.g(), colour.b()),
    );
    Some(egui::Color32::from_rgb(red, green, blue))
}

/// The theme's colours given to the programs it names, as the
/// configuration and the wallpaper have them now.
fn give_colours(state: &mut State) {
    let Some((config, _)) = &state.running else {
        return;
    };
    let theme = &config.desktop.appearance.theme;
    let wallpaper = state
        .wallpaper_accent
        .map(|colour| (colour.r(), colour.g(), colour.b()));
    let colours = gevrek_model::app_colours::colours_of(theme, wallpaper);
    let programs = theme.apply_to.clone();
    state.app_colours.want(colours, &programs);
}

fn look_of(state: &State) -> crate::portal::Look {
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    let part = |value: u8| f64::from(value) / 255.0;
    crate::portal::Look {
        reduce_motion: state.settings.reduce_motion,
        contrast: state.settings.preset.is_high_contrast(),
        dark: palette.dark,
        accent: (
            part(state.accent.r()),
            part(state.accent.g()),
            part(state.accent.b()),
        ),
    }
}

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
            // A press on a window or the bare desktop: the control
            // centre and the notifications go, as they came.
            Event::Runtime { kind, .. } if kind == "desktop.pressed" => {
                let mut state = state.borrow_mut();
                let now = Instant::now();
                if let Some((id, coming)) = state.centre.as_mut() {
                    coming.leave(now);
                    control.redraw(*id);
                }
                if let Some((id, _, _, coming)) = state.control_centre.as_mut() {
                    coming.leave(now);
                    control.redraw(*id);
                }
            }
            // A display is shown to others, or no longer: the zones
            // cover what is not for other eyes.
            Event::Runtime { kind, fields, .. } if kind == "screen.shared" => {
                if let Some(zones) = &state.borrow().zones {
                    zones.screen_shared(&fields);
                }
            }
            // The modifiers held are others: the taskbars' numbers
            // shown while the keys that go to their buttons are held.
            Event::Runtime { kind, fields, .. } if kind == "keys.held" => {
                let mut state = state.borrow_mut();
                let before = numbers_shown(&state);
                state.held = crate::pins::held_of(&fields);
                if before != numbers_shown(&state) {
                    for id in state.panels.values() {
                        control.redraw(*id);
                    }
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
                // (On the display of the panel it was pressed on, if
                // one asked for it; else on the one with the keyboard.)
                let on = asked_output(&state.borrow());
                match action {
                    Some("launcher") => toggle_launcher(state, on.clone(), control),
                    Some("share_other") => open_share_other(state, control),
                    Some("welcome") => crate::tutoring::open_welcome(state.borrow().link.teller()),
                    Some("tutorial") => {
                        let lesson = fields
                            .iter()
                            .find(|(name, _)| name == "lesson")
                            .map(|(_, lesson)| lesson.as_str());
                        tutorial_start(state, lesson, control);
                    }
                    Some("keys_page") => {
                        let state = state.borrow();
                        let Some((config, _)) = &state.running else {
                            return;
                        };
                        match gevrek_model::shortcuts::write_page(config) {
                            Ok(file) => {
                                let file = file.display().to_string();
                                let open = serde_json::json!({
                                    "command": "exec",
                                    "program": "xdg-open",
                                    "args": [file],
                                });
                                state.link.send(Request::Dispatch(open.to_string()));
                            }
                            Err(error) => log::warn!("no page of keys: {error}"),
                        }
                    }
                    Some(pressed @ ("tutorial_next" | "tutorial_back" | "tutorial_leave")) => {
                        let input = match pressed {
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
                    Some("ask") => ask(state, &fields, control),
                    Some("next_waiting") => ask_next_waiting(state, control),
                    Some("dictate") => dictate(state),
                    Some("typed_word") => {
                        let window = state.borrow().wm.as_ref().and_then(told_window);
                        crate::launcher::expand(&fields, window);
                    }
                    Some("window_switcher") => toggle_switcher(state, on.clone(), control),
                    Some("power_menu") | Some("logout") => toggle_power(state, on.clone(), control),
                    Some("notification_center") => toggle_centre(state, on.clone(), control),
                    Some("control_center") => toggle_control(state, on.clone(), control),
                    Some("do_not_disturb") => {
                        let quiet = {
                            let mut state = state.borrow_mut();
                            state.notes.quiet = !state.notes.quiet;
                            state.notes.quiet
                        };
                        let said = if quiet {
                            Osd::words(icons::BELL_SLASH, "Do not disturb")
                        } else {
                            Osd::words(icons::BELL, "Notifications are shown again")
                        };
                        show_osd(state, said, control);
                    }
                    Some(
                        shot @ ("screenshot_screen" | "screenshot_window" | "screenshot_region"),
                    ) => screenshot(state, shot, control),
                    Some("record_screen") => toggle_recording(state, false, control),
                    Some("record_window") => toggle_recording(state, true, control),
                    // A part chosen by dragging: chosen as a
                    // screenshot's is, and filmed from then on (the
                    // same key, or the mark on the panel, ends it).
                    Some("record_region") => {
                        if state.borrow().recording.is_some() {
                            toggle_recording(state, false, control);
                        } else {
                            state.borrow_mut().region_for = RegionFor::Film;
                            screenshot(state, "screenshot_region", control);
                            // (No display to choose on: nothing waits.)
                            if state.borrow().region.is_none() {
                                state.borrow_mut().region_for = RegionFor::Keep;
                            }
                        }
                    }
                    Some("launch") => {
                        let field = |wanted: &str| {
                            fields
                                .iter()
                                .find(|(name, _)| name == wanted)
                                .map_or("", |(_, value)| value.as_str())
                        };
                        let run = field("run") == "true";
                        launch(state, field("text"), run, on.clone(), control);
                    }
                    // Said with a command (`gevrek notify`,
                    // `gevrek shell osd`): shown as it is said.
                    Some(said @ ("notify" | "osd")) => {
                        let field = |wanted: &str| {
                            fields
                                .iter()
                                .find(|(name, _)| name == wanted)
                                .map(|(_, value)| value.as_str())
                        };
                        if said == "notify" {
                            let title = field("title").unwrap_or_default();
                            let text = field("text").unwrap_or_default();
                            match field("from").filter(|from| !from.is_empty()) {
                                Some(from) => {
                                    note(state, from, title, text, -1, control);
                                }
                                None => tell(state, title, text, control),
                            }
                        } else {
                            let osd = Osd::said(field("text").unwrap_or_default(), field("level"));
                            show_osd(state, osd, control);
                        }
                    }
                    // The keys of an application's own shortcut: the
                    // application is told.
                    Some("app_shortcut") => {
                        let field = |wanted: &str| {
                            fields
                                .iter()
                                .find(|(name, _)| name == wanted)
                                .map_or("", |(_, value)| value.as_str())
                        };
                        if let Some(portal) = &state.borrow().portal {
                            portal.shortcut(field("app"), field("id"), field("released") == "true");
                        }
                    }
                    // Something asked of the pinned programs.
                    Some(gevrek_model::command::SHELL_PINS) => pins_asked(state, &fields, control),
                    Some(other) => key_action(state, other, control),
                    None => {}
                }
            }
            Event::Configuration(config, revision) => {
                log::debug!("the configuration of revision {revision} is taken in");
                crate::launcher::remember_by(&config.desktop.shell.launcher);
                state.borrow_mut().running = Some(((*config).clone(), revision));
                {
                    let mut state = state.borrow_mut();
                    let tell = state.link.teller();
                    crate::tutoring::welcome_if_due(&config, &mut state.welcome_asked, tell);
                    crate::tutoring::tell_news_once(state.link.teller());
                }
                // A wallpaper asked for through the portal: written
                // into the configuration that just came, and applied.
                let wanted = state.borrow_mut().wanted_wallpaper.take();
                if let Some(file) = wanted {
                    let mut changed = config.clone();
                    changed.desktop.wallpaper.image = file.to_string_lossy().into_owned();
                    // (Shown, not one of a folder's in turn.)
                    changed.desktop.wallpaper.slideshow.folder.clear();
                    state.borrow().link.send(Request::Apply {
                        config: changed,
                        base_revision: revision,
                        client_id: "gevrek-shell".to_string(),
                    });
                }
                // (The colour around the focused window as it is
                // drawn: the theme's, where the theme gives it.)
                let (red, green, blue) =
                    gevrek_model::theme::accent_of(&config.desktop.appearance, None);
                {
                    let mut state = state.borrow_mut();
                    state.own_accent = egui::Color32::from_rgb(red, green, blue);
                    // (The wallpaper's colour, where the window
                    // manager says the desktop has it, comes first.)
                    state.accent = shown_wallpaper_accent(&state).unwrap_or(state.own_accent);
                    give_colours(&mut state);
                    state.bars = config.desktop.shell.panels.clone();
                    watch_extras(&mut state);
                    let tell = state.link.teller();
                    state
                        .triggers
                        .follow(&config, move |command| tell(Request::Dispatch(command)));
                    // The icons of older programs, carried over to the
                    // tray or no longer, as the configuration has it now.
                    let wanted = crate::tray::older_wanted(
                        config
                            .desktop
                            .shell
                            .panels
                            .iter()
                            .any(|bar| bar.enabled && bar.older_tray_icons),
                        state.tray.is_some(),
                        std::env::var("DISPLAY").ok().as_deref(),
                        crate::tray::Older::found(),
                    );
                    let runs = state.older_icons.as_mut().is_some_and(|older| older.runs());
                    if wanted && !runs {
                        log::debug!("the icons of older programs are carried over to the tray");
                        state.older_icons = crate::tray::Older::start();
                    } else if !wanted && state.older_icons.is_some() {
                        log::debug!("the icons of older programs are no longer carried over");
                        state.older_icons = None;
                    }
                    // Kept still when the desktop is: the shell's own
                    // surfaces, and what applications are told.
                    state.settings.reduce_motion = config.desktop.animations.reduce_motion;
                    state.settings.animation_speed = config.desktop.animations.speed;
                    // High contrast for the desktop: the shell's own
                    // surfaces in their high-contrast colours, else
                    // as the preferences' file says.
                    state.settings.preset = if config.desktop.appearance.high_contrast {
                        gevrek_ui::theme::Preset::HighContrastDark
                    } else {
                        state.own_preset
                    };
                    // Notifications: where, how many, how long.
                    let notes = &config.desktop.shell.notifications;
                    state.notes.configure(notes);
                    state.notes_corner = notes.corner;
                    state.notes_sound = notes.sound;
                    state.night_light = config.desktop.night_light.enabled;
                    // The glass of the larger surfaces: the wallpaper
                    // blurred, read beside the shell when it is another.
                    state.glass = config.desktop.shell.glass.clone();
                    state.moving = config.desktop.animations.enabled;
                    let wallpaper = config
                        .desktop
                        .shell
                        .glass
                        .enabled
                        .then(|| config.desktop.wallpaper.of("").0)
                        .flatten();
                    if wallpaper != state.frost_of {
                        state.frost_of = wallpaper.clone();
                        match (wallpaper, state.verdicts.clone()) {
                            (Some(file), Some(sender)) => {
                                std::thread::spawn(move || {
                                    let picture = crate::frost::frosted(&file);
                                    sender.send(Message::Frost(file, picture));
                                });
                            }
                            _ => state.frost = None,
                        }
                    }
                    state.screenshots = config.desktop.shell.screenshots.clone();
                    state.hearing = crate::osd::hearing(&config.desktop.shell.dictation);
                    state.show_volume = config.desktop.shell.osd.volume;
                    state.lock_before_sleep.store(
                        config.desktop.session.lock_before_sleep,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    // Applications follow the accent too.
                    if let Some(portal) = &state.portal {
                        portal.set(look_of(&state));
                    }
                    state.link.send(Request::State);
                }
                sync_panels(state, control);
                sync_minimaps(state, control);
                zones_configured(state, control);
                // Whatever is open is drawn by the new settings at
                // once (the glass of the control centre, a colour).
                control.redraw_all();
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
                    crate::tutoring::tidy_after_a_stop(
                        &wm,
                        &mut state.tidy_asked,
                        state.link.teller(),
                    );
                    if let Some((surface, ..)) = &state.tutorial {
                        control.redraw(*surface);
                    }
                    state.windows = crate::panel::windows(&wm);
                    // (What closed is not in the person's order of
                    // the taskbar's buttons any more.)
                    let there = state.windows.clone();
                    state.task_order.retain(|window| there.contains(window));
                    let notices = crate::panel::notices(&wm);
                    // A notice that has arisen is told as a
                    // notification too; its mark on the panel stays
                    // while it holds.
                    let arisen = crate::panel::arisen(&notices, &mut state.told);
                    if *state.notices != notices {
                        state.notices = Rc::new(notices);
                    }
                    state.mode = crate::panel::mode(&wm).to_string();
                    if let Some(window) = crate::switcher::with_keyboard(&wm) {
                        state.used.note(window);
                    }
                    // The accent the desktop has from its wallpaper.
                    let from_wallpaper = crate::panel::accent(&wm)
                        .map(|(red, green, blue)| egui::Color32::from_rgb(red, green, blue));
                    if from_wallpaper != state.wallpaper_accent {
                        state.wallpaper_accent = from_wallpaper;
                        state.accent = shown_wallpaper_accent(state).unwrap_or(state.own_accent);
                        give_colours(state);
                        if let Some(portal) = &state.portal {
                            portal.set(look_of(state));
                        }
                        control.redraw_all();
                    }
                    // (The Background portal's account of who has windows.)
                    if let Some(portal) = &state.portal {
                        portal.set_apps(crate::portal::apps_of(&wm));
                    }
                    // A panel is drawn again only where what it
                    // shows is another: its display's view, or what
                    // all of them show (the notices, the keys' mode,
                    // the keyboard's layout). Every panel used to be
                    // drawn for every state, twice for each event.
                    let shows = (
                        state.notices.len(),
                        state.mode.clone(),
                        crate::panel::keyboard_layout(&wm),
                    );
                    let all = state.panel_shows.as_ref() != Some(&shows);
                    state.panel_shows = Some(shows);
                    // (Each display's as its panels find it.)
                    let views: std::collections::HashMap<String, crate::panel::View> = state
                        .outputs
                        .iter()
                        .filter_map(|output| {
                            Some((output.clone(), crate::panel::view(&wm, output)?))
                        })
                        .collect();
                    for (key, id) in &state.panels {
                        let display = crate::panel::key_display(key);
                        if all || state.panel_views.get(display) != views.get(display) {
                            control.redraw(*id);
                        }
                    }
                    state.panel_views = views;
                    // (Where a window lies on a panel that hides
                    // while it is covered: that panel looks.)
                    let covered: std::collections::HashSet<String> = state
                        .panels
                        .keys()
                        .filter(|key| {
                            let display = crate::panel::key_display(key);
                            let id = crate::panel::key_panel(key);
                            let hide = state
                                .running
                                .as_ref()
                                .and_then(|(config, _)| config.desktop.shell.panel_of(id))
                                .map_or_else(Default::default, |panel| panel.hide);
                            crate::panel::monitor_of(&wm, display).is_some_and(|(_, monitor)| {
                                crate::panel::places(&serde_json::json!({
                                    "monitors": [monitor]
                                }))
                                .into_iter()
                                .any(|(place, at)| {
                                    crate::panel::key_panel(&place) == id
                                        && crate::panel::in_the_way(&wm, display, at, hide)
                                })
                            })
                        })
                        .cloned()
                        .collect();
                    if covered != state.covered {
                        state.covered = covered;
                        for id in state.panels.values() {
                            control.redraw(*id);
                        }
                    }
                    // (What is copied does not say by whom.)
                    gevrek_system::clipboard::set_in_use(
                        &focused_window(&wm).unwrap_or_default().1,
                    );
                    state.wm = Some(wm);
                    arisen
                };
                for notice in arisen {
                    tell(state, &notice.title, &notice.text, control);
                }
                // (Which display is the primary one, and what each is
                // called besides its connector, is the state's to
                // say: a panel that is on some displays only may
                // belong elsewhere now. Nothing is done where not.)
                sync_panels(state, control);
                sync_minimaps(state, control);
            }
            // What a panel shows may have changed. (Not after every
            // event of a window: one that is dragged tells of each
            // place it passes, and the panel shows none of them.)
            Event::Runtime { kind, window, .. }
                if crate::panel::concerns(&kind, window, &state.borrow().windows) =>
            {
                let state = state.borrow();
                state.link.send(Request::State);
                // (Again a little later: the window manager's state
                // may be told before it has taken the event in. Not of a
                // canvas: that is told from the state itself.)
                let again: &[u64] = if kind == "layout.canvas_changed" {
                    &[]
                } else {
                    &[180, 400]
                };
                for after in again.iter().copied() {
                    state
                        .link
                        .send(Request::StateAfter(std::time::Duration::from_millis(after)));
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
                if let Some((_, known)) = state.running.as_mut() {
                    *known = revision;
                }
                state.link.send(Request::State);
            }
            // A change of the shell's that was not taken: said, and
            // what runs is fetched again.
            Event::Conflict(why) | Event::ApplyFailed(why) => {
                log::warn!("a change of the shell's was not kept: {why}");
                state.borrow().link.send(Request::Fetch);
                tell(state, "The change was not kept", &why, control);
            }
            // A command of the shell's that the window manager could
            // not carry out: said, not swallowed.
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
                tell(state, "That did not work", &error, control);
            }
            Event::Connected(peer) => {
                log::debug!(
                    "connected to the window manager {} at {} ({}, {})",
                    peer.version,
                    peer.address,
                    peer.backend,
                    peer.platform
                );
            }
            Event::Disconnected(why) => {
                log::debug!("the line to the window manager is down: {why}");
            }
            _ => {}
        }
    }
}

use crate::notifications::{height as notes_height, NOTE_WIDTH};

/// An application asks something through the portal.
fn from_portal(state: &Rc<RefCell<State>>, asked: crate::portal::Asked, control: &mut Control) {
    use crate::portal::Asked;
    match asked {
        // A notification: on the same cards as any other. Sent again
        // under its key, it takes the place of the one before.
        Asked::Notify {
            key,
            app,
            title,
            body,
            urgency,
            buttons,
            default_action,
            picture,
        } => {
            let replaces = state.borrow().portal_notes.get(&key).copied().unwrap_or(0);
            // As the notification service takes them: a key, its
            // words, the next key; a press on the card is "default".
            let mut actions = Vec::new();
            if default_action.is_some() {
                actions.extend(["default".to_string(), String::new()]);
            }
            for (action, label) in buttons {
                actions.extend([action, label]);
            }
            let (answer, number) = std::sync::mpsc::channel();
            from_bus(
                state,
                FromBus::Notify {
                    app: app.clone(),
                    replaces,
                    summary: title,
                    body,
                    actions,
                    urgency,
                    expire_ms: -1,
                    picture,
                    silent: false,
                    sound: None,
                    entry: None,
                    answer,
                },
                control,
            );
            if let Ok(id) = number.try_recv() {
                let mut state = state.borrow_mut();
                // (Not without end: an application that never takes
                // its notifications back.)
                if state.portal_notes.len() > 500 {
                    // Those that are shown are kept: a press on one
                    // still reaches its application. (All were
                    // forgotten at once, the shown ones too.)
                    let shown: std::collections::HashSet<u32> =
                        state.notes.shown().iter().map(|note| note.id).collect();
                    state.portal_notes.retain(|_, id| shown.contains(id));
                    state.portal_ids.retain(|id, _| shown.contains(id));
                }
                // The application's own name for it is what follows
                // its id in the key.
                let name = key
                    .split_once('\n')
                    .map_or("", |(_, name)| name)
                    .to_string();
                state.portal_notes.insert(key, id);
                state.portal_ids.insert(id, (app, name, default_action));
            }
        }
        Asked::Withdraw(key) => {
            let known = state.borrow_mut().portal_notes.remove(&key);
            if let Some(id) = known {
                state.borrow_mut().portal_ids.remove(&id);
                from_bus(state, FromBus::Close(id), control);
            }
        }
        // The screen kept awake, by whoever asks.
        Asked::Awake(asker, asks) => {
            let mut state = state.borrow_mut();
            if state.awake.is_none() && asks {
                match crate::inhibit::start() {
                    Ok(awake) => state.awake = Some(awake),
                    Err(error) => log::warn!("the screen is not kept awake: {error}"),
                }
            }
            if let Some(awake) = state.awake.as_mut() {
                awake.set(&asker, asks);
            }
        }
        // Screen sharing: the user chooses what, or refuses.
        Asked::Share(ask) => open_share(state, ask, control),
        // A picture of the screen, or a colour picked from it.
        Asked::Picture(ask) => picture_asked(state, ask, control),
        Asked::Colour(ask) => choose_for(state, RegionFor::Colour(ask.answer), control),
        // The pointer and the keyboard: the user allows it, or not.
        Asked::Control(ask) => open_control(state, ask, control),
        // An application's own keys.
        Asked::Shortcuts(ask) => open_shortcuts(state, ask, control),
        Asked::ShortcutsList(ask) => {
            let bound =
                state.borrow().running.as_ref().map(|(config, _)| {
                    crate::app_shortcuts::bound(&config.desktop.bindings, &ask.app)
                });
            let _ = ask.answer.send_blocking(Some(bound.unwrap_or_default()));
        }
        Asked::ShortcutsConfigure => crate::control::open_studio("bindings"),
        // Its application is done with it.
        Asked::ShareEnd(session) => {
            let mut state = state.borrow_mut();
            state.casts.remove(&session);
            if state
                .share
                .as_ref()
                .is_some_and(|share| share.ask.session == session)
            {
                if let Some(share) = state.share.take() {
                    let _ = share.ask.answer.send_blocking(None);
                    control.close(share.surface);
                }
            }
        }
        // The wallpaper: the running configuration is asked for, and
        // changed when it comes (`Event::Configuration`).
        Asked::Wallpaper(file) => {
            let mut state = state.borrow_mut();
            state.wanted_wallpaper = Some(file);
            state.link.send(Request::Fetch);
        }
    }
}

/// A notification arrived, or its sender took one back.
fn from_bus(state: &Rc<RefCell<State>>, message: FromBus, control: &mut Control) {
    {
        let mut state = state.borrow_mut();
        match message {
            FromBus::Notify {
                app,
                replaces,
                summary,
                body,
                actions,
                urgency,
                expire_ms,
                picture,
                silent,
                sound,
                entry,
                answer,
            } => {
                let names = [app.as_str(), entry.as_deref().unwrap_or_default()];
                let rule = state.notes.rule_for(&names);
                if crate::notifications::is_heard(
                    state.notes_sound,
                    silent,
                    state.notes.quiet,
                    urgency,
                    &rule,
                ) {
                    gevrek_system::sound::play_event(sound.as_deref());
                }
                let id = state.notes.push(
                    &app,
                    replaces,
                    &summary,
                    &body,
                    &actions,
                    urgency,
                    expire_ms,
                    Instant::now(),
                    &rule,
                );
                let _ = answer.send(id);
                let plain = crate::notifications::plain(&body);
                if let Some(command) = state.triggers.notified(&app, &summary, &plain) {
                    state.link.send(Request::Dispatch(command));
                }
                // (After the answer: reading an icon takes a moment.)
                if let Some(pixels) = picture.and_then(crate::notifications::pixels_of) {
                    state.notes.set_picture(id, pixels);
                }
            }
            FromBus::Close(id) => {
                if state.notes.remove(id) {
                    if let Some(to_bus) = &state.to_bus {
                        let _ = to_bus.send(ToBus::Closed(id, Gone::Closed));
                    }
                }
            }
        }
    }
    show_notes(state, control);
}
