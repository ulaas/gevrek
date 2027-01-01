//! The panels: where they are and what is on them.

use super::*;

/// What colour a pill behind a panel's module is, from the panel's own.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CapsuleFill {
    /// A little lighter or darker than the panel: its words, faint.
    #[default]
    Raised,
    /// The panel's colour, solid.
    Panel,
    /// The accent; what is on it is written in what reads on it.
    Accent,
    /// The panel's words' colour; what is on it in what reads on it.
    Text,
}

/// How a panel's workspaces module draws each workspace.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceStyle {
    /// A tab with its name, the shown one in the accent.
    #[default]
    Tabs,
    /// A small pill each, no names; the shown one long, and it slides
    /// there when another is shown.
    Pills,
    /// The names alone, the shown one in the accent.
    Minimal,
    /// A dot each; the shown one a pill with the picture of the program
    /// that has the keyboard there.
    Focus,
}

/// How a panel's workspaces module shows the workspaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WorkspacesLook {
    pub style: WorkspaceStyle,
    /// The shown one's colour; none: the accent.
    pub shown_colour: Option<(u8, u8, u8)>,
    /// One with windows; none: the panel's words.
    pub windows_colour: Option<(u8, u8, u8)>,
    /// An empty one; none: the panel's words, faint.
    pub empty_colour: Option<(u8, u8, u8)>,
    /// One with a window that asks for attention; none: a warm red.
    pub urgent_colour: Option<(u8, u8, u8)>,
    /// Empty ones are not shown (the shown one always is).
    pub hide_empty: bool,
    /// Names are cut to so many letters (0: whole).
    pub label_length: u32,
    /// Words between two names (`·`, `|`); none: nothing.
    pub separator: Option<String>,
}

impl Default for WorkspacesLook {
    fn default() -> Self {
        Self {
            style: WorkspaceStyle::Tabs,
            shown_colour: None,
            windows_colour: None,
            empty_colour: None,
            urgent_colour: None,
            hide_empty: false,
            label_length: 0,
            separator: None,
        }
    }
}

/// Modules of a panel that stand together on one pill: drawn where the
/// first of them on its side stands, in this order, the others of them on
/// that side beside it. (A module is in one group at most; a gap and a
/// line are in none.)
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PanelGroup {
    /// Its modules, by their names (`clock`, `sound`, `clock#2`).
    pub modules: Vec<String>,
    /// It folds into its first module: the others open beside it while
    /// the pointer is on the group.
    pub fold: bool,
    /// A pill of its own instead of the panel's (none: the panel's, where
    /// it has them; a group of a panel without pills has none then).
    pub capsule: Option<PanelCapsule>,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// A module's own look on a panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ModuleLook {
    /// The font of its words, by the family's name (`Inter`); empty: the
    /// panel's.
    pub font: String,
    /// How large its words and signs are, in percent of the panel's
    /// (50-200).
    pub size: u32,
    /// Its words' colour instead of the panel's.
    pub colour: Option<(u8, u8, u8)>,
    /// Its signs' colour, where they are in its words' colour.
    pub icon_colour: Option<(u8, u8, u8)>,
    /// A press on it does nothing: it only shows.
    pub passive: bool,
    /// A pill of its own instead of the panel's.
    pub capsule: Option<PanelCapsule>,
    /// No pill behind it, though the panel has them.
    pub no_capsule: bool,
    /// Its sign alone; its words slide out while the pointer is on it
    /// (along a panel at the top or the bottom).
    pub peek: bool,
    /// What its presses and the wheel over it do instead of its own.
    pub presses: Presses,
}

/// What presses and the wheel do instead of what they would: each one
/// that is said; one that is not does what it did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Presses {
    pub left: Option<PressAction>,
    pub middle: Option<PressAction>,
    pub right: Option<PressAction>,
    /// The wheel turned away from the user, a notch.
    pub wheel_up: Option<PressAction>,
    /// Towards the user, a notch.
    pub wheel_down: Option<PressAction>,
}

impl Presses {
    /// Whether it changes anything.
    pub fn is_empty(&self) -> bool {
        self.left.is_none()
            && self.middle.is_none()
            && self.right.is_none()
            && self.wheel_up.is_none()
            && self.wheel_down.is_none()
    }

    /// Whether it says what the wheel does.
    pub fn has_wheel(&self) -> bool {
        self.wheel_up.is_some() || self.wheel_down.is_some()
    }
}

/// What a press does: nothing, or a command of the window manager (a
/// program is started by `exec`): `"nothing"`,
/// `{"run": {"command": "exec", "program": "pavucontrol"}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PressAction {
    Nothing,
    Run(DispatchCommand),
}

