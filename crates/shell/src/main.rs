//! gevrek-shell: what a desktop has around its windows.
//!
//! One program for all of it, started with the session. It listens to the
//! window manager: a key bound to a shell action (`{"command": "shell",
//! "action": "launcher"}`, Super+D in the standard keys) arrives here as
//! an event and opens the surface that does it.
//!
//! The panel is the same on every system ([`panel`]: what it shows, which
//! events change that, the drawing of its modules), on the surfaces of
//! the system's host (`gevrek_shellkit::host`). So are the launcher
//! ([`launcher`]: what it lists and how it is drawn), the notifications
//! with their history ([`notifications`]: the stack and its drawing), the
//! on-screen display ([`osd`]) and the power menu ([`power`]). What
//! differs is where they come from and who carries them out: on Linux
//! programs send notifications over the session's bus and the login
//! service ends the session; on Windows the notifications are gevrek's
//! own and the system's calls end the session. Linux has the clipboard,
//! screenshots, the portal and the authentication agent besides (the
//! `linux` half below); Windows has the list of shortcuts as a surface
//! ([`shortcuts`], [`windows`]).

// Each system's half uses its part of the panel's code (who keeps the
// panel's room differs between them), and the tests use all of it: what
// one half leaves unused is not dead.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod panel;

#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg(target_os = "linux")]
mod accessible;
#[cfg(target_os = "linux")]
mod activate;
#[cfg(target_os = "linux")]
mod clipboard;
// The control centre is the same on both; what it asks is carried out by
// each system's half.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
mod control;
// The tutorial's card. (Drawn here; put on a surface by each system's
// half as that is written.)
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod coach;
mod confetti;
mod frost;
#[cfg(target_os = "linux")]
mod inhibit;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod launcher;
mod layout_picker;
#[cfg(target_os = "linux")]
mod media;
mod surface;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod tutoring;
// (On Windows: the keyboard's own keys for what plays.)
#[cfg(any(windows, target_os = "macos"))]
#[path = "media_keys.rs"]
mod media;
// The stack is the same on both; the service on the bus is Linux's.
#[cfg(target_os = "linux")]
mod app_shortcuts;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod notifications;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod osd;
mod patience;
#[cfg(target_os = "linux")]
mod polkit;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod power;
// The menus a panel opens next to itself, the same on every system.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod canvas_map;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod panel_menus;
mod programs;
mod questions;
mod remote_windows;
// The programs pinned to the panels, the same on every system; each
// system's half starts them.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod pins;
// The display's own corners rounded, the same on every system.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod screen_corners;
// What the taskbar's buttons hear of their programs besides their windows.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod lively;
// What the panel's later modules show, looked at beside the shell.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod extras;
mod live;
// The session's and the system's bus, waited on from the shell's threads.
#[cfg(target_os = "linux")]
mod bus;
#[cfg(target_os = "linux")]
mod record;
#[cfg(target_os = "linux")]
mod remote;
#[cfg(target_os = "linux")]
mod screencast;
#[cfg(target_os = "linux")]
mod screenshot;
#[cfg(target_os = "linux")]
mod sleep;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod switcher;
#[cfg(target_os = "linux")]
mod thumbs;
// What the tray shows is the same wherever it is drawn; the tray on the
// bus is Linux's.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod tray;
// Which icons of the tray stand on the panel: the same on both systems.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod tray_choice;
// What the automation graph waits for: on every system.
mod triggers;
// Shown by the shell on Windows; on Linux the settings program's window
// is still the list, and only the tests use this.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod shortcuts;
// The overview of every workspace, where the shell draws it (a
// compositor shows the workspaces themselves).
// The zones of the desktop: containers that hold its icons.
#[cfg(any(windows, target_os = "macos"))]
mod overview;
#[cfg(any(windows, target_os = "macos"))]
mod windows;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod zones;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn main() {
    eprintln!("gevrek-shell runs on Linux and on Windows.");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::run()
}

#[cfg(any(windows, target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    windows::run()
}

