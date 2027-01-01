//! The lessons, as data.
//!
//! A lesson sets a scene and has steps; a step says one thing, names the
//! command that does it (the keys shown are the person's own for that
//! command), and what it waits for. What a lesson says is written here
//! and nowhere else: the card that shows it, the list of lessons and
//! what is new after an update all read it from here.

use crate::facts::Goal;
use std::sync::OnceLock;

/// Where a lesson belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chapter {
    /// The tour a person is offered first: what everybody needs.
    Tour,
    /// A chapter of its own, taken when it is wanted.
    Chapter,
}

/// What a lesson needs of the machine to be done by hand; without it the
/// lesson is only shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// So many displays.
    Displays(usize),
    Touchpad,
    /// A system: `windows` or `linux`.
    System(&'static str),
}

/// What a lesson begins with, on the tutorial's workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scene {
    /// So many practice windows.
    pub windows: usize,
    /// The layout, by its name in a configuration (`dwindle`).
    pub layout: &'static str,
    /// A second workspace of the tutorial's own after the first
    /// (`WORKSPACE_BESIDE`): the lesson goes to the next workspace.
    pub beside: bool,
    /// The lesson has a scratchpad, two keys and a rule of its own while it
    /// is taken (`gevrek_model::lent`); one window more is the scratchpad.
    pub lent: bool,
}

/// What the ring is drawn around while a step waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    None,
    /// The window that has the keyboard.
    Focused,
    /// Every window of the workspace.
    Windows,
    /// The panel.
    Panel,
    /// A surface of the shell, by its name.
    Surface(&'static str),
}

/// The small drawing that shows what a step does before it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demo {
    None,
    /// Windows that float fall into their places.
    Tile,
    /// A window goes; the others take its room.
    Close,
    /// A window comes; the others make room.
    Open,
    /// The keyboard goes from one window to the next.
    Focus,
    /// Two windows change places.
    Swap,
    /// One workspace goes out, another comes in.
    Workspace,
    /// A window goes to another workspace, and the view with it.
    Carry,
    /// Every window small, side by side.
    Overview,
    /// The launcher comes up.
    Launcher,
    /// A window grows and its neighbour shrinks.
    Resize,
    /// One window takes all the room.
    Monocle,
    /// A window lifts off the others.
    Float,
}

/// What a step asks to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Nothing: the step is read.
    None,
    /// A command, as the JSON a binding holds for it.
    Command(&'static str),
    /// One more practice window.
    Practice,
    /// One more, with this title.
    PracticeCalled(&'static str),
}

/// One thing to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// What to do, in one sentence.
    pub say: &'static str,
    /// What it is good for, or what to look at: a sentence more.
    pub why: &'static str,
    pub act: Act,
    /// The command has no key in gevrek's own bindings: the card's
    /// button does it (a person who has bound a key sees that key).
    pub by_button: bool,
    pub goal: Goal,
    pub spot: Spot,
    pub demo: Demo,
}

impl Step {
    /// The page of gevrek studio it names, if it names one.
    pub fn studio_page(&self) -> Option<&'static str> {
        STUDIO_PAGES.into_iter().find(|page| {
            let named = format!("page {page} of gevrek studio");
            self.say.contains(&named) || self.why.contains(&named)
        })
    }
}

/// A lesson.
#[derive(Debug, Clone, PartialEq)]
pub struct Lesson {
    /// Its name for programs (`focus`): what the shell is told to begin
    /// with it, and what the tutorial's memory keeps it by.
    pub id: &'static str,
    pub title: &'static str,
    /// What a person can do after it.
    pub summary: &'static str,
    pub chapter: Chapter,
    /// About so many minutes.
    pub minutes: u32,
    /// The version it came with: what is new after an update.
    pub since: &'static str,
    /// Counted up when the lesson is changed so much that someone who
    /// finished it has not seen it.
    pub revision: u32,
    pub needs: Vec<Need>,
    pub scene: Scene,
    pub steps: Vec<Step>,
}

fn read(say: &'static str, why: &'static str, spot: Spot) -> Step {
    Step {
        say,
        why,
        act: Act::None,
        by_button: false,
        goal: Goal::Read,
        spot,
        demo: Demo::None,
    }
}

fn step(
    say: &'static str,
    why: &'static str,
    command: &'static str,
    goal: Goal,
    spot: Spot,
    demo: Demo,
) -> Step {
    Step {
        say,
        why,
        act: Act::Command(command),
        by_button: false,
        goal,
        spot,
        demo,
    }
}

const FOCUS_LEFT: &str = r#"{"command":"focus_direction","direction":"left"}"#;
const FOCUS_RIGHT: &str = r#"{"command":"focus_direction","direction":"right"}"#;
const FOCUS_DOWN: &str = r#"{"command":"focus_direction","direction":"down"}"#;
const SWAP_LEFT: &str = r#"{"command":"swap_direction","direction":"left"}"#;
const SWAP_RIGHT: &str = r#"{"command":"swap_direction","direction":"right"}"#;
const NEXT_WORKSPACE: &str =
    r#"{"command":"switch_workspace_selector","selector":{"kind":"next"}}"#;
const PREVIOUS_WORKSPACE: &str =
    r#"{"command":"switch_workspace_selector","selector":{"kind":"previous"}}"#;
const CARRY_NEXT: &str = r#"{"command":"move_to_workspace_and_follow","selector":{"kind":"next"}}"#;
const CARRY_PREVIOUS: &str =
    r#"{"command":"move_to_workspace_and_follow","selector":{"kind":"previous"}}"#;