impl PressAction {
    /// The command it sends, if any.
    pub fn command(&self) -> Option<&DispatchCommand> {
        match self {
            Self::Nothing => None,
            Self::Run(command) => Some(command),
        }
    }
}

impl Default for ModuleLook {
    fn default() -> Self {
        Self {
            font: String::new(),
            size: 100,
            colour: None,
            icon_colour: None,
            passive: false,
            capsule: None,
            no_capsule: false,
            peek: false,
            presses: Presses::default(),
        }
    }
}

/// The pill behind each of a panel's modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PanelCapsule {
    /// Its colour, from the panel's.
    pub fill: CapsuleFill,
    /// A colour of its own instead (what is on it in what reads on it).
    pub colour: Option<(u8, u8, u8)>,
    /// 0-255: how solid it is.
    pub opacity: u8,
    /// A line around it, so many pixels wide (0: none).
    pub outline: u8,
    /// The line's colour; none: the panel's words' colour, faint.
    pub outline_colour: Option<(u8, u8, u8)>,
    /// Room between its ends and the module, in pixels.
    pub padding: u32,
    /// Room between it and the panel's edges across it, in pixels.
    pub inset: u32,
    /// How round its corners are, in pixels; none: its ends are round.
    pub radius: Option<u32>,
}

impl Default for PanelCapsule {
    fn default() -> Self {
        Self {
            fill: CapsuleFill::Raised,
            colour: None,
            opacity: 255,
            outline: 0,
            outline_colour: None,
            padding: 8,
            inset: 4,
            radius: None,
        }
    }
}

/// Where the panel is on a display.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelEdge {
    #[default]
    #[serde(alias = "Top")]
    Top,
    #[serde(alias = "Bottom")]
    Bottom,
    /// Down the left side: what the panel shows stands under each other
    /// (`height` is then how wide the panel is).
    Left,
    /// Down the right side.
    Right,
}

impl PanelEdge {
    /// Down a side of the display, not along its top or bottom.
    pub fn is_upright(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// How wide the panel is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelFit {
    /// From one side of the display to the other.
    #[default]
    Full,
    /// As wide as what it shows.
    Content,
}

/// Whether the taskbar has the windows of one program under one button.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TaskGrouping {
    /// A button for every window, always.
    Never,
    /// A button for every window while there is room for them all; one
    /// for each program when there is not.
    #[default]
    WhenFull,
    /// One button for each program, always.
    Always,
}

/// Where the taskbar shows the programs that run and are not pinned to
/// it (its pinned programs stand first, in the order they were put in).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RunningPlace {
    /// After the pinned ones, a thin line between them.
    #[default]
    AfterSeparator,
    /// After the pinned ones, nothing between them.
    After,
    /// Among the pinned ones, wherever they were put down.
    Mixed,
    /// Not at all: the taskbar has the pinned programs only (a dock of
    /// launchers).
    Hidden,
}

/// What a press on a button of the taskbar does, beyond going to its
/// window (a button with the window that has the keyboard, pressed again;
/// a button that stands for several windows).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TaskPress {
    /// A press on a program's several windows lists them; the window in
    /// use, pressed again, stays.
    #[default]
    List,
    /// As `list`, the windows' pictures in the list.
    Pictures,
    /// A press on a program's several windows goes to the next of them.
    Cycle,
    /// The window in use, pressed again, is minimized (a press after
    /// that brings it back); several windows are listed.
    Minimize,
}

/// Where a panel that is not as wide as the display stands along its edge.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelAlign {
    Start,
    #[default]
    Centre,
    End,
}

/// How the panel is drawn.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelStyle {
    /// One strip with everything on it.
    #[default]
    Bar,
    /// Each group (left, middle, right) on a piece of its own, with the
    /// desktop showing between them.
    Islands,
    /// No background: what it shows stands on the desktop itself.
    Bare,
}

/// Which displays a panel is on.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelOn {
    /// Every display, but those `not_on` names.
    #[default]
    All,
    /// The primary display.
    Primary,
    /// The displays `only_on` names, and no other.
    Only,
}

/// How words are written on a panel that goes down a side of the display.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SideText {
    /// Turned a quarter, read from the top down: a word is as long as it
    /// is, and the panel stays narrow.
    #[default]
    Rotated,
    /// Upright and short under each sign: a number, a few letters.
    Stacked,
    /// No words: the signs alone.
    Signs,
}