#[cfg(target_os = "linux")]
mod linux {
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
        /// The first check waits for something that is not typed (it
        /// said so, and asked nothing yet): a password may be given
        /// meanwhile, to a check beside it.
        fn may_go_beside(&self) -> bool {
            self.first
                && !self.beside
                && !self.was_asked
                && self.asked.is_none()
                && !self.said.is_empty()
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
        /// What keeps the rows beside a display's notch free where no
        /// panel stands there, by its name, and how high it was made.
        notch_strips: std::collections::HashMap<String, (u32, SurfaceId)>,
        panel_made: std::collections::HashMap<
            String,
            (gevrek_model::settings::PanelEdge, u32, u32, bool, u32),
        >,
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
                    let now = crate::panel::SystemView::read_with(
                        known.as_ref().filter(|_| !network_due),
                    );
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
                            state.frost =
                                picture.map(|picture| (stamp, std::sync::Arc::new(picture)));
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
                    Message::NotStarted(problem) => {
                        tell(&listening, "Not started", &problem, control)
                    }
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
                            switcher.thumbs =
                                thumbs.into_iter().map(|thumb| (thumb, None)).collect();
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
                                log::debug!(
                                    "polkit asked about a request that is not shown any more"
                                );
                                let _ = answer.send(None);
                            }
                        }
                    }
                    Message::AuthSays { cookie, text } => {
                        let mut state = listening.borrow_mut();
                        if let Some(auth) =
                            state.auth.as_mut().filter(|auth| auth.ask.cookie == cookie)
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
                        tutorial_do(state, todo);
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
                        Some("welcome") => {
                            crate::tutoring::open_welcome(state.borrow().link.teller())
                        }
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
                            tutorial_do(state, todo);
                        }
                        Some("ask") => ask(state, &fields, control),
                        Some("next_waiting") => ask_next_waiting(state, control),
                        Some("dictate") => dictate(state),
                        Some("typed_word") => {
                            let window = state.borrow().wm.as_ref().and_then(told_window);
                            crate::launcher::expand(&fields, window);
                        }
                        Some("window_switcher") => toggle_switcher(state, on.clone(), control),
                        Some("power_menu") | Some("logout") => {
                            toggle_power(state, on.clone(), control)
                        }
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
                            shot
                            @ ("screenshot_screen" | "screenshot_window" | "screenshot_region"),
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
                                let osd =
                                    Osd::said(field("text").unwrap_or_default(), field("level"));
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
                                portal.shortcut(
                                    field("app"),
                                    field("id"),
                                    field("released") == "true",
                                );
                            }
                        }
                        // Something asked of the pinned programs.
                        Some(gevrek_model::command::SHELL_PINS) => {
                            pins_asked(state, &fields, control)
                        }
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
                            state.accent =
                                shown_wallpaper_accent(state).unwrap_or(state.own_accent);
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
                                crate::panel::monitor_of(&wm, display).is_some_and(
                                    |(_, monitor)| {
                                        crate::panel::places(&serde_json::json!({
                                            "monitors": [monitor]
                                        }))
                                        .into_iter()
                                        .any(
                                            |(place, at)| {
                                                crate::panel::key_panel(&place) == id
                                                    && crate::panel::in_the_way(
                                                        &wm, display, at, hide,
                                                    )
                                            },
                                        )
                                    },
                                )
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
                    // may be told before it has taken the event in.)
                    for after in [180, 400] {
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

    /// Look at what the panels' later modules show (the machine's load,
    /// what is playing, what a panel's own program writes) for as long as
    /// a panel shows it, beside the shell; started anew when the panels
    /// want something else of it, and not at all while they want nothing.
    fn watch_extras(state: &mut State) {
        let Some(wanted) = crate::panel::extras_to_watch(&state.bars, state.extras_watch.as_ref())
        else {
            return;
        };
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
        if !wanted.media {
            state.panel_playing = None;
        }
        let Some(sender) = state.extras_sender.clone() else {
            return;
        };
        let mut said: Option<Option<(String, bool)>> = None;
        state.extras_watch = crate::extras::watch(wanted, move |news| {
            if news == crate::extras::News::MediaDue {
                // Asked here, beside the shell, and told when another.
                let now = crate::media::playing().map(|playing| (playing.line(), playing.playing));
                if said.as_ref() != Some(&now) {
                    said = Some(now.clone());
                    sender.send(Message::PanelPlaying(now));
                }
            } else {
                sender.send(Message::Extra(news));
            }
        });
    }

    /// The display of this name, as a configuration can name it: with
    /// what the window manager tells of it (its connector, whether it is
    /// the primary one) where that is known.
    fn display_of(state: &State, name: &str) -> gevrek_model::settings::DisplayRef {
        let known = state.wm.as_ref().and_then(|wm| {
            crate::panel::monitor_of(wm, name).map(|(index, monitor)| {
                gevrek_model::settings::DisplayRef::of_state(monitor, Some(index))
            })
        });
        let mut display = known.unwrap_or_default();
        if !display.is_called(name) {
            display.names.push(name.to_string());
        }
        display
    }

    /// The notch of the display of this name, as the window manager tells.
    fn notch_on(state: &State, name: &str) -> Option<crate::panel::Notch> {
        let (_, monitor) = crate::panel::monitor_of(state.wm.as_ref()?, name)?;
        crate::panel::notch_of(monitor)
    }

    /// The panel that stands beside that notch, if one is to.
    fn beside_notch<'a>(
        state: &'a State,
        name: &str,
    ) -> Option<&'a gevrek_model::settings::PanelProfile> {
        let display = display_of(state, name);
        gevrek_model::settings::PanelProfile::beside_notch(
            state.bars.iter().filter(|bar| bar.is_on(&display)),
        )
    }

    /// Bring the panels in line with the displays and the configuration:
    /// each panel that is switched on, on each display it is on, at the
    /// place the configuration gives it.
    fn sync_panels(state: &Rc<RefCell<State>>, control: &mut Control) {
        let mut shared = state.borrow_mut();
        let shared = &mut *shared;
        // What is wanted: the key of each panel on each display, and how
        // its surface is made.
        let mut wanted: Vec<(String, String, gevrek_model::settings::PanelProfile)> = Vec::new();
        // The displays whose rows beside the notch no panel is to stand in,
        // and how many those are: every surface stays below them.
        let mut strips: std::collections::HashMap<String, u32> = Default::default();
        if shared.with_panel {
            for output in &shared.outputs {
                let display = display_of(shared, output);
                let notch = notch_on(shared, output);
                let beside = beside_notch(shared, output).map(|bar| bar.id.clone());
                if let (Some(notch), None) = (notch, &beside) {
                    strips.insert(output.clone(), notch.height);
                }
                for bar in shared.bars.iter().filter(|bar| bar.is_on(&display)) {
                    wanted.push((
                        crate::panel::key(output, &bar.id),
                        output.clone(),
                        match notch {
                            Some(notch) if beside.as_ref() == Some(&bar.id) => {
                                bar.at_notch(notch.height)
                            }
                            _ => bar.clone(),
                        },
                    ));
                }
            }
        }
        // (Which programs play, for the taskbars' buttons, while a panel has
        // a taskbar.)
        if let Some(sender) = shared.verdicts.clone() {
            let taskbar = wanted
                .iter()
                .any(|(_, _, bar)| bar.shows(gevrek_model::settings::PanelModule::Taskbar));
            crate::lively::watch_sounds(taskbar, move |sounds| {
                sender.send(Message::Sounding(sounds));
            });
        }
        // The strips beside the notches. (The compositor places what keeps
        // room in the order it came: where a strip comes or goes, the
        // panels of that display are made anew after it.)
        let names: std::collections::HashSet<String> = strips
            .keys()
            .chain(shared.notch_strips.keys())
            .cloned()
            .collect();
        let mut fresh_strips: Vec<(String, u32)> = Vec::new();
        for name in names {
            let height = strips.get(&name).copied();
            if shared.notch_strips.get(&name).map(|(made, _)| *made) == height {
                continue;
            }
            if let Some((_, id)) = shared.notch_strips.remove(&name) {
                control.close(id);
            }
            shared
                .panel_made
                .retain(|key, _| crate::panel::key_display(key) != name);
            fresh_strips.extend(height.map(|height| (name, height)));
        }
        // What is open and not wanted any more, or wanted at another
        // place (another edge, another height): its surface goes. (One
        // panel's, not all of them: the others stay as they are.)
        // (The shell's shadow: a panel that casts it has room for it.)
        let shadow = shared
            .running
            .as_ref()
            .map(|(config, _)| config.desktop.shell.shadow.clone());
        let gone: Vec<String> = shared
            .panels
            .keys()
            .filter(|key| {
                let made = shared.panel_made.get(*key);
                !wanted.iter().any(|(wanted, _, bar)| {
                    wanted == *key && made == Some(&crate::panel::geometry(bar, shadow.as_ref()))
                })
            })
            .cloned()
            .collect();
        for key in gone {
            if let Some(id) = shared.panels.remove(&key) {
                log::debug!(
                    "the panel {:?} of {} is closed: it is to be elsewhere, or not there",
                    crate::panel::key_panel(&key),
                    crate::panel::key_display(&key)
                );
                control.close(id);
            }
            shared.numbers.borrow_mut().forget(&key);
            if shared.panel_keys.as_deref() == Some(key.as_str()) {
                shared.panel_keys = None;
            }
            shared.panel_made.remove(&key);
        }
        for (name, height) in fresh_strips {
            let place =
                Place::reserved_strip("gevrek-notch", Edge::Top, height, Some(name.clone()));
            let id = control.open(place, |_, _| Flow::Continue);
            control.reach(id, Vec::new());
            log::debug!("no panel stands beside the notch of {name}: {height} rows are kept free");
            shared.notch_strips.insert(name, (height, id));
        }
        for (key, name, bar) in wanted {
            if shared.panels.contains_key(&key) {
                continue;
            }
            let (edge, height, margin, floating, overhang) =
                crate::panel::geometry(&bar, shadow.as_ref());
            let place = Place {
                name: "gevrek-panel".to_string(),
                edge: match edge {
                    gevrek_model::settings::PanelEdge::Top => Edge::Top,
                    gevrek_model::settings::PanelEdge::Bottom => Edge::Bottom,
                    gevrek_model::settings::PanelEdge::Left => Edge::Left,
                    gevrek_model::settings::PanelEdge::Right => Edge::Right,
                },
                level: Level::Above,
                // (Down a side, `height` is how wide the panel is, and
                // it is as high as the display.)
                width: if edge.is_upright() { height } else { 0 },
                height: if edge.is_upright() { 0 } else { height },
                // Windows keep clear of it, unless it floats over them.
                reserve: !floating,
                overhang,
                keyboard: Keyboard::Never,
                margin: margin as i32,
                output: Some(name.clone()),
            };
            log::debug!("the panel {:?} is opened on {name}", bar.id);
            let drawn = Rc::clone(state);
            let own = key.clone();
            let mut fonts = false;
            // What the wheel has turned over this panel and not yet
            // been counted for.
            let mut wheel = crate::panel::Wheel::default();
            // Its hint, and the parts of its surface the pointer reaches,
            // as they were told to the compositor the last time.
            let mut hints = crate::panel::Hints::default();
            let mut reach: Vec<egui::Rect> = Vec::new();
            // Whether it is out of sight, and what is soft behind it.
            let mut hiding = crate::panel::Hiding::default();
            let mut soft: Vec<gevrek_shellkit::look::BlurRegion> = Vec::new();
            // What other programs drag over it (to be pinned).
            let mut drops = crate::pins::Drops::default();
            let id = control.open(place, move |ui, control| {
                draw_panel(
                    &drawn,
                    &own,
                    ui,
                    &mut fonts,
                    &mut wheel,
                    &mut hints,
                    &mut reach,
                    (&mut hiding, &mut soft, &mut drops),
                    control,
                )
            });
            control.accept_drops(id, Some(crate::pins::PANEL_DROPS));
            shared
                .panel_made
                .insert(key.clone(), crate::panel::geometry(&bar, shadow.as_ref()));
            shared.panels.insert(key, id);
        }
        // The displays' own corners, rounded as it says (none: as they are).
        let radius = shared.running.as_ref().map_or(0, |(config, _)| {
            crate::screen_corners::radius_of(&config.desktop.shell)
        });
        let outputs = if radius == 0 {
            Vec::new()
        } else {
            shared.outputs.clone()
        };
        shared.screen_corners.retain(|output, (made, surfaces)| {
            let same = *made == radius && outputs.contains(output);
            if !same {
                for surface in surfaces.iter() {
                    control.close(*surface);
                }
            }
            same
        });
        for output in outputs {
            if shared.screen_corners.contains_key(&output) {
                continue;
            }
            let surfaces = crate::screen_corners::CORNERS
                .iter()
                .map(|corner| {
                    let corner = *corner;
                    let place =
                        crate::screen_corners::place_of(corner, radius, Some(output.clone()));
                    control.open(place, move |ui, _| {
                        crate::screen_corners::draw(ui, corner);
                        Flow::Continue
                    })
                })
                .collect();
            log::debug!("the corners of {output} are rounded, {radius} points");
            shared.screen_corners.insert(output, (radius, surfaces));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_panel(
        shared: &Rc<RefCell<State>>,
        panel_key: &str,
        ui: &mut egui::Ui,
        fonts: &mut bool,
        wheel: &mut crate::panel::Wheel,
        hints: &mut crate::panel::Hints<SurfaceId>,
        reach: &mut Vec<egui::Rect>,
        (hiding, soft, drops): (
            &mut crate::panel::Hiding,
            &mut Vec<gevrek_shellkit::look::BlurRegion>,
            &mut crate::pins::Drops,
        ),
        control: &mut Control,
    ) -> Flow {
        // (The display's name, and this panel's id there.)
        let output = crate::panel::key_display(panel_key);
        let context = ui.ctx().clone();
        let state = shared.borrow();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
            *fonts = true;
        }
        // (As the configuration has it now. Taken off this display
        // meanwhile: its surface is closed when the panels are brought
        // in line.)
        let Some(bar) = crate::panel::bar_on(
            &state.bars,
            crate::panel::key_panel(panel_key),
            output,
            &display_of(&state, output),
        )
        .cloned() else {
            return Flow::Continue;
        };
        // Beside the display's notch: as high as that, and nothing of it
        // under the camera.
        let notch = notch_on(&state, output)
            .filter(|_| beside_notch(&state, output).is_some_and(|beside| beside.id == bar.id));
        let camera = notch.map(|notch| {
            let display = display_of(&state, output);
            let on_it = state.bars.iter().filter(|bar| bar.is_on(&display));
            let begins = crate::panel::begins_at(on_it, &bar.id);
            (notch.from - begins, notch.to - begins)
        });
        let bar = match notch {
            Some(notch) => bar.at_notch(notch.height),
            None => bar,
        };
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        // A panel that is out of sight at times: in sight while the
        // pointer is on it or a menu of a panel is open, and for a while
        // after; out of sight, nothing is drawn, and the pointer reaches
        // only a strip of its surface at the display's edge (what is
        // under the rest gets its clicks).
        {
            let menu_open = state
                .menu
                .as_ref()
                .is_some_and(|(_, _, alive)| alive.strong_count() > 0);
            let held = context.input(|input| input.pointer.has_pointer()) || menu_open;
            // Over everything, full-screen windows too, while a menu of a
            // panel or the control centre is open; back after.
            let raise = menu_open || state.control_centre.is_some();
            if raise != hiding.raised {
                if let Some(panel) = state.panels.get(panel_key) {
                    hiding.raised = raise;
                    control.set_level(*panel, if raise { Level::Overlay } else { Level::Above });
                }
            }
            hiding.speed = Some(state.settings.animation_speed);
            let (in_sight, again) = hiding.step(
                bar.hide,
                state.covered.contains(panel_key),
                held,
                state.settings.reduce_motion,
                std::time::Instant::now(),
            );
            if let Some(again) = again {
                context.request_repaint_after(again);
            }
            if !in_sight {
                let strip = vec![crate::panel::hidden_reach(context.content_rect(), bar.edge)];
                if *reach != strip {
                    *reach = strip;
                    if let Some(panel) = state.panels.get(panel_key) {
                        control.reach(*panel, reach.clone());
                        if !soft.is_empty() {
                            soft.clear();
                            control.set_blur_regions(*panel, &[]);
                        }
                    }
                    log::debug!("the panel {:?} of {output} goes out of sight", bar.id);
                }
                crate::panel::draw_nothing(ui);
                return Flow::Continue;
            }
        }
        let mut view = state
            .wm
            .as_ref()
            .and_then(|wm| crate::panel::view(wm, output))
            .unwrap_or_default();
        view.camera = camera;
        // The programs pinned to this panel, its windows' programs, and
        // the order the person put the taskbar's buttons in. (Pins
        // another wrote meanwhile: every panel is drawn again.)
        let pins_list = crate::panel::pins_list(&bar, output);
        let (pinned, order, fresh) = state.pins.borrow_mut().with_installed(|board, apps| {
            let fresh = board.fresh();
            board.mark(&mut view.tasks, apps);
            board.mark(&mut view.all_tasks, apps);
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
            // (A program started from its pin whose window came is no
            // longer shown starting.)
            let settled = board.settle(&view.all_tasks);
            if board.anything_starting() {
                context.request_repaint_after(std::time::Duration::from_secs(1));
            }
            (
                board.shown(&pins_list, apps),
                board.order().to_vec(),
                fresh || settled,
            )
        });
        if fresh {
            for id in state.panels.values() {
                control.redraw(*id);
            }
        }
        let pins_locked = state.pins.borrow().locked(&pins_list);
        let numbers = numbers_shown(&state);
        let keys = state.panel_keys.as_deref() == Some(panel_key);
        // What another program drags over the panel, or let go on it.
        let surface = state.panels.get(panel_key).copied();
        let dropped = surface.and_then(|surface| drops.take(control.drag_events(surface)));
        let drop_over = drops.over;
        let keyboard = state.wm.as_ref().and_then(crate::panel::keyboard_layout);
        let ringed = state.ringed == Some(crate::tutoring::PANEL)
            && ring_display(state.wm.as_ref(), &state.facts.display)
                .0
                .is_none_or(|on| on == output);
        crate::coach::mark(ui.ctx(), ringed.then_some(state.accent));
        let asked = crate::panel::draw(
            ui,
            &crate::panel::Shown {
                bar: &bar,
                shadow: state
                    .running
                    .as_ref()
                    .map(|(config, _)| &config.desktop.shell.shadow),
                icon_tint: state
                    .running
                    .as_ref()
                    .map(|(config, _)| &config.desktop.shell.icon_tint)
                    .filter(|tint| tint.enabled),
                view: &view,
                accent: state.accent,
                quiet: state.notes.quiet,
                notices: state.notices.len(),
                mode: &state.mode,
                recording: state.recording.is_some(),
                privacy: state
                    .running
                    .as_ref()
                    .map(|(config, _)| &config.desktop.shell.privacy)
                    .filter(|mark| mark.enabled),
                sharing: !state.casts.is_empty(),
                output: panel_key,
                tray: &state.tray_items,
                system: &state.system,
                keyboard: keyboard.as_ref(),
                extras: &crate::panel::Extras {
                    remote: state.remote_windows,
                    programs: crate::programs::all(state.wm.as_ref(), &state.beacon),
                    ..crate::panel::extras_of(
                        state.load,
                        state.gpu,
                        state.panel_playing.clone(),
                        &state.custom,
                        &bar.id,
                    )
                },
                slide: hiding.slide(std::time::Instant::now()),
                editing: state.arranging.as_deref() == Some(bar.id.as_str()),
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
        state.numbers.borrow_mut().drew(
            panel_key,
            &pins_list,
            view.focused,
            asked.numbered.clone(),
        );
        // A module was taken and put down elsewhere on the panel, or onto
        // another (it joins that one's group): kept in the configuration.
        let placed = asked
            .module_moved
            .map(|moved| (moved, false))
            .or(asked.module_grouped.map(|grouped| (grouped, true)));
        if let (Some(((from, to), onto)), Some((config, revision))) =
            (placed, state.running.clone())
        {
            let mut changed = config;
            let moved = changed
                .desktop
                .shell
                .panel_of_mut(&bar.id)
                .is_some_and(|own| {
                    if onto {
                        own.group_onto(from, to)
                    } else {
                        own.move_module(from, to)
                    }
                });
            if moved {
                state.link.send(Request::Apply {
                    config: Box::new(changed),
                    base_revision: revision,
                    client_id: "gevrek-shell".to_string(),
                });
            }
        }
        // What is playing was pressed; the panel's own words were; the
        // middle button on a window's button closes the window.
        crate::panel::carry_out(&asked, &bar, |command| {
            state.link.send(Request::Dispatch(command));
        });
        // The parts of the surface that are the panel: the pointer
        // reaches those, and what is under the rest gets its clicks.
        if !asked.reach.is_empty() && asked.reach != *reach {
            *reach = asked.reach.clone();
            if let Some(panel) = state.panels.get(panel_key) {
                control.reach(*panel, reach.clone());
            }
        }
        // What is behind the panel is shown soft, where it is to be and
        // the compositor can do it (told when it is other parts).
        if let Some(panel) = state.panels.get(panel_key) {
            let wanted = crate::panel::soft_parts(&bar, &asked.reach, control.blur_available());
            if wanted != *soft {
                control.set_blur_regions(*panel, &wanted);
                *soft = wanted;
            }
        }
        // The word about what the pointer rests on, on a surface of its
        // own: under the panel, or over it when the panel is at the
        // bottom (the compositor finds the side that has room).
        {
            use crate::panel::HintStep;
            // (While a menu of the panel is open nothing is said about
            // what the pointer rests on: the word would lie over the menu.)
            let menu_open = state
                .menu
                .as_ref()
                .is_some_and(|(_, _, alive)| alive.strong_count() > 0);
            // (Nor in the pass a menu is asked for, by the other button
            // on a window's button or a press on anything else: the menu
            // opens below, and the panel may not be drawn again before
            // the pointer moves. The picture of the window stayed up
            // over the menu until then.)
            let menu_asked = asked.task_actions.is_some()
                || asked.task_menu.is_some()
                || asked.layout_menu.is_some()
                || asked.notices.is_some()
                || asked.sound_menu.is_some()
                || asked.panel_menu.is_some()
                || asked.calendar.is_some()
                || asked.privacy_menu.is_some()
                || asked.remote_menu.is_some();
            let wanted = asked
                .hint
                .as_ref()
                .filter(|_| !menu_open && !menu_asked)
                .map(|(_, words)| words.as_str());
            match hints.step(wanted, std::time::Instant::now()) {
                HintStep::Nothing => {}
                HintStep::Close(surface) => control.close(surface),
                HintStep::Wait(long) => context.request_repaint_after(long),
                HintStep::Open(before) => {
                    if let Some(surface) = before {
                        control.close(surface);
                    }
                    if let (Some((anchor, words)), Some(panel)) =
                        (asked.hint.clone(), state.panels.get(panel_key))
                    {
                        // The hint of a window's button has the window's
                        // picture over its title: taken now, beside the
                        // shell (the compositor is asked for the pictures
                        // of the windows, and the one with this title is
                        // its), and shown when it is there.
                        let of_window = asked
                            .over_task
                            .filter(|(button, _)| *button == anchor)
                            .map(|(_, window)| window);
                        if let (Some(window), Some(sender)) = (of_window, state.verdicts.clone()) {
                            let title = view
                                .tasks
                                .iter()
                                .find(|task| task.id == window)
                                .map(|task| task.title.clone())
                                .unwrap_or_default();
                            let _ = std::thread::Builder::new()
                                .name("gevrek-thumbs".to_string())
                                .spawn(move || {
                                    let found = crate::thumbs::take_all(420)
                                        .into_iter()
                                        .find(|thumb| thumb.title == title && thumb.width > 0);
                                    if let Some(picture) = found {
                                        sender.send(Message::Preview(window, picture));
                                    }
                                });
                        }
                        let size = match of_window {
                            Some(_) => crate::panel::task_hint_size(ui, &words),
                            None => crate::panel::hint_size(ui, &words),
                        };
                        let pictured = Rc::clone(shared);
                        let mut shown_picture: Option<(u64, egui::TextureHandle)> = None;
                        let look = bar.clone();
                        let said = words.clone();
                        let mut fonts = false;
                        let settings = state.settings.clone();
                        let beside = bar.edge.is_upright();
                        let surface = control.hint(*panel, anchor, size, beside, move |ui, _| {
                            if !fonts {
                                theme::install_fonts_for(
                                    ui.ctx(),
                                    &settings,
                                    gevrek_ui::fonts::Area::Panel,
                                );
                                fonts = true;
                            }
                            let Some(window) = of_window else {
                                crate::panel::draw_hint(ui, &look, &said);
                                return Flow::Continue;
                            };
                            if let Ok(state) = pictured.try_borrow() {
                                if let Some((stamp, picture)) = state.previews.get(&window) {
                                    if shown_picture.as_ref().map(|(known, _)| *known)
                                        != Some(*stamp)
                                    {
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
                            crate::panel::draw_task_hint(
                                ui,
                                &look,
                                &said,
                                shown_picture.as_ref().map(|(_, picture)| picture),
                            );
                            Flow::Continue
                        });
                        state.task_hint.set(of_window.map(|_| surface));
                        hints.shown = Some((surface, words));
                    }
                }
            }
        }
        // Louder, quieter or muted: done off this thread, and what the
        // sound is afterwards comes back as the others' news does.
        if let (Some(ask), Some(sender)) = (asked.sound, state.verdicts.clone()) {
            std::thread::spawn(move || {
                use gevrek_system::sound::{self, Device};
                match ask {
                    crate::panel::SoundAsk::Step(by) => sound::change(Device::Speaker, by),
                    crate::panel::SoundAsk::Mute => sound::toggle_mute(Device::Speaker),
                };
                sender.send(Message::System(crate::panel::SystemView::read()));
            });
        }
        // The wheel over the brightness.
        if let (Some(by), Some(sender)) = (asked.brightness, state.verdicts.clone()) {
            std::thread::spawn(move || {
                gevrek_system::brightness::change(by);
                sender.send(Message::System(crate::panel::SystemView::read()));
            });
        }
        // The recording's mark: the recording ends (as its key ends it).
        let end_recording = asked.end_recording;
        let end_sharing = asked.end_sharing;
        let share_other = asked.share_other;
        // What presses and the wheel were set to do (`presses`).
        // (What of it is the shell's comes back to it, and opens on this
        // panel's display.)
        for command in &asked.run {
            asking_from(&state, output, command);
            state.link.send(Request::Dispatch(command.clone()));
        }
        // The keyboard's layout: on to the next one, or back.
        if let Some(next) = asked.keyboard {
            state
                .link
                .send(Request::Dispatch(crate::panel::switch_keyboard_layout(
                    next,
                )));
        }
        // A button of the taskbar: to that window.
        if let Some(id) = asked.go {
            state.link.send(Request::Dispatch(
                serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": id}})
                    .to_string(),
            ));
        }
        // The taskbar's own button: whose windows it has. Kept in the
        // configuration, so it is the same after gevrek is started again.
        if let Some(all) = asked.all_tasks {
            if let Some((config, revision)) = state.running.clone() {
                let mut changed = config;
                if let Some(own) = changed.desktop.shell.panel_of_mut(&bar.id) {
                    own.tasks_of_all_workspaces = all;
                }
                state.link.send(Request::Apply {
                    config: Box::new(changed),
                    base_revision: revision,
                    client_id: "gevrek-shell".to_string(),
                });
            }
        }
        // By the display and the workspace's name there, not by its place
        // among the tabs: a place that is stale by the time the window
        // manager hears of it would name another workspace, or make one.
        let show = asked
            .show
            .and_then(|index| crate::panel::show_tab(&view, index));
        // A right-click on a workspace's tab: its new name is asked for.
        let rename = asked
            .rename
            .and_then(|index| view.tabs.get(index))
            .map(|tab| (view.place.clone(), tab.name.clone(), tab.label.clone()));
        let wanted = asked
            .layout_menu
            .map(|anchor| (Menu::Layouts, anchor))
            .or(asked.notices.map(|anchor| (Menu::Notices, anchor)))
            .or(asked.sound_menu.map(|anchor| (Menu::Sound, anchor)))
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
            .or(asked.programs_menu.map(|anchor| (Menu::Programs, anchor)));
        // (The windows a button of the taskbar lists, as they are now.)
        let listed = asked
            .task_menu
            .as_ref()
            .map(|(_, windows)| crate::panel::tasks_of_ids(&view, windows))
            .unwrap_or_default();
        // (What the other button was pressed on, as it is now, and what
        // each line of its menu sends.)
        let acted = asked.task_actions.as_ref().and_then(|(_, target)| {
            let playing = crate::media::playing()
                .map(|playing| (playing.player.clone(), playing.line(), playing.playing));
            let mut jump = state.pins.borrow_mut().with_installed(|_, apps| {
                crate::panel::jump_of(&view, target, asked.task_extra.as_ref(), apps, playing)
            });
            jump.own_list = state.pins.borrow().pins().is_own(&pins_list);
            crate::panel::task_lines(&view, target, &pinned, &pins_list, pins_locked, &jump)
        });
        let pressed = asked.pressed;
        let tray = asked.tray;
        // The wheel and the middle button on an icon of the tray.
        if let Some(host) = &state.tray {
            if let Some((key, notches)) = asked.tray_wheel.clone() {
                host.ask(crate::tray::Ask::Scroll {
                    key,
                    notches,
                    sideways: false,
                });
            }
            if let Some(key) = asked.tray_middle.clone() {
                host.ask(crate::tray::Ask::Middle { key });
            }
        }
        let notices = Rc::clone(&state.notices);
        if let Some(command) = &show {
            state.link.send(Request::Dispatch(command.clone()));
        }
        let panel = state.panels.get(panel_key).copied();
        let open = state
            .menu
            .as_ref()
            .filter(|(_, _, alive)| alive.strong_count() > 0)
            .map(|(id, which, _)| (*id, *which));
        drop(state);
        // A button of the taskbar was put down on another's place: the
        // order is the person's from here on, on every panel (the pins'
        // in their file, the programs' kept too).
        if let Some((moved, onto)) = &asked.slot_moved {
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            let mixed = bar.running == gevrek_model::settings::RunningPlace::Mixed;
            let moved = state.pins.get_mut().moved(
                &pins_list,
                mixed,
                &asked.slots,
                moved,
                onto,
                &mut state.task_order,
            );
            if moved {
                for id in state.panels.values() {
                    control.redraw(*id);
                }
            }
        }
        // What another program dragged over the panel: whether it can be
        // dropped here, or, let go, pinned where the place opened.
        if let (Some(surface), Some(_)) = (surface, drop_over) {
            control.answer_drag(surface, drops.answer(asked.pin_drop.is_some()));
        }
        if let Some((_, said)) = dropped {
            drops.over = None;
            if let Some(place) = &asked.pin_drop {
                let pinned = shared
                    .borrow()
                    .pins
                    .borrow_mut()
                    .with_installed(|board, apps| {
                        board.dropped(&pins_list, place.before.as_deref(), &said, apps)
                    });
                log::info!("pins: {said:?} dropped on the panel of {output}: pinned {pinned}");
            }
            for id in shared.borrow().panels.values() {
                control.redraw(*id);
            }
        }
        // A window's button was put down among the pins: its program is
        // pinned there. A pin let go off the panel is taken off.
        if let Some((window, place)) = &asked.window_pinned {
            let at = shared
                .borrow()
                .pins
                .borrow()
                .place_before(&pins_list, place.before.as_deref());
            let action = gevrek_model::command::PinsAction::PinWindow {
                window: *window,
                list: Some(pins_list.clone()),
                at,
            };
            act_on_pins(shared, &action, control);
        }
        // The taskbar gives the keyboard back.
        if asked.leave_keys && keys {
            leave_taskbar_keys(shared, control);
        }
        if let Some(pin) = &asked.unpin {
            let action = gevrek_model::command::PinsAction::Unpin {
                pin: pin.clone(),
                list: Some(pins_list.clone()),
            };
            act_on_pins(shared, &action, control);
        }
        // A pinned program was pressed: started, its window on this
        // panel's display.
        if let Some(key) = &asked.open_pin {
            let start = shared
                .borrow()
                .pins
                .borrow_mut()
                .with_installed(|board, apps| board.start_of(&pins_list, key, apps));
            for id in shared.borrow().panels.values() {
                control.redraw(*id);
            }
            match start {
                Some(start) => start_pinned(&shared.borrow(), start, Some(output)),
                None => log::info!("pins: {key:?} starts nothing"),
            }
        }
        if end_recording {
            toggle_recording(shared, false, control);
        }
        if end_sharing {
            end_sharing_all(shared);
        }
        if share_other {
            open_share_other(shared, control);
        }
        if let Some((place, name, label)) = rename {
            ask_workspace_name(shared, control, output, place, &name, &label);
        }
        match pressed {
            // (On this panel's display, whichever has the keyboard.)
            Some(PanelModule::Launcher) => {
                toggle_launcher(shared, Some(output.to_string()), control)
            }
            Some(PanelModule::Notifications) => {
                toggle_centre(shared, Some(output.to_string()), control)
            }
            Some(PanelModule::Power) => toggle_power(shared, Some(output.to_string()), control),
            Some(PanelModule::Network | PanelModule::ControlCentre) => {
                toggle_control(shared, Some(output.to_string()), control)
            }
            _ => {}
        }
        // Another workspace is asked for: the menu was for this one.
        if let (Some((id, _)), true, None) = (open, show.is_some(), wanted) {
            control.close(id);
            shared.borrow_mut().menu = None;
        }
        if let Some((key, menu, anchor)) = tray {
            // The tray's own button: the list of every icon, under it; a
            // second press puts the list away.
            if key == crate::tray_choice::TRAY_MORE {
                if let Some((id, was)) = open {
                    control.close(id);
                    shared.borrow_mut().menu = None;
                    if was == Menu::TrayList {
                        return Flow::Continue;
                    }
                }
                if let Some(panel) = panel {
                    open_tray_list(shared, panel, panel_key, anchor, control);
                }
                return Flow::Continue;
            }
            // A menu that is open goes, whichever it is; a second press
            // on an icon puts its menu away.
            if let Some((id, was)) = open {
                control.close(id);
                shared.borrow_mut().menu = None;
                if menu && was == Menu::Tray {
                    return Flow::Continue;
                }
            }
            let mut state = shared.borrow_mut();
            let ask = if menu {
                // The menu is asked of the program; it opens when the
                // answer is there (`from_tray`).
                state.tray_wait = Some((panel_key.to_string(), key.clone(), anchor));
                crate::tray::Ask::Menu { key }
            } else {
                crate::tray::Ask::Activate { key }
            };
            if let Some(tray) = &state.tray {
                tray.ask(ask);
            }
            return Flow::Continue;
        }
        let (Some((which, anchor)), Some(panel)) = (wanted, panel) else {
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
        // The menus that are the same on every system (`panel_menus`).
        let kind = match which {
            Menu::Layouts => crate::panel_menus::Menu::Layouts {
                current: view.layout.clone(),
                // Where the display shows another workspace than the one
                // with the keyboard, the choice is for the one shown here.
                // That one gets the keyboard first, asked for by the
                // display and its place there (see the tabs above).
                first: (!view.focused)
                    .then(|| view.tabs.iter().position(|tab| tab.shown))
                    .flatten()
                    .and_then(|index| crate::panel::show_tab(&view, index)),
            },
            Menu::Notices => crate::panel_menus::Menu::Notices(notices),
            Menu::Sound => crate::panel_menus::Menu::Sound,
            Menu::Panel => crate::panel_menus::Menu::Panel(Box::new(bar.clone())),
            Menu::Calendar => crate::panel_menus::Menu::Calendar,
            Menu::RemoteWindows => crate::panel_menus::Menu::RemoteWindows,
            Menu::Programs => {
                let state = shared.borrow();
                crate::panel_menus::Menu::Programs(crate::programs::all(
                    state.wm.as_ref(),
                    &state.beacon,
                ))
            }
            Menu::Privacy => {
                let state = shared.borrow();
                crate::panel_menus::Menu::Privacy(crate::panel::in_use_shown(
                    &state.system.privacy,
                    !state.casts.is_empty(),
                ))
            }
            Menu::Windows(_) => {
                if listed.is_empty() {
                    return Flow::Continue;
                }
                crate::panel_menus::Menu::Windows(
                    listed,
                    bar.task_press == gevrek_model::settings::TaskPress::Pictures,
                )
            }
            Menu::TaskActions(_) => {
                let Some(lines) = acted else {
                    return Flow::Continue;
                };
                crate::panel_menus::Menu::TaskActions(lines)
            }
            // Opened when its program has answered, not from here.
            Menu::Tray | Menu::TrayList => return Flow::Continue,
        };
        let Some(menu) =
            crate::panel_menus::open(shared, panel, anchor, kind, Rc::clone(&alive), control)
        else {
            return Flow::Continue;
        };
        {
            let mut state = shared.borrow_mut();
            state.menu = Some((menu, which, Rc::downgrade(&alive)));
            state.menu_from = Some(output.to_string());
        }
        Flow::Continue
    }

    /// What the panel shows of the tray (see `tray_choice::for_panel`).
    fn tray_for_panel(state: &mut State) {
        // (The colour of the panel's words, as light as they are.)
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        let colour = (palette.text.r(), palette.text.g(), palette.text.b());
        state.tray_items = Rc::new(crate::tray_choice::for_panel(
            &state.tray_all,
            &state.tray_on_panel,
            colour,
        ));
    }

    /// The list of every icon of the tray, under the tray's own button:
    /// a switch for whether an icon stands on the panel, and a press on
    /// an icon's line is a press on the icon.
    fn open_tray_list(
        shared: &Rc<RefCell<State>>,
        panel: SurfaceId,
        output: &str,
        anchor: egui::Rect,
        control: &mut Control,
    ) {
        use crate::tray_choice::TrayAsk;
        let size = crate::tray_choice::tray_list_size(shared.borrow().tray_all.len());
        let alive = Rc::new(());
        let held = Rc::clone(&alive);
        let state = Rc::clone(shared);
        let output = output.to_string();
        let mut fonts = false;
        let mut pictures = std::collections::HashMap::new();
        let menu = control.popup(panel, anchor, size, move |ui, control| {
            let _held = &held;
            let context = ui.ctx().clone();
            let mut shared = state.borrow_mut();
            let shared = &mut *shared;
            if !fonts {
                theme::install_fonts_for(&context, &shared.settings, gevrek_ui::fonts::Area::Panel);
                fonts = true;
            }
            let palette = shared.settings.resolve(egui::Theme::Dark, shared.accent);
            theme::apply(&context, &palette, &shared.settings);
            // (Escape puts a menu away, as a press elsewhere does.)
            if crate::panel::menu_escape(&context) {
                return Flow::Close;
            }
            match crate::tray_choice::tray_list_draw(
                ui,
                &palette,
                &shared.tray_all,
                &shared.tray_on_panel,
                &mut pictures,
            ) {
                TrayAsk::Nothing => Flow::Continue,
                TrayAsk::Stand(name, on) => {
                    if on {
                        shared.tray_on_panel.insert(name);
                    } else {
                        shared.tray_on_panel.remove(&name);
                    }
                    crate::tray_choice::keep_tray_choice(&shared.tray_on_panel);
                    tray_for_panel(shared);
                    for id in shared.panels.values() {
                        control.redraw(*id);
                    }
                    context.request_repaint();
                    Flow::Continue
                }
                TrayAsk::Press(key, menu) => {
                    let ask = if menu {
                        // Its menu opens where the list was.
                        shared.tray_wait = Some((output.clone(), key.clone(), anchor));
                        crate::tray::Ask::Menu { key }
                    } else {
                        crate::tray::Ask::Activate { key }
                    };
                    if let Some(tray) = &shared.tray {
                        tray.ask(ask);
                    }
                    shared.menu = None;
                    Flow::Close
                }
            }
        });
        shared.borrow_mut().menu = Some((menu, Menu::TrayList, Rc::downgrade(&alive)));
    }

    /// The tray's icons changed, or the menu that was asked for is there:
    /// it opens under its icon, and a press on a line is sent to the
    /// icon's program.
    fn from_tray(
        shared: &Rc<RefCell<State>>,
        message: crate::tray::FromTray,
        control: &mut Control,
    ) {
        let (key, menu) = match message {
            crate::tray::FromTray::Items(items) => {
                let mut state = shared.borrow_mut();
                // A menu is not waited for from a program that is gone.
                let waited = state.tray_wait.take();
                state.tray_wait =
                    waited.filter(|(_, key, _)| items.iter().any(|item| item.key == *key));
                // Every icon is kept; on the panel stand those the person
                // put there, and the tray's own button for the list.
                state.tray_all = items
                    .into_iter()
                    .map(|item| {
                        let name = item.name.clone();
                        (item, name)
                    })
                    .collect();
                tray_for_panel(&mut state);
                for id in state.panels.values() {
                    control.redraw(*id);
                }
                // (The list of the icons, where it is open, shows them.)
                if let Some((id, Menu::TrayList, _)) = &state.menu {
                    control.redraw(*id);
                }
                return;
            }
            crate::tray::FromTray::Menu { key, menu } => (key, menu),
        };
        // The menu that is open, read again (a submenu was opened and
        // its program may have filled it): shown as it is now.
        {
            let state = shared.borrow();
            if let (Some((id, Menu::Tray, _)), Some((open, kept))) = (&state.menu, &state.tray_menu)
            {
                if *open == key && state.tray_wait.is_none() {
                    *kept.borrow_mut() = menu;
                    control.redraw(*id);
                    return;
                }
            }
        }
        let waited = {
            let mut state = shared.borrow_mut();
            match state.tray_wait.take() {
                Some(waited) if waited.1 == key => waited,
                // Another one was asked for since.
                other => {
                    state.tray_wait = other;
                    return;
                }
            }
        };
        let (output, _, anchor) = waited;
        let Some(panel) = shared.borrow().panels.get(&output).copied() else {
            return;
        };
        if crate::tray::lines(&menu).is_empty() {
            return;
        }
        // Another menu that was opened meanwhile gives way.
        if let Some((id, _, _)) = shared.borrow_mut().menu.take() {
            control.close(id);
        }
        let size = crate::panel::tray_menu_size(&menu);
        let menu = Rc::new(RefCell::new(menu));
        let kept = Rc::clone(&menu);
        let mut path: Vec<i32> = Vec::new();
        let opened = key.clone();
        let alive = Rc::new(());
        let held = Rc::clone(&alive);
        let state = Rc::clone(shared);
        let mut fonts = false;
        let surface = control.popup(panel, anchor, size, move |ui, _| {
            let _held = &held;
            let context = ui.ctx().clone();
            let shared = state.borrow();
            if !fonts {
                theme::install_fonts_for(&context, &shared.settings, gevrek_ui::fonts::Area::Panel);
                fonts = true;
            }
            let palette = shared.settings.resolve(egui::Theme::Dark, shared.accent);
            theme::apply(&context, &palette, &shared.settings);
            // (Escape puts a menu away, as a press elsewhere does.)
            if crate::panel::menu_escape(&context) {
                return Flow::Close;
            }
            match crate::panel::tray_menu(ui, &palette, &menu.borrow(), &mut path) {
                None => Flow::Continue,
                // A submenu: its program is told, and the menu stays.
                Some(crate::panel::TrayMenuAsk::Open(id)) => {
                    if let Some(tray) = &shared.tray {
                        tray.ask(crate::tray::Ask::Open {
                            key: key.clone(),
                            id,
                        });
                    }
                    Flow::Continue
                }
                Some(crate::panel::TrayMenuAsk::Press(id)) => {
                    if let Some(tray) = &shared.tray {
                        tray.ask(crate::tray::Ask::Press {
                            key: key.clone(),
                            id,
                        });
                    }
                    Flow::Close
                }
            }
        });
        let mut state = shared.borrow_mut();
        state.menu = Some((surface, Menu::Tray, Rc::downgrade(&alive)));
        state.tray_menu = Some((opened, kept));
    }

    // What a panel's menus need of this shell (`panel_menus`).
    impl crate::panel_menus::PanelShell for State {
        fn settings(&self) -> &gevrek_ui::Settings {
            &self.settings
        }

        fn window_picture(&self, window: u64) -> Option<(u64, [usize; 2], &[u8])> {
            self.previews.get(&window).map(|(stamp, picture)| {
                (
                    *stamp,
                    [picture.width as usize, picture.height as usize],
                    picture.rgba.as_slice(),
                )
            })
        }

        fn privacy_mark(&self) -> gevrek_model::settings::PrivacyMark {
            self.running
                .as_ref()
                .map(|(config, _)| config.desktop.shell.privacy.clone())
                .unwrap_or_default()
        }

        fn share_other(&mut self) {
            if let Some(sender) = &self.verdicts {
                sender.send(Message::ShareOther);
            }
        }

        fn end_sharing(&mut self) {
            let sessions: Vec<String> = self.casts.keys().cloned().collect();
            self.casts.clear();
            if let Some(portal) = &self.portal {
                for session in sessions {
                    portal.share_closed(&session);
                }
            }
        }

        fn do_line(&self, doing: crate::panel::Doing) {
            crate::panel::carry_out_doing(
                doing,
                |command| self.link.send(Request::Dispatch(command)),
                |start| start_pinned(self, start, None),
            );
        }

        fn take_window_pictures(&self, windows: Vec<(u64, String)>) {
            let Some(sender) = self.verdicts.clone() else {
                return;
            };
            // (The compositor gives the pictures of every window at once;
            // each is a window's of the list by its title.)
            let _ = std::thread::Builder::new()
                .name("gevrek-thumbs".to_string())
                .spawn(move || {
                    let all = crate::thumbs::take_all(420);
                    for (window, title) in windows {
                        if let Some(picture) = all
                            .iter()
                            .find(|thumb| thumb.title == title && thumb.width > 0)
                        {
                            sender.send(Message::Preview(window, picture.clone()));
                        }
                    }
                });
        }

        fn accent(&self) -> egui::Color32 {
            self.accent
        }

        fn dispatch(&self, command: String) {
            // (A line of a panel's menu: what of it is the shell's opens
            // on that panel's display.)
            if let Some(output) = &self.menu_from {
                asking_from(self, output, &command);
            }
            self.link.send(Request::Dispatch(command));
        }

        fn bars(&self) -> &[gevrek_model::settings::PanelProfile] {
            &self.bars
        }

        fn arranging(&self) -> Option<&str> {
            self.arranging.as_deref()
        }

        fn set_arranging(&mut self, panel: Option<String>) {
            self.arranging = panel;
        }

        fn redraw_panels(&self, control: &mut Control) {
            for id in self.panels.values() {
                control.redraw(*id);
            }
        }

        fn change_configuration(
            &mut self,
            change: &mut dyn FnMut(&mut gevrek_model::config::Config) -> bool,
        ) {
            if let Some((config, revision)) = self.running.clone() {
                let mut changed = config;
                if change(&mut changed) {
                    self.link.send(Request::Apply {
                        config: Box::new(changed),
                        base_revision: revision,
                        client_id: "gevrek-shell".to_string(),
                    });
                }
            }
        }

        // (Beside the shell: the sound server takes its moment. What the
        // sound is afterwards comes back as the others' news does.)
        fn output_chosen(&self, choose: Box<dyn FnOnce() -> bool + Send>) {
            let Some(sender) = self.verdicts.clone() else {
                return;
            };
            std::thread::spawn(move || {
                choose();
                sender.send(Message::System(crate::panel::SystemView::read()));
            });
        }
    }

    /// Everything that is shared ends (the mark on the panel was
    /// pressed): the streams stop, and the portal is told of each.
    fn end_sharing_all(state: &Rc<RefCell<State>>) {
        let mut state = state.borrow_mut();
        let sessions: Vec<String> = state.casts.keys().cloned().collect();
        state.casts.clear();
        if let Some(portal) = &state.portal {
            for session in sessions {
                portal.share_closed(&session);
            }
        }
    }

    /// The chooser of what to share: so many cards beside one another,
    /// each this wide, with a picture this high above its name.
    const SHARE_COLUMNS: usize = 3;
    const SHARE_CARD: (f32, f32) = (236.0, 133.0);
    const SHARE_NAME: f32 = 42.0;

    /// The size of the chooser for this many things to choose from: as
    /// high as its rows of cards, up to three of them (more are scrolled).
    fn share_size(count: usize) -> (u32, u32) {
        let rows = count.div_ceil(SHARE_COLUMNS).clamp(1, 3) as f32;
        let width = 36.0 + SHARE_COLUMNS as f32 * (SHARE_CARD.0 + 10.0) + 6.0;
        let height = 150.0 + rows * (SHARE_CARD.1 + SHARE_NAME + 10.0);
        (width as u32, height as u32)
    }

    /// Where the choice goes from `chosen` by an arrow key among `count`
    /// cards: `by` one to the side, or a row up or down.
    fn share_step(chosen: usize, count: usize, by: isize) -> usize {
        let to = chosen as isize + by;
        if to < 0 || to >= count as isize {
            chosen
        } else {
            to as usize
        }
    }

    /// The configuration asks for displays to be shared in buffers of
    /// the graphics card.
    fn share_in_card(state: &State) -> bool {
        state
            .running
            .as_ref()
            .is_some_and(|(config, _)| config.desktop.platform.wayland.share_card_buffers)
    }

    /// Begin to share these things for a session: a stream for each, or
    /// none at all when one of them cannot be had.
    fn begin_share(
        sources: &[&crate::screencast::Source],
        pointer: bool,
        beside: bool,
        session: &str,
        in_card: bool,
        sender: Option<gevrek_shellkit::layer::Sender<Message>>,
    ) -> Result<(Vec<crate::portal::Shared>, Vec<crate::screencast::Cast>), String> {
        let mut told = Vec::new();
        let mut casts = Vec::new();
        for (which, source) in sources.iter().enumerate() {
            use crate::screencast::Told;
            let (session, sender) = (session.to_string(), sender.clone());
            let cast =
                crate::screencast::start(&source.what, pointer, beside, in_card, move |told| {
                    if let Some(sender) = &sender {
                        sender.send(match told {
                            Told::Size(width, height) => {
                                Message::ShareSize(session.clone(), which, (width, height))
                            }
                            Told::Ended => Message::ShareEnded(session.clone()),
                        });
                    }
                })
                .map_err(|error| format!("{error:#}"))?;
            told.push(crate::portal::Shared {
                node: cast.node,
                size: cast.size,
                display: matches!(source.what, crate::screencast::What::Output(_)),
                output: match &source.what {
                    crate::screencast::What::Output(name) => Some(name.clone()),
                    crate::screencast::What::Window(_) => None,
                },
            });
            casts.push(cast);
        }
        Ok((told, casts))
    }

    /// The displays a choice of these things would be remembered as:
    /// only displays are (a window is another one the next time).
    fn share_remembered(sources: &[&crate::screencast::Source]) -> Option<Vec<String>> {
        sources
            .iter()
            .map(|source| match &source.what {
                crate::screencast::What::Output(name) => Some(name.clone()),
                crate::screencast::What::Window(_) => None,
            })
            .collect()
    }

    /// An application asks for the screen: show what can be shared.
    fn open_share(state: &Rc<RefCell<State>>, ask: crate::portal::ShareAsk, control: &mut Control) {
        use crate::screencast::What;
        // One request at a time; a second one while the user chooses is
        // refused.
        if state.borrow().share.is_some() {
            log::debug!("a request to share the screen is refused: another is being chosen");
            let _ = ask.answer.send_blocking(None);
            return;
        }
        // (With a picture of each, taken now: the chooser is in none.)
        let sources = match crate::screencast::sources() {
            Ok(all) => share_offered(&all, ask.displays, ask.windows),
            Err(error) => {
                log::warn!("nothing can be shared: {error:#}");
                Vec::new()
            }
        };
        if sources.is_empty() {
            log::debug!("a request to share the screen is refused: there is nothing to share");
            let _ = ask.answer.send_blocking(None);
            tell(
                state,
                "No screen sharing",
                "There is nothing that could be shared.",
                control,
            );
            return;
        }
        // A choice that was remembered for this application: the same
        // displays again, unasked, while every one of them is there.
        let again: Option<Vec<&crate::screencast::Source>> = (!ask.remembered.is_empty())
            .then(|| {
                ask.remembered
                    .iter()
                    .map(|name| {
                        sources
                            .iter()
                            .find(|source| source.what == What::Output(name.clone()))
                    })
                    .collect()
            })
            .flatten();
        if let Some(again) = again {
            let sender = state.borrow().verdicts.clone();
            let in_card = share_in_card(&state.borrow());
            if let Ok((streams, casts)) = begin_share(
                &again,
                ask.pointer,
                ask.beside,
                &ask.session,
                in_card,
                sender,
            ) {
                log::debug!(
                    "{} is given {} streams of the screen",
                    ask.app,
                    streams.len()
                );
                let _ = ask.answer.send_blocking(Some(crate::portal::Answer {
                    streams,
                    remember: Some(ask.remembered.clone()),
                }));
                state
                    .borrow_mut()
                    .casts
                    .insert(ask.session.clone(), Sharing { ask, casts });
                // (The mark on the panel says that it is shared.)
                let state = state.borrow();
                for id in state.panels.values() {
                    control.redraw(*id);
                }
                return;
            }
        }
        show_share(state, ask, sources, 0, None, control);
    }

    /// What of all there is can be chosen: displays, windows, or both.
    /// (The shell's own surfaces are no windows; a window without a title
    /// has nothing to be known by.)
    fn share_offered(
        all: &[crate::screencast::Source],
        displays: bool,
        windows: bool,
    ) -> Vec<crate::screencast::Source> {
        use crate::screencast::What;
        all.iter()
            .filter(|source| match source.what {
                What::Output(_) => displays,
                What::Window(_) => windows,
            })
            .filter(|source| !source.label.is_empty())
            .cloned()
            .collect()
    }

    /// What one stream that is shared now can show instead, and the card
    /// of what it shows; with what its application asked for.
    fn share_others(
        state: &State,
        change: &ShareChange,
    ) -> Option<(
        crate::portal::ShareAsk,
        Vec<crate::screencast::Source>,
        usize,
    )> {
        let (session, which) = change.streams.get(change.at)?;
        let sharing = state.casts.get(session)?;
        let cast = sharing.casts.get(*which)?;
        let ask = crate::portal::ShareAsk {
            several: false,
            may_remember: false,
            ..sharing.ask.clone()
        };
        let sources = share_offered(
            &change.all,
            ask.displays,
            ask.windows && !cast.displays_only,
        );
        let now = sources
            .iter()
            .position(|source| source.what == cast.what)
            .unwrap_or(0);
        Some((ask, sources, now))
    }

    /// Something else is to be shown in a sharing that runs: show what
    /// there is, as when it was asked for.
    fn open_share_other(state: &Rc<RefCell<State>>, control: &mut Control) {
        if state.borrow().share.is_some() {
            return;
        }
        let streams: Vec<(String, usize)> = state
            .borrow()
            .casts
            .iter()
            .flat_map(|(session, sharing)| {
                (0..sharing.casts.len()).map(move |which| (session.clone(), which))
            })
            .collect();
        if streams.is_empty() {
            tell(
                state,
                "Nothing is shared",
                "No application is shown the screen now.",
                control,
            );
            return;
        }
        let all = match crate::screencast::sources() {
            Ok(all) => all,
            Err(error) => {
                log::warn!("nothing else can be shared: {error:#}");
                return;
            }
        };
        let change = ShareChange {
            streams,
            at: 0,
            all,
        };
        let found = share_others(&state.borrow(), &change);
        if let Some((ask, sources, now)) = found {
            show_share(state, ask, sources, now, Some(change), control);
        }
    }

    /// Open the chooser.
    fn show_share(
        state: &Rc<RefCell<State>>,
        ask: crate::portal::ShareAsk,
        sources: Vec<crate::screencast::Source>,
        chosen: usize,
        change: Option<ShareChange>,
        control: &mut Control,
    ) {
        let (width, height) = share_size(sources.len());
        let place = Place {
            name: "gevrek-share".to_string(),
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
        let drawn = Rc::clone(state);
        let mut fonts = false;
        let surface = control.open(place, move |ui, _| draw_share(&drawn, ui, &mut fonts));
        state.borrow_mut().share = Some(Share {
            surface,
            change,
            ask,
            marked: std::collections::BTreeSet::new(),
            remember: false,
            pictures: vec![None; sources.len()],
            sources,
            chosen,
            problem: String::new(),
        });
    }

    fn draw_share(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
        use crate::screencast::What;
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let sender = state.verdicts.clone();
        let in_card = share_in_card(&state);
        // The next of the streams that run, with what it can show.
        let on =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
        if let Some(mut share) = on.then(|| state.share.take()).flatten() {
            if let Some(change) = share
                .change
                .as_mut()
                .filter(|change| change.streams.len() > 1)
            {
                change.at = (change.at + 1) % change.streams.len();
                if let Some((ask, sources, now)) = share_others(&state, change) {
                    share.ask = ask;
                    share.pictures = vec![None; sources.len()];
                    share.sources = sources;
                    share.chosen = now;
                }
            }
            state.share = Some(share);
        }
        let state = &mut *state;
        let Some(share) = state.share.as_mut() else {
            return Flow::Close;
        };
        let pressed =
            |key| context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
        let mut refuse = pressed(egui::Key::Escape);
        let mut accept = pressed(egui::Key::Enter);
        let count = share.sources.len();
        let mut moved = false;
        if share.ask.several && pressed(egui::Key::Space) && !share.marked.remove(&share.chosen) {
            share.marked.insert(share.chosen);
        }
        // (The key for what the box at the bottom says.)
        if share.ask.may_remember && pressed(egui::Key::R) {
            share.remember = !share.remember;
        }
        for (key, by) in [
            (egui::Key::ArrowRight, 1),
            (egui::Key::ArrowLeft, -1),
            (egui::Key::ArrowDown, SHARE_COLUMNS as isize),
            (egui::Key::ArrowUp, -(SHARE_COLUMNS as isize)),
        ] {
            if pressed(key) {
                share.chosen = share_step(share.chosen, count, by);
                moved = true;
            }
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                    .corner_radius(14)
                    .inner_margin(18),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(icons::SCREENCAST)
                            .size(22.0)
                            .color(palette.accent_fg()),
                    );
                    ui.label(
                        egui::RichText::new(if share.change.is_some() {
                            "Share something else"
                        } else {
                            "Share the screen"
                        })
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                    );
                });
                ui.add_space(4.0);
                let who = if share.ask.app.is_empty() {
                    "An application".to_string()
                } else {
                    share.ask.app.clone()
                };
                let words = match &share.change {
                    None => format!("{who} asks to see what is on the screen."),
                    Some(change) if change.streams.len() > 1 => format!(
                        "{who} sees what you choose from now on ({} of {}: Tab for the next).",
                        change.at + 1,
                        change.streams.len()
                    ),
                    Some(_) => format!("{who} sees what you choose from now on."),
                };
                ui.label(egui::RichText::new(words).color(palette.text));
                ui.add_space(8.0);
                let room = (ui.available_height() - 46.0).max(SHARE_CARD.1);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                        ui.horizontal_wrapped(|ui| {
                            for index in 0..count {
                                let source = &share.sources[index];
                                let (card, response) = ui.allocate_exact_size(
                                    egui::vec2(SHARE_CARD.0, SHARE_CARD.1 + SHARE_NAME),
                                    egui::Sense::click(),
                                );
                                let chosen = share.chosen == index;
                                let painter = ui.painter();
                                painter.rect_filled(
                                    card,
                                    10,
                                    if chosen {
                                        palette.accent.gamma_multiply(0.22)
                                    } else if response.hovered() {
                                        palette.text.gamma_multiply(0.08)
                                    } else {
                                        palette.text.gamma_multiply(0.04)
                                    },
                                );
                                painter.rect_stroke(
                                    card,
                                    10,
                                    egui::Stroke::new(
                                        if chosen { 2.0 } else { 1.0 },
                                        if chosen {
                                            palette.accent
                                        } else {
                                            palette.border
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                // The picture, whole, in the card's upper part.
                                let frame = egui::Rect::from_min_size(
                                    card.min + egui::vec2(8.0, 8.0),
                                    egui::vec2(SHARE_CARD.0 - 16.0, SHARE_CARD.1 - 12.0),
                                );
                                let icon = match source.what {
                                    What::Output(_) => icons::MONITOR,
                                    What::Window(_) => icons::APP_WINDOW,
                                };
                                match &source.preview {
                                    Some(preview) if preview.width > 0 && preview.height > 0 => {
                                        let texture =
                                            share.pictures[index].get_or_insert_with(|| {
                                                let image =
                                                    egui::ColorImage::from_rgba_unmultiplied(
                                                        [
                                                            preview.width as usize,
                                                            preview.height as usize,
                                                        ],
                                                        &preview.rgba,
                                                    );
                                                context.load_texture(
                                                    format!("share-{index}"),
                                                    image,
                                                    egui::TextureOptions::LINEAR,
                                                )
                                            });
                                        let by = (frame.width() / preview.width as f32)
                                            .min(frame.height() / preview.height as f32);
                                        let place = egui::Rect::from_center_size(
                                            frame.center(),
                                            egui::vec2(
                                                preview.width as f32 * by,
                                                preview.height as f32 * by,
                                            ),
                                        );
                                        let whole = egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        );
                                        painter.image(
                                            texture.id(),
                                            place,
                                            whole,
                                            egui::Color32::WHITE,
                                        );
                                    }
                                    // No picture could be taken: its sign.
                                    _ => {
                                        painter.text(
                                            frame.center(),
                                            egui::Align2::CENTER_CENTER,
                                            icon,
                                            egui::FontId::proportional(40.0),
                                            palette.muted,
                                        );
                                    }
                                }
                                // Its name, and a window's program under it.
                                let words = egui::Rect::from_min_max(
                                    egui::pos2(card.left() + 10.0, frame.bottom() + 2.0),
                                    egui::pos2(card.right() - 10.0, card.bottom() - 4.0),
                                );
                                let cut = painter.with_clip_rect(words);
                                cut.text(
                                    words.left_top() + egui::vec2(0.0, 2.0),
                                    egui::Align2::LEFT_TOP,
                                    format!("{icon}  {}", source.label),
                                    egui::FontId::proportional(13.5),
                                    palette.text,
                                );
                                if !source.detail.is_empty() {
                                    cut.text(
                                        words.left_top() + egui::vec2(0.0, 21.0),
                                        egui::Align2::LEFT_TOP,
                                        &source.detail,
                                        egui::FontId::proportional(11.5),
                                        palette.muted,
                                    );
                                }
                                if chosen && moved {
                                    ui.scroll_to_rect(card, None);
                                }
                                // Marked to be shared, where several may be.
                                if share.marked.contains(&index) {
                                    let badge = card.right_top() + egui::vec2(-18.0, 18.0);
                                    painter.circle_filled(badge, 11.0, palette.accent);
                                    painter.text(
                                        badge,
                                        egui::Align2::CENTER_CENTER,
                                        icons::CHECK,
                                        egui::FontId::proportional(13.0),
                                        theme::readable(egui::Color32::BLACK, palette.accent, 4.5),
                                    );
                                }
                                if response.clicked() {
                                    share.chosen = index;
                                    if share.ask.several && !share.marked.remove(&index) {
                                        share.marked.insert(index);
                                    }
                                }
                                if response.double_clicked() {
                                    accept = true;
                                }
                            }
                        });
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !share.problem.is_empty() {
                        ui.label(egui::RichText::new(&share.problem).color(palette.error));
                    } else if share.ask.may_remember {
                        // (Only displays are remembered: said where a
                        // window is among what is chosen.)
                        ui.checkbox(&mut share.remember, "Do not ask this application again (R)")
                            .on_hover_text("Holds for displays; a window is asked for every time.");
                    } else if share.ask.several {
                        ui.label(
                            egui::RichText::new("Several can be chosen: Space marks one.")
                                .color(palette.muted),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if ui.button("Share").clicked() {
                            accept = true;
                        }
                        let no = if share.change.is_some() {
                            "Leave it"
                        } else {
                            "Refuse"
                        };
                        if ui.button(no).clicked() {
                            refuse = true;
                        }
                    });
                });
            });
        if refuse {
            if let Some(share) = state.share.take() {
                if share.change.is_none() {
                    log::debug!("the screen is not shared with {}: refused", share.ask.app);
                    let _ = share.ask.answer.send_blocking(None);
                }
            }
            return Flow::Close;
        }
        if let (true, Some(change)) = (accept, &share.change) {
            let what = share
                .sources
                .get(share.chosen)
                .map(|source| source.what.clone());
            let cast = change.streams.get(change.at).and_then(|(session, which)| {
                state
                    .casts
                    .get_mut(session)
                    .and_then(|sharing| sharing.casts.get_mut(*which))
            });
            // (It may have ended while it was chosen.)
            if let (Some(what), Some(cast)) = (what, cast) {
                if cast.what != what {
                    cast.show(what);
                }
            }
            state.share = None;
            return Flow::Close;
        }
        if accept {
            // What is marked, or the one that is chosen.
            let which: Vec<usize> = if share.marked.is_empty() {
                vec![share.chosen]
            } else {
                share.marked.iter().copied().collect()
            };
            let chosen: Vec<&crate::screencast::Source> = which
                .iter()
                .filter_map(|index| share.sources.get(*index))
                .collect();
            if chosen.is_empty() {
                return Flow::Continue;
            }
            let session = share.ask.session.clone();
            match begin_share(
                &chosen,
                share.ask.pointer,
                share.ask.beside,
                &session,
                in_card,
                sender,
            ) {
                Ok((streams, casts)) => {
                    let remember = share.remember.then(|| share_remembered(&chosen)).flatten();
                    if let Some(Share { ask, .. }) = state.share.take() {
                        let _ = ask
                            .answer
                            .send_blocking(Some(crate::portal::Answer { streams, remember }));
                        state.casts.insert(session, Sharing { ask, casts });
                    }
                    return Flow::Close;
                }
                Err(why) => {
                    log::warn!("not shared: {why}");
                    share.problem = why;
                }
            }
        }
        Flow::Continue
    }

    /// What an application that asks to control the desktop would do,
    /// in words, by the devices it asks for.
    fn control_words(devices: u32) -> &'static str {
        use crate::portal::{KEYBOARD, POINTER};
        match (devices & POINTER != 0, devices & KEYBOARD != 0) {
            (true, false) => "move the pointer and press its buttons",
            (false, true) => "type on the keyboard",
            _ => "move the pointer and type on the keyboard",
        }
    }

    /// An application asks (through the portal) to control the desktop:
    /// the user is asked, every time. One question at a time; a second
    /// one meanwhile is refused.
    fn open_control(
        state: &Rc<RefCell<State>>,
        ask: crate::portal::ControlAsk,
        control: &mut Control,
    ) {
        if state.borrow().control_ask.is_some() {
            log::debug!("a request to control the desktop is refused: another is asked");
            let _ = ask.answer.send_blocking(false);
            return;
        }
        log::debug!("the question whether the desktop may be controlled is opened");
        let place = Place {
            name: "gevrek-control".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: 460,
            height: 190,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            output: None,
        };
        let drawn = Rc::clone(state);
        let mut fonts = false;
        let surface = control.open(place, move |ui, _| draw_control(&drawn, ui, &mut fonts));
        state.borrow_mut().control_ask = Some((surface, ask));
    }

    /// The question: Escape (or its button) refuses; only the button
    /// that says so allows, no key does.
    fn draw_control(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some((_, ask)) = state.control_ask.as_ref() else {
            return Flow::Close;
        };
        let mut said: Option<bool> = context
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            .then_some(false);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                    .corner_radius(14)
                    .inner_margin(18),
            )
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Control of the desktop")
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);
                let who = if ask.app.is_empty() {
                    "An application".to_string()
                } else {
                    ask.app.clone()
                };
                ui.label(
                    egui::RichText::new(format!(
                        "{who} asks to {}, as if it sat at this machine.",
                        control_words(ask.devices)
                    ))
                    .color(palette.text),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("It can do so until it ends, or is closed.")
                        .color(palette.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                    if ui.button("Allow").clicked() {
                        said = Some(true);
                    }
                    if ui.button("Refuse").clicked() {
                        said = Some(false);
                    }
                });
            });
        let Some(said) = said else {
            return Flow::Continue;
        };
        if let Some((_, ask)) = state.control_ask.take() {
            log::debug!(
                "{} may {}control the desktop",
                ask.app,
                if said { "" } else { "not " }
            );
            let _ = ask.answer.send_blocking(said);
        }
        Flow::Close
    }

    /// An application asks (through the portal) for keys of its own.
    /// Those it has already are answered at once; for new ones the user
    /// is asked, and allowed they are added to the running
    /// configuration as bindings.
    fn open_shortcuts(
        state: &Rc<RefCell<State>>,
        ask: crate::portal::ShortcutsAsk,
        control: &mut Control,
    ) {
        use crate::app_shortcuts::Plan;
        let planned = state.borrow().running.as_ref().map(|(config, _)| {
            crate::app_shortcuts::plan(&config.live_bindings(), &ask.app, &ask.wanted)
        });
        // (No configuration known, or a question is up already: refused.)
        let Some(planned) = planned.filter(|_| state.borrow().shortcut_ask.is_none()) else {
            log::debug!(
                "shortcuts for {} are refused: no configuration, or another question is up",
                ask.app
            );
            let _ = ask.answer.send_blocking(None);
            return;
        };
        if !planned
            .iter()
            .any(|(_, plan)| matches!(plan, Plan::Bind(_)))
        {
            let bound =
                state.borrow().running.as_ref().map(|(config, _)| {
                    crate::app_shortcuts::bound(&config.desktop.bindings, &ask.app)
                });
            log::debug!("{} asks for no new shortcut: told what it has", ask.app);
            let _ = ask.answer.send_blocking(Some(bound.unwrap_or_default()));
            return;
        }
        log::debug!("the question of {}'s shortcuts is opened", ask.app);
        let place = Place {
            name: "gevrek-shortcuts".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: 520,
            height: (200 + 28 * planned.len().min(12)) as u32,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            output: None,
        };
        let drawn = Rc::clone(state);
        let mut fonts = false;
        let surface = control.open(place, move |ui, _| draw_shortcuts(&drawn, ui, &mut fonts));
        state.borrow_mut().shortcut_ask = Some((surface, ask, planned));
    }

    /// The question: Escape (or its button) refuses; only the button
    /// that says so allows.
    fn draw_shortcuts(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
        use crate::app_shortcuts::Plan;
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some((_, ask, planned)) = state.shortcut_ask.as_ref() else {
            return Flow::Close;
        };
        let mut said: Option<bool> = context
            .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            .then_some(false);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                    .corner_radius(14)
                    .inner_margin(18),
            )
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Keys for an application")
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);
                let who = if ask.app.is_empty() {
                    "An application"
                } else {
                    ask.app.as_str()
                };
                ui.label(
                    egui::RichText::new(format!(
                        "{who} asks for keys that work whatever window has the keyboard:"
                    ))
                    .color(palette.text),
                );
                ui.add_space(6.0);
                for (wanted, plan) in planned.iter().take(12) {
                    ui.horizontal(|ui| {
                        let what = if wanted.description.trim().is_empty() {
                            &wanted.id
                        } else {
                            &wanted.description
                        };
                        ui.label(egui::RichText::new(what).color(palette.text));
                        match plan {
                            Plan::Bind(chord) => {
                                ui.label(
                                    egui::RichText::new(chord.words())
                                        .monospace()
                                        .color(palette.accent_fg()),
                                );
                            }
                            Plan::Bound(keys) => {
                                ui.label(
                                    egui::RichText::new(format!("{keys} (it has them)"))
                                        .monospace()
                                        .color(palette.muted),
                                );
                            }
                            Plan::Not(why) => {
                                ui.label(
                                    egui::RichText::new(format!("no keys: {why}"))
                                        .color(palette.muted),
                                );
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "They are bindings like any other afterwards: changed or taken out in gevrek studio.",
                    )
                    .size(12.0)
                    .color(palette.faint),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                    if ui.button("Allow").clicked() {
                        said = Some(true);
                    }
                    if ui.button("Refuse").clicked() {
                        said = Some(false);
                    }
                });
            });
        let Some(said) = said else {
            return Flow::Continue;
        };
        let Some((_, ask, planned)) = state.shortcut_ask.take() else {
            return Flow::Close;
        };
        let Some((config, revision)) = state.running.clone().filter(|_| said) else {
            log::debug!("the shortcuts of {} are refused", ask.app);
            let _ = ask.answer.send_blocking(None);
            return Flow::Close;
        };
        let mut changed = config;
        for (wanted, plan) in &planned {
            if let Plan::Bind(chord) = plan {
                changed
                    .desktop
                    .bindings
                    .extend(crate::app_shortcuts::bindings_of(&ask.app, wanted, chord));
            }
        }
        let bound = crate::app_shortcuts::bound(&changed.desktop.bindings, &ask.app);
        state.link.send(Request::Apply {
            config: Box::new(changed),
            base_revision: revision,
            client_id: "gevrek-shell".to_string(),
        });
        log::debug!("{} is given {} shortcuts", ask.app, bound.len());
        let _ = ask.answer.send_blocking(Some(bound));
        Flow::Close
    }

    /// polkit asks for the user's word, or takes a request back.
    fn from_agent(
        state: &Rc<RefCell<State>>,
        message: crate::polkit::FromAgent,
        control: &mut Control,
    ) {
        match message {
            crate::polkit::FromAgent::Begin(ask) => {
                state.borrow_mut().auth_waiting.push(ask);
                next_auth(state, control);
            }
            crate::polkit::FromAgent::Cancel(cookie) => {
                let mut shared = state.borrow_mut();
                shared.auth_waiting.retain(|ask| ask.cookie != cookie);
                if shared
                    .auth
                    .as_ref()
                    .is_some_and(|auth| auth.ask.cookie == cookie)
                {
                    if let Some(auth) = shared.auth.take() {
                        control.close(auth.surface);
                    }
                }
                drop(shared);
                next_auth(state, control);
            }
        }
    }

    /// Show the next request that waits, when none is shown.
    fn next_auth(state: &Rc<RefCell<State>>, control: &mut Control) {
        let mut shared = state.borrow_mut();
        if shared.auth.is_some() || shared.auth_waiting.is_empty() {
            return;
        }
        let ask = shared.auth_waiting.remove(0);
        log::debug!("the authentication dialog is opened for {}", ask.user);
        let place = Place {
            name: "gevrek-authentication".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: 520,
            height: 236,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            output: None,
        };
        let drawn = Rc::clone(state);
        let mut fonts = false;
        let surface = control.open(place, move |ui, _| draw_auth(&drawn, ui, &mut fonts));
        let (user, cookie) = (ask.user.clone(), ask.cookie.clone());
        shared.auth = Some(Auth {
            surface,
            ask,
            password: String::new(),
            checking: true,
            asked: None,
            first: true,
            beside: false,
            was_asked: false,
            said: String::new(),
            problem: String::new(),
        });
        let sender = shared.verdicts.clone();
        drop(shared);
        auth_check(state, user, cookie, None, sender);
    }

    /// Have the system check the user for the request that is shown: on
    /// a thread of its own, which asks the dialog what the system asks
    /// and tells it what the system says. With a password that was
    /// `typed` already it is the check beside the first.
    fn auth_check(
        state: &Rc<RefCell<State>>,
        user: String,
        cookie: String,
        typed: Option<String>,
        sender: Option<gevrek_shellkit::layer::Sender<Message>>,
    ) {
        let Some(sender) = sender else {
            return;
        };
        let beside = typed.is_some();
        let (asks, says, ends) = (sender.clone(), sender.clone(), sender);
        let (asked_for, said_for, ended_for) = (cookie.clone(), cookie.clone(), cookie.clone());
        let spawned = std::thread::Builder::new()
            .name("gevrek-auth-check".to_string())
            .spawn(move || {
                let ask = |question: &str, seen: bool| {
                    let (answer, typed) = std::sync::mpsc::channel();
                    asks.send(Message::AuthAsks {
                        cookie: asked_for.clone(),
                        question: question.to_string(),
                        seen,
                        answer,
                    });
                    typed.recv().ok().flatten()
                };
                let say = |text: &str| {
                    says.send(Message::AuthSays {
                        cookie: said_for.clone(),
                        text: text.to_string(),
                    });
                };
                let verdict = match typed {
                    Some(typed) => {
                        let ask = crate::polkit::typed_before(typed, ask);
                        crate::polkit::check(&user, &cookie, ask, say)
                    }
                    None => crate::polkit::check(&user, &cookie, ask, say),
                };
                ends.send(Message::Verdict(ended_for, beside, verdict));
            });
        if spawned.is_err() {
            if let Some(auth) = state.borrow_mut().auth.as_mut() {
                if beside {
                    auth.beside = false;
                } else {
                    auth.first = false;
                }
                auth.checking = false;
                auth.problem = "The check could not be started.".to_string();
            }
        }
    }

    /// polkit's helper answered the password that was given.
    fn auth_verdict(
        state: &Rc<RefCell<State>>,
        cookie: &str,
        beside: bool,
        verdict: crate::polkit::Verdict,
        control: &mut Control,
    ) {
        let again = {
            let mut shared = state.borrow_mut();
            let sender = shared.verdicts.clone();
            // (The verdict of a request that is not shown any more is
            // nobody's.)
            let Some(auth) = shared
                .auth
                .as_mut()
                .filter(|auth| auth.ask.cookie == cookie)
            else {
                return;
            };
            if beside {
                auth.beside = false;
            } else {
                auth.first = false;
            }
            // (The other check may still run, and what it asks stays
            // asked: only the last to end leaves nothing asked.)
            let other = auth.first || auth.beside;
            if !other {
                auth.checking = false;
                auth.asked = None;
            }
            match verdict {
                crate::polkit::Verdict::Yes => {
                    log::debug!("the authentication of {} held", auth.ask.user);
                    let _ = auth.ask.answer.send_blocking(true);
                    let surface = auth.surface;
                    shared.auth = None;
                    control.close(surface);
                    None
                }
                // The password given beside was not right: the first
                // check still waits (for its finger), and another
                // password may be typed.
                crate::polkit::Verdict::No(said) if beside && auth.first => {
                    auth.problem = if said.is_empty() {
                        "That was not right.".to_string()
                    } else {
                        said
                    };
                    if auth.asked.is_none() {
                        auth.was_asked = false;
                    }
                    control.redraw(auth.surface);
                    None
                }
                // The first check gave up while a password is checked
                // beside it: that one's verdict is waited for.
                crate::polkit::Verdict::No(_) if other => None,
                // Not right: said, and the system asks once more.
                crate::polkit::Verdict::No(said) => {
                    auth.problem = if said.is_empty() {
                        "That was not right.".to_string()
                    } else {
                        said
                    };
                    auth.said.clear();
                    control.redraw(auth.surface);
                    // (A password given beside was an answer too.)
                    if std::mem::take(&mut auth.was_asked) || beside {
                        auth.checking = true;
                        auth.first = true;
                        Some((auth.ask.user.clone(), auth.ask.cookie.clone(), sender))
                    } else {
                        None
                    }
                }
                crate::polkit::Verdict::Refused => None,
                crate::polkit::Verdict::Broken(why) => {
                    auth.problem = why;
                    control.redraw(auth.surface);
                    None
                }
            }
        };
        if let Some((user, cookie, sender)) = again {
            auth_check(state, user, cookie, None, sender);
        }
        next_auth(state, control);
    }

    fn draw_auth(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some(auth) = state.auth.as_mut() else {
            return Flow::Close;
        };
        let mut submit = false;
        let mut dismiss =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                    .corner_radius(14)
                    .inner_margin(18),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(icons::SHIELD_CHECK)
                            .size(22.0)
                            .color(palette.accent_fg()),
                    );
                    ui.label(
                        egui::RichText::new("Your word is needed")
                            .size(17.0)
                            .strong()
                            .color(palette.text),
                    );
                });
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(&auth.ask.message).color(palette.text))
                        .wrap(),
                );
                ui.label(
                    egui::RichText::new(&auth.ask.action)
                        .size(11.5)
                        .monospace()
                        .color(palette.faint),
                );
                ui.add_space(10.0);
                // What the system asks, in its words (its usual
                // question for a password is said with whose it is).
                let (question, seen) = match &auth.asked {
                    Some((question, seen, _)) => (
                        crate::polkit::question_shown(question, &auth.ask.user),
                        *seen,
                    ),
                    None => (format!("Password of {}", auth.ask.user), false),
                };
                // (While a finger is waited for a password may be typed
                // all the same.)
                let asking = auth.asked.is_some() || auth.may_go_beside();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(question).color(palette.muted));
                    let field_id = egui::Id::unique("gevrek authentication password");
                    if asking {
                        ui.memory_mut(|memory| memory.request_focus(field_id));
                    }
                    ui.add_enabled(
                        asking,
                        egui::TextEdit::singleline(&mut auth.password)
                            .id(field_id)
                            .password(!seen)
                            .desired_width(220.0),
                    );
                });
                if asking
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    && !auth.password.is_empty()
                {
                    submit = true;
                }
                ui.add_space(6.0);
                if auth.beside && auth.asked.is_none() {
                    ui.label(egui::RichText::new("Checking…").color(palette.muted));
                } else if !auth.said.is_empty() || !auth.problem.is_empty() {
                    // (What went wrong, and what the system says
                    // meanwhile: a finger to be put on a reader.)
                    ui.horizontal_wrapped(|ui| {
                        if !auth.problem.is_empty() {
                            ui.label(egui::RichText::new(&auth.problem).color(palette.error));
                        }
                        if !auth.said.is_empty() && auth.said != auth.problem {
                            ui.label(egui::RichText::new(&auth.said).color(palette.text));
                        }
                    });
                } else if auth.checking {
                    ui.label(egui::RichText::new("Checking…").color(palette.muted));
                } else {
                    ui.label(
                        egui::RichText::new("Enter gives it · Esc refuses")
                            .size(12.0)
                            .color(palette.faint),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("Refuse").clicked() {
                        dismiss = true;
                    }
                });
            });
        // A password while the first check waits for a finger: to a check
        // beside it, begun once the state is free again.
        let mut beside = None;
        if submit && auth.may_go_beside() {
            log::debug!("a password is given while the system's check waits for something else");
            auth.beside = true;
            auth.problem.clear();
            beside = Some((
                auth.ask.user.clone(),
                auth.ask.cookie.clone(),
                std::mem::take(&mut auth.password),
            ));
        } else if submit {
            // The answer goes to the system's check, which goes on.
            if let Some((_, _, answer)) = auth.asked.take() {
                auth.checking = true;
                auth.problem.clear();
                auth.said.clear();
                // (What was typed goes to the check alone, never to the log.)
                log::debug!("the authentication dialog's answer goes to the system's check");
                let _ = answer.send(Some(std::mem::take(&mut auth.password)));
            }
        }
        if dismiss {
            // (Taken back, whatever the system's check is at: it is told
            // at its next question, and its verdict is nobody's.)
            log::debug!("the authentication dialog is dismissed");
            if let Some((_, _, answer)) = auth.asked.take() {
                let _ = answer.send(None);
            }
            let _ = auth.ask.answer.send_blocking(false);
            state.auth = None;
            if let Some(shell) = &state.verdicts {
                shell.send(Message::NextRequest);
            }
            return Flow::Close;
        }
        if let Some((user, cookie, typed)) = beside {
            let sender = state.verdicts.clone();
            drop(state);
            auth_check(shared, user, cookie, Some(typed), sender);
        }
        Flow::Continue
    }

    /// A display's name, a window's place on it (logical pixels from the
    /// display's corner) and the display's size, each where it is known.
    type FocusedPlace = (
        Option<String>,
        Option<(f32, f32, f32, f32)>,
        Option<(f32, f32)>,
    );

    /// How long after a panel asked the window manager for something of
    /// the shell's the shell's part of it is still taken for that panel's.
    const ASKED_FROM_PANEL: std::time::Duration = std::time::Duration::from_secs(2);

    /// A panel on `output` sends the window manager `command`: where that
    /// asks for something of the shell's, what the shell opens for it
    /// opens on that display (`asked_output`).
    fn asking_from(state: &State, output: &str, command: &str) {
        if matches!(
            serde_json::from_str::<gevrek_model::command::DispatchCommand>(command),
            Ok(gevrek_model::command::DispatchCommand::Shell { .. })
        ) {
            *state.asked_from.borrow_mut() = Some((output.to_string(), Instant::now()));
        }
    }

    /// The display what the window manager asks of the shell now opens
    /// on (`crate::panel::On`): the one of the panel it was pressed on a
    /// moment ago, else the one with the keyboard. Never merely where the
    /// pointer is.
    fn asked_output(state: &State) -> Option<String> {
        match state.asked_from.borrow_mut().take() {
            Some((output, when)) if when.elapsed() <= ASKED_FROM_PANEL => Some(output),
            _ => keyboard_output(state),
        }
    }

    /// The display with the keyboard's window, by its name.
    fn keyboard_output(state: &State) -> Option<String> {
        focused_place(state).0
    }

    /// The display that has the keyboard's window, and that window's
    /// place on it (logical pixels from the display's corner).
    fn focused_place(state: &State) -> FocusedPlace {
        let Some(wm) = &state.wm else {
            return (None, None, None);
        };
        let monitors = wm["monitors"].as_array().cloned().unwrap_or_default();
        let Some(monitor) = monitors
            .iter()
            .find(|monitor| monitor["is_focused"].as_bool().unwrap_or(false))
            .or(monitors.first())
        else {
            return (None, None, None);
        };
        let name = monitor["connector"]
            .as_str()
            .filter(|name| !name.is_empty())
            .or_else(|| monitor["name"].as_str())
            .map(str::to_string);
        let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0) as f32;
        let corner = (
            number(&monitor["position"]["x"]),
            number(&monitor["position"]["y"]),
        );
        let size = (
            number(&monitor["size"]["width"]),
            number(&monitor["size"]["height"]),
        );
        let window = monitor["workspaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|workspace| workspace["id"] == monitor["workspace"]["id"])
            .flat_map(|workspace| {
                workspace["detailed_windows"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .find(|window| window["is_focused"].as_bool().unwrap_or(false))
            .map(|window| {
                (
                    number(&window["position"]["x"]) - corner.0,
                    number(&window["position"]["y"]) - corner.1,
                    number(&window["size"]["width"]),
                    number(&window["size"]["height"]),
                )
            });
        (name, window, Some(size))
    }

    /// Say something of the shell's own as a notification.
    /// Something asked of the pinned programs (the `pins` command, a
    /// line of a taskbar button's menu): done, what is to be started
    /// started, and what cannot be said.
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
                    numbers.of(&list).and_then(|(panel, numbered)| {
                        crate::panel::activated(numbered, *index, *another)
                            .map(|activation| (activation, panel.to_string()))
                    })
                };
                match activation {
                    Some((crate::panel::Activation::Go(window), _)) => {
                        shared
                            .borrow()
                            .link
                            .send(Request::Dispatch(crate::panel::go_to_window(window)));
                    }
                    Some((crate::panel::Activation::Start(program), panel)) => {
                        let start = shared
                            .borrow()
                            .pins
                            .borrow_mut()
                            .with_installed(|board, apps| board.start_of(&list, &program, apps));
                        match start {
                            Some(start) => {
                                let output = crate::panel::key_display(&panel).to_string();
                                start_pinned(&shared.borrow(), start, Some(&output));
                                for id in shared.borrow().panels.values() {
                                    control.redraw(*id);
                                }
                            }
                            None => log::info!("pins: {program:?} starts nothing"),
                        }
                    }
                    None => log::debug!("pins: the taskbar has no button {index} to go to"),
                }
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
                    if let Some(id) = state.panels.get(&before) {
                        control.set_keyboard(*id, Keyboard::Never);
                    }
                }
                if let Some(id) = state.panels.get(&panel).copied() {
                    control.set_keyboard(id, Keyboard::Exclusive);
                    state.panel_keys = Some(panel);
                }
                for id in state.panels.values() {
                    control.redraw(*id);
                }
            }
            _ => act_on_pins(shared, &action, control),
        }
    }

    /// Whether the taskbars show their buttons' numbers: the keys that go
    /// to them by their numbers are held.
    fn numbers_shown(state: &State) -> bool {
        state.running.as_ref().is_some_and(|(config, _)| {
            crate::pins::number_keys(&config.desktop.bindings).contains(&state.held)
        })
    }

    /// The taskbar that has the keyboard gives it back.
    fn leave_taskbar_keys(shared: &Rc<RefCell<State>>, control: &mut Control) {
        let mut state = shared.borrow_mut();
        if let Some(panel) = state.panel_keys.take() {
            if let Some(id) = state.panels.get(&panel) {
                control.set_keyboard(*id, Keyboard::Never);
            }
            for id in state.panels.values() {
                control.redraw(*id);
            }
        }
    }

    /// Do what is asked of the pins: the panels drawn again where they
    /// changed, why not where they did not, a program started.
    fn act_on_pins(
        shared: &Rc<RefCell<State>>,
        action: &gevrek_model::command::PinsAction,
        control: &mut Control,
    ) {
        let acted = {
            let state = shared.borrow();
            let acted = state
                .pins
                .borrow_mut()
                .with_installed(|board, apps| board.act(action, state.wm.as_ref(), apps));
            acted
        };
        let mut refused = None;
        let start = crate::pins::after(
            acted,
            |why| refused = Some(why),
            || {
                for id in shared.borrow().panels.values() {
                    control.redraw(*id);
                }
            },
        );
        if let Some(why) = refused {
            show_osd(shared, Osd::words(icons::PUSH_PIN, &why), control);
        }
        if let Some(start) = start {
            start_pinned(&shared.borrow(), start, None);
        }
    }

    /// Start what a pinned program starts, as the launcher starts it: an
    /// installed program over the bus where it wants that, else by its
    /// command, which the window manager runs (its window on `output`
    /// where one is said); a file, a folder or an address with what
    /// opens it. An installed program is counted as the launcher counts
    /// it.
    fn start_pinned(state: &State, start: crate::pins::Start, output: Option<&str>) {
        use crate::pins::Start;
        let exec = |program: &str, args: &[String]| serde_json::json!({"command": "exec", "program": program, "args": args});
        match start {
            Start::App(app) => {
                if let Some(output) = output {
                    let expect = serde_json::json!({"command": "expect_window", "output": output});
                    state.link.send(Request::Dispatch(expect.to_string()));
                }
                let command = crate::launcher::start_command(&app, &state.terminal);
                if app.dbus_activatable {
                    let tell = state.link.teller();
                    let activation = crate::launcher::Activation {
                        app: app.id.clone(),
                        action: None,
                    };
                    crate::activate::start(activation, move || {
                        if !command.is_null() {
                            tell(Request::Dispatch(command.to_string()));
                        }
                    });
                } else if !command.is_null() {
                    state.link.send(Request::Dispatch(command.to_string()));
                }
                let path = crate::launcher::usage_file();
                crate::launcher::Usage::load(&path).bump(&app.id, &path);
                log::info!("pins: {} is started", app.name);
            }
            Start::Command { exec: words, cwd } => {
                let Some((program, args)) = words.split_first() else {
                    return;
                };
                if let Some(cwd) = cwd {
                    log::debug!("pins: {program} is started where gevrek runs, not in {cwd}");
                }
                state
                    .link
                    .send(Request::Dispatch(exec(program, args).to_string()));
            }
            Start::Open(place) => state
                .link
                .send(Request::Dispatch(exec("xdg-open", &[place]).to_string())),
        }
    }

    fn tell(state: &Rc<RefCell<State>>, summary: &str, body: &str, control: &mut Control) {
        tell_for(state, summary, body, -1, control);
    }

    /// The same; `stay_ms`: how long it stays (0: until it is pressed;
    /// less: the usual time).
    fn tell_for(
        state: &Rc<RefCell<State>>,
        summary: &str,
        body: &str,
        stay_ms: i32,
        control: &mut Control,
    ) {
        {
            let state = state.borrow();
            if let Some(command) = state.triggers.notified("gevrek", summary, body) {
                state.link.send(Request::Dispatch(command));
            }
        }
        note(state, "gevrek", summary, body, stay_ms, control);
    }

    /// The same, of `from`: gevrek, or another machine.
    fn note(
        state: &Rc<RefCell<State>>,
        from: &str,
        summary: &str,
        body: &str,
        stay_ms: i32,
        control: &mut Control,
    ) {
        // (For the usual time, `desktop.shell.notifications.stay_seconds`,
        // as on Windows: it stayed five seconds whatever was set.)
        state
            .borrow_mut()
            .notes
            .tell(from, summary, body, stay_ms, Instant::now());
        show_notes(state, control);
    }

    /// Write a picture to a file and say where it is.
    fn keep(
        state: &Rc<RefCell<State>>,
        picture: &crate::screenshot::Picture,
        control: &mut Control,
    ) {
        // On the clipboard too, to be pasted at once (where the clipboard
        // is kept by the shell).
        let wanted = state.borrow().screenshots.clone();
        let copied = wanted.clipboard
            && match (&state.borrow().clipboard, crate::screenshot::png(picture)) {
                (Some(clipboard), Ok(png)) => {
                    clipboard.put_picture(png);
                    true
                }
                _ => false,
            };
        // Only for pasting, where the configuration says so (and the
        // clipboard took it: a picture is never lost for that).
        if !wanted.save && copied {
            return tell(
                state,
                "Screenshot copied",
                "It is on the clipboard.",
                control,
            );
        }
        let folder = crate::screenshot::folder_of(&wanted.folder);
        match crate::screenshot::save(picture, &folder) {
            Ok(path) => tell(
                state,
                if copied {
                    "Screenshot saved and copied"
                } else {
                    "Screenshot saved"
                },
                &path.display().to_string(),
                control,
            ),
            Err(error) => tell(
                state,
                "The screenshot was not saved",
                &format!("{error:#}"),
                control,
            ),
        }
    }

    /// The recording's key: begin a film of the display with the
    /// keyboard (or, with `window`, of the place the window with the
    /// keyboard has now), or end the one that is going on and say where
    /// it is.
    fn toggle_recording(state: &Rc<RefCell<State>>, window: bool, control: &mut Control) {
        let going = state.borrow_mut().recording.take();
        if let Some(recording) = going {
            log::debug!("the recording ends: asked again");
            for id in state.borrow().panels.values() {
                control.redraw(*id);
            }
            // The file is finished beside the shell: it waits for nothing.
            if let Some(sender) = state.borrow().verdicts.clone() {
                if let Err(error) = std::thread::Builder::new()
                    .name("gevrek-record-end".to_string())
                    .spawn(move || {
                        sender.send(Message::Recorded(recording.finish()));
                    })
                {
                    log::warn!("the recording is not finished: no thread for it: {error}");
                }
            }
            return show_osd(state, Osd::words(icons::STOP, "Recording ended"), control);
        }
        let (output, ..) = focused_place(&state.borrow());
        let (of, words) = if window {
            // The window by its own pictures: it is followed wherever
            // it is moved to.
            let Some((title, app_id)) = state.borrow().wm.as_ref().and_then(focused_window) else {
                return tell(
                    state,
                    "No recording",
                    "No window has the keyboard to be recorded.",
                    control,
                );
            };
            (
                crate::record::Of::Window { title, app_id },
                "Recording the window: the same key ends it",
            )
        } else {
            (
                crate::record::Of::Display { output, part: None },
                "Recording the screen: the same key ends it",
            )
        };
        begin_recording(state, of, words, control);
    }

    /// The title and the program of the window that has the keyboard.
    fn focused_window(wm: &serde_json::Value) -> Option<(String, String)> {
        window_in_use(wm).map(|window| {
            let said = |key: &str| window[key].as_str().unwrap_or_default().to_string();
            (said("title"), said("app_id"))
        })
    }

    fn window_in_use(wm: &serde_json::Value) -> Option<&serde_json::Value> {
        wm["monitors"]
            .as_array()?
            .iter()
            .flat_map(|monitor| monitor["workspace"]["detailed_windows"].as_array())
            .flatten()
            .find(|window| window["is_focused"].as_bool().unwrap_or(false))
    }

    /// The same window, as its program is asked of it.
    fn told_window(wm: &serde_json::Value) -> Option<gevrek_launch::tools::Window> {
        let window = window_in_use(wm)?;
        Some(gevrek_launch::tools::Window {
            id: window["window_id"].as_u64()?,
            process: window["pid"].as_u64().unwrap_or_default() as u32,
            title: window["title"].as_str().unwrap_or_default().to_string(),
        })
    }

    /// Begin a film of something, and say so.
    fn begin_recording(
        state: &Rc<RefCell<State>>,
        of: crate::record::Of,
        words: &str,
        control: &mut Control,
    ) {
        let (folder, sound) = {
            let state = state.borrow();
            (
                crate::screenshot::folder_of(&state.screenshots.folder),
                state.screenshots.record_sound,
            )
        };
        match crate::record::start(of, &folder, sound) {
            Ok(recording) => {
                // (Asked for and not to be had: said, and the film is
                // taken without it.)
                let silent = sound && !recording.sound;
                {
                    let mut state = state.borrow_mut();
                    state.recording = Some(recording);
                    // (Its mark comes on the panels.)
                    for id in state.panels.values() {
                        control.redraw(*id);
                    }
                }
                if silent {
                    tell(
                        state,
                        "Recording without sound",
                        "GStreamer cannot listen to the sound server here (its pulsesrc is missing).",
                        control,
                    );
                }
                show_osd(state, Osd::words(icons::RECORD, words), control);
            }
            Err(error) => tell(state, "No recording", &format!("{error:#}"), control),
        }
    }

    /// A screenshot key: the display, the focused window, or a part
    /// chosen by dragging.
    fn screenshot(state: &Rc<RefCell<State>>, which: &str, control: &mut Control) {
        let (output, window, logical) = focused_place(&state.borrow());
        log::debug!(
            "a screenshot ({which}) of {}",
            output.as_deref().unwrap_or("the display")
        );
        let picture = match crate::screenshot::take(output.as_deref()) {
            Ok(picture) => picture,
            Err(error) => {
                log::debug!("no picture of the screen: {error:#}");
                return tell(
                    state,
                    "No picture of the screen",
                    &format!("{error:#}"),
                    control,
                );
            }
        };
        // The picture is in the display's own pixels; places are logical.
        let scale = logical
            .filter(|size| size.0 > 0.0)
            .map_or(1.0, |size| picture.width as f32 / size.0);
        match which {
            "screenshot_window" => {
                let part = window.and_then(|(x, y, width, height)| {
                    let device = |value: f32| (value * scale).round().max(0.0) as u32;
                    crate::screenshot::crop(
                        &picture,
                        (device(x), device(y), device(width), device(height)),
                    )
                });
                match part {
                    Some(part) => keep(state, &part, control),
                    None => tell(
                        state,
                        "No window has the keyboard",
                        "The whole display was not taken instead.",
                        control,
                    ),
                }
            }
            "screenshot_region" => {
                if state.borrow().region.is_some() {
                    return;
                }
                state.borrow_mut().region_output = output.clone();
                let place = Place {
                    name: "gevrek-screenshot".to_string(),
                    edge: Edge::Fill,
                    level: Level::Overlay,
                    width: 0,
                    height: 0,
                    reserve: false,
                    overhang: 0,
                    keyboard: Keyboard::Exclusive,
                    margin: 0,
                    output,
                };
                let picture = Rc::new(picture);
                let shared = Rc::clone(state);
                let mut texture: Option<egui::TextureHandle> = None;
                let id = control.open(place, move |ui, control| {
                    draw_region(&shared, ui, control, &mut texture)
                });
                state.borrow_mut().region = Some((id, picture, None));
            }
            _ => keep(state, &picture, control),
        }
    }

    /// Write a picture an application asked for through the portal to
    /// a file of gevrek's own (under the cache), for the portal to hand
    /// on. `None` where it could not be written.
    fn hand_over(picture: &crate::screenshot::Picture) -> Option<std::path::PathBuf> {
        let folder = gevrek_model::paths::cache_dir().join("portal");
        match crate::screenshot::save(picture, &folder) {
            Ok(file) => Some(file),
            Err(error) => {
                log::warn!("the picture an application asked for was not written: {error:#}");
                None
            }
        }
    }

    /// An application asks (through the portal) for a picture of the
    /// screen: the display that has the keyboard at once, or what the
    /// user chooses of it.
    fn picture_asked(
        state: &Rc<RefCell<State>>,
        ask: crate::portal::PictureAsk,
        control: &mut Control,
    ) {
        if !ask.interactive {
            let (output, ..) = focused_place(&state.borrow());
            let file = match crate::screenshot::take(output.as_deref()) {
                Ok(picture) => hand_over(&picture),
                Err(error) => {
                    log::warn!("no picture of the screen for an application: {error:#}");
                    None
                }
            };
            log::debug!(
                "an application asked for a picture of the screen: {}",
                if file.is_some() { "given" } else { "none" }
            );
            let _ = ask.answer.send_blocking(file);
            return;
        }
        choose_for(state, RegionFor::Picture(ask.answer), control);
    }

    /// The frozen picture of the display is put up for this purpose;
    /// where it cannot be (one is up already, no picture is to be had)
    /// whoever asked is told that nothing was chosen.
    fn choose_for(state: &Rc<RefCell<State>>, purpose: RegionFor, control: &mut Control) {
        let refuse = |purpose: RegionFor| match purpose {
            RegionFor::Picture(answer) => {
                log::debug!("an application's picture of the screen is refused: one is chosen already, or none can be had");
                let _ = answer.send_blocking(None);
            }
            RegionFor::Colour(answer) => {
                log::debug!("an application's colour is refused: a part is chosen already, or no picture can be had");
                let _ = answer.send_blocking(None);
            }
            _ => {}
        };
        if state.borrow().region.is_some() {
            return refuse(purpose);
        }
        state.borrow_mut().region_for = purpose;
        screenshot(state, "screenshot_region", control);
        if state.borrow().region.is_none() {
            let purpose = std::mem::take(&mut state.borrow_mut().region_for);
            refuse(purpose);
        }
    }

    /// The frozen picture of the display, to drag a part out of.
    fn draw_region(
        shared: &Rc<RefCell<State>>,
        ui: &mut egui::Ui,
        control: &mut Control,
        texture: &mut Option<egui::TextureHandle>,
    ) -> Flow {
        let context = ui.ctx().clone();
        let (picture, began, accent) = {
            let state = shared.borrow();
            let Some((_, picture, began)) = &state.region else {
                return Flow::Close;
            };
            (Rc::clone(picture), *began, state.accent)
        };
        let shown = texture.get_or_insert_with(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [picture.width as usize, picture.height as usize],
                &picture.pixels,
            );
            context.load_texture("gevrek screenshot", image, egui::TextureOptions::LINEAR)
        });
        let screen = ui.max_rect();
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter();
        let for_colour = matches!(shared.borrow().region_for, RegionFor::Colour(_));
        // (A colour is picked from the picture as it is, not dimmed.)
        let light = if for_colour { 255 } else { 110 };
        painter.image(shown.id(), screen, whole, egui::Color32::from_gray(light));
        context.set_cursor_icon(egui::CursorIcon::Crosshair);
        // The picture's pixel under a place on the surface.
        let pixel_at = |at: egui::Pos2| -> Option<[u8; 3]> {
            let x = ((at.x / screen.width()) * picture.width as f32) as i64;
            let y = ((at.y / screen.height()) * picture.height as f32) as i64;
            if x < 0 || y < 0 || x >= i64::from(picture.width) || y >= i64::from(picture.height) {
                return None;
            }
            let index = (y as usize * picture.width as usize + x as usize) * 4;
            picture
                .pixels
                .get(index..index + 3)
                .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        };
        let response = ui.interact(screen, ui.scope_id().with("region"), egui::Sense::drag());
        let pointer = response.interact_pointer_pos();
        if response.drag_started() {
            if let (Some(at), Some(region)) = (pointer, shared.borrow_mut().region.as_mut()) {
                region.2 = Some(at);
            }
        }
        let chosen = began
            .zip(pointer.or_else(|| context.pointer_latest_pos()))
            .map(|(from, to)| egui::Rect::from_two_pos(from, to))
            .filter(|_| !for_colour);
        if for_colour {
            // The colour under the pointer, shown beside it.
            if let Some((at, [red, green, blue])) = context
                .pointer_latest_pos()
                .and_then(|at| pixel_at(at).map(|pixel| (at, pixel)))
            {
                let swatch =
                    egui::Rect::from_min_size(at + egui::vec2(18.0, 18.0), egui::vec2(44.0, 44.0));
                painter.rect_filled(swatch, 6.0, egui::Color32::from_rgb(red, green, blue));
                painter.rect_stroke(
                    swatch,
                    6.0,
                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                    egui::StrokeKind::Outside,
                );
            }
            painter.text(
                screen.center_top() + egui::vec2(0.0, 40.0),
                egui::Align2::CENTER_CENTER,
                "Press on the colour to take · Esc leaves",
                egui::FontId::proportional(16.0),
                egui::Color32::WHITE,
            );
        } else if let Some(part) = chosen {
            // The chosen part at its full light, with an edge.
            let uv = egui::Rect::from_min_max(
                egui::pos2(part.min.x / screen.width(), part.min.y / screen.height()),
                egui::pos2(part.max.x / screen.width(), part.max.y / screen.height()),
            );
            painter.image(shown.id(), part, uv, egui::Color32::WHITE);
            painter.rect_stroke(
                part,
                0.0,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Outside,
            );
        } else {
            painter.text(
                screen.center_top() + egui::vec2(0.0, 40.0),
                egui::Align2::CENTER_CENTER,
                match shared.borrow().region_for {
                    RegionFor::Film => "Drag over the part to record · Esc leaves",
                    RegionFor::Picture(_) => {
                        "Drag over the part to hand over, or press for all of it · Esc leaves"
                    }
                    _ => "Drag over the part to keep · Esc leaves",
                },
                egui::FontId::proportional(16.0),
                egui::Color32::WHITE,
            );
        }
        let mut done =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut taken = None;
        let mut pixels = None;
        // Let go where it was pressed: no part, but a place.
        let mut pressed_at = None;
        // (A press let go at once may never have been a drag to the
        // toolkit: the button going up ends it all the same.)
        let let_go =
            response.drag_stopped() || context.input(|input| input.pointer.primary_released());
        if let_go {
            if chosen.is_none_or(|part| part.width() < 3.0 && part.height() < 3.0) {
                pressed_at = pointer.or_else(|| context.pointer_latest_pos());
            }
            if let Some(part) = chosen.filter(|part| part.width() >= 3.0 && part.height() >= 3.0) {
                let across = picture.width as f32 / screen.width();
                let down = picture.height as f32 / screen.height();
                let part = (
                    (part.min.x * across).round().max(0.0) as u32,
                    (part.min.y * down).round().max(0.0) as u32,
                    (part.width() * across).round() as u32,
                    (part.height() * down).round() as u32,
                );
                pixels = Some(part);
                taken = crate::screenshot::crop(&picture, part);
            }
            done = true;
        }
        if done {
            let (purpose, output) = {
                let mut state = shared.borrow_mut();
                state.region = None;
                (
                    std::mem::take(&mut state.region_for),
                    state.region_output.take(),
                )
            };
            match (purpose, pixels, taken) {
                // Chosen to be filmed: from now on, that part.
                (RegionFor::Film, Some(part), _) => begin_recording(
                    shared,
                    crate::record::Of::Display {
                        output,
                        part: Some(part),
                    },
                    "Recording the part: the same key ends it",
                    control,
                ),
                (RegionFor::Keep, _, Some(part)) => keep(shared, &part, control),
                // For an application: the part, or all of the display
                // where it was only pressed on; nothing where it was left.
                (RegionFor::Picture(answer), _, taken) => {
                    let wanted = taken.or_else(|| {
                        pressed_at.map(|_| crate::screenshot::Picture {
                            width: picture.width,
                            height: picture.height,
                            pixels: picture.pixels.clone(),
                        })
                    });
                    let file = wanted.and_then(|picture| hand_over(&picture));
                    log::debug!(
                        "an application's picture of the screen: {}",
                        if file.is_some() {
                            "given"
                        } else {
                            "left by the person"
                        }
                    );
                    let _ = answer.send_blocking(file);
                }
                (RegionFor::Colour(answer), _, _) => {
                    let colour = pressed_at.and_then(pixel_at).map(|[red, green, blue]| {
                        (
                            f64::from(red) / 255.0,
                            f64::from(green) / 255.0,
                            f64::from(blue) / 255.0,
                        )
                    });
                    log::debug!(
                        "an application's colour: {}",
                        if colour.is_some() {
                            "picked"
                        } else {
                            "left by the person"
                        }
                    );
                    let _ = answer.send_blocking(colour);
                }
                _ => {}
            }
            return Flow::Close;
        }
        Flow::Continue
    }

    /// A frosted surface is about to open: the display is taken as it is
    /// now (beside what draws) for its glass to show, windows and all.
    /// Until that has come the glass shows the wallpaper.
    fn glass_scene(state: &Rc<RefCell<State>>) {
        let mut state = state.borrow_mut();
        // (Another frosted surface is open: its picture serves, and has
        // not this one in it.)
        if !state.glass.enabled || state.centre.is_some() || state.control_centre.is_some() {
            return;
        }
        state.frost_scene = None;
        state.frost_asked += 1;
        let asked = state.frost_asked;
        let (output, ..) = focused_place(&state);
        let Some(sender) = state.verdicts.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let picture = crate::screenshot::take(output.as_deref())
                .ok()
                .and_then(|taken| {
                    crate::frost::frosted_scene(taken.width, taken.height, taken.pixels)
                });
            sender.send(Message::Scene(asked, picture));
        });
    }

    /// Open the notification centre (what arrived, to look at again), or
    /// close it when it is open.
    fn toggle_centre(state: &Rc<RefCell<State>>, output: Option<String>, control: &mut Control) {
        // Open: it goes (the way it came), and is closed when it is gone.
        if let Some((id, coming)) = state.borrow_mut().centre.as_mut() {
            log::debug!("the notification centre goes: asked again");
            coming.leave(Instant::now());
            control.redraw(*id);
            return;
        }
        log::debug!("the notification centre is opened");
        glass_scene(state);
        let place = Place {
            name: "gevrek-notification-centre".to_string(),
            edge: Edge::Right,
            level: Level::Overlay,
            width: 400,
            height: 0,
            reserve: false,
            // (It does not take the keyboard from the window that has
            // it: it has the keyboard when something in it is pressed.)
            overhang: 0,
            keyboard: Keyboard::OnDemand,
            margin: 12,
            // (On the display it was asked for on: `crate::panel::On`.)
            output: output.clone(),
        };
        let shared = Rc::clone(state);
        let mut query = String::new();
        let mut fonts = false;
        let id = control.open(place, move |ui, _| {
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::Notifications,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let escape = context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let now = Instant::now();
            let Some((_, coming)) = state.centre else {
                return Flow::Close;
            };
            if coming.gone(now, state.moving) {
                state.centre = None;
                return Flow::Close;
            }
            let glass = crate::frost::texture(
                &context,
                state.frost_scene.as_ref().or(state.frost.as_ref()),
            );
            let display = state
                .wm
                .as_ref()
                .and_then(crate::frost::display_with_keyboard)
                .unwrap_or(egui::Vec2::ZERO);
            let look = crate::frost::Look {
                glass: glass.as_ref().filter(|_| state.glass.enabled),
                tint: state.glass.tint,
                // (At the right edge, a margin in from it and from the top.)
                origin: egui::pos2(display.x - 12.0 - 400.0, 12.0),
                display,
                shown: coming.shown(now, state.moving),
                from_right: true,
            };
            crate::coach::mark(
                ui.ctx(),
                (state.ringed == Some("gevrek-notification-centre")).then_some(state.accent),
            );
            let asked = crate::notifications::draw_centre(
                ui,
                &palette,
                &state.notes,
                now,
                &mut query,
                &look,
                state.clipboard.is_some(),
            );
            if let Some(id) = asked.copy {
                copy_note(&state, id);
            }
            let close = escape || asked.close;
            state.notes.quiet = asked.quiet;
            if let Some(id) = asked.forget_one {
                state.notes.forget_one(id);

                context.request_repaint();
            }
            if asked.forget {
                state.notes.forget_history();
            }
            if close {
                if let Some((_, coming)) = state.centre.as_mut() {
                    coming.leave(now);
                }
                context.request_repaint();
            }
            Flow::Continue
        });
        // (Beside the panels, not over them, where there is room.)
        control.keep_clear_of_panels(id);
        state.borrow_mut().centre = Some((id, crate::frost::Coming::new(Instant::now())));
    }

    /// Open the control centre, or close it when it is open.
    fn toggle_control(state: &Rc<RefCell<State>>, output: Option<String>, control: &mut Control) {
        // Open: it goes (the way it came), and is closed when it is gone.
        if let Some((id, _, _, coming)) = state.borrow_mut().control_centre.as_mut() {
            log::debug!("the control centre goes: asked again");
            coming.leave(Instant::now());
            control.redraw(*id);
            return;
        }
        log::debug!("the control centre is opened");
        glass_scene(state);
        let place = Place {
            name: "gevrek-control-centre".to_string(),
            edge: Edge::Right,
            level: Level::Overlay,
            width: crate::control::WIDTH,
            height: 0,
            reserve: false,
            // (It does not take the keyboard from the window that has
            // it: it has the keyboard when something in it is pressed.)
            overhang: 0,
            keyboard: Keyboard::OnDemand,
            margin: 12,
            // (On the display it was asked for on: `crate::panel::On`.)
            output: output.clone(),
        };
        let shared = Rc::clone(state);
        let mut fonts = false;
        let id = control.open(place, move |ui, control| {
            let context = ui.ctx().clone();
            let asked = {
                let mut state = shared.borrow_mut();
                let state = &mut *state;
                if !fonts {
                    theme::install_fonts_for(
                        &context,
                        &state.settings,
                        gevrek_ui::fonts::Area::ControlCentre,
                    );
                    fonts = true;
                }
                let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
                theme::apply(&context, &palette, &state.settings);
                let escape = context
                    .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                let now = Instant::now();
                let moving = state.moving;
                let glass = crate::frost::texture(
                    &context,
                    state.frost_scene.as_ref().or(state.frost.as_ref()),
                );
                let display = state
                    .wm
                    .as_ref()
                    .and_then(crate::frost::display_with_keyboard)
                    .unwrap_or(egui::Vec2::ZERO);
                let Some((_, held, mixer, coming)) = state.control_centre.as_mut() else {
                    return Flow::Close;
                };
                if coming.gone(now, moving) {
                    state.control_centre = None;
                    return Flow::Close;
                }
                let look = crate::frost::Look {
                    glass: glass.as_ref().filter(|_| state.glass.enabled),
                    tint: state.glass.tint,
                    // (At the right edge, a margin in from it and from the top.)
                    origin: egui::pos2(display.x - 12.0 - crate::control::WIDTH as f32, 12.0),
                    display,
                    shown: coming.shown(now, moving),
                    from_right: true,
                };
                let facts = crate::control::Facts {
                    volume: state.system.volume,
                    outputs: mixer.outputs.clone(),
                    inputs: mixer.inputs.clone(),
                    streams: mixer.streams.clone(),
                    brightness: state.system.brightness,
                    quiet: state.notes.quiet,
                    night_light: state.night_light,
                    recording: state.recording.is_some(),
                    profiles: state.power_profiles.clone(),
                    network: state.system.network.clone(),
                    playing: state.playing.clone(),
                    bluetooth: state.bluetooth.clone(),
                    wifi: state.wifi.clone(),
                    joining: state.wifi_joining.clone(),
                    wifi_looking: state.wifi_looking,
                };
                crate::coach::mark(
                    ui.ctx(),
                    (state.ringed == Some("gevrek-control-centre")).then_some(state.accent),
                );
                let mut asked = crate::control::draw(ui, &palette, &facts, held, &look);
                if escape {
                    asked.push(crate::control::Ask::Close);
                }
                asked
            };
            let mut close = false;
            for ask in asked {
                use crate::control::Ask;
                use gevrek_system::sound::{self, Device};
                // What takes a moment is done beside the shell, which is
                // told how things stand afterwards.
                let beside = |work: Box<dyn FnOnce() + Send>| {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            work();
                            sender.send(Message::System(crate::panel::SystemView::read()));
                        });
                    }
                };
                match ask {
                    Ask::Close => close = true,
                    Ask::Volume(step) => beside(Box::new(move || {
                        sound::change(Device::Speaker, step);
                    })),
                    Ask::Mute => beside(Box::new(|| {
                        sound::toggle_mute(Device::Speaker);
                    })),
                    Ask::Output(_) | Ask::Input(_) | Ask::Stream(..) | Ask::StreamMute(_) => {
                        if let Some(sender) = shared.borrow().verdicts.clone() {
                            std::thread::spawn(move || {
                                match ask {
                                    Ask::Output(device) => sound::choose_output(device),
                                    Ask::Input(device) => sound::choose_input(device),
                                    Ask::Stream(id, percent) => sound::set_stream(id, percent),
                                    Ask::StreamMute(id) => sound::toggle_stream_mute(id),
                                    _ => false,
                                };
                                sender.send(Message::Mixer(sound::mixer()));
                                sender.send(Message::System(crate::panel::SystemView::read()));
                            });
                        }
                    }
                    Ask::Brightness(step) => beside(Box::new(move || {
                        gevrek_system::brightness::change(step);
                    })),
                    Ask::Quiet(quiet) => shared.borrow_mut().notes.quiet = quiet,
                    Ask::NightLight => {
                        let mut state = shared.borrow_mut();
                        // (Shown at once; the configuration says the same
                        // when it comes.)
                        state.night_light = !state.night_light;
                        let command =
                            serde_json::json!({"command": "shell", "action": "night_light"});
                        state.link.send(Request::Dispatch(command.to_string()));
                        state.link.send(Request::Fetch);
                    }
                    Ask::Media(what) => {
                        let sender = shared.borrow().verdicts.clone();
                        std::thread::spawn(move || {
                            crate::media::tell(what);
                            // (The player has taken the key in a moment.)
                            std::thread::sleep(std::time::Duration::from_millis(400));
                            if let Some(sender) = sender {
                                sender.send(Message::Playing(crate::media::playing()));
                            }
                        });
                    }
                    Ask::Record => toggle_recording(&shared, false, control),
                    Ask::Lock => {
                        let command = serde_json::json!({"command": "shell", "action": "lock"});
                        shared
                            .borrow()
                            .link
                            .send(Request::Dispatch(command.to_string()));
                        close = true;
                    }
                    Ask::PowerMenu => {
                        close = true;
                        // (On the display the control centre is on.)
                        toggle_power(&shared, output.clone(), control);
                    }
                    Ask::Settings(page) => {
                        close = true;
                        crate::control::open_studio(page);
                    }
                    Ask::Wifi(on) => {
                        if let Some(sender) = shared.borrow().verdicts.clone() {
                            std::thread::spawn(move || {
                                gevrek_system::wifi::set_enabled(on);
                                if on {
                                    // (A radio that has just come on has
                                    // heard nothing yet.)
                                    look_for_networks(&sender);
                                } else {
                                    sender.send(Message::Wifi(gevrek_system::wifi::read()));
                                }
                                sender.send(Message::System(crate::panel::SystemView::read()));
                            });
                        }
                    }
                    Ask::WifiJoin {
                        name,
                        known,
                        password,
                    } => {
                        let sender = {
                            let mut state = shared.borrow_mut();
                            state.wifi_joining = Some(name.clone());
                            state.verdicts.clone()
                        };
                        if let Some(sender) = sender {
                            std::thread::spawn(move || {
                                if !gevrek_system::wifi::join(&name, known, password.as_deref()) {
                                    log::warn!("the wireless network {name} was not joined");
                                }
                                sender.send(Message::Wifi(gevrek_system::wifi::read()));
                                sender.send(Message::System(crate::panel::SystemView::read()));
                            });
                        }
                        context.request_repaint();
                    }
                    Ask::Bluetooth(on) => {
                        if let Some(sender) = shared.borrow().verdicts.clone() {
                            std::thread::spawn(move || {
                                gevrek_system::bluetooth::set_power(on);
                                // (The radio takes a moment to follow:
                                // told as it stands until it has.)
                                for _ in 0..12 {
                                    let now = gevrek_system::bluetooth::read();
                                    let there =
                                        now.as_ref().is_none_or(|radio| radio.powered == on);
                                    sender.send(Message::Bluetooth(now));
                                    if there {
                                        break;
                                    }
                                    std::thread::sleep(std::time::Duration::from_millis(500));
                                }
                            });
                        }
                    }
                    Ask::BluetoothDevice(address, on) => {
                        if let Some(sender) = shared.borrow().verdicts.clone() {
                            std::thread::spawn(move || {
                                gevrek_system::bluetooth::connect(&address, on);
                                sender.send(Message::Bluetooth(gevrek_system::bluetooth::read()));
                            });
                        }
                    }
                    Ask::Profile(profile) => {
                        if let Some(sender) = shared.borrow().verdicts.clone() {
                            std::thread::spawn(move || {
                                gevrek_system::power_profile::choose(&profile);
                                sender
                                    .send(Message::Profiles(gevrek_system::power_profile::read()));
                            });
                        }
                    }
                }
            }
            if close {
                // It goes; the surface is closed when it is gone.
                if let Some((_, _, _, coming)) = shared.borrow_mut().control_centre.as_mut() {
                    coming.leave(Instant::now());
                }
                context.request_repaint();
            }
            Flow::Continue
        });
        // The devices to play on, as the sound server lists them now,
        // and the machine's power profiles. (The programs that play and
        // the devices to record from come a moment later: each program
        // is asked for its loudness.)
        let outputs = gevrek_system::sound::Mixer {
            outputs: gevrek_system::sound::outputs(),
            ..Default::default()
        };
        let profiles = gevrek_system::power_profile::read();
        // What is playing, and how bluetooth stands, are asked beside
        // the shell.
        if let Some(sender) = state.borrow().verdicts.clone() {
            std::thread::spawn(move || {
                sender.send(Message::Mixer(gevrek_system::sound::mixer()));
                sender.send(Message::Playing(crate::media::playing()));
                sender.send(Message::Bluetooth(gevrek_system::bluetooth::read()));
                // (Last: looking for networks may take a few seconds.)
                let wifi = gevrek_system::wifi::read();
                let none_heard = wifi
                    .as_ref()
                    .is_some_and(|wifi| wifi.enabled && wifi.networks.is_empty());
                sender.send(Message::Wifi(wifi));
                if none_heard {
                    look_for_networks(&sender);
                }
            });
        }
        let mut state = state.borrow_mut();
        state.power_profiles = profiles;
        // (Beside the panels, not over them, where there is room.)
        control.keep_clear_of_panels(id);
        state.control_centre = Some((
            id,
            Default::default(),
            outputs,
            crate::frost::Coming::new(Instant::now()),
        ));
    }

    /// Ask the system to look for wireless networks and tell how the
    /// wireless side stands until some are heard (a radio that has just
    /// come on, or a list that was never asked for, has none at first),
    /// for a dozen seconds at most.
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
            std::thread::sleep(std::time::Duration::from_millis(1500));
            // (Asked again half way: the first asking may have come
            // before the radio was ready to look.)
            if round == 3 {
                gevrek_system::wifi::rescan();
            }
        }
        sender.send(Message::WifiLooking(false));
    }

    /// The running configuration is another: the zones of the desktop
    /// are started, told, or put away, as it says
    /// (`desktop.zones.enabled`).
    fn zones_configured(state: &Rc<RefCell<State>>, control: &mut Control) {
        let mut shared = state.borrow_mut();
        let shared = &mut *shared;
        let Some(config) = shared
            .running
            .as_ref()
            .map(|(config, _)| config.desktop.zones.clone())
        else {
            return;
        };
        let Some(sender) = shared.verdicts.clone() else {
            return;
        };
        let look = Rc::clone(state);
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
                    let context = ui.ctx();
                    if !*fonts {
                        theme::install_fonts_for(
                            context,
                            &state.settings,
                            gevrek_ui::fonts::Area::Zones,
                        );
                        *fonts = true;
                    }
                    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
                    theme::apply(context, &palette, &state.settings);
                    (palette, state.settings.clone())
                })
            },
            // What an item opens is started by the window manager, as
            // what the launcher starts is: no child of the shell.
            || {
                let tell = shared.link.teller();
                crate::zones::Starter {
                    dispatch: Box::new(move |command| tell(Request::Dispatch(command))),
                    terminal: shared.terminal.clone(),
                }
            },
            // (Nothing draws desktop icons here but the zones.)
            false,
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
        if let Some((mut config, _)) = state.running.clone() {
            config.desktop.zones = changed;
            apply_configuration(&mut state, config);
        }
    }

    /// Open the power menu, or close it when it is open.
    fn toggle_power(state: &Rc<RefCell<State>>, output: Option<String>, control: &mut Control) {
        if let Some((id, ..)) = state.borrow_mut().power.take() {
            log::debug!("the power menu is closed: asked again");
            control.close(id);
            return;
        }
        log::debug!("the power menu is opened");
        let place = Place {
            name: "gevrek-power".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: crate::power::SIZE.0,
            height: crate::power::SIZE.1,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            // (On the display it was asked for on: `crate::panel::On`.)
            output: output.clone(),
        };
        let shared = Rc::clone(state);
        let mut fonts = false;
        let id = control.open(place, move |ui, _| {
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::ControlCentre,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let Some((_, armed, problem)) = state.power.clone() else {
                return Flow::Close;
            };
            let mut close = context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            crate::coach::mark(
                ui.ctx(),
                (state.ringed == Some("gevrek-power")).then_some(state.accent),
            );
            let chosen = crate::power::draw(ui, &palette, armed, &problem);
            if let Some(choice) = chosen {
                match crate::power::step(choice, armed) {
                    crate::power::Step::CarryOut(choice) => {
                        let done = match choice.command() {
                            Some(command) => {
                                state.link.send(Request::Dispatch(command.to_string()));
                                Ok(())
                            }
                            None => crate::power::ask_machine(choice),
                        };
                        match done {
                            Ok(()) => close = true,
                            Err(why) => {
                                if let Some(power) = state.power.as_mut() {
                                    power.1 = None;
                                    power.2 = why;
                                }
                            }
                        }
                    }
                    crate::power::Step::Arm(choice) => {
                        if let Some(power) = state.power.as_mut() {
                            power.1 = Some(choice);
                            power.2.clear();
                        }
                    }
                }
                context.request_repaint();
            }
            if close {
                state.power = None;
                return Flow::Close;
            }
            Flow::Continue
        });
        state.borrow_mut().power = Some((id, None, String::new()));
    }

    /// Give the window manager a configuration the shell changed (a
    /// workspace's title, what the taskbar shows). It is the shell's own
    /// from this moment, so that a second change made before the window
    /// manager has answered builds on the first; the revision it answers
    /// with is taken in `Event::Applied`, and a change it refuses is told
    /// and the running configuration fetched again.
    fn apply_configuration(state: &mut State, changed: gevrek_model::config::Config) {
        let revision = state.running.as_ref().map_or(0, |(_, revision)| *revision);
        state.link.send(Request::Apply {
            config: Box::new(changed.clone()),
            base_revision: revision,
            client_id: "gevrek-shell".to_string(),
        });
        crate::launcher::remember_by(&changed.desktop.shell.launcher);
        state.running = Some((changed, revision));
    }

    /// Ask for a workspace's new name, in a small box on the display of
    /// the panel whose tab was pressed. Enter gives the workspace of that
    /// display the name as its title, and leaves the workspaces of that
    /// name on the other displays as they are (`panel::renaming`): it is
    /// written into the configuration, which the window manager takes in
    /// at once and has again when it is started anew. A name that cannot
    /// be is said in the box, which stays.
    ///
    /// `display` is the output the box is put on; `place` the display as
    /// the window manager and the configuration name it, `name` what the
    /// workspace is known by there, `label` what it is shown by now.
    fn ask_workspace_name(
        state: &Rc<RefCell<State>>,
        control: &mut Control,
        display: &str,
        place: gevrek_model::settings::DisplayRef,
        name: &str,
        label: &str,
    ) {
        if let Some((id, ..)) = state.borrow_mut().rename.take() {
            control.close(id);
        }
        let surface = Place {
            name: "gevrek-rename".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: crate::panel::RENAME_SIZE.0,
            height: crate::panel::RENAME_SIZE.1,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            output: Some(display.to_string()),
        };
        let key = name.to_string();
        let shared = Rc::clone(state);
        let mut fonts = false;
        let id = control.open(surface, move |ui, _| {
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            if !fonts {
                theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let Some((_, old, mut name, mut problem)) = state.rename.clone() else {
                return Flow::Close;
            };
            let mut close = context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let before = name.clone();
            match crate::panel::rename_box(ui, &palette, &old, &mut name, &problem) {
                Some(true) => {
                    let running = state.running.as_ref().map(|(config, _)| config);
                    match crate::panel::renaming(running, &place, &key, &name) {
                        crate::panel::Renaming::Nothing => close = true,
                        crate::panel::Renaming::Refused(why) => problem = why,
                        crate::panel::Renaming::Apply(changed) => {
                            log::info!(
                                "workspace {key:?} of {} is shown as {:?} from now on",
                                place.name(),
                                name.trim()
                            );
                            apply_configuration(state, *changed);
                            state
                                .link
                                .send(Request::StateAfter(std::time::Duration::from_millis(120)));
                            close = true;
                        }
                    }
                }
                Some(false) => close = true,
                None => {
                    if name != before {
                        problem.clear();
                    }
                }
            }
            if close {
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

    /// How long the on-screen display stays after the last key.
    const OSD_STAY: std::time::Duration = crate::osd::STAY;

    /// A key of the keyboard's top row: do it, and say what was done.
    fn key_action(state: &Rc<RefCell<State>>, action: &str, control: &mut Control) {
        use gevrek_system::sound::{self, Device};
        let level_of = Osd::sound;
        let player =
            |ask: crate::media::Ask, icon: &'static str, words: &str| match crate::media::tell(ask)
            {
                Some(name) => Osd::words(icon, format!("{words}: {name}")),
                None => Osd::words(icon, "Nothing is playing"),
            };
        let osd = match action {
            "volume_up" => level_of(Device::Speaker, sound::change(Device::Speaker, 5)),
            "volume_down" => level_of(Device::Speaker, sound::change(Device::Speaker, -5)),
            "volume_mute" => level_of(Device::Speaker, sound::toggle_mute(Device::Speaker)),
            "mic_mute" => level_of(Device::Microphone, sound::toggle_mute(Device::Microphone)),
            "media_play_pause" => player(
                crate::media::Ask::PlayPause,
                icons::PLAY_PAUSE,
                "Play or pause",
            ),
            "media_next" => player(crate::media::Ask::Next, icons::SKIP_FORWARD, "Next"),
            "media_previous" => player(crate::media::Ask::Previous, icons::SKIP_BACK, "Previous"),
            "media_stop" => player(crate::media::Ask::Stop, icons::STOP, "Stop"),
            "brightness_up" => Osd::brightness(gevrek_system::brightness::change(5)),
            "brightness_down" => Osd::brightness(gevrek_system::brightness::change(-5)),
            // What the shell does not do yet is left alone, without a word.
            _ => return,
        };
        // (The volume is changed either way; shown unless the
        // configuration leaves that to something else.)
        if action.starts_with("volume_") && !state.borrow().show_volume {
            return;
        }
        show_osd(state, osd, control);
    }

    /// Say something at the bottom of the display for a moment.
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
                control,
            ),
        }
    }

    /// The key for it was pressed: beacon's panes are known while a panel shows
    /// them, else beacon is asked first.
    fn ask_next_waiting(state: &Rc<RefCell<State>>, control: &mut Control) {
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
        let sender = state.borrow().extras_sender.clone();
        if let Some(sender) = sender {
            crate::programs::ask(move |panes| {
                sender.send(Message::Waiting(panes));
            });
        }
    }

    /// The key for it was pressed: listen, or write down what was heard.
    fn dictate(state: &Rc<RefCell<State>>) {
        let mut state = state.borrow_mut();
        if let Some(dictation) = &state.dictation {
            dictation.end();
            return;
        }
        let Some(sender) = state.verdicts.clone() else {
            return;
        };
        let hearing = state.hearing.clone();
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
        {
            let mut state = state.borrow_mut();
            if step.is_last() {
                state.dictation = None;
            }
            if let (gevrek_system::dictation::Step::Copy(text), Some(clipboard)) =
                (&step, &state.clipboard)
            {
                clipboard.put(text);
            }
        }
        match Osd::dictation(&step) {
            Some((osd, stay)) => show_osd_for(state, osd, stay, control),
            None => hide_osd(state, control),
        }
    }

    /// What is said at the bottom of the display goes.
    fn hide_osd(state: &Rc<RefCell<State>>, control: &mut Control) {
        if let Some((id, _, until)) = state.borrow_mut().osd.as_mut() {
            *until = Instant::now();
            control.redraw(*id);
        }
    }

    fn show_osd(state: &Rc<RefCell<State>>, osd: Osd, control: &mut Control) {
        show_osd_for(state, osd, OSD_STAY, control);
    }

    fn show_osd_for(
        state: &Rc<RefCell<State>>,
        osd: Osd,
        stay: std::time::Duration,
        control: &mut Control,
    ) {
        let until = Instant::now() + stay;
        let open = state
            .borrow()
            .osd
            .as_ref()
            .map(|(id, ..)| *id)
            .filter(|id| control.is_open(*id));
        match open {
            Some(id) => {
                state.borrow_mut().osd = Some((id, osd, until));
                control.redraw(id);
            }
            None => {
                log::debug!("the on-screen display is opened");
                let place = Place {
                    name: "gevrek-osd".to_string(),
                    edge: Edge::Bottom,
                    level: Level::Overlay,
                    width: crate::osd::SIZE.0,
                    height: crate::osd::SIZE.1,
                    reserve: false,
                    overhang: 0,
                    keyboard: Keyboard::Never,
                    margin: crate::osd::MARGIN,
                    output: None,
                };
                let shared = Rc::clone(state);
                let mut fonts = false;
                let id = control.open(place, move |ui, _| draw_osd(&shared, ui, &mut fonts));
                state.borrow_mut().osd = Some((id, osd, until));
            }
        }
    }

    fn draw_osd(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !*fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Osd);
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some((_, osd, until)) = state.osd.clone() else {
            return Flow::Close;
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            state.osd = None;
            return Flow::Close;
        }
        context.request_repaint_after(left + std::time::Duration::from_millis(20));
        crate::osd::draw(ui, &palette, &osd);
        Flow::Continue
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
                let bound = state.borrow().running.as_ref().map(|(config, _)| {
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

    fn throw_confetti(state: &Rc<RefCell<State>>, control: &mut Control) {
        let (accent, still) = {
            let state = state.borrow();
            (state.accent, state.settings.reduce_motion)
        };
        if still {
            return;
        }
        let begun = Instant::now();
        control.open(
            crate::confetti::place(),
            move |ui, _| match crate::confetti::draw(ui, begun, accent) {
                true => Flow::Continue,
                false => Flow::Close,
            },
        );
    }

    /// Every notification on the screen goes, as if each had been pressed
    /// away: whoever sent it is told. (Not a question: somebody waits for
    /// its answer.)
    fn put_notes_away(state: &Rc<RefCell<State>>) {
        let mut state = state.borrow_mut();
        while let Some(id) = state.notes.first_to_put_away() {
            state.notes.remove(id);
            if state.portal_ids.remove(&id).is_some() {
                state.portal_notes.retain(|_, known| *known != id);
            } else if let Some(to_bus) = &state.to_bus {
                let _ = to_bus.send(ToBus::Closed(id, Gone::Dismissed));
            }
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
        let (surface, height, empty, corner) = {
            let state = state.borrow();
            (
                state.notes_surface,
                notes_height(&state.notes),
                state.notes.is_empty(),
                state.notes_corner,
            )
        };
        match surface {
            Some(id) if control.is_open(id) => {
                if !empty {
                    control.resize(id, NOTE_WIDTH, height);
                }
                control.redraw(id);
            }
            _ if empty => {}
            _ => {
                log::debug!("the notifications' surface is opened");
                let place = Place {
                    name: "gevrek-notifications".to_string(),
                    edge: {
                        use gevrek_model::settings::NotificationCorner as Corner;
                        match corner {
                            Corner::TopRight => Edge::TopRight,
                            Corner::TopLeft => Edge::TopLeft,
                            Corner::BottomRight => Edge::BottomRight,
                            Corner::BottomLeft => Edge::BottomLeft,
                        }
                    },
                    level: Level::Overlay,
                    width: NOTE_WIDTH,
                    height,
                    reserve: false,
                    overhang: 0,
                    keyboard: Keyboard::Never,
                    margin: 12,
                    output: None,
                };
                let shared = Rc::clone(state);
                let mut fonts = false;
                let id = control.open(place, move |ui, control| {
                    draw_notes(&shared, ui, control, &mut fonts)
                });
                state.borrow_mut().notes_surface = Some(id);
            }
        }
    }

    /// Put what a notification says on the clipboard (its button on a
    /// card, or in the list of what arrived).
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
        if !*fonts {
            theme::install_fonts_for(
                &context,
                &state.settings,
                gevrek_ui::fonts::Area::Notifications,
            );
            *fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let now = Instant::now();
        let before = state.notes.shown().len();
        {
            let state = &mut *state;
            let is_there = gevrek_system::processes::is_running;
            state.questions.tidy(&mut state.notes, is_there);
        }
        // Those whose time is over go, and their senders are told.
        for id in state.notes.expire(now) {
            if let Some(to_bus) = &state.to_bus {
                let _ = to_bus.send(ToBus::Closed(id, Gone::Expired));
            }
        }
        let pressed =
            crate::notifications::draw_cards(ui, &palette, &state.notes, state.clipboard.is_some());
        // What one says, onto the clipboard: the card stays.
        if let Some(Pressed::Copy(id)) = &pressed {
            copy_note(&state, *id);
        }
        let dismissed = matches!(pressed, Some(Pressed::Gone(..)));
        if let Some(Pressed::Gone(id, action)) = pressed {
            state.notes.remove(id);
            // A question's answer is told to who asked.
            if let Some(told) = state.questions.pressed(id, action.as_deref()) {
                state.link.send(Request::Dispatch(told));
            }
            // One that came through the portal: its application is told
            // there, in its own words.
            if let Some((app, name, default)) = state.portal_ids.remove(&id) {
                state.portal_notes.retain(|_, known| *known != id);
                let chosen = match action.as_deref() {
                    Some("default") => default,
                    other => other.map(str::to_string),
                };
                if let (Some(chosen), Some(portal)) = (chosen, &state.portal) {
                    portal.chose(&app, &name, &chosen);
                }
            } else if let Some(to_bus) = &state.to_bus {
                if let Some(key) = action {
                    let _ = to_bus.send(ToBus::Action(id, key));
                }
                let _ = to_bus.send(ToBus::Closed(id, Gone::Dismissed));
            }
        }
        if state.notes.is_empty() {
            state.notes_surface = None;
            return Flow::Close;
        }
        if state.notes.shown().len() != before || dismissed {
            if let Some(id) = state.notes_surface {
                control.resize(id, NOTE_WIDTH, notes_height(&state.notes));
            }
            context.request_repaint();
        }
        // (Who asked a question may go without a word.)
        if !state.questions.is_empty() {
            context.request_repaint_after(crate::questions::LOOK);
        }
        // Drawn again when the next one's time is over.
        if let Some(next) = state.notes.next_expiry() {
            context.request_repaint_after(
                next.saturating_duration_since(now) + std::time::Duration::from_millis(30),
            );
        }
        Flow::Continue
    }

    /// Open the launcher, or close it when it is open.
    /// The window switcher on its key: up, or (pressed again while it is
    /// up without its modifier held) away.
    fn toggle_switcher(state: &Rc<RefCell<State>>, output: Option<String>, control: &mut Control) {
        // Its key again while it is up (the modifier still held, Tab
        // pressed once more: the key is the window manager's, the surface
        // never sees it): on to the next window.
        let open = {
            let mut state = state.borrow_mut();
            state.switcher.as_mut().map(|(id, switcher)| {
                switcher.step(1);
                *id
            })
        };
        if let Some(id) = open {
            control.redraw(id);
            return;
        }
        log::debug!("the switcher is opened");
        let entries = {
            let state = state.borrow();
            let entries = state
                .wm
                .as_ref()
                .map(crate::switcher::entries)
                .unwrap_or_default();
            state.used.order(entries)
        };
        let (width, height) = crate::switcher::size(entries.len());
        let place = Place {
            name: "gevrek-switcher".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width,
            height,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            // (On the display it was asked for on: `crate::panel::On`.)
            output: output.clone(),
        };
        let shared = Rc::clone(state);
        let mut fonts = false;
        let mut icons_seen: std::collections::HashMap<String, egui::TextureHandle> =
            Default::default();
        let id = control.open(place, move |ui, _| {
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::Switcher,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let asked = {
                let Some((_, switcher)) = state.switcher.as_mut() else {
                    return Flow::Close;
                };
                let icons = &mut state.icons;
                crate::switcher::draw(ui, &palette, switcher, &mut |context, class| {
                    // A window's class is usually its application's icon.
                    if let Some(picture) = icons_seen.get(class) {
                        return Some(picture.clone());
                    }
                    crate::patience::waited(context, || icons.answer(class, 64).map(|_| ()));
                    let found = icons.get(class, 64)?;
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [found.width as usize, found.height as usize],
                        &found.pixels,
                    );
                    let picture = context.load_texture(
                        class.to_string(),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    icons_seen.insert(class.to_string(), picture.clone());
                    Some(picture)
                })
            };
            if let Some(window) = asked.go {
                let command = serde_json::json!({
                    "command": "focus_window",
                    "selector": {"kind": "handle", "value": window},
                });
                state.link.send(Request::Dispatch(command.to_string()));
            }
            if asked.close {
                state.switcher = None;
                Flow::Close
            } else {
                Flow::Continue
            }
        });
        state.borrow_mut().switcher = Some((id, crate::switcher::Switcher::new(entries)));
        // The pictures of the windows, taken beside the switcher: it is
        // up at once, and shows them when they are there.
        if let Some(sender) = state.borrow().verdicts.clone() {
            let _ = std::thread::Builder::new()
                .name("gevrek-thumbs".to_string())
                .spawn(move || {
                    sender.send(Message::Thumbs(crate::thumbs::take_all(640)));
                });
        }
    }

    /// Begin the tutorial (the lesson to take next), or nothing when it is
    /// taken already: its card comes up at the bottom of the display, over
    /// everything, and never has the keyboard.
    /// The ring of the tutorial as the shell holds it.
    struct Ring {
        surface: SurfaceId,
        /// The display's name, as its surface was opened on it.
        output: Option<String>,
        /// Where the ring is, in the display's own points.
        at: Rc<std::cell::Cell<crate::tutoring::Around>>,
    }

    /// The display the tutorial is on, as the window manager's state
    /// tells of it: the name a surface is opened on it by, and where its
    /// corner is on the desktop (windows are told of by their places on
    /// the desktop; a surface draws in its display's own points).
    fn ring_display(wm: Option<&serde_json::Value>, display: &str) -> (Option<String>, (i32, i32)) {
        let monitors = wm.and_then(|wm| wm["monitors"].as_array());
        let Some(monitor) = monitors.and_then(|monitors| {
            monitors
                .iter()
                .find(|monitor| monitor["name"].as_str() == Some(display))
                .or_else(|| {
                    monitors
                        .iter()
                        .find(|monitor| monitor["is_focused"].as_bool() == Some(true))
                })
                .or(monitors.first())
        }) else {
            return (None, (0, 0));
        };
        let name = monitor["connector"]
            .as_str()
            .filter(|name| !name.is_empty())
            .or_else(|| monitor["name"].as_str())
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0).round() as i32;
        (
            name,
            (
                number(&monitor["position"]["x"]),
                number(&monitor["position"]["y"]),
            ),
        )
    }

    /// The ring is around `around` (a place on the desktop; none: there
    /// is no ring). It is drawn on one surface over the whole of the
    /// tutorial's display, above everything, which the pointer goes
    /// through: opened where there was none, drawn again where the ring
    /// is around something else, closed where there is nothing to be
    /// around. (Windows has four thin surfaces for it, its sides: there a
    /// surface as large as a display is not seen through everywhere.)
    fn put_ring(
        ring: &mut Option<Ring>,
        around: Option<crate::tutoring::Around>,
        (output, corner): (Option<String>, (i32, i32)),
        accent: egui::Color32,
        control: &mut Control,
    ) {
        // (On another display than before: its surface is of that one.)
        if ring
            .as_ref()
            .is_some_and(|ring| around.is_none() || ring.output != output)
        {
            if let Some(ring) = ring.take() {
                if control.is_open(ring.surface) {
                    control.close(ring.surface);
                }
            }
        }
        let Some((x, y, width, height)) = around else {
            return;
        };
        let around = (x - corner.0, y - corner.1, width, height);
        match ring.as_ref() {
            Some(ring) => {
                if ring.at.get() != around {
                    ring.at.set(around);
                    control.redraw(ring.surface);
                }
            }
            None => {
                let place = Place {
                    name: "gevrek-ring".to_string(),
                    edge: Edge::Fill,
                    level: Level::Marks,
                    width: 0,
                    height: 0,
                    reserve: false,
                    overhang: 0,
                    keyboard: Keyboard::Never,
                    margin: 0,
                    output: output.clone(),
                };
                let at = Rc::new(std::cell::Cell::new(around));
                let drawn = Rc::clone(&at);
                let surface = control.open(place, move |ui, _| {
                    use crate::tutoring::{RING, RING_GAP};
                    let (x, y, width, height) = drawn.get();
                    // As far outside what it is around as on Windows, and
                    // as thick: the line's middle is half of it further.
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(x as f32, y as f32),
                        egui::vec2(width as f32, height as f32),
                    )
                    .expand(RING_GAP as f32 + RING as f32 / 2.0);
                    ui.painter().rect_stroke(
                        rect,
                        0.0,
                        egui::Stroke::new(RING as f32, accent),
                        egui::StrokeKind::Middle,
                    );
                    Flow::Continue
                });
                *ring = Some(Ring {
                    surface,
                    output,
                    at,
                });
            }
        }
    }

    fn tutorial_start(state: &Rc<RefCell<State>>, lesson: Option<&str>, control: &mut Control) {
        if state.borrow().tutorial.is_some() {
            let mut state = state.borrow_mut();
            let todo = match (&mut state.tutorial, lesson) {
                (Some((_, tutoring, _)), Some(lesson)) => {
                    tutoring.take_instead(lesson, Instant::now())
                }
                _ => Vec::new(),
            };
            tutorial_do(&mut state, todo);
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
        let place = Place {
            name: "gevrek-coach".to_string(),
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
        let id = control.open(place, move |ui, control| {
            use crate::tutoring::Shown;
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::Dialogs,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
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
            let display = ring_display(state.wm.as_ref(), &facts.display);
            let Some((_, tutoring, _)) = state.tutorial.as_mut() else {
                put_ring(&mut state.ring, None, display, accent, control);
                return Flow::Close;
            };
            let mut todo = tutoring.facts(facts.clone(), now);
            todo.extend(tutoring.tick(now));
            // The ring around what the step that waits is about: the
            // window with the keyboard, or all the windows. (The panel
            // rings itself: where it is on the display is its surface's own
            // to know here.)
            let around = crate::tutoring::ring_around(tutoring.spot(), &facts, None);
            put_ring(&mut state.ring, around, display.clone(), accent, control);
            // One of the shell's own surfaces draws its ring itself.
            let ringed = crate::tutoring::ringed(tutoring.spot(), true);
            if std::mem::replace(&mut state.ringed, ringed) != ringed {
                let (launcher, control_centre, centre, power) = (
                    state.launcher.as_ref().map(|(id, _)| *id),
                    state.control_centre.as_ref().map(|(id, ..)| *id),
                    state.centre.as_ref().map(|(id, _)| *id),
                    state.power.as_ref().map(|(id, ..)| *id),
                );
                for id in [launcher, control_centre, centre, power]
                    .into_iter()
                    .flatten()
                {
                    control.redraw(id);
                }
                for id in state.panels.values() {
                    control.redraw(*id);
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
                    let keys = match (step.act, state.running.as_ref()) {
                        (gevrek_tutorial::lessons::Act::Command(command), Some((config, _))) => {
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
            tutorial_do(state, todo);
            if state.tutorial.is_none() {
                put_ring(&mut state.ring, None, display, accent, control);
                return Flow::Close;
            }
            // (Looked at again a few times a second: a step is done, help
            // comes, by time and by what the window manager says.)
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            Flow::Continue
        });
        let mut state = state.borrow_mut();
        let state = &mut *state;
        state.tutorial = Some((id, tutoring, Vec::new()));
        tutorial_do(state, todo);
    }

    /// Carry out what the tutorial asks for: commands for the window
    /// manager, practice windows, its end.
    fn tutorial_do(state: &mut State, todo: Vec<crate::tutoring::Do>) {
        use crate::tutoring::Do;
        for one in todo {
            match one {
                Do::Dispatch(command) => state.link.send(Request::Dispatch(command)),
                Do::OpenCalled(name) => {
                    if let Some((_, _, windows)) = state.tutorial.as_mut() {
                        crate::tutoring::open_called(windows, name);
                    }
                }
                Do::OpenPractice(count) => {
                    if let Some((_, _, windows)) = state.tutorial.as_mut() {
                        crate::tutoring::open_practice(windows, count);
                    }
                }
                Do::End => {
                    if let Some((_, tutoring, windows)) = state.tutorial.take() {
                        log::info!("the tutorial ends");
                        crate::tutoring::tidy(
                            tutoring.before.clone(),
                            windows,
                            tutoring.own_windows(),
                            tutoring.beside_there(),
                            state.link.teller(),
                        );
                    }
                }
            }
        }
    }

    /// Do what one of the launcher's tools said.
    fn carry_out_act(
        state: &mut State,
        act: gevrek_launch::tools::Act,
        setting: gevrek_launch::tools::Setting,
    ) {
        use crate::launcher::News;
        use gevrek_launch::tools::Act;
        let sender = state.verdicts.clone();
        let say = |title: &str, text: &str| {
            if let Some(sender) = &sender {
                sender.send(Message::Tool(News::Say {
                    title: title.to_string(),
                    text: text.to_string(),
                    stays: false,
                }));
            }
        };
        match act {
            Act::Dispatch(commands) => {
                for command in commands {
                    state.link.send(Request::Dispatch(command.to_string()));
                }
            }
            Act::End(end) => {
                let choice = match end {
                    "sleep" => crate::power::Choice::Suspend,
                    "restart" => crate::power::Choice::Restart,
                    _ => crate::power::Choice::ShutDown,
                };
                if let Err(why) = crate::power::ask_machine(choice) {
                    say(choice.words(), &why);
                }
            }
            Act::Awake => {
                state.kept_awake = !state.kept_awake;
                if state.awake.is_none() && state.kept_awake {
                    match crate::inhibit::start() {
                        Ok(awake) => state.awake = Some(awake),
                        Err(error) => {
                            state.kept_awake = false;
                            say("Keep awake", &error.to_string());
                            return;
                        }
                    }
                }
                if let Some(awake) = state.awake.as_mut() {
                    awake.set("the launcher", state.kept_awake);
                }
                let says = if state.kept_awake {
                    "No sleep and no dark display, until you choose it again"
                } else {
                    "The machine may sleep again"
                };
                say("Keep awake", says);
            }
            Act::Forget(text) => {
                if let Some(clipboard) = &state.clipboard {
                    clipboard
                        .history
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .forget(text.as_deref());
                }
                if text.is_none() {
                    gevrek_system::copied_pictures::forget(None);
                }
            }
            Act::Plain(text) => {
                if let Some(clipboard) = &state.clipboard {
                    clipboard.put_plain(&text);
                }
            }
            Act::Picture(id) => {
                let picture = gevrek_system::copied_pictures::of(id);
                if let (Some(clipboard), Some(picture)) = (&state.clipboard, picture) {
                    clipboard.put_picture(picture.png.to_vec());
                }
            }
            Act::ForgetPicture(id) => gevrek_system::copied_pictures::forget(Some(id)),
            Act::ReadScreen => {
                if let Some(sender) = state.verdicts.clone() {
                    crate::launcher::read_next_picture(setting, move |news| {
                        sender.send(Message::Tool(news));
                    });
                }
                let region = serde_json::json!({"command": "shell", "action": "screenshot_region"});
                state.link.send(Request::Dispatch(region.to_string()));
            }
            Act::All(acts) => {
                for act in acts {
                    carry_out_act(state, act, setting.clone());
                }
            }
            Act::Confetti => {
                if let Some(sender) = state.verdicts.clone() {
                    sender.send(Message::Tool(News::Confetti));
                }
            }
            Act::PutAway => {
                if let Some(sender) = state.verdicts.clone() {
                    sender.send(Message::Tool(News::PutAway));
                }
            }
            // (As the portal picks one for an application.)
            Act::PickColour => {
                let Some(sender) = state.verdicts.clone() else {
                    return;
                };
                let (answer, answered) = async_channel::bounded(1);
                let ask = crate::portal::ColourAsk { answer };
                sender.send(Message::Portal(crate::portal::Asked::Colour(ask)));
                std::thread::spawn(move || {
                    if let Ok(Some((red, green, blue))) = answered.recv_blocking() {
                        let byte = |one: f64| (one.clamp(0.0, 1.0) * 255.0).round() as u8;
                        let (red, green, blue) = (byte(red), byte(green), byte(blue));
                        let colour = format!("#{red:02x}{green:02x}{blue:02x}");
                        sender.send(Message::Tool(News::Copy(colour)));
                    }
                });
            }
            Act::Do(job) => {
                if let Some(sender) = state.verdicts.clone() {
                    crate::launcher::work(job, setting, move |news| {
                        sender.send(Message::Tool(news));
                    });
                }
            }
            // (The rest are a line's own: `Entry::does`.)
            _ => {}
        }
    }

    /// Carry out the line of the launcher that was chosen; a window that
    /// comes of it is to open on the display `shown_on`.
    fn run_line(
        state: &mut State,
        asked: crate::launcher::Asked,
        setting: gevrek_launch::tools::Setting,
        gamescope: bool,
        shown_on: Option<&str>,
    ) {
        let Some(mut entry) = asked.run else {
            return;
        };
        // Shift+Enter: inside gamescope, where that is installed
        // (by its command; not over the bus, which would start it
        // outside).
        if asked.in_gamescope && gamescope {
            if let Some(command) = crate::launcher::in_gamescope(&entry.command) {
                entry.command = command;
                entry.activate = None;
            }
        }
        if let Some(act) = entry.act.take() {
            carry_out_act(state, act, setting);
        }
        if let Some(address) = &entry.open {
            let start = crate::pins::Start::Open(address.clone());
            start_pinned(state, start, shown_on);
        }
        // A program of another machine: its window comes here.
        if let (Some((machine, program)), Some(sender)) =
            (entry.remote.clone(), state.verdicts.clone())
        {
            crate::remote_windows::start(machine, program, move |why| {
                log::warn!("{why}");
                sender.send(Message::NotStarted(why));
            });
        }
        match (&entry.copy, &state.clipboard) {
            (Some(text), Some(clipboard)) => clipboard.put(text),
            (Some(_), None) => {}
            (None, _) => {
                // (Its window is to open on the launcher's display.
                // Not for a window that is there already and is
                // only gone to: no new one comes.)
                if let (Some(output), true) = (shown_on, entry.app.is_some()) {
                    let expect = serde_json::json!({"command": "expect_window", "output": output});
                    state.link.send(Request::Dispatch(expect.to_string()));
                }
                match &entry.activate {
                    // Over the bus where the application wants that;
                    // its command where the bus does not answer.
                    Some(activation) => {
                        let tell = state.link.teller();
                        let command = entry.command.clone();
                        crate::activate::start(activation.clone(), move || {
                            if !command.is_null() {
                                tell(Request::Dispatch(command.to_string()));
                            }
                        });
                    }
                    None if entry.command.is_null() => {}
                    None => state
                        .link
                        .send(Request::Dispatch(entry.command.to_string())),
                }
            }
        }
        if let (true, Some(sender)) = (asked.paste, state.verdicts.clone()) {
            crate::launcher::paste_soon(move |news| {
                sender.send(Message::Tool(news));
            });
        }
        if let Some(app) = &entry.app {
            let path = crate::launcher::usage_file();
            crate::launcher::Usage::load(&path).bump_for(app, &asked.typed, &path);
        }
    }

    /// The launcher as it opens: with the programs, the windows, what was
    /// copied, and the tools.
    fn make_launcher(state: &mut State) -> Launcher {
        let terminal = state.terminal.clone();
        // The windows that are open, to switch to by typing.
        let windows = state
            .wm
            .as_ref()
            .map(crate::launcher::open_windows)
            .unwrap_or_default();
        // (Kept from the last time, and read again only where a folder
        // of entries changed: with many applications reading them all
        // took longer than the launcher should take to come up.)
        let apps = state.apps.installed();
        let profile = state
            .running
            .as_ref()
            .map(|(config, _)| config.desktop.shell.launcher.clone())
            .unwrap_or_default();
        let gap = state
            .running
            .as_ref()
            .map_or(0, |(config, _)| config.desktop.layouts.gaps_in);
        Launcher::new(apps, &terminal)
            .configured(profile)
            .with_machines(crate::remote_windows::Programs::of_known_machines())
            .with(
                windows,
                crate::launcher::Usage::load(&crate::launcher::usage_file()),
            )
            .with_copied(
                state
                    .clipboard
                    .as_ref()
                    .map(|clipboard| {
                        clipboard
                            .history
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .texts()
                            .to_vec()
                    })
                    .unwrap_or_default(),
            )
            .with_tools(state.wm.as_ref(), gap, &state.screenshots.folder)
            .with_ways(
                &state
                    .running
                    .as_ref()
                    .map(|(config, _)| config.clone())
                    .unwrap_or_default(),
            )
            .still(state.settings.reduce_motion)
    }

    /// The launcher with a text in it; `run`: the line that text finds
    /// first is carried out at once, and the launcher is not seen.
    fn launch(
        state: &Rc<RefCell<State>>,
        typed: &str,
        run: bool,
        output: Option<String>,
        control: &mut Control,
    ) {
        if run {
            let mut held = state.borrow_mut();
            let mut launcher = make_launcher(&mut held);
            if let Some(asked) = launcher.first_of(typed) {
                let setting = launcher.setting();
                run_line(&mut held, asked, setting, false, output.as_deref());
                return;
            }
        }
        let open = state.borrow_mut().launcher.take();
        if let Some((id, _)) = open {
            control.close(id);
        }
        open_launcher(state, typed.to_string(), output, control);
    }

    fn toggle_launcher(state: &Rc<RefCell<State>>, output: Option<String>, control: &mut Control) {
        let open = state.borrow_mut().launcher.take();
        if let Some((id, _)) = open {
            log::debug!("the launcher is closed: asked again");
            control.close(id);
            return;
        }
        open_launcher(state, String::new(), output, control);
    }

    fn open_launcher(
        state: &Rc<RefCell<State>>,
        typed: String,
        output: Option<String>,
        control: &mut Control,
    ) {
        log::debug!("the launcher is opened");
        // On the display it was asked for on (the panel's whose button
        // was pressed, else the one with the keyboard): what is chosen in
        // it opens on that display too, wherever the pointer and the
        // focus are by the time its window comes.
        let shown_on: Option<String> = output;
        let place = Place {
            name: "gevrek-launcher".to_string(),
            edge: Edge::Centre,
            level: Level::Overlay,
            width: crate::launcher::SIZE.0,
            height: crate::launcher::SIZE.1,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Exclusive,
            margin: 0,
            output: shown_on.clone(),
        };
        // (Looked for once, when the launcher is opened.)
        let gamescope = crate::launcher::gamescope_is_there();
        let shared = Rc::clone(state);
        let mut fonts = false;
        // The icons this surface has as pictures of its own, by name.
        let mut icons_seen: std::collections::HashMap<String, egui::TextureHandle> =
            Default::default();
        let id = control.open(place, move |ui, control| {
            let context = ui.ctx().clone();
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::Launcher,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let asked = {
                // Programs' icons in one colour, where it says.
                let tint = state
                    .running
                    .as_ref()
                    .map(|(config, _)| &config.desktop.shell.icon_tint)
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
                let hint = if gamescope {
                    "Apps, sums, the web   / for all that can be typed   Shift+Enter gamescope"
                } else {
                    "Search apps, sums, the web    / for all that can be typed"
                };
                crate::coach::mark(
                    ui.ctx(),
                    (state.ringed == Some("gevrek-launcher")).then_some(state.accent),
                );
                let icons = &mut state.icons;
                crate::launcher::draw(ui, &palette, launcher, hint, &mut |context, entry| {
                    // (Grey where they are drawn in one colour.)
                    let key = if grey {
                        format!("{}#grey", entry.icon)
                    } else {
                        entry.icon.clone()
                    };
                    if let Some(picture) = icons_seen.get(&key) {
                        return Some(picture.clone());
                    }
                    // Not there yet: the line shows a letter, and is
                    // drawn again when the icon was found.
                    crate::patience::waited(context, || icons.answer(&entry.icon, 64).map(|_| ()));
                    let found = icons.get(&entry.icon, 64)?;
                    let pixels = if grey {
                        crate::panel::greyed(&found.pixels)
                    } else {
                        found.pixels.clone()
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [found.width as usize, found.height as usize],
                        &pixels,
                    );
                    let picture =
                        context.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
                    icons_seen.insert(key, picture.clone());
                    Some(picture)
                })
            };
            let mut flow = if asked.close {
                Flow::Close
            } else {
                Flow::Continue
            };
            // A file dragged out of it: it stays until that is over.
            let own = state.launcher.as_ref().map(|(own, _)| *own);
            if let Some(own) = own {
                if let Some(file) = &asked.drag {
                    let scale = context.pixels_per_point();
                    control.start_drag(own, crate::launcher::drag_of(file, &palette, scale));
                }
                if crate::launcher::drag_ended(&control.drag_events(own)) == Some(true) {
                    flow = Flow::Close;
                }
            }
            if asked.run.is_some() {
                let setting = state.launcher.as_ref().map(|(_, open)| open.setting());
                let setting = setting.unwrap_or_default();
                run_line(state, asked, setting, gamescope, shown_on.as_deref());
                flow = Flow::Close;
            }
            if flow == Flow::Close {
                state.launcher = None;
            }
            flow
        });
        let mut state = state.borrow_mut();
        let mut launcher = make_launcher(&mut state);
        launcher.typed = typed;
        state.launcher = Some((id, launcher));
    }
}