const OVERVIEW: &str = r#"{"command":"toggle_expose"}"#;
const LAUNCHER: &str = r#"{"command":"shell","action":"launcher"}"#;
const CONTROL_CENTRE: &str = r#"{"command":"shell","action":"control_center"}"#;
const SHORTCUTS: &str = r#"{"command":"show_shortcuts"}"#;
const CLOSE: &str = r#"{"command":"close_active"}"#;
const WIDER: &str = r#"{"command":"resize_axis","axis":"horizontal","sizing":"increase"}"#;
const MONOCLE: &str = r#"{"command":"toggle_monocle"}"#;
const FLOAT: &str = r#"{"command":"toggle_floating"}"#;
const TILE: &str = r#"{"command":"set_layout","layout":"Dwindle"}"#;

fn tour() -> Vec<Lesson> {
    let lesson = |id, title, summary, minutes, scene, steps| Lesson {
        id,
        title,
        summary,
        chapter: Chapter::Tour,
        minutes,
        since: "0.7.0",
        revision: 1,
        needs: Vec::new(),
        scene,
        steps,
    };
    let tiled = Scene {
        windows: 3,
        layout: "dwindle",
        beside: false,
        lent: false,
    };
    vec![
        lesson(
            "tiling",
            "Windows arrange themselves",
            "Know what gevrek does with windows, and why nothing overlaps.",
            2,
            Scene {
                windows: 3,
                layout: "floating",
                beside: false,
                lent: false,
            },
            vec![
                read(
                    "These are practice windows, on a workspace of the tutorial's own.",
                    "Your own windows are where you left them, and stay there.",
                    Spot::Windows,
                ),
                Step {
                    by_button: true,
                    ..step(
                        "They float, as on any desktop: you would place each one by hand. Let gevrek place them.",
                        "Every window gets a share of the display. None lies over another.",
                        TILE,
                        Goal::Tiles,
                        Spot::Windows,
                        Demo::Tile,
                    )
                },
                step(
                    "Close the window that has the keyboard.",
                    "The others take its room at once: there is never a hole to fill.",
                    CLOSE,
                    Goal::WindowClosed,
                    Spot::Focused,
                    Demo::Close,
                ),
                Step {
                    act: Act::Practice,
                    by_button: true,
                    ..step(
                        "Open another window.",
                        "It gets a place, and the others make room for it.",
                        "",
                        Goal::WindowOpened,
                        Spot::Windows,
                        Demo::Open,
                    )
                },
                read(
                    "The coloured border is around the window that has the keyboard.",
                    "What you type goes there. The next lesson moves it.",
                    Spot::Focused,
                ),
            ],
        ),
        lesson(
            "focus",
            "Going from window to window",
            "Give any window the keyboard without reaching for the pointer.",
            1,
            tiled,
            vec![
                step(
                    "Go to the window on the right.",
                    "The border goes with the keyboard.",
                    FOCUS_RIGHT,
                    Goal::FocusChanged,
                    Spot::Focused,
                    Demo::Focus,
                ),
                step(
                    "Now to the one below.",
                    "Left, right, up and down: the window that lies that way.",
                    FOCUS_DOWN,
                    Goal::FocusChanged,
                    Spot::Focused,
                    Demo::Focus,
                ),
                step(
                    "And back to the left.",
                    "A press with the pointer on a window does the same. The keys are quicker once the hands know them.",
                    FOCUS_LEFT,
                    Goal::FocusChanged,
                    Spot::Focused,
                    Demo::Focus,
                ),
            ],
        ),
        lesson(
            "move",
            "Moving a window",
            "Put a window where you want it among the others.",
            1,
            tiled,
            vec![
                step(
                    "Move this window to the right.",
                    "It changes places with the window that was there.",
                    SWAP_RIGHT,
                    Goal::WindowMoved,
                    Spot::Focused,
                    Demo::Swap,
                ),
                step(
                    "And back to the left.",
                    "The keys to move are the keys to go, with one more held.",
                    SWAP_LEFT,
                    Goal::WindowMoved,
                    Spot::Focused,
                    Demo::Swap,
                ),
            ],
        ),
        lesson(
            "workspaces",
            "Workspaces",
            "Keep things apart on workspaces, and take a window along.",
            2,
            Scene {
                beside: true,
                ..tiled
            },
            vec![
                step(
                    "Show the next workspace.",
                    "A workspace is a desktop of its own. This one is empty; the practice windows wait on the one before.",
                    NEXT_WORKSPACE,
                    Goal::WorkspaceChanged,
                    Spot::Panel,
                    Demo::Workspace,
                ),
                step(
                    "Go back to the one before.",
                    "The panel shows the workspaces of this display; a press on one shows it.",
                    PREVIOUS_WORKSPACE,
                    Goal::WorkspaceChanged,
                    Spot::Panel,
                    Demo::Workspace,
                ),
                step(
                    "Take the window that has the keyboard to the next workspace.",
                    "The window goes, and the view goes with it.",
                    CARRY_NEXT,
                    Goal::WindowCarried,
                    Spot::Focused,
                    Demo::Carry,
                ),
                step(
                    "Bring it back.",
                    "Workspaces with a number have keys of their own: the number to show one, and one more key held to take a window there.",
                    CARRY_PREVIOUS,
                    Goal::WindowCarried,
                    Spot::Focused,
                    Demo::Carry,
                ),
                step(
                    "Look at every window of this workspace at once.",
                    "A press on a window there gives it the keyboard. The same key, or Escape, puts the overview away.",
                    OVERVIEW,
                    Goal::Done("toggle_expose"),
                    Spot::Windows,
                    Demo::Overview,
                ),
            ],
        ),
        lesson(
            "launcher",
            "Starting programs",
            "Start any program with a few letters.",
            1,
            tiled,
            vec![
                step(
                    "Open the launcher.",
                    "It lists the programs of this machine, the ones you start most first.",
                    LAUNCHER,
                    Goal::Shown("gevrek-launcher"),
                    Spot::Surface("gevrek-launcher"),
                    Demo::Launcher,
                ),
                read(
                    "Type a few letters of a program's name; Enter starts the one that is marked.",
                    "After a > it finds everything gevrek itself can do, after a : what you copied lately. Tab goes to the row of buttons under the field.",
                    Spot::Surface("gevrek-launcher"),
                ),
                Step {
                    act: Act::None,
                    ..step(
                        "Put it away with Escape.",
                        "Nothing is started.",
                        "",
                        Goal::Gone("gevrek-launcher"),
                        Spot::Surface("gevrek-launcher"),
                        Demo::None,
                    )
                },
            ],
        ),
        lesson(
            "shape",
            "Giving a window more room",
            "Make a window wider, give it the whole display, or lift it off the others.",
            2,
            tiled,
            vec![
                step(
                    "Make this window wider.",
                    "Its neighbour gives the room: the windows still fill the display.",
                    WIDER,
                    Goal::WindowResized,
                    Spot::Focused,
                    Demo::Resize,
                ),
                step(
                    "Give it all the room.",
                    "The other windows are behind it, where they were.",
                    MONOCLE,
                    Goal::Layout("monocle"),
                    Spot::Focused,
                    Demo::Monocle,
                ),
                step(
                    "And back among the others.",
                    "The same key again.",
                    MONOCLE,
                    Goal::LayoutChanged,
                    Spot::Windows,
                    Demo::Monocle,
                ),
                step(
                    "Let this window float.",
                    "A floating window lies over the others and keeps the size you give it: for a dialog, a calculator, a film in a corner.",
                    FLOAT,
                    Goal::Floats(true),
                    Spot::Focused,
                    Demo::Float,
                ),
                step(
                    "Put it back among the tiled ones.",
                    "The same key again.",
                    FLOAT,
                    Goal::Floats(false),
                    Spot::Focused,
                    Demo::Float,
                ),
            ],
        ),
        lesson(
            "studio",
            "The settings: gevrek studio",
            "Know where everything is changed, and how to open it: it does not open by itself.",
            2,
            tiled,
            vec![
                read(
                    "Everything about gevrek is set in one program: gevrek studio.",
                    "Keys, layouts, the look, the panel, rules for windows, displays, the wallpaper: each has its page there.",
                    Spot::None,
                ),
                read(
                    "It does not start with gevrek. You open it when you want to change something, and close it after.",
                    "gevrek runs without it: what you set is kept in your configuration.",
                    Spot::None,
                ),
                Step {
                    act: Act::None,
                    ..step(
                        "Open it: the launcher, then Tab to the row of buttons under the field. gevrek studio is the first of the three at its right.",
                        "In a terminal, `gevrek start editor` opens it too.",
                        "",
                        Goal::WindowOpened,
                        Spot::Surface("gevrek-launcher"),
                        Demo::Open,
                    )
                },
                read(
                    "This is gevrek studio. Its pages are on the left; the first, Overview, has this tutorial too.",
                    "A change is tried first, and kept only when you apply it. Undo takes it back.",
                    Spot::Focused,
                ),
                step(
                    "Close it again, as you close any window.",
                    "gevrek goes on as before. The studio is there the next time you want it.",
                    CLOSE,
                    Goal::WindowClosed,
                    Spot::Focused,
                    Demo::Close,
                ),
            ],
        ),
        lesson(
            "around",
            "Where everything is",
            "Find the panel, the control centre, the list of keys, and this tutorial again.",
            2,
            tiled,
            vec![
                read(
                    "The panel shows the workspaces, the windows that are open, and how the machine stands.",
                    "Every part of it can be pressed.",
                    Spot::Panel,
                ),
                step(
                    "Open the control centre.",
                    "Sound, networks, bluetooth, the night light: each shows what is in use, and opens its list when pressed.",
                    CONTROL_CENTRE,
                    Goal::Shown("gevrek-control-centre"),
                    Spot::Surface("gevrek-control-centre"),
                    Demo::None,
                ),
                Step {
                    act: Act::None,
                    ..step(
                        "Put it away with Escape.",
                        "",
                        "",
                        Goal::Gone("gevrek-control-centre"),
                        Spot::Surface("gevrek-control-centre"),
                        Demo::None,
                    )
                },
                step(
                    "Open the list of every key.",
                    "It is the list of your own configuration: change a key in the settings, and the list says the new one.",
                    SHORTCUTS,
                    Goal::Done("show_shortcuts"),
                    Spot::None,
                    Demo::None,
                ),
                read(
                    "That was the tour. Every lesson of it can be taken again, whenever you want.",
                    "The launcher finds the tutorial after a >, and so does `gevrek tutorial` in a terminal. gevrek studio's first page lists the lessons.",
                    Spot::None,
                ),
            ],
        ),
    ]
}