/// When a panel is out of sight.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PanelHide {
    /// Never: it is always there.
    #[default]
    Never,
    /// Always, until the pointer comes to its edge of the display; no
    /// room is kept for it.
    Always,
    /// While a window lies where it stands (it floats over the windows
    /// then; no room is kept for it).
    Covered,
    /// While the workspace on its display has a window that is to be seen:
    /// it is there on an empty one. No room is kept for it.
    Occupied,
}

/// What a new panel can be made as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelModel {
    /// A strip along the top with everything on it.
    Bar,
    /// A short one at the bottom, as wide as what it shows: the windows.
    Dock,
    /// A narrow one down the left side.
    Rail,
}

impl PanelModel {
    pub const ALL: [PanelModel; 3] = [PanelModel::Bar, PanelModel::Dock, PanelModel::Rail];

    pub fn label(self) -> &'static str {
        match self {
            PanelModel::Bar => "A bar along the top",
            PanelModel::Dock => "A dock at the bottom",
            PanelModel::Rail => "A rail down the left side",
        }
    }

    /// The panel it makes (its id is made one no other has when it is
    /// added: `ShellConfig::add_panel`).
    pub fn panel(self) -> PanelProfile {
        match self {
            PanelModel::Bar => PanelProfile {
                id: "bar".to_string(),
                ..PanelProfile::default()
            },
            PanelModel::Dock => PanelProfile {
                id: "dock".to_string(),
                edge: PanelEdge::Bottom,
                style: PanelStyle::Bar,
                fit: PanelFit::Content,
                align: PanelAlign::Centre,
                floating: true,
                height: 46,
                margin: 8,
                corner_radius: 16,
                left: vec![PanelModule::Launcher],
                centre: vec![PanelModule::Taskbar],
                right: Vec::new(),
                task_width: 0,
                tasks_of_all_workspaces: true,
                ..PanelProfile::default()
            },
            PanelModel::Rail => PanelProfile {
                id: "rail".to_string(),
                edge: PanelEdge::Left,
                height: 40,
                margin: 0,
                corner_radius: 0,
                left: vec![PanelModule::Launcher, PanelModule::Workspaces],
                centre: Vec::new(),
                right: vec![PanelModule::Sound, PanelModule::Battery, PanelModule::Clock],
                ..PanelProfile::default()
            },
        }
    }
}

/// What the module `custom` of a panel says.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct CustomModule {
    /// Words that stand there as they are.
    pub text: String,
    /// A program and its arguments, started without a shell: the first
    /// line it writes stands there in place of `text` (nothing: `text`).
    pub command: Vec<String>,
    /// How often the program is asked again, in seconds (0: once, when
    /// the panel comes up; never oftener than every 2 seconds).
    pub every_seconds: u32,
    /// The program keeps running, and each line it writes stands there from
    /// then on, as words or as JSON (`{"text": "3 new", "colour":
    /// "#ff8000", "hint": "From Ada"}`). A press on the module is written to
    /// it as a line (`press`, with the other button `second`). It is started
    /// again when it ends; `every_seconds` is not used.
    pub live: bool,
    /// A program and its arguments that a press on the module starts.
    pub on_press: Vec<String>,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl CustomModule {
    /// How often its program is asked, where it is asked again at all.
    pub fn every(&self) -> Option<std::time::Duration> {
        (self.every_seconds > 0 && !self.live && !self.command.is_empty())
            .then(|| std::time::Duration::from_secs(u64::from(self.every_seconds.clamp(2, 86_400))))
    }
}

/// One thing a panel shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PanelModule {
    /// A button that opens the launcher.
    Launcher,
    /// The workspaces of the display; a press shows one.
    Workspaces,
    /// The layout of the shown workspace; a press opens the menu of layouts.
    Layout,
    /// The title of the focused window.
    Title,
    /// The time, as `clock_format` writes it.
    Clock,
    /// How many windows the shown workspace has.
    Stats,
    /// A bell: the notifications that were shown, and do-not-disturb.
    Notifications,
    /// A button that opens the power menu.
    Power,
    /// How loud the sound is: the wheel over it makes it louder and
    /// quieter, a press mutes it.
    Sound,
    /// How full the battery is, on a machine that has one.
    Battery,
    /// Whether the machine is on a network, and which.
    Network,
    /// The icons of programs that run in the background. (A panel that
    /// does not name it has them beside its marks all the same: taking
    /// the module off does not hide them.)
    Tray,
    /// The windows of the shown workspace, each a button that goes to
    /// it.
    Taskbar,
    /// How bright the machine's own display is, on a machine where that
    /// can be set (a laptop); the wheel over it makes it brighter and
    /// darker.
    Brightness,
    /// The keyboard layout in use (`tr`); a press goes to the next of
    /// `desktop.input.keyboard.layouts`, the other button to the one
    /// before.
    Keyboard,
    /// A button that opens the control centre: what is set often (the
    /// sound, the brightness, the radios, what is playing), in one place.
    ControlCentre,
    /// A gap between two modules.
    Spacer,
    /// A thin line between two modules.
    Separator,
    /// What is playing: its title, and buttons for the piece before, to
    /// pause and go on, and the next piece.
    Media,
    /// How busy the processor is and how full the memory, in percent.
    Load,
    /// How busy the graphics card is and how full its own memory, in
    /// percent (and how warm it is, where that is known).
    Gpu,
    /// Windows of other machines that run gevrek: how many are shown here; a
    /// press lists those that are open there, to be shown and hidden.
    RemoteWindows,
    /// What programs are doing (`gevrek status`, and the panes of the
    /// terminal beacon): the one that wants you most, and how many more; a
    /// press lists them, to go to. Nothing where nothing runs.
    Programs,
    /// A small map of the shown workspace's canvas where it is a space:
    /// its windows, and the part that is in view; a press on a window goes
    /// to it. Nothing under any other layout.
    Map,
    /// Words of the person's own, or the first line a program of theirs
    /// writes (the panel's `custom`).
    Custom,
    /// A module this version does not know, by its name: kept in its
    /// place and written back as it was, not drawn.
    #[serde(untagged)]
    #[schemars(skip)]
    Other(String),
}

impl PanelModule {
    /// The modules this version draws.
    pub fn all() -> &'static [PanelModule] {
        &[
            Self::Launcher,
            Self::Workspaces,
            Self::Layout,
            Self::Title,
            Self::Clock,
            Self::Stats,
            Self::Notifications,
            Self::Power,
            Self::Sound,
            Self::Battery,
            Self::Network,
            Self::Tray,
            Self::Taskbar,
            Self::Brightness,
            Self::Keyboard,
            Self::ControlCentre,
            Self::Spacer,
            Self::Separator,
            Self::Media,
            Self::Load,
            Self::Gpu,
            Self::RemoteWindows,
            Self::Programs,
            Self::Map,
            Self::Custom,
        ]
    }

    /// The name it is written by (`clock`; one this version does not
    /// know, by its own).
    pub fn key(&self) -> String {
        match self {
            Self::Other(name) => name.clone(),
            known => serde_json::to_value(known)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default(),
        }
    }

    /// The modules a panel may have more than once.
    pub fn may_repeat(&self) -> bool {
        matches!(self, Self::Spacer | Self::Separator)
    }

    /// A copy of a module this version knows, written as its name and a
    /// suffix of its own (`clock#2`, `custom#weather`): the module, and
    /// the suffix. A copy has its own look (`looks`) and its own settings
    /// (`PanelProfile::copies`). `None` for a module that is no copy, and
    /// for one of a module this version does not know.
    pub fn copy_of(&self) -> Option<(PanelModule, &str)> {
        let Self::Other(name) = self else {
            return None;
        };
        let (base, suffix) = name.split_once('#')?;
        if !Self::is_suffix(suffix) {
            return None;
        }
        let base: PanelModule =
            serde_json::from_value(serde_json::Value::String(base.to_string())).ok()?;
        (!matches!(base, Self::Other(_))).then_some((base, suffix))
    }

    /// What it is: itself, or for a copy the module it is a copy of.
    pub fn kind(&self) -> PanelModule {
        self.copy_of()
            .map_or_else(|| self.clone(), |(base, _)| base)
    }

    /// A copy of `self` called `suffix` (`clock` and `2`: `clock#2`).
    pub fn copy_named(&self, suffix: &str) -> PanelModule {
        PanelModule::Other(format!("{}#{suffix}", self.key()))
    }

    /// What may follow the `#` of a copy: small letters, digits and `-`,
    /// at least one.
    pub fn is_suffix(suffix: &str) -> bool {
        !suffix.is_empty()
            && suffix.chars().all(|letter| {
                letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-'
            })
    }
}

/// The settings of a copy of a module (`clock#2`) that are its own: each
/// that is not given is the panel's (`clock_format`, `custom`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ModuleCopy {
    /// A copy of the clock: the time, in `strftime` form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_format: Option<String>,
    /// A copy of `custom`: what it says, its program, and what a press
    /// starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomModule>,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// A panel: what it shows at its left, in its middle and at its right,