/// A step whose command has no key in gevrek's own bindings: the card's
/// button does it.
fn button(
    say: &'static str,
    why: &'static str,
    command: &'static str,
    goal: Goal,
    spot: Spot,
    demo: Demo,
) -> Step {
    Step {
        by_button: true,
        ..step(say, why, command, goal, spot, demo)
    }
}

/// A step that asks for a surface of the shell to be put away (Escape
/// does it; no command of the window manager's).
fn put_away(say: &'static str, why: &'static str, surface: &'static str) -> Step {
    Step {
        act: Act::None,
        ..step(
            say,
            why,
            "",
            Goal::Gone(surface),
            Spot::Surface(surface),
            Demo::None,
        )
    }
}

const LAYOUT_MASTER: &str = r#"{"command":"set_layout","layout":"MasterStack"}"#;
const LAYOUT_GRID: &str = r#"{"command":"set_layout","layout":"Grid"}"#;
const LAYOUT_SCROLLING: &str = r#"{"command":"set_layout","layout":"Scrolling"}"#;
const JOIN_NEXT: &str = r#"{"command":"merge_group_next"}"#;
const TAB_NEXT: &str = r#"{"command":"cycle_group_next"}"#;
const LEAVE_TABS: &str = r#"{"command":"ungroup_active"}"#;
const CENTRE: &str = r#"{"command":"center_active"}"#;
const MAXIMIZE: &str = r#"{"command":"toggle_maximized"}"#;
const ON_TOP: &str = r#"{"command":"toggle_pinned"}"#;
const NEXT_DISPLAY: &str = r#"{"command":"focus_monitor","target":{"kind":"next"}}"#;
const PREVIOUS_DISPLAY: &str = r#"{"command":"focus_monitor","target":{"kind":"previous"}}"#;
const CARRY_TO_NEXT_DISPLAY: &str = r#"{"command":"move_window_to_monitor_and_follow","window":{"kind":"active"},"target":{"kind":"next"}}"#;
const CARRY_TO_PREVIOUS_DISPLAY: &str = r#"{"command":"move_window_to_monitor_and_follow","window":{"kind":"active"},"target":{"kind":"previous"}}"#;
const NOTIFICATIONS: &str = r#"{"command":"shell","action":"notification_center"}"#;
const POWER_MENU: &str = r#"{"command":"shell","action":"power_menu"}"#;