/// on the displays it is on. Its room is kept free of windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PanelProfile {
    /// What it is known by: to a command, and to the shell from one
    /// start to the next (small letters, digits and `-`; no two panels
    /// have the same).
    pub id: String,
    /// What it is called where panels are listed (nothing: its id).
    pub name: String,
    /// Show the panel and keep its place free of windows.
    pub enabled: bool,
    /// Which displays it is on: all, the primary one, or those named.
    pub on: PanelOn,
    /// For `on: only`: the displays it is on, by name (`DP-2`,
    /// `HDMI-A-1`; upper and lower case are the same).
    pub only_on: Vec<String>,
    /// For `on: all`: the displays it is not on.
    pub not_on: Vec<String>,
    pub edge: PanelEdge,
    /// How it is drawn: one strip, a piece for each group, or nothing
    /// behind what it shows.
    pub style: PanelStyle,
    /// From side to side, or as wide as what it shows.
    pub fit: PanelFit,
    /// A width of its own in pixels (0: by `fit`).
    pub width: u32,
    /// Where it stands along its edge when it is not as wide as the
    /// display: at the start, in the middle or at the end.
    pub align: PanelAlign,
    /// It floats over the windows: no room is kept free for it, and
    /// windows reach to the display's edge under it.
    pub floating: bool,
    /// When it is out of sight: never, always until the pointer comes
    /// to its edge, or while a window lies where it stands.
    pub hide: PanelHide,
    /// What is behind it is blurred, where the system can do that and
    /// the panel is not solid.
    pub blur: bool,
    /// It casts the shell's shadow (`desktop.shell.shadow`) on what is
    /// beside it: the windows, the desktop.
    pub shadow: bool,
    /// A line around it, so many pixels wide (0: none).
    pub outline: u8,
    /// The line's colour; none: its words' colour, faint.
    pub outline_colour: Option<(u8, u8, u8)>,
    /// A pill behind each module it shows (none: no pills). A module that
    /// shows nothing has none, and gaps and lines never do.
    pub capsule: Option<PanelCapsule>,
    /// The font of its words, by the family's name (`Inter`), with its
    /// weight (`Inter SemiBold`), or a font file (`/home/me/Mine.ttf`);
    /// empty: the one the appearance has for panels.
    pub font: String,
    /// How large the words and signs of its modules are, in percent
    /// (50-200); a module's own `size` is in percent of this.
    pub text_size: u32,
    /// A module's own look, by its name (`clock`, `workspaces`...): over
    /// the panel's.
    pub looks: BTreeMap<String, ModuleLook>,
    /// How its workspaces module shows the workspaces.
    pub workspaces: WorkspacesLook,
    /// The layout module says the layout's name beside its sign (off: the
    /// sign alone).
    pub layout_text: bool,
    /// Modules that stand together on one pill, and may fold into the
    /// first of them.
    pub groups: Vec<PanelGroup>,
    /// What presses and the wheel do on the panel where nothing stands
    /// (its empty ends): instead of its menu (the other button) and of
    /// going through the workspaces (the wheel).
    pub presses: Presses,
    /// Presses go through where nothing stands: only its modules take the
    /// pointer, and what is under the rest of it (the desktop, a window
    /// under a floating panel) gets the presses. Its `presses` are not
    /// heard then.
    pub presses_through: bool,
    /// How words are written on it where it goes down a side: turned a
    /// quarter, upright and short, or not at all.
    pub side_text: SideText,
    /// On a display with a camera housing at its top (the notch of Apple's
    /// laptops), a panel at the top is as high as the notch and reaches
    /// from side to side, with nothing under the camera; its `height`,
    /// `margin`, `width` and `fit` count elsewhere. Off: it stands below
    /// the notch, as it is set. (The first panel at the top; without a
    /// notch this changes nothing.)
    pub apple_notch: bool,
    /// Height of the panel in pixels.
    pub height: u32,
    /// Room between the panel and the edges of the screen, in pixels (0:
    /// the panel reaches from edge to edge).
    pub margin: u32,
    pub corner_radius: u32,
    /// Each corner's own radius, in pixels: top left, top right, bottom
    /// right, bottom left (none: `corner_radius` for all four).
    pub corners: Option<[u32; 4]>,
    /// Where the panel meets the display's edge, its corners curve the
    /// other way, so many pixels: into the display beside it when it is
    /// narrower than the display, or towards the windows from both its
    /// ends when it reaches from side to side (0: none). Of a panel drawn
    /// as one strip that has no margin.
    pub flare: u32,
    /// Room between the panel's ends and what it shows, in pixels.
    pub padding: u32,
    /// Room between two things it shows, in pixels.
    pub spacing: u32,
    /// 0-255.
    pub opacity: u8,
    pub background: (u8, u8, u8),
    pub text: (u8, u8, u8),
    /// The colour of what is active; the active border's colour when not given.
    pub accent: Option<(u8, u8, u8)>,
    /// What stands at the left, in this order.
    pub left: Vec<PanelModule>,
    /// What stands in the middle.
    pub centre: Vec<PanelModule>,
    /// What stands at the right, the last one at the edge.
    pub right: Vec<PanelModule>,
    /// How wide the title of the focused window is, in pixels: it keeps
    /// that width whatever it says, and a longer title is cut off with
    /// "…" (0: as wide as its words, which moves everything after it
    /// when they change).
    pub title_width: u32,
    /// How wide a window's button on the taskbar is at most, in pixels;
    /// every button is that wide, or narrower when there are many (0:
    /// each as wide as its words).
    pub task_width: u32,
    /// Whether the taskbar has the windows of every workspace of its
    /// display, or only those of the workspace that is shown. (The
    /// taskbar has a button of its own that says which, and changes it.)
    #[serde(default)]
    pub tasks_of_all_workspaces: bool,
    /// Whether the windows of one program stand under one button of the
    /// taskbar (a press on it lists them): never, when there is no room
    /// for a button each, or always. (The buttons get narrower first,
    /// down to a window's picture alone; windows there is still no room
    /// for are listed by a button of their own.)
    #[serde(default)]
    pub task_grouping: TaskGrouping,
    /// Which list of pinned programs the taskbar shows, by its name
    /// (`main` unless another is said; panels that name the same list
    /// share it). The shell keeps the lists in `panel/pins.json` of its
    /// state folder. Empty: no pinned programs on this panel.
    pub pins: String,
    /// Each display has pins of its own: the panel's list (`pins`) until
    /// a pin is added, taken off or moved there; from then on a list of
    /// that display's (`main@DP-2`).
    pub pins_per_display: bool,
    /// How much the taskbar's buttons grow under the pointer, in percent
    /// (0: not at all), as far as the panel's thickness lets them: a
    /// panel taller than its buttons gives them room. Not where less
    /// motion is asked for.
    pub magnify: u8,
    /// Where the taskbar shows the programs that run and are not pinned:
    /// after the pinned ones (with a line between, or without), among
    /// them, or not at all.
    pub running: RunningPlace,
    /// What a press on a button of the taskbar does beyond going to its
    /// window: lists a program's windows (with their pictures, or
    /// without), goes through them, or minimizes the window in use.
    pub task_press: TaskPress,
    /// The clock, in `strftime` form.
    pub clock_format: String,
    /// Show the icons of older programs in the tray too: those that
    /// embed a little window in the panel, X11's way (Wine, old Java and
    /// GTK 2 programs). They are carried over by a program of its own
    /// (`xembedsniproxy`), where that is installed and X11 programs can
    /// run; without it nothing is different.
    pub older_tray_icons: bool,
    /// What its module `custom` says.
    pub custom: CustomModule,
    /// The settings of its copies of modules, by the copy's name
    /// (`clock#2`, `custom#weather`): what a copy does not give itself is
    /// the panel's.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub copies: BTreeMap<String, ModuleCopy>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for PanelProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            id: "main".to_string(),
            name: String::new(),
            enabled: true,
            on: PanelOn::All,
            only_on: Vec::new(),
            not_on: Vec::new(),
            hide: PanelHide::Never,
            blur: false,
            shadow: false,
            outline: 0,
            outline_colour: None,
            capsule: None,
            font: String::new(),
            text_size: 100,
            looks: BTreeMap::new(),
            workspaces: WorkspacesLook::default(),
            layout_text: false,
            groups: Vec::new(),
            presses: Presses::default(),
            presses_through: false,
            side_text: SideText::Rotated,
            custom: CustomModule::default(),
            copies: BTreeMap::new(),
            edge: PanelEdge::Top,
            style: PanelStyle::Bar,
            fit: PanelFit::Full,
            width: 0,
            align: PanelAlign::Centre,
            floating: false,
            apple_notch: true,
            height: 36,
            margin: 6,
            corner_radius: 10,
            corners: None,
            flare: 0,
            padding: 10,
            spacing: 8,
            opacity: 235,
            background: (17, 19, 27),
            text: (214, 220, 232),
            accent: None,
            left: vec![
                PanelModule::Launcher,
                PanelModule::Workspaces,
                PanelModule::Layout,
                PanelModule::Title,
            ],
            centre: Vec::new(),
            right: vec![
                PanelModule::Tray,
                PanelModule::Network,
                PanelModule::Sound,
                PanelModule::Battery,
                PanelModule::ControlCentre,
                PanelModule::Clock,
            ],
            title_width: 260,
            task_width: 150,
            tasks_of_all_workspaces: false,
            task_grouping: TaskGrouping::WhenFull,
            pins: crate::command::MAIN_PINS.to_string(),
            pins_per_display: false,
            magnify: 0,
            running: RunningPlace::AfterSeparator,
            task_press: TaskPress::List,
            clock_format: "%a %d %b  %H:%M".to_string(),
            older_tray_icons: true,
        }
    }
}

impl PanelProfile {
    /// Take the module at one place (a side: 0 the left, 1 the middle, 2
    /// the right; and its place there) and put it down at another: before
    /// what stands at that place, or at the side's end where the place is
    /// past it. Whether anything stands elsewhere now.
    pub fn move_module(&mut self, from: (usize, usize), to: (usize, usize)) -> bool {
        let key = self
            .side_mut(from.0.min(2))
            .get(from.1)
            .map(PanelModule::key);
        let moved = self.shift_module(from, to);
        // (Taken elsewhere, it is out of its group.)
        if let (true, Some(key)) = (moved, key) {
            self.leave_group(&key);
        }
        moved
    }

    /// `move_module`, its group kept.
    pub(super) fn shift_module(&mut self, from: (usize, usize), to: (usize, usize)) -> bool {
        if from.0 > 2 || to.0 > 2 {
            return false;
        }
        let before = (self.left.clone(), self.centre.clone(), self.right.clone());
        let module = {
            let side = self.side_mut(from.0);
            if from.1 >= side.len() {
                return false;
            }
            side.remove(from.1)
        };
        // (Taken out of the same side before the place it goes to: that
        // place is one nearer now.)
        let mut at = to.1;
        if from.0 == to.0 && from.1 < at {
            at -= 1;
        }
        let side = self.side_mut(to.0);
        let at = at.min(side.len());
        side.insert(at, module);
        before != (self.left.clone(), self.centre.clone(), self.right.clone())
    }