/// The chapters: each a lesson of its own, taken when it is wanted, in
/// the order they are offered after the tour.
fn chapters() -> Vec<Lesson> {
    let lesson = |id, title, summary, minutes, needs, scene, steps| Lesson {
        id,
        title,
        summary,
        chapter: Chapter::Chapter,
        minutes,
        since: "0.7.10",
        revision: 1,
        needs,
        scene,
        steps,
    };
    let tiled = Scene {
        windows: 3,
        layout: "dwindle",
        beside: false,
        lent: false,
    };
    vec![
        lesson(
            "layouts",
            "Layouts and the scrolling strip",
            "Give a workspace another way to place its windows, and know the strip.",
            2,
            Vec::new(),
            tiled,
            vec![
                read(
                    "A layout is the rule a workspace places its windows by. Every workspace has one of its own.",
                    "These three are in Dwindle: each window that comes takes half the room of the one before.",
                    Spot::Windows,
                ),
                button(
                    "Give this workspace a master and a stack.",
                    "One window has the large place and the others share the side: for one thing you work on and a few you keep an eye on.",
                    LAYOUT_MASTER,
                    Goal::Layout("MasterStack"),
                    Spot::Windows,
                    Demo::None,
                ),
                button(
                    "Now a grid.",
                    "Every window as large as the others: for many small ones.",
                    LAYOUT_GRID,
                    Goal::Layout("Grid"),
                    Spot::Windows,
                    Demo::None,
                ),
                button(
                    "And the scrolling strip.",
                    "The windows stand side by side, in columns, on a strip that is longer than the display. A window that comes makes no other smaller: the strip grows.",
                    LAYOUT_SCROLLING,
                    Goal::Layout("Scrolling"),
                    Spot::Windows,
                    Demo::None,
                ),
                step(
                    "Go to the column on the right.",
                    "The view follows the keyboard along the strip. The wheel moves it too, with Alt and the key your shortcuts are held with.",
                    FOCUS_RIGHT,
                    Goal::FocusChanged,
                    Spot::Focused,
                    Demo::Focus,
                ),
                button(
                    "Back to Dwindle.",
                    "Which layout a workspace begins with, and what each layout can be told (the master's share, how wide a column is), is on the page Workspaces and layout of gevrek studio.",
                    TILE,
                    Goal::Layout("dwindle"),
                    Spot::Windows,
                    Demo::Tile,
                ),
            ],
        ),
        lesson(
            "tabs",
            "Windows that share a place",
            "Join windows as tabs, go round them, and take one out again.",
            1,
            Vec::new(),
            tiled,
            vec![
                step(
                    "Join this window with the next one.",
                    "The two share one place now, as tabs: one is in front, the other behind it.",
                    JOIN_NEXT,
                    Goal::Tabs(true),
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "Bring the other tab to the front.",
                    "The same key goes round the tabs of a place.",
                    TAB_NEXT,
                    Goal::FocusChanged,
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "Take this window out of the tabs.",
                    "It has a place of its own again.",
                    LEAVE_TABS,
                    Goal::Tabs(false),
                    Spot::Focused,
                    Demo::None,
                ),
                read(
                    "Tabs keep what belongs together in one place: a browser and its notes, three terminals.",
                    "One key joins a window with the one before it, another turns the tabs of a place on and off. The list of keys has them all.",
                    Spot::Windows,
                ),
            ],
        ),
        lesson(
            "floating",
            "Floating windows",
            "Place a floating window, maximize it, keep it above the others, and drag windows with the pointer.",
            3,
            Vec::new(),
            tiled,
            vec![
                step(
                    "Let this window float.",
                    "It lies over the tiled ones and keeps the size it has.",
                    FLOAT,
                    Goal::Floats(true),
                    Spot::Focused,
                    Demo::Float,
                ),
                step(
                    "Bring it to the middle of the display.",
                    "A key for it, where the pointer would have to drag.",
                    CENTRE,
                    Goal::WindowMoved,
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "Maximize it.",
                    "It fills the room the windows have, beside the panel, and keeps its frame.",
                    MAXIMIZE,
                    Goal::Maximized(true),
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "And back.",
                    "The same key again. A tiled window can be maximized so too, and is in its tile again afterwards.",
                    MAXIMIZE,
                    Goal::Maximized(false),
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "Keep it above every other window.",
                    "For what is to stay in sight: a film, a calculator. One window of a workspace can be kept so.",
                    ON_TOP,
                    Goal::Done("toggle_pinned"),
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "Let it go again.",
                    "The same key.",
                    ON_TOP,
                    Goal::Done("toggle_pinned"),
                    Spot::Focused,
                    Demo::None,
                ),
                read(
                    "With the pointer, a window is taken by its title bar; or anywhere on it, with the key your shortcuts are held with: the left button moves it, the right one makes it larger and smaller.",
                    "With Shift held, a tiled window that is dragged trades places with the one it is let go over; without it, it goes back to its own place.",
                    Spot::Focused,
                ),
                step(
                    "Put the window back among the tiled ones.",
                    "The same key that let it float.",
                    FLOAT,
                    Goal::Floats(false),
                    Spot::Focused,
                    Demo::Float,
                ),
            ],
        ),
        lesson(
            "displays",
            "Several displays",
            "Go from display to display, and take a window along.",
            2,
            vec![Need::Displays(2)],
            tiled,
            vec![
                read(
                    "Every display has workspaces of its own, and shows one of them.",
                    "The panel of a display shows that display's workspaces.",
                    Spot::Panel,
                ),
                step(
                    "Go to the next display.",
                    "The keyboard goes there: to the window that last had it on that display.",
                    NEXT_DISPLAY,
                    Goal::WorkspaceChanged,
                    Spot::None,
                    Demo::None,
                ),
                step(
                    "And back.",
                    "Next and before go round the displays in their order.",
                    PREVIOUS_DISPLAY,
                    Goal::WorkspaceChanged,
                    Spot::None,
                    Demo::None,
                ),
                step(
                    "Take this window to the next display.",
                    "It joins the workspace that display shows, and the keyboard goes with it.",
                    CARRY_TO_NEXT_DISPLAY,
                    Goal::WindowCarried,
                    Spot::Focused,
                    Demo::Carry,
                ),
                step(
                    "Bring it back.",
                    "The keys to take a window along are the keys to go, with one more held.",
                    CARRY_TO_PREVIOUS_DISPLAY,
                    Goal::WindowCarried,
                    Spot::Focused,
                    Demo::Carry,
                ),
                read(
                    "A window that is dragged to another display with the pointer belongs to that display from then on.",
                    "Where each display lies, how it is turned and how large things are on it, is on the page Displays of gevrek studio.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "scratchpads",
            "Scratchpads",
            "Call a program over the others with a key, and put it away again.",
            2,
            Vec::new(),
            Scene {
                lent: true,
                ..tiled
            },
            vec![
                read(
                    "A scratchpad is a program kept out of sight until its key calls it: a terminal, a notebook, a player.",
                    "One of these windows is one for the time of this lesson, and so is its key. Yours are left as they are.",
                    Spot::None,
                ),
                step(
                    "Call the scratchpad.",
                    "It leaves its tile and comes over the others.",
                    gevrek_model::lent::TOGGLE,
                    Goal::Done("toggle_scratchpad"),
                    Spot::Windows,
                    Demo::Float,
                ),
                step(
                    "Put it away with the same key.",
                    "It is out of sight now, and its program runs on.",
                    gevrek_model::lent::TOGGLE,
                    Goal::Done("toggle_scratchpad"),
                    Spot::Focused,
                    Demo::None,
                ),
                step(
                    "And call it once more.",
                    "It comes over whatever workspace is shown, as it was left.",
                    gevrek_model::lent::TOGGLE,
                    Goal::Done("toggle_scratchpad"),
                    Spot::None,
                    Demo::None,
                ),
                read(
                    "Your own is made on the page Scratchpads of gevrek studio: the program, where on the display it comes and how large, and whether it goes when another window gets the keyboard.",
                    "Then it is given a key on the page Key bindings: the command is called Toggle scratchpad.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "shell",
            "The panel, messages and pictures of the screen",
            "Read what gevrek has told you, and take a picture of the screen.",
            2,
            Vec::new(),
            tiled,
            vec![
                read(
                    "What stands on a panel, in which order and at which edge of the display, is set on the page Panels of gevrek studio.",
                    "A display can have several panels, or none.",
                    Spot::Panel,
                ),
                step(
                    "Open what gevrek has told you.",
                    "The newest first. A button there forgets all of it; a switch keeps new messages from showing for a while.",
                    NOTIFICATIONS,
                    Goal::Shown("gevrek-notification-centre"),
                    Spot::Surface("gevrek-notification-centre"),
                    Demo::None,
                ),
                put_away(
                    "Put it away with Escape.",
                    "A press beside it does the same.",
                    "gevrek-notification-centre",
                ),
                read(
                    "The Print key, with the key your shortcuts are held with, takes a picture of a part of the screen that you mark.",
                    "With Ctrl as well it is the whole screen, with Alt the window that has the keyboard.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "pointer",
            "The pointer and the touchpad",
            "Do with the wheel, a corner of the display and the touchpad what the keys do.",
            2,
            Vec::new(),
            Scene {
                beside: true,
                ..tiled
            },
            vec![
                step(
                    "Show the next workspace.",
                    "The wheel does this too, with the key your shortcuts are held with: one notch, one workspace.",
                    NEXT_WORKSPACE,
                    Goal::WorkspaceChanged,
                    Spot::Panel,
                    Demo::Workspace,
                ),
                step(
                    "And back.",
                    "With one more key held, the wheel takes the window along, or goes from window to window.",
                    PREVIOUS_WORKSPACE,
                    Goal::WorkspaceChanged,
                    Spot::Panel,
                    Demo::Workspace,
                ),
                read(
                    "The pointer, left for a moment in the top left corner of a display, shows every window of the workspace at once.",
                    "What each corner does is set on the page Mouse and gestures of gevrek studio.",
                    Spot::None,
                ),
                read(
                    "On a touchpad, a swipe with three fingers or more can be given a command, on the same page.",
                    "The page shows what the touchpad tells while you try a swipe on it.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "settings",
            "Keys, rules and the look",
            "Try a key, a window rule and another look, and know which page of gevrek studio changes what.",
            3,
            Vec::new(),
            Scene {
                lent: true,
                ..tiled
            },
            vec![
                step(
                    "Press the key that was made for this lesson.",
                    "A binding is a key and a command: this one shows a message. It goes with the lesson.",
                    gevrek_model::lent::SAY,
                    Goal::Done("notify"),
                    Spot::None,
                    Demo::None,
                ),
                read(
                    "Your own keys are on the page Key bindings of gevrek studio, and each can be another.",
                    "The page can hear a key: press it instead of spelling it.",
                    Spot::None,
                ),
                Step {
                    act: Act::PracticeCalled(gevrek_model::lent::CALCULATOR),
                    by_button: true,
                    ..step(
                        "Open a calculator.",
                        "A window rule, made for this lesson too, says that it floats: so it comes over the others, not among them.",
                        "",
                        Goal::Floats(true),
                        Spot::None,
                        Demo::None,
                    )
                },
                read(
                    "A window rule says what becomes of a window when it opens: by its title, its program or its class, it floats, goes to a workspace, or gets a look of its own.",
                    "Rules are on the page Window rules. They are asked in their order, and each shows which of the open windows it is about.",
                    Spot::Focused,
                ),
                button(
                    "Give the windows more room between them.",
                    "Only on this workspace, which goes with the tutorial.",
                    r#"{"command":"adjust_container_padding","delta":16}"#,
                    Goal::Done("adjust_container_padding"),
                    Spot::Windows,
                    Demo::None,
                ),
                button(
                    "And take it back.",
                    "",
                    r#"{"command":"adjust_container_padding","delta":-16}"#,
                    Goal::Done("adjust_container_padding"),
                    Spot::Windows,
                    Demo::None,
                ),
                read(
                    "Borders, the room between windows, colours and what moves how are on the pages Appearance and Animations.",
                    "A change is tried first, on the desktop as it is, and kept only when you apply it. Undo takes it back.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "graph",
            "The automation graph",
            "Know what the graph is for, and where it is drawn.",
            1,
            Vec::new(),
            tiled,
            vec![
                read(
                    "Beside keys and rules gevrek has a graph: boxes joined by wires that say \"when this happens, do that\".",
                    "What happens is at the left: a key, a window that opens, the start. What is done follows along the wires.",
                    Spot::None,
                ),
                read(
                    "It is drawn on the page Automation graph of gevrek studio: a wire is made by dragging from one box's pin to another's.",
                    "A graph can be tried there before it is kept, and each box lights up as it runs.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "session",
            "Locking, leaving and switching off",
            "Find the power menu and the keys that lock the screen and end the session.",
            1,
            Vec::new(),
            tiled,
            vec![
                step(
                    "Open the power menu.",
                    "Lock, sign out, sleep, restart, shut down. Nothing happens until one is chosen, and those that end your work ask a second time.",
                    POWER_MENU,
                    Goal::Shown("gevrek-power"),
                    Spot::Surface("gevrek-power"),
                    Demo::None,
                ),
                put_away(
                    "Put it away with Escape.",
                    "Nothing was switched off.",
                    "gevrek-power",
                ),
                read(
                    "One key locks the screen at once, another switches the displays off until the next key or movement.",
                    "The list of keys has both. When the screen locks by itself is on the page Session of gevrek studio.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "terminal",
            "gevrek from a terminal",
            "Ask gevrek how things stand, and tell it what to do, from a terminal or a script.",
            2,
            Vec::new(),
            tiled,
            vec![
                read(
                    "Everything a key does can be said in a terminal. `gevrek state` tells what windows, workspaces and displays there are.",
                    "With `--json` it is written for a script to read.",
                    Spot::None,
                ),
                read(
                    "`gevrek dispatch` runs one command, given as a binding holds it: `gevrek dispatch '{\"command\":\"toggle_floating\"}'`.",
                    "Many commands have a name of their own too: `gevrek focus-next`, `gevrek lock`. `gevrek --help` lists them.",
                    Spot::None,
                ),
                read(
                    "`gevrek log` shows what happens while it happens: a window that opens, a workspace that is shown.",
                    "`gevrek notify \"Done\"` shows a message of your own, at the end of a script.",
                    Spot::None,
                ),
                read(
                    "`gevrek start all` and `gevrek stop all` start and stop gevrek; `gevrek status` says what runs.",
                    "`gevrek tutorial` begins this tutorial, or goes on where it was left.",
                    Spot::None,
                ),
            ],
        ),
        lesson(
            "trouble",
            "When something goes wrong",
            "Know where gevrek says what is wrong, and how to get out of a corner.",
            2,
            Vec::new(),
            tiled,
            vec![
                read(
                    "When gevrek has something to tell (another program on the same keys, a setting it cannot keep), a yellow mark stands on the panel.",
                    "A press on it lists what there is. `gevrek health` in a terminal says the same.",
                    Spot::Panel,
                ),
                step(
                    "Open the list of every key.",
                    "A key that does not do what you expect may be bound to something else: the list says what each key does now.",
                    SHORTCUTS,
                    Goal::Done("show_shortcuts"),
                    Spot::None,
                    Demo::None,
                ),
                read(
                    "A configuration that does not work can be taken back: the one before each change is kept, and gevrek studio's page History has them.",
                    "The page Problems says what is wrong with the one that is open.",
                    Spot::None,
                ),
                read(
                    "`gevrek stop all` ends gevrek and gives every window back as it was. `gevrek start all` starts it again.",
                    "What gevrek wrote down while it ran is beside its other files: `gevrek log` shows it as it is written.",
                    Spot::None,
                ),
            ],
        ),
    ]
}

impl Lesson {
    /// What this machine lacks of what the lesson needs to be done by
    /// hand, said for the card: the lesson is only shown then. Nothing
    /// where it lacks nothing (or where what is needed cannot be known
    /// from here: a touchpad).
    pub fn lacks(&self, displays: usize) -> Option<&'static str> {
        self.needs.iter().find_map(|need| match need {
            Need::Displays(wanted) if displays < *wanted => {
                Some("This needs a second display: here it is only shown.")
            }
            Need::System(system) if !system.eq_ignore_ascii_case(std::env::consts::OS) => {
                Some("This is for another system: here it is only shown.")
            }
            _ => None,
        })
    }
}

/// The pages of gevrek studio the lessons name ("the page Key bindings
/// of gevrek studio"), as the studio calls them. A lesson names no other
/// (`every_lesson_can_be_taken`), and the studio has each of them (its
/// own test `the_pages_the_tutorial_names_are_there`).
pub const STUDIO_PAGES: [&str; 13] = [
    "Workspaces and layout",
    "Swapping tiles",
    "Displays",
    "Scratchpads",
    "Key bindings",
    "Panels",
    "Mouse and gestures",
    "Window rules",
    "Appearance",
    "Automation graph",
    "Session",
    "History",
    "Problems",
];

/// Every lesson, the tour first, in the order they are offered.
pub fn lessons() -> &'static [Lesson] {
    static ALL: OnceLock<Vec<Lesson>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = tour();
        all.extend(chapters());
        all
    })
}

/// The lessons that are no part of the tour, in the order they are
/// offered after it.
pub fn the_chapters() -> Vec<&'static Lesson> {
    lessons()
        .iter()
        .filter(|lesson| lesson.chapter == Chapter::Chapter)
        .collect()
}

/// The lessons written out as a page of the documentation
/// (`docs/TUTORIAL.md`): every lesson with what it is for and each of its
/// steps, with the keys gevrek's own bindings have for it. The page is
/// made from the lessons and held against them by a test
/// (`the_documentation_says_what_the_lessons_say`), so the two say the
/// same.
pub fn written_out() -> String {
    let config = gevrek_model::examples::starting_configuration();
    let mut page = String::from(
        "# The tutorial, lesson by lesson\n\
         \n\
         This page is made from the lessons themselves (`crates/tutorial/src/lessons.rs`)\n\
         and held against them by a test: change a lesson, then\n\
         `GEVREK_BLESS=1 cargo test -p gevrek-tutorial written_out`.\n\
         \n\
         `gevrek tutorial` begins the tutorial, or goes on where it was left. It runs\n\
         on practice windows, on a workspace of its own, and says each step with the\n\
         keys of *your* configuration; the keys below are the ones gevrek starts with,\n\
         where Super is the key your shortcuts are held with (the Windows key). A step without keys is\n\
         done with the button on the tutorial's card.\n",
    );
    let part = |page: &mut String, title: &str, about: &str, lessons: Vec<&Lesson>| {
        page.push_str(&format!("\n## {title}\n\n{about}\n"));
        for lesson in lessons {
            page.push_str(&format!(
                "\n### {} (`{}`, about {} min)\n\n{}\n",
                lesson.title, lesson.id, lesson.minutes, lesson.summary
            ));
            for need in &lesson.needs {
                let needs = match need {
                    Need::Displays(count) => format!("{count} displays"),
                    Need::Touchpad => "a touchpad".to_string(),
                    Need::System(system) => format!("the system {system}"),
                };
                page.push_str(&format!(
                    "\nNeeds {needs}; without, the lesson is shown and not done.\n"
                ));
            }
            page.push('\n');
            for (at, step) in lesson.steps.iter().enumerate() {
                let keys = match step.act {
                    Act::Command(command) if !step.by_button => crate::keys_for(&config, command)
                        .iter()
                        .take(2)
                        // (The key the shortcuts are held with has one
                        // name here, whatever the system calls it.)
                        .map(|keys| format!("`{}`", keys.replace("Win+", "Super+")))
                        .collect::<Vec<_>>()
                        .join(" or "),
                    _ => String::new(),
                };
                page.push_str(&format!("{}. {}", at + 1, step.say));
                if !keys.is_empty() {
                    page.push_str(&format!(" ({keys})"));
                }
                if !step.why.is_empty() {
                    page.push_str(&format!("\n   {}", step.why));
                }
                page.push('\n');
            }
        }
    };
    part(
        &mut page,
        "The tour",
        "What everybody needs, offered at the first start: one lesson after the other.",
        the_tour(),
    );
    part(
        &mut page,
        "After the tour",
        "Each a lesson of its own, offered in this order once the tour is taken, and taken\n\
         again whenever it is wanted.",
        the_chapters(),
    );
    page
}

/// The lesson of this name.
pub fn lesson(id: &str) -> Option<&'static Lesson> {
    lessons().iter().find(|lesson| lesson.id == id)
}

/// The lessons of the tour, in their order.
pub fn the_tour() -> Vec<&'static Lesson> {
    lessons()
        .iter()
        .filter(|lesson| lesson.chapter == Chapter::Tour)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gevrek_model::command::DispatchCommand;

    /// `docs/TUTORIAL.md` is the lessons written out, word for word.
    /// (`GEVREK_BLESS=1` writes it anew, to be looked at and kept.)
    #[test]
    fn the_documentation_says_what_the_lessons_say() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/TUTORIAL.md");
        let wanted = written_out();
        // Every lesson and every step is in it.
        for lesson in lessons() {
            assert!(wanted.contains(lesson.title) && wanted.contains(lesson.summary));
            for step in &lesson.steps {
                assert!(wanted.contains(step.say), "{}: {}", lesson.id, step.say);
            }
        }
        if std::env::var_os("GEVREK_BLESS").is_some() {
            std::fs::write(&file, &wanted).expect("the page is written");
            return;
        }
        let there = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            there == wanted,
            "docs/TUTORIAL.md does not say what the lessons say \
             (GEVREK_BLESS=1 cargo test -p gevrek-tutorial written_out, then look at the diff)"
        );
    }

    #[test]
    fn every_lesson_can_be_taken() {
        let all = lessons();
        assert!(the_tour().len() >= 7);
        // What the welcome says of the tour's length holds ("about a
        // quarter of an hour").
        let minutes: u32 = the_tour().iter().map(|lesson| lesson.minutes).sum();
        assert!(
            (10..=17).contains(&minutes),
            "the tour takes {minutes} minutes"
        );
        // After the tour: the chapters, each a lesson of its own.
        let chapters: Vec<&str> = the_chapters().iter().map(|lesson| lesson.id).collect();
        assert_eq!(
            chapters,
            [
                "layouts",
                "tabs",
                "floating",
                "displays",
                "scratchpads",
                "shell",
                "pointer",
                "settings",
                "graph",
                "session",
                "terminal",
                "trouble"
            ]
        );
        assert_eq!(all.len(), the_tour().len() + chapters.len());
        // (The tour comes first: what is offered next goes by the order.)
        assert!(all[..the_tour().len()]
            .iter()
            .all(|lesson| lesson.chapter == Chapter::Tour));
        // What a lesson needs of the machine, and what is said where
        // the machine lacks it.
        let displays = lesson("displays").expect("the lesson");
        assert!(displays.lacks(1).is_some() && displays.lacks(2).is_none());
        assert!(lesson("focus").expect("the lesson").lacks(0).is_none());
        // A page of gevrek studio that a lesson names is one it has.
        for lesson in all {
            for step in &lesson.steps {
                let said = format!("{} {}", step.say, step.why);
                for (at, _) in said.match_indices("the page ") {
                    let rest = &said[at + "the page ".len()..];
                    assert!(
                        STUDIO_PAGES.iter().any(|page| rest.starts_with(page)),
                        "{}: no page of the studio is called as in \"{rest}\"",
                        lesson.id
                    );
                }
            }
        }
        let mut ids: Vec<&str> = all.iter().map(|lesson| lesson.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "a lesson's name is its own");
        let config = gevrek_model::examples::starting_configuration();
        for lesson in all {
            assert!(!lesson.steps.is_empty(), "{}", lesson.id);
            assert!(lesson.minutes >= 1 && !lesson.title.is_empty() && !lesson.summary.is_empty());
            assert!(
                gevrek_model::layout::LayoutType::all()
                    .iter()
                    .any(|layout| layout.config_name() == lesson.scene.layout),
                "{}: the scene's layout {}",
                lesson.id,
                lesson.scene.layout
            );
            for (index, step) in lesson.steps.iter().enumerate() {
                let at = format!("{} step {}", lesson.id, index + 1);
                assert!(!step.say.is_empty(), "{at}");
                // A step that is only read waits for nothing, and one
                // that waits has something to wait for.
                assert_eq!(
                    step.goal == Goal::Read,
                    step.act == Act::None
                        && step.demo == Demo::None
                        && !matches!(step.goal, Goal::Gone(_)),
                    "{at}"
                );
                let Act::Command(command) = step.act else {
                    continue;
                };
                // A command the window manager knows.
                let read: DispatchCommand = serde_json::from_str(command)
                    .unwrap_or_else(|error| panic!("{at}: {command}: {error}"));
                assert!(
                    !matches!(read, DispatchCommand::Unknown(_)),
                    "{at}: {command}"
                );
                // With a key in what gevrek starts with, unless the
                // card's button is how it is done.
                let keys = crate::keys_for(&config, command);
                assert_eq!(keys.is_empty(), step.by_button, "{at}: keys {keys:?}");
            }
        }
    }
}