    /// The group a module is in, by its name.
    pub fn group_of(&self, name: &str) -> Option<usize> {
        self.groups
            .iter()
            .position(|group| group.modules.iter().any(|module| module == name))
    }

    /// Take a module out of its group; a group left with one module is no
    /// more. Whether it was in one.
    pub fn leave_group(&mut self, name: &str) -> bool {
        let Some(group) = self.group_of(name) else {
            return false;
        };
        self.groups[group].modules.retain(|module| module != name);
        if self.groups[group].modules.len() < 2 {
            self.groups.remove(group);
        }
        true
    }

    /// Put the module at one place (a side and its place there) down onto
    /// the one at another: it stands after that one, and in its group (a
    /// new one of the two where that one is in none), after it. A gap or a
    /// line is grouped with nothing. Whether anything changed.
    pub fn group_onto(&mut self, from: (usize, usize), onto: (usize, usize)) -> bool {
        if from == onto || from.0 > 2 || onto.0 > 2 {
            return false;
        }
        let (Some(module), Some(target)) = (
            self.side_mut(from.0).get(from.1).cloned(),
            self.side_mut(onto.0).get(onto.1).cloned(),
        ) else {
            return false;
        };
        if module.may_repeat() || target.may_repeat() {
            return false;
        }
        let before = self.clone();
        let (key, onto_key) = (module.key(), target.key());
        self.shift_module(from, (onto.0, onto.1 + 1));
        // (Within its own group it only goes after that one.)
        if self.group_of(&key).is_none() || self.group_of(&key) != self.group_of(&onto_key) {
            self.leave_group(&key);
        } else if let Some(group) = self.group_of(&key) {
            self.groups[group].modules.retain(|module| *module != key);
        }
        match self.group_of(&onto_key) {
            Some(group) => {
                let modules = &mut self.groups[group].modules;
                let at = modules
                    .iter()
                    .position(|module| *module == onto_key)
                    .map_or(modules.len(), |at| at + 1);
                modules.insert(at, key);
            }
            None => self.groups.push(PanelGroup {
                modules: vec![onto_key, key],
                ..PanelGroup::default()
            }),
        }
        *self != before
    }

    pub(super) fn side_mut(&mut self, side: usize) -> &mut Vec<PanelModule> {
        match side {
            0 => &mut self.left,
            1 => &mut self.centre,
            _ => &mut self.right,
        }
    }

    /// Whether this is the panel of that id (upper and lower case are
    /// the same).
    pub fn is(&self, id: &str) -> bool {
        self.id.trim().eq_ignore_ascii_case(id.trim())
    }

    /// What it is called: its name, or its id where it has none.
    pub fn label(&self) -> &str {
        match self.name.trim() {
            "" => self.id.trim(),
            name => name,
        }
    }

    /// Whether it is on a display: it is switched on, and means it.
    pub fn is_on(&self, display: &DisplayRef) -> bool {
        self.enabled
            && match self.on {
                PanelOn::All => !self.not_on.iter().any(|name| display.is_called(name)),
                PanelOn::Primary => display.primary,
                PanelOn::Only => self.only_on.iter().any(|name| display.is_called(name)),
            }
    }

    /// Whether room is kept for it: not for one that floats over the
    /// windows, nor for one that is out of sight at times.
    pub fn keeps_room(&self) -> bool {
        self.enabled && !self.floating && self.hide == PanelHide::Never
    }

    /// Which of the panels of a display, in their order, stands beside
    /// its notch: the first at the top, where it is to (`apple_notch`).
    pub fn beside_notch<'a>(
        panels: impl IntoIterator<Item = &'a PanelProfile>,
    ) -> Option<&'a PanelProfile> {
        panels
            .into_iter()
            .find(|panel| panel.enabled && panel.edge == PanelEdge::Top)
            .filter(|panel| panel.apple_notch)
    }

    /// This panel as it is beside a notch `height` pixels high: as high
    /// as that, at the display's edge from side to side (the corners there
    /// are the display's own).
    pub fn at_notch(&self, height: u32) -> PanelProfile {
        let [_, _, right, left] = self.corners.unwrap_or([self.corner_radius; 4]);
        PanelProfile {
            height,
            margin: 0,
            width: 0,
            fit: PanelFit::Full,
            corners: Some([0, 0, right, left]),
            ..self.clone()
        }
    }

    /// How much of the monitor's edge is kept free of windows.
    pub fn reserved(&self) -> i32 {
        if self.keeps_room() {
            (self.height.clamp(16, 200) + self.margin.min(100)) as i32
        } else {
            0
        }
    }

    /// How thick it is, and how far from the display's edges, in the
    /// pixels of the configuration.
    pub fn thickness(&self) -> i32 {
        self.height.clamp(16, 200) as i32
    }

    /// (None for one that is out of sight at times: it stands at the
    /// display's very edge, where the pointer comes to bring it back.)
    pub fn gap(&self) -> i32 {
        if self.hide == PanelHide::Never {
            self.margin.min(100) as i32
        } else {
            0
        }
    }

    /// The module, or a copy of it, is somewhere on the panel.
    pub fn shows(&self, module: PanelModule) -> bool {
        self.modules().any(|shown| shown.kind() == module)
    }

    /// Every module on the panel, from the left to the right.
    pub fn modules(&self) -> impl Iterator<Item = &PanelModule> {
        self.left.iter().chain(&self.centre).chain(&self.right)
    }

    /// The modules on the panel that are `kind` or a copy of it, each
    /// once, by their names (`custom`, `custom#weather`).
    pub fn named(&self, kind: &PanelModule) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for module in self.modules().filter(|module| module.kind() == *kind) {
            let name = module.key();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// How the clock called `name` (`clock`, `clock#2`) writes the time:
    /// its copy's own format, or the panel's.
    pub fn clock_format_of(&self, name: &str) -> &str {
        self.copies
            .get(name)
            .and_then(|copy| copy.clock_format.as_deref())
            .unwrap_or(&self.clock_format)
    }

    /// What the module `custom` called `name` says and does: its copy's
    /// own, or the panel's.
    pub fn custom_of(&self, name: &str) -> &CustomModule {
        self.copies
            .get(name)
            .and_then(|copy| copy.custom.as_ref())
            .unwrap_or(&self.custom)
    }

    /// Put a module on the panel (at the left what is about the windows,
    /// at the right the rest, before the clock), or take it off.
    pub fn set_shown(&mut self, module: PanelModule, shown: bool) {
        let there = self.modules().any(|there| *there == module);
        if shown == there && !(shown && module.may_repeat()) {
            return;
        }
        if !shown {
            for side in [&mut self.left, &mut self.centre, &mut self.right] {
                side.retain(|there| *there != module);
            }
            return;
        }
        // (A copy goes where the module it is a copy of goes.)
        let kind = module.kind();
        if matches!(kind, PanelModule::Launcher) {
            self.left.insert(0, module);
        } else if matches!(
            kind,
            PanelModule::Workspaces
                | PanelModule::Layout
                | PanelModule::Title
                | PanelModule::Taskbar
        ) {
            self.left.push(module);
        } else if matches!(kind, PanelModule::Clock | PanelModule::Power) {
            self.right.push(module);
        } else {
            let before_clock = self
                .right
                .iter()
                .position(|there| matches!(there, PanelModule::Clock | PanelModule::Power));
            self.right
                .insert(before_clock.unwrap_or(self.right.len()), module);
        }
    }
}
