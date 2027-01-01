use crate::command::{DispatchCommand, WindowSelector, WorkspaceSelector};
use crate::focus::FocusConfig;
use crate::geometry::Rect;
use crate::graph::BorderStyle;
use crate::layout::{LayoutDefaults, LayoutOverrides, LayoutType, WindowSizes};
use crate::platform::windows::{SystemBackdrop, WindowCorner};
use crate::rules::{MatchKind, MatchStrategy};
use crate::tile_swap::TileSwap;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const DESKTOP_CONFIG_SCHEMA_VERSION: u32 = 31;

/// What is wrong with the pattern in a command's window selector, where
/// it has one that cannot be read (`re:` and what follows is a regular
/// expression). A selector read from words on a command line is checked
/// as it is read; one out of a file was not checked at all.
fn selector_pattern_problem(command: &DispatchCommand) -> Option<String> {
    let written = serde_json::to_value(command).ok()?;
    let mut problem = None;
    // (Only what selects a window: a program's arguments and a
    // workspace's name may begin with any letters.)
    fn within_selector(value: &serde_json::Value, problem: &mut Option<String>) {
        match value {
            serde_json::Value::String(text) => {
                if let Some(pattern) = text.strip_prefix("re:") {
                    if let Err(error) = regex::Regex::new(pattern) {
                        *problem = Some(format!(
                            "The pattern '{pattern}' is no regular expression: {error}"
                        ));
                    }
                }
            }
            serde_json::Value::Array(items) => {
                items.iter().for_each(|item| within_selector(item, problem))
            }
            serde_json::Value::Object(fields) => fields
                .values()
                .for_each(|field| within_selector(field, problem)),
            _ => {}
        }
    }
    if let serde_json::Value::Object(fields) = &written {
        for (key, field) in fields {
            // (A workspace is selected by `selector` too, by its name,
            // which is no pattern.)
            if matches!(key.as_str(), "selector" | "window")
                && field["kind"].as_str() != Some("name")
            {
                within_selector(field, &mut problem);
            }
        }
    }
    problem
}

fn window_selector_is_empty(selector: &WindowSelector) -> bool {
    match selector {
        WindowSelector::Active | WindowSelector::Floating | WindowSelector::Tiled => false,
        WindowSelector::Handle(handle) => *handle <= 0,
        WindowSelector::ProcessId(pid) => *pid == 0,
        WindowSelector::Title(value)
        | WindowSelector::InitialTitle(value)
        | WindowSelector::Class(value)
        | WindowSelector::InitialClass(value)
        | WindowSelector::Executable(value)
        | WindowSelector::Path(value)
        | WindowSelector::Tag(value) => value.trim().is_empty(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct DesktopConfig {
    pub schema_version: u32,
    pub focus: FocusConfig,
    pub apply_system_rules: bool,
    /// The terminals Omarchy's tools open for a moment (its menus,
    /// installers and updates, btop, the "about" window) float, as they
    /// do in its own Hyprland session. A window rule of your own that
    /// tiles one of them counts for more.
    pub float_omarchy_windows: bool,
    /// Watch the configuration file for external changes and hot-reload on
    /// modification. On by default.
    pub watch_configuration: bool,
    /// Adopt windows that already exist when the WM starts into their
    /// monitor's active workspace. When false, existing
    /// windows are left in place and only newly created windows are managed.
    pub manage_existing_on_startup: bool,
    /// After adopting the windows that exist at start, put each back on the
    /// workspace it was on when the WM last stopped, and show the workspace
    /// each monitor showed. Needs `manage_existing_on_startup`. Off by default.
    pub restore_session_on_startup: bool,
    /// Whether gevrek's own programs write their debug lines to their
    /// logs, for tracking down what went wrong. `auto`: on before gevrek
    /// 1.0 (and in a build made with `GEVREK_DEBUG_LOG=1`), off from 1.0
    /// on. Each program reads it when it starts; `RUST_LOG`, where it is
    /// set, says instead.
    pub debug_log: DebugLog,
    pub appearance: AppearanceProfile,
    /// What only one backend can apply (`platform.windows`,
    /// `platform.wayland`).
    pub platform: crate::platform::PlatformConfig,
    pub animations: AnimationProfile,
    /// Global work-area offset applied to every monitor after the Windows
    /// work area and per-monitor reservations.
    pub work_area_offset: ReservedArea,
    pub monitors: Vec<MonitorProfile>,
    /// The layout settings of every workspace: the gaps, the layout, and
    /// each layout's own. A workspace gives itself any of them to have
    /// another (`workspaces`).
    pub layouts: LayoutDefaults,
    pub workspaces: Vec<WorkspaceProfile>,
    /// A tiled window dragged onto another tile trades places with the
    /// window there.
    pub tile_swap: TileSwap,
    /// Zones: containers on the desktop that hold its icons. Off until
    /// there is something to show them with.
    pub zones: crate::zones::ZonesConfig,
    pub startup: Vec<StartupProfile>,
    pub scratchpads: Vec<ScratchpadProfile>,
    pub bindings: Vec<BindingProfile>,
    pub gestures: GestureSettings,
    /// What the pointer does when it is put into a corner of a display.
    pub hot_corners: HotCornersProfile,
    pub window_rules: Vec<WindowRuleProfile>,
    /// The desktop's own surfaces: the panel.
    pub shell: ShellConfig,
    /// Keyboards, mice and touchpads, where gevrek owns them.
    pub input: crate::input::InputConfig,
    /// The displays: place, mode, scale, primary.
    pub outputs: Vec<crate::outputs::OutputProfile>,
    /// The session: what every program in it is told.
    pub session: crate::session::SessionConfig,
    /// What is behind the windows.
    pub wallpaper: crate::wallpaper::WallpaperConfig,
    /// Warmer colours in the evening.
    pub night_light: crate::night_light::NightLightConfig,
    /// This desktop for a VNC viewer on another machine. Off by default.
    pub remote: crate::remote::RemoteConfig,
    /// The pointer's pictures: one of gevrek's own sets, on every system.
    pub cursor: crate::cursor::CursorConfig,
    /// Rules for the surfaces of shells (panels, launchers,
    /// notifications), by the name each says it has. Where gevrek draws
    /// the desktop (Linux).
    pub layer_rules: Vec<crate::layer_rules::LayerRule>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            schema_version: DESKTOP_CONFIG_SCHEMA_VERSION,
            focus: FocusConfig::default(),
            apply_system_rules: true,
            float_omarchy_windows: true,
            // (A change of the file is a change of the desktop: the
            // plan's principle 7. Off, a file edited by hand or by
            // another program waited for the next login without a word.)
            watch_configuration: true,
            manage_existing_on_startup: true,
            restore_session_on_startup: false,
            debug_log: DebugLog::Auto,
            appearance: AppearanceProfile::default(),
            platform: Default::default(),
            animations: AnimationProfile::default(),
            work_area_offset: ReservedArea::default(),
            monitors: Vec::new(),
            layouts: LayoutDefaults::default(),
            workspaces: Vec::new(),
            tile_swap: TileSwap::default(),
            zones: Default::default(),
            startup: Vec::new(),
            scratchpads: Vec::new(),
            bindings: Vec::new(),
            gestures: GestureSettings::default(),
            hot_corners: HotCornersProfile::default(),
            window_rules: Vec::new(),
            shell: ShellConfig::default(),
            input: Default::default(),
            outputs: Vec::new(),
            session: Default::default(),
            wallpaper: Default::default(),
            night_light: Default::default(),
            remote: Default::default(),
            cursor: Default::default(),
            layer_rules: Vec::new(),
        }
    }
}

/// The desktop's own surfaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ShellConfig {
    /// The panels: each at an edge of the displays it is on, with what
    /// stands on it and how it looks. One, at the top of every display,
    /// where nothing else is set; none at all is no panel.
    pub panels: Vec<PanelProfile>,
    /// Where notifications are shown, how many at once and for how long.
    pub notifications: NotificationsProfile,
    /// Where pictures of the screen go.
    pub screenshots: ScreenshotsProfile,
    /// The look of the control centre and the notifications' panel:
    /// frosted glass over the wallpaper, or plain.
    pub glass: GlassProfile,
    /// What is said in the middle of the screen for a moment.
    pub osd: OsdProfile,
    /// The one shadow the shell's surfaces cast, those that cast one (a
    /// panel with `shadow`).
    pub shadow: ShellShadow,
    /// The displays' own corners rounded off, so many pixels (0: as they
    /// are): black over whatever is there, the pointer going through.
    pub screen_corners: u32,
    /// Programs' icons in one colour, where it says (off: in their own).
    pub icon_tint: IconTint,
    /// A mark on every panel while a program uses the microphone, the
    /// camera or the screen.
    pub privacy: PrivacyMark,
    /// What the launcher finds besides programs, windows and commands.
    pub launcher: LauncherProfile,
    /// What writes down what is said (the action `dictate`).
    pub dictation: DictationProfile,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            panels: vec![PanelProfile::default()],
            notifications: Default::default(),
            screenshots: Default::default(),
            glass: Default::default(),
            osd: Default::default(),
            shadow: Default::default(),
            screen_corners: 0,
            icon_tint: Default::default(),
            privacy: Default::default(),
            launcher: Default::default(),
            dictation: Default::default(),
            extra: Default::default(),
        }
    }
}

/// Dictation: what is said while the action `dictate` listens is given to a
/// program on this machine, and what that writes down is typed into the
/// window in use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct DictationProfile {
    /// The program and its words, which has to write what it hears and
    /// nothing else. `{file}` stands for the recording (WAV, 16 kHz, one
    /// channel), `{model}` and `{language}` for the two below.
    pub command: Vec<String>,
    /// The file of the model the program hears with (`~` is the home
    /// folder): for whisper.cpp one of its `ggml-*.bin`.
    pub model: String,
    /// The language spoken, as the program names it (`en`, `de`, `tr`), or
    /// `auto`.
    pub language: String,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for DictationProfile {
    fn default() -> Self {
        let command = [
            "whisper-cli",
            "-m",
            "{model}",
            "-l",
            "{language}",
            "-np",
            "-nt",
            "-f",
            "{file}",
        ];
        Self {
            command: command.map(str::to_string).to_vec(),
            model: String::new(),
            language: "auto".to_string(),
            extra: Default::default(),
        }
    }
}

/// A key that does something when it is pressed twice.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DoubleTap {
    #[default]
    None,
    Ctrl,
    Alt,
    Shift,
}

/// The key that is held for several at once.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HyperKey {
    #[default]
    CapsLock,
    RightCtrl,
    RightAlt,
    RightShift,
    RightWin,
    ScrollLock,
    Insert,
}

/// What that key does when it is pressed and let go with no other.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HyperAlone {
    /// What it always does.
    #[default]
    Itself,
    Escape,
    Nothing,
}

/// What a window does that is told to take the half it has already.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HalfAgain {
    /// It takes two thirds, then a third, then the half.
    #[default]
    Sizes,
    /// It goes on to the other half of the display on that side.
    Displays,
}

/// A card under the launcher's empty field. Each is there only while it has
/// something to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LauncherCard {
    /// What is next in the calendars: chosen, the meeting is joined, or the
    /// agenda opens.
    Event,
    /// The timer that is due first.
    Timer,
    /// What plays: chosen, it is stopped for now, or goes on.
    Playing,
    /// The weather at `cards_weather`.
    Weather,
    /// The prices of `cards_shares`, a card for each.
    Share,
    /// The text that was copied last: chosen, it is copied again. Whoever
    /// sees the launcher open sees it.
    Clipboard,
}

/// What the launcher finds besides programs, windows and commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherProfile {
    /// Sums, measures in another unit and times elsewhere are answered
    /// (`20% off 150`, `72 f to c`, `3pm pst in est`), on this machine.
    pub answers: bool,
    /// Pages found by a word and what comes after it: `gh smithay`
    /// searches GitHub for "smithay".
    pub links: Vec<LauncherLink>,
    /// The `keyword` of the link that is offered, last, for whatever else
    /// is typed; several with blanks between them (`g wiki`) are offered in
    /// that order. Empty: none is.
    pub search_with: String,
    /// Short names of your own for programs and gevrek's commands.
    pub aliases: Vec<LauncherAlias>,
    /// Programs that stand first while nothing is typed, in this order (by
    /// their names).
    pub favourites: Vec<String>,
    /// Programs that are not listed (by their names).
    pub hidden: Vec<String>,
    /// How many texts that were copied are remembered (after a `:`).
    #[schemars(range(min = 1, max = 1000))]
    pub copies: u32,
    /// A text with one of these in it is not remembered.
    pub copies_not: Vec<String>,
    /// What looks like a key or a token is remembered as well.
    pub copies_secrets: bool,
    /// Nothing is remembered that was copied in one of these programs, by
    /// the names of their files (`keepass`), on Linux by what they call
    /// themselves (`org.keepassxc.KeePassXC`, or the last part of it). Not
    /// on macOS.
    pub copies_not_from: Vec<String>,
    /// The texts are known after a restart too, in a file only you can
    /// read; on Windows it is encrypted with your account.
    pub copies_saved: bool,
    /// The word of a snippet is replaced by its text while you type it, in
    /// any program (Windows, Linux). gevrek hears every key for it; what was typed
    /// is neither kept nor written anywhere.
    pub expand: bool,
    /// Folders whose files are found besides those of your home (`~` is
    /// your home).
    pub folders: Vec<String>,
    /// Files and folders that are not found: a name (`secret`), or a
    /// pattern (`*.tmp`, `work/*/old`).
    pub ignored: Vec<String>,
    /// Addresses of calendars (`https://…/basic.ics`) whose events are
    /// found with `agenda`, besides those of `calendars` in gevrek's folder.
    pub calendars: Vec<String>,
    /// Other machines may be asked for what a money is worth, and for the
    /// weather, a word or a share when you type the word for it
    /// (`weather oslo`), and for the calendars above. Nothing else that is
    /// typed is sent anywhere.
    pub online: bool,
    /// Your own key for KLIPY (klipy.com/developers), whose moving pictures
    /// `gif` finds. Empty: none are asked for.
    pub gifs_key: String,
    /// Your own key for GIPHY (developers.giphy.com), for the same: with
    /// both, those of both are found. Empty: none are asked for.
    pub giphy_key: String,
    /// The cards under the field while nothing is typed, in this order; four
    /// of them at the most. Empty: none.
    pub cards: Vec<LauncherCard>,
    /// The place whose weather the card shows (`Oslo`). Empty: none is
    /// asked for.
    pub cards_weather: String,
    /// The shares whose prices the cards show, by the letters they are
    /// traded as (`AAPL`).
    pub cards_shares: Vec<String>,
    /// Only the field is there until something is typed.
    pub compact: bool,
    /// The launcher is missing in pictures of the screen, and where it is
    /// shared (Windows, macOS; in gevrek's own compositor a layer rule for
    /// `gevrek-launcher` does it).
    pub private: bool,
    /// The launcher opens when this key is pressed twice, quickly and alone
    /// (Windows, Linux).
    pub double_tap: DoubleTap,
    /// Caps Lock (or `hyper_key`) held is Ctrl, Alt, Shift and the Windows
    /// key together (Windows).
    pub hyper: bool,
    /// The key that does it (Windows).
    pub hyper_key: HyperKey,
    /// What that key does when it is pressed with no other (Windows).
    pub hyper_alone: HyperAlone,
    /// Shift is among the keys it holds; without it, it holds Ctrl, Alt and
    /// the Windows key, and Shift is free to make more of them (Windows).
    pub hyper_shift: bool,
    /// A window told to take a half again (`window left half`): it goes
    /// through two thirds and a third, or on to the next display.
    pub half_again: HalfAgain,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for LauncherProfile {
    fn default() -> Self {
        let link = |keyword: &str, name: &str, address: &str| LauncherLink {
            keyword: keyword.to_string(),
            name: name.to_string(),
            address: address.to_string(),
        };
        Self {
            answers: true,
            links: vec![
                link("g", "Google", "https://www.google.com/search?q={query}"),
                link("gh", "GitHub", "https://github.com/search?q={query}"),
                link(
                    "yt",
                    "YouTube",
                    "https://www.youtube.com/results?search_query={query}",
                ),
                link(
                    "wiki",
                    "Wikipedia",
                    "https://en.wikipedia.org/w/index.php?search={query}",
                ),
                link(
                    "map",
                    "OpenStreetMap",
                    "https://www.openstreetmap.org/search?query={query}",
                ),
            ],
            search_with: "g".to_string(),
            aliases: Vec::new(),
            favourites: Vec::new(),
            hidden: Vec::new(),
            copies: 30,
            copies_not: Vec::new(),
            copies_secrets: false,
            copies_not_from: Vec::new(),
            copies_saved: true,
            expand: false,
            folders: Vec::new(),
            ignored: Vec::new(),
            calendars: Vec::new(),
            online: true,
            gifs_key: String::new(),
            giphy_key: String::new(),
            cards: vec![
                LauncherCard::Event,
                LauncherCard::Timer,
                LauncherCard::Playing,
                LauncherCard::Weather,
                LauncherCard::Share,
            ],
            cards_weather: String::new(),
            cards_shares: Vec::new(),
            compact: false,
            private: false,
            double_tap: DoubleTap::None,
            hyper: false,
            hyper_key: HyperKey::CapsLock,
            hyper_alone: HyperAlone::Itself,
            hyper_shift: true,
            half_again: HalfAgain::Sizes,
            extra: Default::default(),
        }
    }
}

/// A page the launcher opens for a word and what is typed after it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherLink {
    /// The word it is found by, without blanks.
    pub keyword: String,
    /// What it is called in the list.
    pub name: String,
    /// The address, `{query}` where the words go.
    pub address: String,
}

impl LauncherProfile {
    /// What of it cannot work as it is written: told, and nothing is
    /// held up by it (a link just added has no address yet).
    fn doubts(&self) -> Vec<ConfigIssue> {
        let mut issues = Vec::new();
        for (index, link) in self.links.iter().enumerate() {
            let path = format!("desktop.shell.launcher.links[{index}]");
            if link.keyword.is_empty() || link.keyword.contains(char::is_whitespace) {
                issues.push(ConfigIssue::warning(
                    format!("{path}.keyword"),
                    "a link is found by one word without blanks",
                ));
            }
            if !link.is_address() {
                issues.push(ConfigIssue::warning(
                    format!("{path}.address"),
                    "a link needs a whole address, such as https://example.org/?q={query}",
                ));
            }
        }
        for search in self.search_with.split_whitespace() {
            let known = |link: &LauncherLink| link.keyword.eq_ignore_ascii_case(search);
            if !self.links.iter().any(known) {
                issues.push(ConfigIssue::warning(
                    "desktop.shell.launcher.search_with",
                    format!("no link has the keyword {search:?}"),
                ));
            }
        }
        issues
    }
}

impl LauncherLink {
    /// Whether it is an address with its scheme (`https://`), and not a
    /// program or a file, which the system would start or open as well.
    pub fn is_address(&self) -> bool {
        self.address
            .split_once("://")
            .is_some_and(|(scheme, rest)| {
                scheme.len() > 1
                    && !scheme.eq_ignore_ascii_case("file")
                    && scheme.starts_with(|letter: char| letter.is_ascii_alphabetic())
                    && scheme
                        .chars()
                        .all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter))
                    && !rest.is_empty()
            })
    }

    /// The address with `words` in it, each letter that means something
    /// in an address written so that it does not.
    pub fn filled(&self, words: &str) -> String {
        let mut query = String::new();
        for byte in words.trim().bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                query.push(char::from(byte));
            } else {
                query.push_str(&format!("%{byte:02X}"));
            }
        }
        self.address.replace("{query}", &query)
    }
}

/// A short name for something the launcher finds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LauncherAlias {
    /// What is typed.
    pub alias: String,
    /// The program's name, or the command's as the launcher lists it
    /// after a `>`.
    pub opens: String,
}

/// The mark on the panels while a program uses the microphone, the camera
/// or the screen: a sign for each in use, in its colour, and on a press
/// the programs that use them (with the microphone's mute, and an end to
/// gevrek's own sharing of the screen). It takes the place of the mark
/// that said the screen is shared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PrivacyMark {
    /// Shown while one is in use. (Off: the screen's sharing has its own
    /// mark again.)
    pub enabled: bool,
    pub microphone_colour: (u8, u8, u8),
    pub camera_colour: (u8, u8, u8),
    pub screen_colour: (u8, u8, u8),
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for PrivacyMark {
    fn default() -> Self {
        Self {
            enabled: true,
            microphone_colour: (245, 150, 40),
            camera_colour: (60, 190, 90),
            screen_colour: (220, 60, 60),
            extra: Default::default(),
        }
    }
}

/// Where a shadow falls from what casts it.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ShadowDirection {
    /// All around it.
    Centre,
    Up,
    /// Below it, as from a light above.
    #[default]
    Down,
    Left,
    Right,
    UpLeft,
    UpRight,
    DownLeft,
    DownRight,
}

/// Programs' icons drawn in one colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct IconTint {
    /// Drawn so at all.
    pub enabled: bool,
    /// The colour; none: the words' colour where they are drawn.
    pub colour: Option<(u8, u8, u8)>,
    /// The taskbar's buttons and pins.
    pub taskbar: bool,
    /// The tray's icons.
    pub tray: bool,
    /// The launcher's lines.
    pub launcher: bool,
}

impl Default for IconTint {
    fn default() -> Self {
        Self {
            enabled: false,
            colour: None,
            taskbar: true,
            tray: true,
            launcher: true,
        }
    }
}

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

/// The shadow of the shell's surfaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ShellShadow {
    pub direction: ShadowDirection,
    /// How far it fades out, in pixels (0-48).
    pub size: u32,
    /// How dark it is where it begins, 0-255 (times the surface's own
    /// opacity).
    pub strength: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ShellShadow {
    fn default() -> Self {
        Self {
            direction: ShadowDirection::Down,
            size: 14,
            strength: 140,
            extra: Default::default(),
        }
    }
}

impl ShellShadow {
    /// How far it lies from what casts it, in pixels, across and down.
    pub fn offset(&self) -> (f32, f32) {
        let step = self.size.min(48) as f32 / 3.0;
        let (x, y) = match self.direction {
            ShadowDirection::Centre => (0.0, 0.0),
            ShadowDirection::Up => (0.0, -1.0),
            ShadowDirection::Down => (0.0, 1.0),
            ShadowDirection::Left => (-1.0, 0.0),
            ShadowDirection::Right => (1.0, 0.0),
            ShadowDirection::UpLeft => (-0.7, -0.7),
            ShadowDirection::UpRight => (0.7, -0.7),
            ShadowDirection::DownLeft => (-0.7, 0.7),
            ShadowDirection::DownRight => (0.7, 0.7),
        };
        (x * step, y * step)
    }

    /// How far beyond what casts it the shadow reaches, at most, in
    /// pixels.
    pub fn reach(&self) -> u32 {
        let (x, y) = self.offset();
        (self.size.min(48) as f32 + x.abs().max(y.abs())).ceil() as u32
    }
}

impl ShellConfig {
    /// The first panel, which is the only one in most configurations:
    /// `None` where there is no panel at all.
    pub fn panel(&self) -> Option<&PanelProfile> {
        self.panels.first()
    }

    /// The first panel, to be changed; where there is none, one is put
    /// there (switched on, as a new one is).
    pub fn panel_mut(&mut self) -> &mut PanelProfile {
        if self.panels.is_empty() {
            self.panels.push(PanelProfile::default());
        }
        &mut self.panels[0]
    }

    /// The panel of this id.
    pub fn panel_of(&self, id: &str) -> Option<&PanelProfile> {
        self.panels.iter().find(|panel| panel.is(id))
    }

    pub fn panel_of_mut(&mut self, id: &str) -> Option<&mut PanelProfile> {
        self.panels.iter_mut().find(|panel| panel.is(id))
    }

    /// The panels that are on a display, in their order: those that are
    /// switched on and mean it.
    pub fn panels_on<'a>(
        &'a self,
        display: &'a DisplayRef,
    ) -> impl Iterator<Item = &'a PanelProfile> + 'a {
        self.panels.iter().filter(move |panel| panel.is_on(display))
    }

    /// Some panel that is switched on shows this module.
    pub fn shows(&self, module: PanelModule) -> bool {
        self.panels
            .iter()
            .any(|panel| panel.enabled && panel.shows(module.clone()))
    }

    /// An id no panel has yet, made of `wanted` (`side`, `side-2`, ...).
    pub fn free_panel_id(&self, wanted: &str) -> String {
        let wanted = match panel_id_of(wanted) {
            id if id.is_empty() => "panel".to_string(),
            id => id,
        };
        if self.panel_of(&wanted).is_none() {
            return wanted;
        }
        (2..)
            .map(|number| format!("{wanted}-{number}"))
            .find(|id| self.panel_of(id).is_none())
            .unwrap_or(wanted)
    }

    /// Add a panel (its id made one no other has), and give its id back.
    pub fn add_panel(&mut self, mut panel: PanelProfile) -> String {
        panel.id = self.free_panel_id(&panel.id);
        let id = panel.id.clone();
        self.panels.push(panel);
        id
    }

    /// Take the panel of this id away; whether there was one.
    pub fn remove_panel(&mut self, id: &str) -> bool {
        let before = self.panels.len();
        self.panels.retain(|panel| !panel.is(id));
        self.panels.len() != before
    }

    /// What is wrong with the panels, each with where it is.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        if self.screen_corners > 64 {
            problems.push((
                "desktop.shell.screen_corners".to_string(),
                "A display's corners are rounded 64 pixels at most".to_string(),
            ));
        }
        for (index, panel) in self.panels.iter().enumerate() {
            let path = format!("desktop.shell.panels[{index}]");
            if panel.id.trim().is_empty() {
                problems.push((format!("{path}.id"), "A panel needs an id".to_string()));
            } else if panel_id_of(&panel.id) != panel.id {
                problems.push((
                    format!("{path}.id"),
                    format!(
                        "The id {:?} has other than small letters, digits and '-': {:?} would do",
                        panel.id,
                        panel_id_of(&panel.id)
                    ),
                ));
            } else if self.panels[..index].iter().any(|other| other.is(&panel.id)) {
                problems.push((
                    format!("{path}.id"),
                    format!("Two panels have the id {:?}", panel.id),
                ));
            }
            if panel.on == PanelOn::Only && panel.only_on.iter().all(|name| name.trim().is_empty())
            {
                problems.push((
                    format!("{path}.only_on"),
                    "A panel that is on named displays only names none".to_string(),
                ));
            }
            if panel.flare > 64 {
                problems.push((
                    format!("{path}.flare"),
                    "A panel's corners curve outward 64 pixels at most".to_string(),
                ));
            }
            // A copy's settings are of a copy (`clock#2`), and of what it
            // is a copy of.
            for (name, copy) in &panel.copies {
                let place = format!("{path}.copies.{name}");
                let Some((kind, _)) = PanelModule::Other(name.clone()).copy_of() else {
                    problems.push((
                        place,
                        format!(
                            "{name:?} is not the name of a copy: a module's name, '#', and small letters, digits or '-' (clock#2)"
                        ),
                    ));
                    continue;
                };
                if copy.clock_format.is_some() && kind != PanelModule::Clock {
                    problems.push((
                        format!("{place}.clock_format"),
                        format!("{name} is no clock: a format is for a copy of the clock"),
                    ));
                }
                if copy.custom.is_some() && kind != PanelModule::Custom {
                    problems.push((
                        format!("{place}.custom"),
                        format!("{name} is no copy of `custom`"),
                    ));
                }
            }
            if !(50..=200).contains(&panel.text_size) {
                problems.push((
                    format!("{path}.text_size"),
                    "A panel's words are drawn at 50 to 200 percent".to_string(),
                ));
            }
            for (name, look) in &panel.looks {
                if !(50..=200).contains(&look.size) {
                    problems.push((
                        format!("{path}.looks.{name}.size"),
                        "A module is drawn at 50 to 200 percent".to_string(),
                    ));
                }
            }
            let too_big = |capsule: &PanelCapsule| {
                capsule.padding > 40 || capsule.inset > 20 || capsule.outline > 8
            };
            const PILL: &str =
                "A pill has 40 pixels of room at its ends at most, 20 across, and a line 8 wide";
            if panel.capsule.as_ref().is_some_and(too_big) {
                problems.push((format!("{path}.capsule"), PILL.to_string()));
            }
            for (number, group) in panel.groups.iter().enumerate() {
                let place = format!("{path}.groups[{number}]");
                if group.modules.len() < 2 {
                    problems.push((
                        format!("{place}.modules"),
                        "A group has two modules at least".to_string(),
                    ));
                }
                if group.capsule.as_ref().is_some_and(too_big) {
                    problems.push((format!("{place}.capsule"), PILL.to_string()));
                }
                for (at, name) in group.modules.iter().enumerate() {
                    let module = PanelModule::Other(name.clone());
                    let module = serde_json::from_value::<PanelModule>(serde_json::json!(name))
                        .unwrap_or(module);
                    if module.may_repeat() {
                        problems.push((
                            format!("{place}.modules[{at}]"),
                            format!(
                                "A {name} is in no group: it may stand on a panel more than once"
                            ),
                        ));
                    } else if group.modules[..at].contains(name)
                        || panel.groups[..number]
                            .iter()
                            .any(|other| other.modules.contains(name))
                    {
                        problems.push((
                            format!("{place}.modules[{at}]"),
                            format!("{name} is in one group at most"),
                        ));
                    }
                }
            }
            if panel.outline > 16 {
                problems.push((
                    format!("{path}.outline"),
                    "A panel's line is 16 pixels wide at most".to_string(),
                ));
            }
            if panel.magnify > 100 {
                problems.push((
                    format!("{path}.magnify"),
                    "Buttons grow by 100 percent at most".to_string(),
                ));
            }
            if panel.pins.contains(crate::command::OF_DISPLAY) {
                problems.push((
                    format!("{path}.pins"),
                    format!(
                        "A list's name has no {:?}: that stands before a display's name in a display's own list",
                        crate::command::OF_DISPLAY
                    ),
                ));
            }
        }
        problems
    }
}

/// What may be a panel's id of a text: its small letters, digits and
/// `-`, anything else between them a `-`.
pub fn panel_id_of(text: &str) -> String {
    let mut id = String::new();
    for letter in text.trim().chars() {
        if letter.is_ascii_alphanumeric() {
            id.push(letter.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.trim_end_matches('-').to_string()
}

/// The on-screen display: what is said in the middle of the screen for a
/// moment when something changes (how loud the sound is, do not disturb).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct OsdProfile {
    /// A change of the volume is shown. Off: it is left to the system's
    /// own display (Windows shows one for its volume keys); on Linux
    /// nothing else shows it, and the volume changes without a word.
    pub volume: bool,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for OsdProfile {
    fn default() -> Self {
        Self {
            volume: true,
            extra: Default::default(),
        }
    }
}

/// Frosted glass for the shell's larger surfaces (the control centre,
/// the notifications' panel): what is on the display shows through
/// them blurred, under a tint, as it was when the surface was opened
/// (the wallpaper alone where no picture of the display can be had).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GlassProfile {
    /// Off: the surfaces are plain, of one colour.
    pub enabled: bool,
    /// How dark the glass is, from 0 (the blurred wallpaper as it is) to
    /// 255 (nothing of it is seen).
    pub tint: u8,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for GlassProfile {
    fn default() -> Self {
        Self {
            enabled: true,
            tint: 165,
            extra: Default::default(),
        }
    }
}

/// Where the pictures the screenshot keys take go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ScreenshotsProfile {
    /// The folder they are written into (`~` is the home folder). Empty:
    /// `Screenshots` in the pictures folder.
    pub folder: String,
    /// Put each on the clipboard as well, to be pasted at once.
    pub clipboard: bool,
    /// Write each into the folder. (With this off and the clipboard on, a
    /// picture is only there to be pasted.)
    pub save: bool,
    /// A recording of the screen has what the machine plays in it, too
    /// (not the microphone). Off: a film without sound.
    pub record_sound: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ScreenshotsProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            folder: String::new(),
            clipboard: true,
            save: true,
            record_sound: false,
        }
    }
}

/// Whether gevrek's programs write their debug lines (`desktop.debug_log`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DebugLog {
    /// As the build says: on before 1.0, off from 1.0 on.
    #[default]
    Auto,
    /// Always.
    On,
    /// Never (warnings and errors are still written).
    Off,
}

impl DebugLog {
    pub fn is_auto(&self) -> bool {
        *self == DebugLog::Auto
    }
}

/// The corner of the display notifications are shown in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NotificationCorner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

/// How notifications are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NotificationsProfile {
    pub corner: NotificationCorner,
    /// How many are shown at once; the others wait their turn. 1 to 10.
    pub shown: u32,
    /// How long one stays that does not say itself, in seconds. 1 to 60.
    pub stay_seconds: u32,
    /// A sound when one arrives (the desktop's sound for a message, or
    /// the one the sender names). Not while do not disturb is on, unless
    /// the sender says it cannot wait; not when the sender asks for none.
    pub sound: bool,
    /// What is done with the notifications of some programs. The first rule
    /// that is for the sender counts.
    pub rules: Vec<NotificationRule>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// When a program's notifications are heard.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RuleSound {
    /// As the others: where sounds are on.
    #[default]
    Usual,
    /// Though the others are not. (Not while do not disturb holds them
    /// back, nor where the sender asks for silence.)
    Always,
    Never,
}

/// What is done with a program's notifications.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NotificationRule {
    /// Who sends them, as the notification centre calls it (`Firefox`), or
    /// on Linux the name of its desktop entry; a `*` stands for any
    /// letters. Upper and lower case are the same. gevrek's own are
    /// `gevrek`.
    pub app: String,
    /// They are shown on a card when they arrive.
    pub popup: bool,
    /// They are kept in the notification centre.
    pub history: bool,
    pub sound: RuleSound,
    /// They are shown and heard while do not disturb is on, too.
    pub through: bool,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for NotificationRule {
    fn default() -> Self {
        Self {
            app: String::new(),
            popup: true,
            history: true,
            sound: RuleSound::Usual,
            through: false,
            extra: Default::default(),
        }
    }
}

impl Default for NotificationsProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            corner: NotificationCorner::TopRight,
            shown: 5,
            stay_seconds: 6,
            sound: false,
            rules: Vec::new(),
        }
    }
}

impl NotificationsProfile {
    /// What is done with what one of these names sends.
    pub fn rule_for(&self, names: &[&str]) -> NotificationRule {
        let rule = self.rules.iter().find(|rule| {
            let is = |name: &&str| !name.is_empty() && crate::layer_rules::matches(&rule.app, name);
            !rule.app.trim().is_empty() && names.iter().any(is)
        });
        rule.cloned().unwrap_or_default()
    }

    fn doubts(&self) -> Vec<ConfigIssue> {
        let all = self.rules.iter().enumerate();
        all.filter(|(_, rule)| rule.app.trim().is_empty())
            .map(|(index, _)| {
                ConfigIssue::warning(
                    format!("desktop.shell.notifications.rules[{index}].app"),
                    "a rule for no program does nothing",
                )
            })
            .collect()
    }

    /// How many are shown at once, within what makes sense.
    pub fn shown_at_once(&self) -> usize {
        self.shown.clamp(1, 10) as usize
    }

    /// How long one stays, within what makes sense.
    pub fn stay(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.stay_seconds.clamp(1, 60)))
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
    fn shift_module(&mut self, from: (usize, usize), to: (usize, usize)) -> bool {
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

    fn side_mut(&mut self, side: usize) -> &mut Vec<PanelModule> {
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

impl MonitorSelector {
    /// How closely it names a display: a display's own name before its
    /// place among the displays, that before "the primary one", that
    /// before "every display". Of two entries for one workspace that both
    /// mean a display, the closer one counts there.
    pub fn closeness(&self) -> u8 {
        match self {
            Self::Name(_) => 3,
            Self::Index(_) => 2,
            Self::Primary => 1,
            Self::Any => 0,
        }
    }
}

/// A display, as far as a configuration can name one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayRef {
    /// Every name it answers to (its name, its connector, its device).
    pub names: Vec<String>,
    /// Its place among the displays, from 0, where that is known.
    pub index: Option<usize>,
    pub primary: bool,
}

impl DisplayRef {
    /// A display known by its name alone.
    pub fn named(name: &str) -> Self {
        Self {
            names: vec![name.trim().to_string()],
            index: None,
            primary: false,
        }
    }

    /// A display of the window manager's state (one of its `monitors`),
    /// with its place among them where that is known. Its names, the one
    /// a configuration writes for it first: its connector (on Windows the
    /// device's path, which no two displays share), then its name.
    pub fn of_state(monitor: &serde_json::Value, index: Option<usize>) -> Self {
        let mut names: Vec<String> = Vec::new();
        for name in [monitor["connector"].as_str(), monitor["name"].as_str()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                names.push(name.to_string());
            }
        }
        Self {
            names,
            index,
            primary: monitor["is_primary"].as_bool().unwrap_or(false),
        }
    }

    /// The name a configuration writes for it: the first it has.
    pub fn name(&self) -> &str {
        self.names.first().map_or("", String::as_str)
    }

    pub fn is_called(&self, wanted: &str) -> bool {
        let wanted = wanted.trim();
        !wanted.is_empty()
            && self
                .names
                .iter()
                .any(|name| name.trim().eq_ignore_ascii_case(wanted))
    }

    /// Whether a selector means this display.
    pub fn is_meant_by(&self, selector: &MonitorSelector) -> bool {
        match selector {
            MonitorSelector::Any => true,
            MonitorSelector::Primary => self.primary,
            MonitorSelector::Index(index) => self.index == Some(*index),
            MonitorSelector::Name(name) => self.is_called(name),
        }
    }
}

/// What came of giving a workspace a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Titled {
    /// It has the title now.
    Changed,
    /// It had it already.
    Same,
    /// No workspace of that name is written down for the display.
    Unknown,
    /// Another workspace of the display is shown by that title, or named
    /// so.
    Taken,
}

impl Titled {
    pub fn changed(self) -> bool {
        self == Self::Changed
    }
}

fn same_name(one: &str, other: &str) -> bool {
    one.trim().eq_ignore_ascii_case(other.trim())
}

/// Of a list of workspace entries, the ones a display has
/// (`DesktopConfig::workspaces_where`).
pub fn workspaces_where(
    profiles: &[WorkspaceProfile],
    means: impl Fn(&MonitorSelector) -> bool,
) -> Vec<&WorkspaceProfile> {
    let mut chosen: Vec<&WorkspaceProfile> = Vec::new();
    for profile in profiles.iter().filter(|profile| means(&profile.monitor)) {
        match chosen
            .iter_mut()
            .find(|there| same_name(&there.name, &profile.name))
        {
            Some(there) => {
                if profile.monitor.closeness() > there.monitor.closeness() {
                    *there = profile;
                }
            }
            None => chosen.push(profile),
        }
    }
    chosen.retain(|profile| profile.enabled && !profile.name.trim().is_empty());
    chosen
}

impl WorkspaceProfile {
    /// What is shown of it: its title, or its name where it has none.
    pub fn label(&self) -> &str {
        match self.title.as_deref().map(str::trim) {
            Some(title) if !title.is_empty() => title,
            _ => self.name.trim(),
        }
    }

    /// The title to write down for what a person typed: none for nothing
    /// and for the workspace's own name.
    pub fn title_for(&self, typed: &str) -> Option<String> {
        let typed = typed.trim();
        (!typed.is_empty() && typed != self.name.trim()).then(|| typed.to_string())
    }
}

impl DesktopConfig {
    /// The workspaces a display has, in the order they are written in:
    /// for each name the entry that names the display most closely (its
    /// own before the one for every display), and of those only the ones
    /// that are switched on. `means` says whether a selector means the
    /// display (`DisplayRef::is_meant_by`, or the window manager's own
    /// knowledge of its displays).
    pub fn workspaces_where(
        &self,
        means: impl Fn(&MonitorSelector) -> bool,
    ) -> Vec<&WorkspaceProfile> {
        workspaces_where(&self.workspaces, means)
    }

    /// The workspaces of a display (`workspaces_where`).
    pub fn workspaces_on(&self, display: &DisplayRef) -> Vec<&WorkspaceProfile> {
        self.workspaces_where(|selector| display.is_meant_by(selector))
    }

    /// The entry a display has for the workspace `name`.
    pub fn workspace_on(&self, display: &DisplayRef, name: &str) -> Option<&WorkspaceProfile> {
        self.workspaces_on(display)
            .into_iter()
            .find(|profile| same_name(&profile.name, name))
    }

    /// Give the workspace `name` of one display the title `title` (what
    /// is shown of it), and leave the workspaces of that name on the other
    /// displays as they are. Nothing that names the workspace changes: a
    /// title is only what is shown.
    ///
    /// A workspace that is written down for this display by its name is
    /// given the title. One that it has from an entry for several
    /// displays keeps that entry, and the display gets one of its own, a
    /// copy with the title, right after it. An entry of the display's own
    /// that says nothing else than the one it stands for is taken away
    /// again (the title given back).
    ///
    /// An empty title, or the workspace's name, is no title: the
    /// workspace is shown by its name.
    pub fn title_workspace_on(&mut self, display: &DisplayRef, name: &str, title: &str) -> Titled {
        if display.name().is_empty() {
            return Titled::Unknown;
        }
        let Some(current) = self.workspace_on(display, name) else {
            return Titled::Unknown;
        };
        let wanted = current.title_for(title);
        if current.title_for(current.label()) == wanted {
            return Titled::Same;
        }
        let shown = wanted
            .clone()
            .unwrap_or_else(|| current.name.trim().to_string());
        let taken = self.workspaces_on(display).into_iter().any(|other| {
            !same_name(&other.name, name)
                && (same_name(other.label(), &shown) || same_name(&other.name, &shown))
        });
        if taken {
            return Titled::Taken;
        }
        let own = |profile: &WorkspaceProfile| {
            matches!(&profile.monitor, MonitorSelector::Name(named) if display.is_called(named))
                && same_name(&profile.name, name)
        };
        let at = match self.workspaces.iter().position(own) {
            Some(at) => at,
            None => {
                // (Right after the one it stands for: a display's
                // workspaces are in the order they are written in.)
                let Some(shared) = self.workspaces.iter().position(|profile| {
                    same_name(&profile.name, name) && display.is_meant_by(&profile.monitor)
                }) else {
                    return Titled::Unknown;
                };
                let mut entry = self.workspaces[shared].clone();
                entry.monitor = MonitorSelector::Name(display.name().to_string());
                self.workspaces.insert(shared + 1, entry);
                shared + 1
            }
        };
        self.workspaces[at].title = wanted;
        self.drop_needless_entry(display, at);
        Titled::Changed
    }

    /// An entry of a display's own that says exactly what the display
    /// would have without it is taken out.
    fn drop_needless_entry(&mut self, display: &DisplayRef, at: usize) {
        let own = self.workspaces[at].clone();
        let without = self
            .workspaces
            .iter()
            .enumerate()
            .filter(|(index, profile)| {
                *index != at
                    && same_name(&profile.name, &own.name)
                    && display.is_meant_by(&profile.monitor)
            })
            .max_by_key(|(_, profile)| profile.monitor.closeness())
            .map(|(_, profile)| profile.clone());
        let Some(mut without) = without else {
            return;
        };
        without.monitor = own.monitor.clone();
        if serde_json::to_value(&without).ok() == serde_json::to_value(&own).ok() {
            self.workspaces.remove(at);
        }
    }

    /// Give the workspace `name` the title `title` on every display: in
    /// every entry that is written down for it.
    pub fn title_workspace(&mut self, name: &str, title: &str) -> Titled {
        if !self
            .workspaces
            .iter()
            .any(|profile| same_name(&profile.name, name))
        {
            return Titled::Unknown;
        }
        let typed = title.trim();
        let taken = !typed.is_empty()
            && self.workspaces.iter().any(|other| {
                !same_name(&other.name, name)
                    && other.enabled
                    && (same_name(other.label(), typed) || same_name(&other.name, typed))
            });
        if taken {
            return Titled::Taken;
        }
        let mut changed = false;
        for profile in &mut self.workspaces {
            if same_name(&profile.name, name) {
                let wanted = profile.title_for(typed);
                changed |= profile.title != wanted;
                profile.title = wanted;
            }
        }
        // (Entries of single displays that only had another title say
        // nothing of their own now.)
        let mut at = 0;
        while at < self.workspaces.len() {
            let before = self.workspaces.len();
            if let MonitorSelector::Name(display) = self.workspaces[at].monitor.clone() {
                if same_name(&self.workspaces[at].name, name) {
                    self.drop_needless_entry(&DisplayRef::named(&display), at);
                }
            }
            if self.workspaces.len() == before {
                at += 1;
            }
        }
        if changed {
            Titled::Changed
        } else {
            Titled::Same
        }
    }

    /// Write down a workspace that a display has only for now (one that
    /// was opened while gevrek ran), so that it is there the next time
    /// too: an entry of that display's own, after its others, with the
    /// settings of the workspace the display starts with. Nothing happens
    /// when the display has one of that name already. Returns whether it
    /// was written down.
    pub fn keep_workspace_on(&mut self, display: &DisplayRef, name: &str, title: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || display.name().is_empty() {
            return false;
        }
        if self
            .workspaces
            .iter()
            .any(|profile| same_name(&profile.name, name) && display.is_meant_by(&profile.monitor))
        {
            return false;
        }
        let like = {
            let there = self.workspaces_on(display);
            there
                .iter()
                .find(|profile| profile.default)
                .or(there.first())
                .map(|profile| (*profile).clone())
        };
        let mut entry = like.unwrap_or_else(|| WorkspaceProfile {
            // (No borders of its own: the look's.)
            appearance_override: false,
            ..WorkspaceProfile::default()
        });
        entry.name = name.to_string();
        entry.title = None;
        entry.title = entry.title_for(title);
        entry.monitor = MonitorSelector::Name(display.name().to_string());
        entry.default = false;
        entry.persistent = true;
        entry.enabled = true;
        entry.on_created_empty = None;
        self.workspaces.push(entry);
        true
    }

    /// Change the workspace `name` for one display alone: in an entry of
    /// that display's own, made from what the display has now where it
    /// has none yet. What the workspace is named and which display the
    /// entry is for stay as they are, whatever `change` does. An entry of
    /// the display's own that says nothing else than the one it stands
    /// for is taken out again. Returns whether there is such a workspace.
    pub fn edit_workspace_on(
        &mut self,
        display: &DisplayRef,
        name: &str,
        change: impl FnOnce(&mut WorkspaceProfile),
    ) -> bool {
        if display.name().is_empty() {
            return false;
        }
        let own = |profile: &WorkspaceProfile| {
            matches!(&profile.monitor, MonitorSelector::Name(named) if display.is_called(named))
                && same_name(&profile.name, name)
        };
        let at = match self.workspaces.iter().position(own) {
            Some(at) => at,
            None => {
                // (One that is switched off for every display can be had
                // by one display: the entry it is made from need not be
                // on.)
                let Some(shared) = self
                    .workspaces
                    .iter()
                    .enumerate()
                    .filter(|(_, profile)| {
                        same_name(&profile.name, name) && display.is_meant_by(&profile.monitor)
                    })
                    .max_by_key(|(_, profile)| profile.monitor.closeness())
                    .map(|(index, _)| index)
                else {
                    return false;
                };
                let mut entry = self.workspaces[shared].clone();
                entry.monitor = MonitorSelector::Name(display.name().to_string());
                self.workspaces.insert(shared + 1, entry);
                shared + 1
            }
        };
        let (key, monitor) = (
            self.workspaces[at].name.clone(),
            self.workspaces[at].monitor.clone(),
        );
        change(&mut self.workspaces[at]);
        self.workspaces[at].name = key;
        self.workspaces[at].monitor = monitor;
        self.drop_needless_entry(display, at);
        true
    }

    /// Change the workspace `name` on every display: in every entry that
    /// is written down for it. Returns whether there is one.
    pub fn edit_workspace(&mut self, name: &str, change: impl Fn(&mut WorkspaceProfile)) -> bool {
        let mut found = false;
        for profile in &mut self.workspaces {
            if same_name(&profile.name, name) {
                let (key, monitor) = (profile.name.clone(), profile.monitor.clone());
                change(profile);
                profile.name = key;
                profile.monitor = monitor;
                found = true;
            }
        }
        found
    }

    /// The entry of a display's own for the workspace `name`, where it
    /// has one.
    pub fn own_workspace_entry(&self, display: &DisplayRef, name: &str) -> Option<usize> {
        self.workspaces.iter().position(|profile| {
            matches!(&profile.monitor, MonitorSelector::Name(named) if display.is_called(named))
                && same_name(&profile.name, name)
        })
    }

    /// A display has the workspace `name` as every display has it again:
    /// its own entry for it is taken out. Returns whether it had one.
    /// (A workspace that only this display has is left: taking its only
    /// entry out would be taking the workspace away.)
    pub fn share_workspace_on(&mut self, display: &DisplayRef, name: &str) -> bool {
        let Some(at) = self.own_workspace_entry(display, name) else {
            return false;
        };
        let has_another = self.workspaces.iter().enumerate().any(|(index, profile)| {
            index != at && same_name(&profile.name, name) && display.is_meant_by(&profile.monitor)
        });
        if !has_another {
            return false;
        }
        self.workspaces.remove(at);
        true
    }

    /// The workspace `name` is the one a display starts with (`None`: every
    /// display, in every entry). No other workspace is that there.
    pub fn start_with_workspace(&mut self, display: Option<&DisplayRef>, name: &str) {
        match display {
            None => {
                for profile in &mut self.workspaces {
                    profile.default = same_name(&profile.name, name);
                }
            }
            Some(display) => {
                let there: Vec<String> = self
                    .workspaces_on(display)
                    .iter()
                    .map(|profile| profile.name.clone())
                    .collect();
                for key in there {
                    let wanted = same_name(&key, name);
                    let is = self
                        .workspace_on(display, &key)
                        .is_some_and(|profile| profile.default);
                    if is != wanted {
                        self.edit_workspace_on(display, &key, |profile| profile.default = wanted);
                    }
                }
            }
        }
    }

    /// A name for a new workspace: the lowest number none is named or
    /// shown by.
    pub fn free_workspace_name(&self) -> String {
        (1usize..)
            .map(|number| number.to_string())
            .find(|text| {
                !self.workspaces.iter().any(|profile| {
                    same_name(&profile.name, text) || same_name(profile.label(), text)
                })
            })
            .unwrap_or_default()
    }

    /// Write down a new workspace, after the others: for one display, or
    /// (`None`) for every display. It is laid out as the workspace that is
    /// started with, takes its look from the appearance, and stays when it
    /// is empty. Returns its name.
    pub fn add_workspace(&mut self, display: Option<&DisplayRef>) -> String {
        let like = self
            .workspaces
            .iter()
            .find(|profile| profile.enabled && profile.default)
            .or(self.workspaces.iter().find(|profile| profile.enabled))
            .cloned();
        let mut entry = like.unwrap_or_else(|| WorkspaceProfile {
            appearance_override: false,
            ..WorkspaceProfile::default()
        });
        entry.name = self.free_workspace_name();
        entry.title = None;
        entry.monitor = match display {
            Some(display) if !display.name().is_empty() => {
                MonitorSelector::Name(display.name().to_string())
            }
            _ => MonitorSelector::Any,
        };
        entry.default = self.workspaces.iter().all(|profile| !profile.enabled);
        entry.persistent = true;
        entry.enabled = true;
        entry.on_created_empty = None;
        let name = entry.name.clone();
        self.workspaces.push(entry);
        name
    }

    /// Take the workspace `name` out of the configuration: every entry
    /// that is written down for it. (The keys that name it are left: they
    /// open a workspace of the moment by that name.) Returns whether
    /// there was one.
    pub fn remove_workspace(&mut self, name: &str) -> bool {
        let before = self.workspaces.len();
        self.workspaces
            .retain(|profile| !same_name(&profile.name, name));
        self.workspaces.len() != before
    }

    /// A display does not have the workspace `name` (`false`), or has it
    /// again. One that only this display has is taken out for good.
    pub fn have_workspace_on(&mut self, display: &DisplayRef, name: &str, have: bool) -> bool {
        let Some(own) = self.own_workspace_entry(display, name) else {
            return self.edit_workspace_on(display, name, |profile| profile.enabled = have);
        };
        let only_here = !self.workspaces.iter().enumerate().any(|(index, profile)| {
            index != own && same_name(&profile.name, name) && display.is_meant_by(&profile.monitor)
        });
        if only_here && !have {
            self.workspaces.remove(own);
            return true;
        }
        self.edit_workspace_on(display, name, |profile| profile.enabled = have)
    }

    /// Put the workspace `name` before the workspace `before` (`None`: at
    /// the end), with every entry it has. The order they are written in
    /// is the order a display's workspaces are in. Returns whether
    /// anything moved.
    pub fn move_workspace(&mut self, name: &str, before: Option<&str>) -> bool {
        if before.is_some_and(|before| same_name(before, name)) {
            return false;
        }
        let was: Vec<String> = self.workspaces.iter().map(|p| p.name.clone()).collect();
        let (moved, mut rest): (Vec<WorkspaceProfile>, Vec<WorkspaceProfile>) =
            std::mem::take(&mut self.workspaces)
                .into_iter()
                .partition(|profile| same_name(&profile.name, name));
        let at = before
            .and_then(|before| {
                rest.iter()
                    .position(|profile| same_name(&profile.name, before))
            })
            .unwrap_or(rest.len());
        rest.splice(at..at, moved);
        self.workspaces = rest;
        was != self
            .workspaces
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
    }

    /// Give the workspace `old` the name `new` (the name it is known by
    /// to what names it, not what is shown of it: `title_workspace`), in
    /// everything that is written down of it: its entries, and the keys
    /// and gestures that name it (they go on meaning the same workspace).
    /// Nothing happens
    /// when no workspace is written down by the old name, when the new
    /// one is empty, or when another workspace already has it. Returns
    /// whether anything changed.
    pub fn rename_workspace(&mut self, old: &str, new: &str) -> bool {
        let (old, new) = (old.trim(), new.trim());
        if new.is_empty() || old == new {
            return false;
        }
        let is = |name: &str, wanted: &str| name.trim().eq_ignore_ascii_case(wanted);
        let taken = !old.eq_ignore_ascii_case(new)
            && self.workspaces.iter().any(|profile| is(&profile.name, new));
        if taken || !self.workspaces.iter().any(|profile| is(&profile.name, old)) {
            return false;
        }
        for profile in &mut self.workspaces {
            if is(&profile.name, old) {
                profile.name = new.to_string();
            }
        }
        for binding in &mut self.bindings {
            binding.command.follow_workspace_rename(old, new);
        }
        for gesture in &mut self.gestures.profiles {
            gesture.command.follow_workspace_rename(old, new);
        }
        true
    }

    /// The key most of the bindings are held with: Super (the Windows
    /// key), unless more of them are held with Alt and not with Super.
    pub fn main_key(&self) -> MainKey {
        let with = |super_held: bool, alt_held: bool| {
            self.bindings
                .iter()
                .filter(|binding| {
                    binding.enabled && binding.win == super_held && binding.alt == alt_held
                })
                .count()
        };
        if with(false, true) > with(true, false) {
            MainKey::Alt
        } else {
            MainKey::Super
        }
    }

    /// Hold the bindings with another main key: every binding and every
    /// gesture's key that was held with Super is held with Alt, and one
    /// that was held with Alt with Super. Each keeps the other keys it
    /// had, so two bindings that were on different keys still are (the
    /// two keys change places; nothing is lost and nothing collides that
    /// did not before). Nothing happens where `to` is the key they are
    /// held with already. Returns what then lies on keys the system or
    /// most programs use themselves ([`MainKey::taken_by_others`]): the
    /// names of those bindings with their keys, for the person to be
    /// told.
    pub fn set_main_key(&mut self, to: MainKey) -> Vec<(String, String)> {
        if self.main_key() != to {
            for binding in &mut self.bindings {
                std::mem::swap(&mut binding.win, &mut binding.alt);
            }
        }
        self.bindings
            .iter()
            .filter(|binding| binding.enabled)
            .filter_map(|binding| {
                let held = (binding.win, binding.alt, binding.ctrl, binding.shift);
                MainKey::taken_by_others(held, &binding.key)
                    .map(|keys| (binding.name.clone(), keys.to_string()))
            })
            .collect()
    }

    pub fn validate(&self) -> Vec<ConfigIssue> {
        let mut issues = Vec::new();
        for (path, message) in self
            .input
            .problems()
            .into_iter()
            .chain(self.session.problems())
            .chain(self.night_light.problems())
            .chain(self.remote.problems())
            .chain(self.cursor.problems())
            .chain(crate::outputs::problems(&self.outputs))
            .chain(self.zones.problems())
            .chain(self.shell.problems())
        {
            issues.push(ConfigIssue::error(path, message));
        }
        for (path, message) in self.zones.remarks() {
            issues.push(ConfigIssue::warning(path, message));
        }
        issues.extend(self.shell.launcher.doubts());
        issues.extend(self.shell.notifications.doubts());
        if self.schema_version > DESKTOP_CONFIG_SCHEMA_VERSION {
            issues.push(ConfigIssue::error(
                "desktop.schema_version",
                format!(
                    "Configuration schema {} is newer than supported schema {}",
                    self.schema_version, DESKTOP_CONFIG_SCHEMA_VERSION
                ),
            ));
        }
        if self.focus.history_size == 0 {
            issues.push(ConfigIssue::error(
                "desktop.focus.history_size",
                "Focus history must contain at least one entry",
            ));
        }
        if !(1..=32).contains(&self.appearance.border_width) {
            issues.push(ConfigIssue::error(
                "desktop.appearance.border_width",
                "Border width must be between 1 and 32 pixels",
            ));
        }
        if !is_supported_border_style(&self.appearance.border_style) {
            issues.push(ConfigIssue::error(
                "desktop.appearance.border_style",
                unsupported_border_style_message(&self.appearance.border_style),
            ));
        }
        // How far a shadow and a glow reach, and how far a shadow lies
        // from its window: what a display can show.
        let effects = &self.appearance.effects;
        if effects.shadow.radius > 200 {
            issues.push(ConfigIssue::error(
                "desktop.appearance.effects.shadow.radius",
                "A shadow's radius must be at most 200 pixels",
            ));
        }
        for (name, offset) in [
            ("offset_x", effects.shadow.offset_x),
            ("offset_y", effects.shadow.offset_y),
        ] {
            if !(-200..=200).contains(&offset) {
                issues.push(ConfigIssue::error(
                    format!("desktop.appearance.effects.shadow.{name}"),
                    "A shadow's offset must be between -200 and 200 pixels",
                ));
            }
        }
        if effects.glow.radius > 200 {
            issues.push(ConfigIssue::error(
                "desktop.appearance.effects.glow.radius",
                "A glow's radius must be at most 200 pixels",
            ));
        }
        let floating = &self.appearance.floating;
        if floating.separate
            && floating.border_enabled
            && !(1..=32).contains(&floating.border_width)
        {
            issues.push(ConfigIssue::error(
                "desktop.appearance.floating.border_width",
                "Border width must be between 1 and 32 pixels",
            ));
        }
        if !(0..=5000).contains(&self.animations.session.duration_ms) {
            issues.push(ConfigIssue::error(
                "desktop.animations.session.duration_ms",
                "The change between lock screen and desktop takes at most 5000 milliseconds",
            ));
        }
        if self.appearance.window_opacity < 20 {
            issues.push(ConfigIssue::error(
                "desktop.appearance.window_opacity",
                "Window opacity must be at least 20",
            ));
        }
        if self.appearance.inactive_window_opacity < 20 {
            issues.push(ConfigIssue::error(
                "desktop.appearance.inactive_window_opacity",
                "Inactive window opacity must be at least 20",
            ));
        }
        if !(10..=200).contains(&self.appearance.stackbar.height) {
            issues.push(ConfigIssue::error(
                "desktop.appearance.stackbar.height",
                "Stackbar height must be between 10 and 200 pixels",
            ));
        }
        if let Some(palette) = &self.appearance.theme.palette {
            if crate::theme::find_palette(palette).is_none()
                && !crate::theme::palette_follows_wallpaper(&self.appearance.theme)
            {
                issues.push(ConfigIssue::error(
                    "desktop.appearance.theme.palette",
                    format!(
                        "Unknown Base16 palette '{palette}'. Built-in palettes: {}",
                        crate::theme::palette_names()
                    ),
                ));
            }
        }
        if let Some(accent) = &self.appearance.theme.accent {
            if crate::theme::accent_index(accent).is_none()
                && crate::theme::accent_colour(accent).is_none()
                && !crate::theme::follows_wallpaper(&self.appearance.theme)
            {
                issues.push(ConfigIssue::error(
                    "desktop.appearance.theme.accent",
                    format!(
                        "Unknown Base16 accent '{accent}'. Use a slot name like base0d (base00..base0f), 'wallpaper' for the colour of the wallpaper, or a colour of your own as #rrggbb"
                    ),
                ));
            }
        }
        if self.appearance.invisible_borders.enabled
            && !(1..=200).contains(&self.appearance.invisible_borders.size)
        {
            issues.push(ConfigIssue::error(
                "desktop.appearance.invisible_borders.size",
                "Invisible border size must be between 1 and 200 pixels",
            ));
        }
        for (edge, value) in [
            ("left", self.work_area_offset.left),
            ("top", self.work_area_offset.top),
            ("right", self.work_area_offset.right),
            ("bottom", self.work_area_offset.bottom),
        ] {
            if !(0..=10_000).contains(&value) {
                issues.push(ConfigIssue::error(
                    format!("desktop.work_area_offset.{edge}"),
                    "Work-area offset must be between 0 and 10000 pixels",
                ));
            }
        }
        if self
            .animations
            .fps
            .is_some_and(|fps| !(30..=240).contains(&fps))
        {
            issues.push(ConfigIssue::error(
                "desktop.animations.fps",
                "Animation fps must be between 30 and 240",
            ));
        }
        for (name, channel) in self.animations.channels() {
            if !(16..=5000).contains(&channel.duration_ms) {
                issues.push(ConfigIssue::error(
                    format!("desktop.animations.{name}.duration_ms"),
                    "Animation duration must be between 16 and 5000 milliseconds",
                ));
            }
        }

        for (index, monitor) in self.monitors.iter().enumerate() {
            let path = format!("desktop.monitors[{index}]");
            if matches!(&monitor.monitor, MonitorSelector::Name(name) if name.trim().is_empty()) {
                issues.push(ConfigIssue::error(
                    format!("{path}.monitor"),
                    "Named monitor profiles require a monitor name",
                ));
            }
            if monitor.index_preference.is_some()
                && !matches!(&monitor.monitor, MonitorSelector::Name(_))
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.index_preference"),
                    "Monitor index preferences require a name: monitor selector (the stable display name keys the preference)",
                ));
            }
            for (edge, value) in [
                ("left", monitor.reserved.left),
                ("top", monitor.reserved.top),
                ("right", monitor.reserved.right),
                ("bottom", monitor.reserved.bottom),
            ] {
                if !(0..=10_000).contains(&value) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.reserved.{edge}"),
                        "Reserved monitor space must be between 0 and 10000 pixels",
                    ));
                }
            }
        }

        let mut startup_ids = HashSet::new();
        let mut enabled_startup_ids = HashSet::new();
        for (index, profile) in self.startup.iter().enumerate() {
            let path = format!("desktop.startup[{index}]");
            let id = profile.id.trim().to_ascii_lowercase();
            if id.is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.id"),
                    "Startup application ID cannot be empty",
                ));
            } else if !startup_ids.insert(id) {
                issues.push(ConfigIssue::error(
                    format!("{path}.id"),
                    format!("Duplicate startup application ID '{}'", profile.id),
                ));
            }
            if profile.enabled {
                enabled_startup_ids.insert(profile.id.trim().to_ascii_lowercase());
            }
            validate_launch_profile(&profile.launch, &format!("{path}.launch"), &mut issues);
            if profile.delay_ms > 300_000 {
                issues.push(ConfigIssue::error(
                    format!("{path}.delay_ms"),
                    "Startup delay cannot exceed five minutes",
                ));
            }
            if profile.restart_delay_ms > 300_000 {
                issues.push(ConfigIssue::error(
                    format!("{path}.restart_delay_ms"),
                    "Restart delay cannot exceed five minutes",
                ));
            }
        }

        let mut workspace_names = HashSet::new();
        // The layout settings of every workspace.
        LayoutChecks::of_defaults(&self.layouts).check("desktop.layouts", &mut issues);
        for (index, workspace) in self.workspaces.iter().enumerate() {
            let path = format!("desktop.workspaces[{index}]");
            if workspace.enabled && workspace.name.trim().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    "Workspace name cannot be empty",
                ));
            }
            // (One entry for a workspace and the same displays: a display
            // may have one of its own beside the one for every display.)
            let entry = (
                workspace.name.trim().to_lowercase(),
                serde_json::to_string(&workspace.monitor)
                    .unwrap_or_default()
                    .to_lowercase(),
            );
            if !workspace_names.insert(entry) {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    format!(
                        "Workspace '{}' is written down twice for the same display",
                        workspace.name
                    ),
                ));
            }
            if workspace
                .title
                .as_deref()
                .is_some_and(|title| title.chars().count() > 64)
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.title"),
                    "A workspace's title cannot be longer than 64 letters",
                ));
            }
            // (The gaps, shares and sizes it gives itself: as those of
            // every workspace are held.)
            let own = &workspace.overrides;
            let mut asked = LayoutChecks::default();
            asked
                .gaps
                .extend(own.gaps_in.map(|gap| ("gaps_in".to_string(), gap)));
            asked
                .gaps
                .extend(own.gaps_out.map(|gap| ("gaps_out".to_string(), gap)));
            asked.ratios.extend(
                own.master_ratio
                    .map(|ratio| ("master_ratio".to_string(), ratio)),
            );
            asked.counts.extend(
                own.master_count
                    .map(|count| ("master_count".to_string(), count)),
            );
            asked.widths.extend(
                own.sizes
                    .column_width
                    .map(|width| ("sizes.column_width".to_string(), width)),
            );
            if let Some(places) = &own.sizes.by_place {
                asked
                    .places
                    .push(("sizes.by_place".to_string(), places.clone()));
            }
            asked.splits.extend(
                own.sizes
                    .split
                    .map(|split| ("sizes.split".to_string(), split)),
            );
            asked.check(&path, &mut issues);
            if workspace.appearance_override && !(1..=32).contains(&workspace.border_width) {
                issues.push(ConfigIssue::error(
                    format!("{path}.border_width"),
                    "Border width must be between 1 and 32 pixels",
                ));
            }
            if workspace.appearance_override && !is_supported_border_style(&workspace.border_style)
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.border_style"),
                    unsupported_border_style_message(&workspace.border_style),
                ));
            }
            for (edge, value) in [
                ("left", workspace.work_area_offset.left),
                ("top", workspace.work_area_offset.top),
                ("right", workspace.work_area_offset.right),
                ("bottom", workspace.work_area_offset.bottom),
            ] {
                if !(0..=10_000).contains(&value) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.work_area_offset.{edge}"),
                        "Workspace work-area offset must be between 0 and 10000 pixels",
                    ));
                }
            }
            if let Some(launch) = &workspace.on_created_empty {
                validate_launch_profile(launch, &format!("{path}.on_created_empty"), &mut issues);
            }
        }

        if !(0.0..=1.0).contains(&self.tile_swap.preview_opacity) {
            issues.push(ConfigIssue::error(
                "desktop.tile_swap.preview_opacity",
                "The opacity of the tile swap preview must be between 0 and 1",
            ));
        }

        let mut binding_chords = HashSet::new();
        let mut binding_input_policies = std::collections::HashMap::new();
        let mut binding_submaps = HashSet::from(["default".to_string()]);
        for binding in &self.bindings {
            let submap = binding.normalized_submap();
            if !submap.is_empty() {
                binding_submaps.insert(submap);
            }
        }
        let mut scratchpad_ids = HashSet::new();
        let mut enabled_scratchpad_ids = HashSet::new();
        for (index, scratchpad) in self.scratchpads.iter().enumerate() {
            let path = format!("desktop.scratchpads[{index}]");
            let id = scratchpad.id.trim().to_ascii_lowercase();
            if id.is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.id"),
                    "Scratchpad ID cannot be empty",
                ));
            } else if !scratchpad_ids.insert(id.clone()) {
                issues.push(ConfigIssue::error(
                    format!("{path}.id"),
                    format!("Duplicate scratchpad ID '{}'", scratchpad.id),
                ));
            }
            if !scratchpad.enabled {
                // (Its pattern is checked all the same: it can be read
                // once the scratchpad is switched on.)
                if matches!(scratchpad.match_strategy, MatchStrategy::Regex)
                    && regex::Regex::new(&scratchpad.pattern).is_err()
                {
                    issues.push(ConfigIssue::error(
                        format!("{path}.pattern"),
                        "Scratchpad pattern is an invalid regular expression",
                    ));
                }
                continue;
            }
            enabled_scratchpad_ids.insert(id);
            if !matches!(
                scratchpad.match_kind,
                MatchKind::Title | MatchKind::Class | MatchKind::Exe | MatchKind::Path
            ) {
                issues.push(ConfigIssue::error(
                    format!("{path}.match_kind"),
                    "Scratchpads can match title, class, executable, or path",
                ));
            }
            if scratchpad.pattern.trim().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.pattern"),
                    "Scratchpad match pattern cannot be empty",
                ));
            } else if matches!(scratchpad.match_strategy, MatchStrategy::Regex)
                && regex::RegexBuilder::new(&scratchpad.pattern)
                    .case_insensitive(!scratchpad.case_sensitive)
                    .build()
                    .is_err()
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.pattern"),
                    "Scratchpad pattern contains an invalid regular expression",
                ));
            }
            if !(1..=100).contains(&scratchpad.width_percent)
                || !(1..=100).contains(&scratchpad.height_percent)
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.size"),
                    "Scratchpad width and height must be between 1 and 100 percent",
                ));
            }
            if matches!(&scratchpad.monitor, MonitorSelector::Name(name) if name.trim().is_empty())
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.monitor"),
                    "Named scratchpad monitor selectors require a name",
                ));
            }
            if scratchpad
                .launch
                .as_ref()
                .is_some_and(|launch| launch.program.trim().is_empty())
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.launch.program"),
                    "Scratchpad launch program cannot be empty",
                ));
            }
            if let Some(launch) = &scratchpad.launch {
                validate_launch_environment(launch, &format!("{path}.launch"), &mut issues);
            }
        }

        for (index, binding) in self.bindings.iter().enumerate() {
            let path = format!("desktop.bindings[{index}]");
            if !binding.enabled {
                continue;
            }
            if binding.key.trim().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.key"),
                    "Binding key cannot be empty",
                ));
            }
            if binding.normalized_submap().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.submap"),
                    "Binding submap cannot be empty",
                ));
            }
            if binding.device == BindingDevice::Mouse
                && !matches!(
                    binding.normalized_key().as_str(),
                    "LEFT" | "RIGHT" | "MIDDLE" | "X1" | "X2" | "WHEEL_UP" | "WHEEL_DOWN"
                )
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.key"),
                    "Mouse bindings use LEFT, RIGHT, MIDDLE, X1, X2, WHEEL_UP, or WHEEL_DOWN",
                ));
            }
            if binding.device == BindingDevice::Keyboard
                && crate::keys::key_name_to_vk(&binding.normalized_key()).is_none()
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.key"),
                    format!("Unknown keyboard key '{}'", binding.key.trim()),
                ));
            }
            if binding.device == BindingDevice::Mouse
                && binding.normalized_key().starts_with("WHEEL_")
                && binding.trigger != BindingTrigger::Press
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.trigger"),
                    "Mouse wheel bindings only support the press trigger",
                ));
            }
            if binding.trigger == BindingTrigger::LongPress
                && !(100..=10_000).contains(&binding.long_press_ms)
            {
                issues.push(ConfigIssue::error(
                    format!("{path}.long_press_ms"),
                    "Long-press duration must be between 100 and 10000 milliseconds",
                ));
            }
            let chord = binding.chord_key();
            if !binding_chords.insert(chord) {
                issues.push(ConfigIssue::error(
                    path.clone(),
                    "Another enabled binding uses the same key chord",
                ));
            }
            let input = binding.input_key();
            if let Some(existing_consume) = binding_input_policies.insert(input, binding.consume) {
                if existing_consume != binding.consume {
                    issues.push(ConfigIssue::error(
                        format!("{path}.consume"),
                        "All triggers for the same input chord and submap must use the same consume/pass-through policy",
                    ));
                }
            }
            if matches!(
                &binding.command,
                DispatchCommand::SwitchWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::MoveToWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::MoveToWorkspaceAndFollow {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::RenameWorkspace {
                    selector: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::MoveWindowToWorkspace {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::MoveWindowToWorkspaceAndFollow {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::FocusMonitor {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::MoveWorkspaceToMonitor {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::SwapActiveWorkspaces {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::FocusMonitorWorkspace {
                    target: crate::command::MonitorTarget::Name(name),
                    ..
                } | DispatchCommand::FocusMonitorWorkspace {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } if name.trim().is_empty()
            ) {
                issues.push(ConfigIssue::error(
                    format!("{path}.command.selector"),
                    "Named workspace and monitor selectors require a non-empty name",
                ));
            }
            let empty_argument = match &binding.command {
                DispatchCommand::AddWindowTag { tag }
                | DispatchCommand::RemoveWindowTag { tag }
                | DispatchCommand::ToggleWindowTag { tag } => tag.trim().is_empty(),
                DispatchCommand::AddSelectedWindowTag { selector, tag }
                | DispatchCommand::RemoveSelectedWindowTag { selector, tag }
                | DispatchCommand::ToggleSelectedWindowTag { selector, tag } => {
                    window_selector_is_empty(selector) || tag.trim().is_empty()
                }
                DispatchCommand::EnableRule { name }
                | DispatchCommand::DisableRule { name }
                | DispatchCommand::ToggleRule { name } => name.trim().is_empty(),
                DispatchCommand::ToggleScratchpad { id }
                | DispatchCommand::LaunchStartup { id }
                | DispatchCommand::StopStartup { id }
                | DispatchCommand::RestartStartup { id } => id.trim().is_empty(),
                DispatchCommand::Exec { program, .. } => program.trim().is_empty(),
                DispatchCommand::SetBindingSubmap { name } => name.trim().is_empty(),
                DispatchCommand::RenameWorkspace { name, .. } => name.trim().is_empty(),
                DispatchCommand::FocusWindow { selector }
                | DispatchCommand::CloseWindow { selector }
                | DispatchCommand::ManageWindow { selector }
                | DispatchCommand::UnmanageWindow { selector }
                | DispatchCommand::ToggleWindowFullscreen { selector }
                | DispatchCommand::ToggleWindowPseudotile { selector }
                | DispatchCommand::ToggleWindowGroup { selector }
                | DispatchCommand::ToggleWindowGroupLock { selector }
                | DispatchCommand::CycleWindowGroup { selector, .. }
                | DispatchCommand::FocusWindowGroupIndex { selector, .. }
                | DispatchCommand::MoveWindowInGroup { selector, .. }
                | DispatchCommand::ClearSelectedWindowTags { selector }
                | DispatchCommand::ToggleWindowPinned { selector }
                | DispatchCommand::ToggleWindowFloating { selector }
                | DispatchCommand::CenterWindow { selector }
                | DispatchCommand::RaiseWindow { selector }
                | DispatchCommand::LowerWindow { selector }
                | DispatchCommand::MoveWindow { selector, .. }
                | DispatchCommand::ResizeWindow { selector, .. }
                | DispatchCommand::SetWindowPinned { selector, .. }
                | DispatchCommand::SetWindowMinimized { selector, .. }
                | DispatchCommand::SetWindowFloating { selector, .. }
                | DispatchCommand::MoveWindowToWorkspace {
                    window: selector, ..
                }
                | DispatchCommand::MoveWindowToWorkspaceAndFollow {
                    window: selector, ..
                } => window_selector_is_empty(selector),
                _ => false,
            };
            if empty_argument {
                issues.push(ConfigIssue::error(
                    format!("{path}.command"),
                    "Tag, named-rule, and scratchpad binding arguments cannot be empty",
                ));
            }
            if let Some(problem) = selector_pattern_problem(&binding.command) {
                issues.push(ConfigIssue::error(
                    format!("{path}.command.selector"),
                    problem,
                ));
            }
            if let DispatchCommand::SetBindingSubmap { name } = &binding.command {
                let target = name.trim().to_ascii_lowercase();
                if !target.is_empty() && !binding_submaps.contains(&target) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.command.name"),
                        format!("No binding submap named '{}' exists", name.trim()),
                    ));
                }
            }
            if let DispatchCommand::ToggleScratchpad { id } = &binding.command {
                let id = id.trim().to_ascii_lowercase();
                if !id.is_empty() && !scratchpad_ids.contains(&id) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.command.id"),
                        format!("No scratchpad profile named '{}' exists", id),
                    ));
                } else if !id.is_empty() && !enabled_scratchpad_ids.contains(&id) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.command.id"),
                        format!("Scratchpad profile '{}' is disabled", id),
                    ));
                }
            }
            if let DispatchCommand::LaunchStartup { id }
            | DispatchCommand::StopStartup { id }
            | DispatchCommand::RestartStartup { id } = &binding.command
            {
                let id = id.trim().to_ascii_lowercase();
                if !id.is_empty() && !startup_ids.contains(&id) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.command.id"),
                        format!("No startup application named '{}' exists", id),
                    ));
                } else if matches!(&binding.command, DispatchCommand::LaunchStartup { .. })
                    && !id.is_empty()
                    && !enabled_startup_ids.contains(&id)
                {
                    issues.push(ConfigIssue::error(
                        format!("{path}.command.id"),
                        format!("Startup application '{}' is disabled", id),
                    ));
                }
            }
        }

        if self.gestures.enabled {
            if !(50..=5_000).contains(&self.gestures.idle_timeout_ms) {
                issues.push(ConfigIssue::error(
                    "desktop.gestures.idle_timeout_ms",
                    "Gesture idle timeout must be between 50 and 5000 milliseconds",
                ));
            }
            if !(1.0..=3.0).contains(&self.gestures.axis_lock_ratio) {
                issues.push(ConfigIssue::error(
                    "desktop.gestures.axis_lock_ratio",
                    "Gesture axis lock ratio must be between 1.0 and 3.0",
                ));
            }
        }
        let mut gesture_names = HashSet::new();
        let mut gesture_chords = HashSet::new();
        for (index, gesture) in self.gestures.profiles.iter().enumerate() {
            let path = format!("desktop.gestures.profiles[{index}]");
            if gesture.name.trim().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    "Gesture name cannot be empty",
                ));
            } else if !gesture_names.insert(gesture.name.trim().to_ascii_lowercase()) {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    format!("Duplicate gesture name '{}'", gesture.name),
                ));
            }
            if !gesture.enabled {
                continue;
            }
            if !(2..=5).contains(&gesture.fingers) {
                issues.push(ConfigIssue::error(
                    format!("{path}.fingers"),
                    "Swipe gestures require between 2 and 5 fingers",
                ));
            }
            if !(2.0..=100.0).contains(&gesture.distance_percent) {
                issues.push(ConfigIssue::error(
                    format!("{path}.distance_percent"),
                    "Gesture commit distance must be between 2 and 100 percent of the touchpad",
                ));
            }
            if !gesture_chords.insert((gesture.fingers, gesture.direction)) {
                issues.push(ConfigIssue::error(
                    path.clone(),
                    "Another enabled gesture uses the same finger count and direction",
                ));
            }
            if matches!(
                &gesture.command,
                DispatchCommand::SwitchWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::MoveToWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::MoveToWorkspaceAndFollow {
                    selector: WorkspaceSelector::Name(name)
                } | DispatchCommand::RenameWorkspace {
                    selector: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::MoveWindowToWorkspace {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::MoveWindowToWorkspaceAndFollow {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } | DispatchCommand::FocusMonitor {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::MoveWorkspaceToMonitor {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::SwapActiveWorkspaces {
                    target: crate::command::MonitorTarget::Name(name)
                } | DispatchCommand::FocusMonitorWorkspace {
                    target: crate::command::MonitorTarget::Name(name),
                    ..
                } | DispatchCommand::FocusMonitorWorkspace {
                    workspace: WorkspaceSelector::Name(name),
                    ..
                } if name.trim().is_empty()
            ) {
                issues.push(ConfigIssue::error(
                    format!("{path}.command.selector"),
                    "Named workspace and monitor selectors require a non-empty name",
                ));
            }
            let empty_argument = match &gesture.command {
                DispatchCommand::AddWindowTag { tag }
                | DispatchCommand::RemoveWindowTag { tag }
                | DispatchCommand::ToggleWindowTag { tag } => tag.trim().is_empty(),
                DispatchCommand::AddSelectedWindowTag { selector, tag }
                | DispatchCommand::RemoveSelectedWindowTag { selector, tag }
                | DispatchCommand::ToggleSelectedWindowTag { selector, tag } => {
                    window_selector_is_empty(selector) || tag.trim().is_empty()
                }
                DispatchCommand::EnableRule { name }
                | DispatchCommand::DisableRule { name }
                | DispatchCommand::ToggleRule { name } => name.trim().is_empty(),
                DispatchCommand::ToggleScratchpad { id }
                | DispatchCommand::LaunchStartup { id }
                | DispatchCommand::StopStartup { id }
                | DispatchCommand::RestartStartup { id } => id.trim().is_empty(),
                DispatchCommand::SetBindingSubmap { name } => name.trim().is_empty(),
                DispatchCommand::RenameWorkspace { name, .. } => name.trim().is_empty(),
                DispatchCommand::FocusWindow { selector }
                | DispatchCommand::CloseWindow { selector }
                | DispatchCommand::ManageWindow { selector }
                | DispatchCommand::UnmanageWindow { selector }
                | DispatchCommand::ToggleWindowFullscreen { selector }
                | DispatchCommand::ToggleWindowPseudotile { selector }
                | DispatchCommand::ToggleWindowGroup { selector }
                | DispatchCommand::ToggleWindowGroupLock { selector }
                | DispatchCommand::CycleWindowGroup { selector, .. }
                | DispatchCommand::FocusWindowGroupIndex { selector, .. }
                | DispatchCommand::MoveWindowInGroup { selector, .. }
                | DispatchCommand::ClearSelectedWindowTags { selector }
                | DispatchCommand::ToggleWindowPinned { selector }
                | DispatchCommand::ToggleWindowFloating { selector }
                | DispatchCommand::CenterWindow { selector }
                | DispatchCommand::RaiseWindow { selector }
                | DispatchCommand::LowerWindow { selector }
                | DispatchCommand::MoveWindow { selector, .. }
                | DispatchCommand::ResizeWindow { selector, .. }
                | DispatchCommand::SetWindowPinned { selector, .. }
                | DispatchCommand::SetWindowMinimized { selector, .. }
                | DispatchCommand::SetWindowFloating { selector, .. }
                | DispatchCommand::MoveWindowToWorkspace {
                    window: selector, ..
                }
                | DispatchCommand::MoveWindowToWorkspaceAndFollow {
                    window: selector, ..
                } => window_selector_is_empty(selector),
                _ => false,
            };
            let empty_argument = empty_argument
                || matches!(&gesture.command, DispatchCommand::Exec { program, .. } if program.trim().is_empty());
            if empty_argument {
                issues.push(ConfigIssue::error(
                    format!("{path}.command"),
                    "Gesture action arguments cannot be empty",
                ));
            }
            // What the command names is there: as for a key's command.
            match &gesture.command {
                DispatchCommand::SetBindingSubmap { name } => {
                    let target = name.trim().to_ascii_lowercase();
                    if !target.is_empty() && !binding_submaps.contains(&target) {
                        issues.push(ConfigIssue::error(
                            format!("{path}.command.name"),
                            format!("No binding submap named '{}' exists", name.trim()),
                        ));
                    }
                }
                DispatchCommand::ToggleScratchpad { id } => {
                    let id = id.trim().to_ascii_lowercase();
                    if !id.is_empty() && !scratchpad_ids.contains(&id) {
                        issues.push(ConfigIssue::error(
                            format!("{path}.command.id"),
                            format!("No scratchpad profile named '{id}' exists"),
                        ));
                    } else if !id.is_empty() && !enabled_scratchpad_ids.contains(&id) {
                        issues.push(ConfigIssue::error(
                            format!("{path}.command.id"),
                            format!("Scratchpad profile '{id}' is disabled"),
                        ));
                    }
                }
                DispatchCommand::LaunchStartup { id }
                | DispatchCommand::StopStartup { id }
                | DispatchCommand::RestartStartup { id } => {
                    let id = id.trim().to_ascii_lowercase();
                    if !id.is_empty() && !startup_ids.contains(&id) {
                        issues.push(ConfigIssue::error(
                            format!("{path}.command.id"),
                            format!("No startup application named '{id}' exists"),
                        ));
                    } else if matches!(&gesture.command, DispatchCommand::LaunchStartup { .. })
                        && !id.is_empty()
                        && !enabled_startup_ids.contains(&id)
                    {
                        issues.push(ConfigIssue::error(
                            format!("{path}.command.id"),
                            format!("Startup application '{id}' is disabled"),
                        ));
                    }
                }
                _ => {}
            }
            if let Some(problem) = selector_pattern_problem(&gesture.command) {
                issues.push(ConfigIssue::error(
                    format!("{path}.command.selector"),
                    problem,
                ));
            }
        }

        let mut rule_names = HashSet::new();
        for (index, rule) in self.window_rules.iter().enumerate() {
            let path = format!("desktop.window_rules[{index}]");
            if rule.name.trim().is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    "Rule name cannot be empty",
                ));
            } else if !rule_names.insert(rule.name.trim().to_lowercase()) {
                issues.push(ConfigIssue::error(
                    format!("{path}.name"),
                    format!("Duplicate rule name '{}'", rule.name),
                ));
            }
            if !rule.enabled {
                // (Its patterns are checked all the same: a rule can be
                // switched on while gevrek runs, by a key or a command,
                // and nothing reads the file again then.)
                for (predicate_index, predicate) in rule.predicates.iter().enumerate() {
                    if matches!(predicate.strategy, MatchStrategy::Regex)
                        && regex::RegexBuilder::new(&predicate.value)
                            .case_insensitive(!predicate.case_sensitive)
                            .build()
                            .is_err()
                    {
                        issues.push(ConfigIssue::error(
                            format!("{path}.predicates[{predicate_index}].value"),
                            "Predicate contains an invalid regular expression",
                        ));
                    }
                }
                continue;
            }
            if rule.predicates.is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.predicates"),
                    "An enabled rule needs at least one predicate",
                ));
            }
            if rule.effects.is_empty() {
                issues.push(ConfigIssue::error(
                    format!("{path}.effects"),
                    "An enabled rule needs at least one effect",
                ));
            }
            for (predicate_index, predicate) in rule.predicates.iter().enumerate() {
                if predicate.value.trim().is_empty() && !predicate.kind.is_boolean_property() {
                    issues.push(ConfigIssue::error(
                        format!("{path}.predicates[{predicate_index}].value"),
                        "Predicate value cannot be empty",
                    ));
                }
                if matches!(predicate.strategy, MatchStrategy::Regex)
                    && regex::RegexBuilder::new(&predicate.value)
                        .case_insensitive(!predicate.case_sensitive)
                        .build()
                        .is_err()
                {
                    issues.push(ConfigIssue::error(
                        format!("{path}.predicates[{predicate_index}].value"),
                        "Predicate contains an invalid regular expression",
                    ));
                }
            }
            for (effect_index, effect) in rule.effects.iter().enumerate() {
                if matches!(
                    effect,
                    RuleEffect::AddTag(tag) | RuleEffect::RemoveTag(tag) if tag.trim().is_empty()
                ) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.effects[{effect_index}]"),
                        "Tag effects require a non-empty tag",
                    ));
                }
                if matches!(effect, RuleEffect::Opacity(opacity) if *opacity < 20) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.effects[{effect_index}]"),
                        "A rule's opacity must be at least 20, as every window's (a window nobody sees cannot be found again)",
                    ));
                }
                if matches!(
                    effect,
                    RuleEffect::Resize { width, height }
                        | RuleEffect::MinSize { width, height }
                        | RuleEffect::MaxSize { width, height }
                        if width.resolve(100) <= 0 || height.resolve(100) <= 0
                ) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.effects[{effect_index}]"),
                        "Resize and size-constraint dimensions must resolve to a positive size",
                    ));
                }
            }
        }
        issues
    }

    pub fn has_errors(&self) -> bool {
        self.validate()
            .iter()
            .any(|issue| issue.severity == ConfigIssueSeverity::Error)
    }
}

/// Border styles the live GDI border renderer actually renders
/// (`dwm/window_manager.rs::apply_border_window_region`). Anything else used
/// to be silently rendered as a solid square, so it is rejected here instead.
fn is_supported_border_style(style: &BorderStyle) -> bool {
    matches!(
        style,
        BorderStyle::Square | BorderStyle::Rounded | BorderStyle::Double | BorderStyle::Dashed
    )
}

fn unsupported_border_style_message(style: &BorderStyle) -> String {
    format!(
        "Border style {:?} is not supported by the border renderer; supported styles: Square, Rounded, Double, Dashed",
        style
    )
}

fn validate_launch_profile(launch: &LaunchProfile, path: &str, issues: &mut Vec<ConfigIssue>) {
    if launch.program.trim().is_empty() {
        issues.push(ConfigIssue::error(
            format!("{path}.program"),
            "Launch program cannot be empty",
        ));
    }
    validate_launch_environment(launch, path, issues);
}

fn validate_launch_environment(launch: &LaunchProfile, path: &str, issues: &mut Vec<ConfigIssue>) {
    for name in launch.environment.keys() {
        if name.trim().is_empty() || name.contains('=') || name.contains('\0') {
            issues.push(ConfigIssue::error(
                format!("{path}.environment"),
                "Environment variable names cannot be empty or contain '=' or NUL",
            ));
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AppearanceProfile {
    pub border_enabled: bool,
    pub border_width: i32,
    pub border_offset: i32,
    pub border_style: BorderStyle,
    pub active_border_color: (u8, u8, u8),
    pub inactive_border_color: (u8, u8, u8),
    pub active_border_alpha: u8,
    pub inactive_border_alpha: u8,
    /// Base alpha for every managed window before focus-relative effects.
    pub window_opacity: u8,
    /// Apply a lower effective alpha to unfocused managed windows.
    pub dim_inactive: bool,
    /// Maximum effective alpha for an inactive window when dimming is enabled.
    pub inactive_window_opacity: u8,
    /// Keep fullscreen windows fully opaque even while they are not focused.
    pub dim_fullscreen: bool,
    /// Tab strip shown above containers holding 2+ windows.
    pub stackbar: StackbarProfile,
    /// Master switch for the transparency system.
    /// When false, every managed window renders fully opaque regardless of
    /// the configured opacity values; `toggle-transparency` flips this at
    /// runtime.
    pub transparency_enabled: bool,
    /// For eyes that need it: the borders of the windows are drawn wide
    /// and in colours that stand out whatever is behind them (white
    /// around the window with the keyboard, grey around the others),
    /// whatever the settings above and the theme say; the desktop's own
    /// surfaces (the panel, the launcher, notifications, the lock screen)
    /// take their high-contrast colours, and applications are told that
    /// more contrast is wanted.
    pub high_contrast: bool,
    /// Base16 theme driving border and stackbar accent colors. Explicit
    /// per-color settings override theme-derived colors.
    pub theme: ThemeProfile,
    /// Transparent border reservation: tiled windows are shrunk by `size` on
    /// every edge as if a border were drawn, but no border is rendered
    ///.
    pub invisible_borders: InvisibleBordersProfile,
    /// Drawn effects around and over windows: shadow, glow, a gradient
    /// border, a tint. All off by default.
    pub effects: WindowEffectsProfile,
    /// The border and glow of floating windows, set apart from those of
    /// the tiled ones (the settings above).
    pub floating: FloatingAppearance,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// Effects drawn around and over the managed windows. They are drawn by the
/// window manager itself (not by the programs), so they look the same on
/// every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct WindowEffectsProfile {
    /// Radius of the corners of the drawn border, glow and shadow, in pixels.
    pub corner_radius: CornerRadius,
    pub shadow: ShadowEffect,
    pub glow: GlowEffect,
    pub gradient: BorderGradient,
    pub tint: TintEffect,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl WindowEffectsProfile {
    /// Whether anything is drawn around the windows (the tint is drawn over
    /// them and does not count here).
    pub fn draws_around(&self) -> bool {
        self.shadow.enabled || self.glow.enabled || self.gradient.enabled
    }

    pub fn any(&self) -> bool {
        self.draws_around() || self.tint.enabled
    }

    /// How far the drawing reaches beyond the border, in pixels.
    pub fn margin(&self) -> i32 {
        let mut margin = 0;
        if self.shadow.enabled {
            // (Numbers out of a file, of any size: none of this overflows.)
            let far = |value: i32| value.checked_abs().unwrap_or(i32::MAX);
            let reach = i32::try_from(self.shadow.radius)
                .unwrap_or(i32::MAX)
                .saturating_add(far(self.shadow.offset_x).max(far(self.shadow.offset_y)));
            margin = margin.max(reach);
        }
        if self.glow.enabled {
            margin = margin.max(i32::try_from(self.glow.radius).unwrap_or(i32::MAX));
        }
        margin.clamp(0, 160)
    }
}

/// A corner radius in pixels (10 by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct CornerRadius(pub u32);

impl Default for CornerRadius {
    fn default() -> Self {
        Self(10)
    }
}

/// A soft shadow under every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ShadowEffect {
    pub enabled: bool,
    /// How far the shadow fades out, in pixels.
    pub radius: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub color: (u8, u8, u8),
    /// Strength under the focused window, 0-255.
    pub opacity: u8,
    /// Strength under the other windows, 0-255.
    pub inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ShadowEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            radius: 28,
            offset_x: 0,
            offset_y: 8,
            color: (0, 0, 0),
            opacity: 150,
            inactive_opacity: 90,
        }
    }
}

/// A coloured light around the focused window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GlowEffect {
    pub enabled: bool,
    /// How far the light reaches, in pixels.
    pub radius: u32,
    /// Its colour; the border's colour when not given.
    pub color: Option<(u8, u8, u8)>,
    /// Strength around the focused window, 0-255.
    pub opacity: u8,
    /// Strength around the other windows, 0-255 (0: only the focused one glows).
    pub inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for GlowEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            radius: 18,
            color: None,
            opacity: 170,
            inactive_opacity: 0,
        }
    }
}

/// The border runs from its own colour into a second one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct BorderGradient {
    pub enabled: bool,
    /// The colour the focused window's border runs into.
    pub active_end: (u8, u8, u8),
    /// The colour the other windows' borders run into.
    pub inactive_end: (u8, u8, u8),
    /// Direction of the run, in degrees (0: left to right, 90: top to bottom).
    pub angle: f32,
    /// Seconds for one turn of the focused window's gradient; 0 keeps it still.
    pub spin_seconds: f32,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for BorderGradient {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            active_end: (200, 80, 255),
            inactive_end: (40, 45, 60),
            angle: 45.0,
            spin_seconds: 0.0,
        }
    }
}

/// A veil of colour over windows, to set the focused one apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TintEffect {
    pub enabled: bool,
    pub color: (u8, u8, u8),
    /// Strength over the windows that are not focused, 0-255.
    pub inactive_opacity: u8,
    /// Strength over the focused window, 0-255 (0: none).
    pub active_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for TintEffect {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            color: (12, 16, 32),
            inactive_opacity: 70,
            active_opacity: 0,
        }
    }
}

impl Default for AppearanceProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            border_enabled: true,
            border_width: 4,
            border_offset: -1,
            border_style: BorderStyle::Rounded,
            active_border_color: (0, 170, 255),
            inactive_border_color: (70, 80, 95),
            active_border_alpha: 255,
            inactive_border_alpha: 180,
            window_opacity: 255,
            dim_inactive: false,
            inactive_window_opacity: 220,
            dim_fullscreen: false,
            stackbar: StackbarProfile::default(),
            transparency_enabled: true,
            high_contrast: false,
            theme: ThemeProfile::default(),
            invisible_borders: InvisibleBordersProfile::default(),
            effects: WindowEffectsProfile::default(),
            floating: FloatingAppearance::softer_than(4, -1, &GlowEffect::default()),
        }
    }
}

/// The border and the glow of a floating window. A window that floats
/// lies over the others, and reads as lighter with a thinner border and
/// less of a glow than the tiled windows have; what is not set here (the
/// colours when they are left out, the border's style, the shadow, the
/// gradient, the corners) is as for every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct FloatingAppearance {
    /// Floating windows have the look set here. Off: they look as the
    /// tiled windows do, and nothing else of this section is read.
    pub separate: bool,
    pub border_enabled: bool,
    pub border_width: i32,
    pub border_offset: i32,
    /// The border's colour around the focused floating window; the tiled
    /// windows' colour when not given.
    pub active_border_color: Option<(u8, u8, u8)>,
    /// The same for the other floating windows.
    pub inactive_border_color: Option<(u8, u8, u8)>,
    /// How opaque the focused floating window's border is, 0-255; as for
    /// the tiled windows when not given.
    pub active_border_alpha: Option<u8>,
    pub inactive_border_alpha: Option<u8>,
    /// How far the glow reaches around a floating window, in pixels (the
    /// glow itself is switched on and coloured under `effects.glow`).
    pub glow_radius: u32,
    /// Its strength around the focused floating window, 0-255.
    pub glow_opacity: u8,
    /// Its strength around the other floating windows, 0-255.
    pub glow_inactive_opacity: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl FloatingAppearance {
    /// The look that goes with a tiled look: a border one pixel thinner
    /// (never none at all), and two thirds of the glow, in reach and in
    /// strength. The colours are the tiled windows'.
    pub fn softer_than(border_width: i32, border_offset: i32, glow: &GlowEffect) -> Self {
        let two_thirds = |value: u32| value.saturating_mul(2).div_ceil(3);
        Self {
            extra: Default::default(),
            separate: true,
            border_enabled: true,
            border_width: if border_width > 1 {
                border_width - 1
            } else {
                border_width
            },
            border_offset,
            active_border_color: None,
            inactive_border_color: None,
            active_border_alpha: None,
            inactive_border_alpha: None,
            glow_radius: two_thirds(glow.radius),
            glow_opacity: two_thirds(u32::from(glow.opacity)) as u8,
            glow_inactive_opacity: two_thirds(u32::from(glow.inactive_opacity)) as u8,
        }
    }

    /// The look that goes with the rest of an appearance (see
    /// [`Self::softer_than`]).
    pub fn softer_than_tiled(appearance: &AppearanceProfile) -> Self {
        Self::softer_than(
            appearance.border_width,
            appearance.border_offset,
            &appearance.effects.glow,
        )
    }
}

impl Default for FloatingAppearance {
    fn default() -> Self {
        Self::softer_than(4, -1, &GlowEffect::default())
    }
}

/// Base16 theme selection: a built-in palette plus the
/// accent slot used for the active border and stackbar accent. Resolution
/// lives in `crate::theme`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ThemeProfile {
    /// Built-in Base16 palette name (see `crate::theme::BASE16_PALETTES`);
    /// `None` disables theming. `wallpaper`: a whole palette made from the
    /// colour that stands out in the wallpaper (Material You's way, as
    /// `scheme` says), its accent that colour.
    pub palette: Option<String>,
    /// Base16 accent slot (`base00`..`base0F`); defaults to `base0D` when a
    /// palette is configured. `wallpaper`: the colour that stands out in
    /// the wallpaper, with or without a palette. `#rrggbb`: a colour of
    /// your own, with or without a palette.
    pub accent: Option<String>,
    /// The kind of palette made from the wallpaper (`palette: wallpaper`).
    pub scheme: WallpaperScheme,
    /// Other programs given the palette's colours, by name: `gtk` (GTK 3
    /// and 4, and the desktop's dark or light wish), `qt` (KDE's colour
    /// scheme, qt5ct and qt6ct), `kitty`, `foot`, `alacritty`, `wezterm`,
    /// `beacon` (1.0.10 or later), `windows-terminal` (a colour scheme
    /// called gevrek), `windows` (Windows' own accent colour and dark or light apps), or a template
    /// of one's own (`templates/<name>.json` beside the configuration).
    /// What gevrek wrote for one that is no longer named is taken back.
    pub apply_to: Vec<String>,
    /// Other programs are given the light version of the palette.
    pub light: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// What kind of palette is made from the wallpaper's colour (Material
/// You's schemes).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperScheme {
    /// Calm: the colour, softened, and neutrals tinted by it.
    #[default]
    TonalSpot,
    /// Strong colours.
    Vibrant,
    /// Its hue turned, playful.
    Expressive,
    /// Close to grey.
    Neutral,
    /// As near the wallpaper's colour as can be read.
    Fidelity,
    /// Greys alone, the accent too.
    Monochrome,
}

/// Transparent border reservation: tiled
/// windows are shrunk by `size` on every edge as if a border were drawn, but
/// no border is rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct InvisibleBordersProfile {
    pub enabled: bool,
    /// Width in pixels of the transparent band reserved around every tiled
    /// window.
    pub size: i32,
}

impl Default for InvisibleBordersProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 8,
        }
    }
}

/// Tab strip rendered above a container that holds 2+ windows, showing one
/// tab per window with the focused tab highlighted.
/// Opt-in: disabled by default; `toggle-stackbar` flips
/// `enabled` at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct StackbarProfile {
    pub enabled: bool,
    /// Height of the tab strip in pixels; the container's windows get the
    /// layout rect minus this strip at the top.
    pub height: i32,
    pub background_color: (u8, u8, u8),
    /// Text (and active-tab accent) color of the focused tab.
    pub active_text_color: (u8, u8, u8),
    /// Text color of unfocused tabs.
    pub inactive_text_color: (u8, u8, u8),
    /// The family of the font the titles are written in, as "Segoe UI" or
    /// "Inter". Empty: the system's own (Segoe UI on Windows, fontconfig's
    /// sans-serif on Linux).
    pub font: String,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for StackbarProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: false,
            // (Lower and darker than it was until 2026-11-15, as the
            // panel is; the tab of the window shown is marked in that
            // window's border colour where it has a border, in this
            // one where it has none.)
            height: 30,
            background_color: (22, 22, 28),
            active_text_color: (64, 224, 208),
            inactive_text_color: (170, 172, 184),
            font: String::new(),
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ShadowPolicy {
    /// Respect the target window's native style and Windows compositor policy.
    #[default]
    Default,
    /// Ask DWM to render the native non-client frame and its shadow.
    Enabled,
    /// Disable DWM non-client rendering, including the native shadow.
    Disabled,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AnimationCurve {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    CubicOut,
    BackOut,
    /// A spring that comes to rest without swinging past: quick at first,
    /// then settling.
    Spring,
    /// A spring that swings a little past where it is going and back.
    SpringBouncy,
}

/// How a spring with this much damping (1: just no swing) has moved after
/// the part `t` of its time, when it is at rest at the end of it.
fn spring(t: f32, damping: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    // Stiff enough to be within a thousandth of rest when the time is up.
    let rate = 6.9 / damping;
    if damping >= 1.0 {
        // No swing: the fastest way to rest.
        return 1.0 - (1.0 + rate * t) * (-rate * t).exp();
    }
    let swing = rate * (1.0 - damping * damping).sqrt();
    let decay = (-damping * rate * t).exp();
    1.0 - decay * ((swing * t).cos() + damping * rate / swing * (swing * t).sin())
}

/// Where a spring is, measured from where it comes to rest, after the part
/// `t` of its time: it began `displacement` away, moving at `velocity`
/// (away from rest is the direction of `displacement`; per whole time).
/// With `displacement` -1 and no velocity this is `spring(t, damping) - 1`.
fn spring_motion(t: f32, damping: f32, displacement: f32, velocity: f32) -> f32 {
    if t >= 1.0 {
        return 0.0;
    }
    let t = t.max(0.0);
    let rate = 6.9 / damping;
    if damping >= 1.0 {
        return (displacement + (velocity + rate * displacement) * t) * (-rate * t).exp();
    }
    let swing = rate * (1.0 - damping * damping).sqrt();
    let decay = (-damping * rate * t).exp();
    decay
        * (displacement * (swing * t).cos()
            + (velocity + damping * rate * displacement) / swing * (swing * t).sin())
}

impl AnimationCurve {
    /// The damping of the springs (1: just no swing); `None` for the curves
    /// that are a path through time and not a spring.
    pub fn spring_damping(self) -> Option<f32> {
        match self {
            Self::Spring => Some(1.0),
            Self::SpringBouncy => Some(0.55),
            _ => None,
        }
    }

    /// For the springs: how far from its end a movement still is after the
    /// part `t` of its time, when it began `displacement` from the end and
    /// already moving at `velocity` (in the same unit, per whole time of
    /// the movement). This is what lets a movement that interrupts another
    /// go on at the speed the first one had, instead of starting from rest.
    /// `None` for the other curves: they have no speed to take over.
    pub fn spring_remaining(self, t: f32, displacement: f32, velocity: f32) -> Option<f32> {
        self.spring_damping()
            .map(|damping| spring_motion(t, damping, displacement, velocity))
    }

    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(2),
            Self::EaseInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Self::CubicOut => 1.0 - (1.0 - t).powi(3),
            Self::BackOut => {
                let c1 = 1.70158;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Self::Spring => spring(t, 1.0),
            Self::SpringBouncy => spring(t, 0.55),
        }
    }
}

#[cfg(test)]
mod curve_tests {
    use super::AnimationCurve;

    const ALL: [AnimationCurve; 8] = [
        AnimationCurve::Linear,
        AnimationCurve::EaseIn,
        AnimationCurve::EaseOut,
        AnimationCurve::EaseInOut,
        AnimationCurve::CubicOut,
        AnimationCurve::BackOut,
        AnimationCurve::Spring,
        AnimationCurve::SpringBouncy,
    ];

    #[test]
    fn every_curve_starts_where_it_was_and_ends_where_it_goes() {
        for curve in ALL {
            assert!(
                curve.sample(0.0).abs() < 1e-4,
                "{curve:?} starts at {}",
                curve.sample(0.0)
            );
            assert!(
                (curve.sample(1.0) - 1.0).abs() < 1e-4,
                "{curve:?} ends at {}",
                curve.sample(1.0)
            );
            // Just before the end it is all but there: no jump on the last frame.
            assert!(
                (curve.sample(0.99) - 1.0).abs() < 0.03,
                "{curve:?} at 0.99 is {}",
                curve.sample(0.99)
            );
        }
    }

    #[test]
    fn a_spring_is_quick_at_first_and_only_the_bouncy_one_swings_past() {
        let steps = (0..=100).map(|step| step as f32 / 100.0);
        let highest = |curve: AnimationCurve| {
            steps
                .clone()
                .map(|t| curve.sample(t))
                .fold(0.0f32, f32::max)
        };
        assert!(
            highest(AnimationCurve::Spring) <= 1.0005,
            "the plain spring does not swing past"
        );
        let bounce = highest(AnimationCurve::SpringBouncy);
        assert!(
            bounce > 1.03 && bounce < 1.2,
            "the bouncy one swings a little past: {bounce}"
        );
        // Most of the way in the first third.
        assert!(AnimationCurve::Spring.sample(0.33) > 0.6);
        assert!(AnimationCurve::SpringBouncy.sample(0.33) > 0.8);
        // The plain spring only ever moves forward.
        let mut last = 0.0;
        for t in steps {
            let now = AnimationCurve::Spring.sample(t);
            assert!(now + 1e-5 >= last, "at {t}: {now} after {last}");
            last = now;
        }
    }

    #[test]
    fn a_spring_from_rest_is_the_curve_and_one_already_moving_gets_further() {
        for curve in [AnimationCurve::Spring, AnimationCurve::SpringBouncy] {
            for step in 0..=20 {
                let t = step as f32 / 20.0;
                // From rest, a whole way of 1: what `sample` draws.
                let remaining = curve.spring_remaining(t, -1.0, 0.0).unwrap();
                assert!(
                    (1.0 + remaining - curve.sample(t)).abs() < 1e-4,
                    "{curve:?} at {t}: {remaining}"
                );
            }
            // Already moving towards the end: nearer to it early on.
            let rest = curve.spring_remaining(0.05, -1.0, 0.0).unwrap();
            let moving = curve.spring_remaining(0.05, -1.0, 4.0).unwrap();
            assert!(moving > rest + 0.1, "{curve:?}: {moving} against {rest}");
            // Moving away from the end: further from it first, then back.
            let away = curve.spring_remaining(0.01, -1.0, -4.0).unwrap();
            assert!(away < -1.0, "{curve:?}: {away}");
            // At rest when the time is up, whatever the speed was.
            assert_eq!(curve.spring_remaining(1.0, -1.0, 9.0), Some(0.0));
            assert!(curve.spring_remaining(0.99, -1.0, 4.0).unwrap().abs() < 0.03);
        }
        // The other curves have no speed to take over.
        assert_eq!(
            AnimationCurve::EaseOut.spring_remaining(0.5, -1.0, 0.0),
            None
        );
        assert_eq!(AnimationCurve::Linear.spring_damping(), None);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AnimationChannelProfile {
    pub enabled: bool,
    pub duration_ms: u32,
    pub curve: AnimationCurve,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl AnimationChannelProfile {
    pub const fn new(enabled: bool, duration_ms: u32, curve: AnimationCurve) -> Self {
        Self {
            extra: crate::Extra::new(),
            enabled,
            duration_ms,
            curve,
        }
    }
}

impl Default for AnimationChannelProfile {
    fn default() -> Self {
        Self::new(true, 180, AnimationCurve::EaseInOut)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct AnimationProfile {
    pub enabled: bool,
    /// Nothing moves across the screen: windows and workspaces are at
    /// their new places at once, whatever the channels below say. What
    /// stays where it is and only changes (a border's colour, a window
    /// fading in or out) still does. For people whom movement on the
    /// screen makes unwell, and for anyone who finds it in the way.
    pub reduce_motion: bool,
    /// How fast every animation runs, the window manager's and the
    /// shell's, in percent (25-400): 200 takes half the time.
    pub speed: u32,
    /// How many times a second what moves is moved on, at most (30-240).
    /// Not given: once for each picture the display shows, at whatever
    /// rate that is. Given, it is kept to in whole pictures of the
    /// display, the nearest there is: 60 on a display of 120 Hz is every
    /// second one, and more than the display shows is as much as it
    /// shows. (How long a movement takes does not depend on it.)
    #[schemars(range(min = 30, max = 240))]
    pub fps: Option<u32>,
    pub layout: AnimationChannelProfile,
    pub workspace: AnimationChannelProfile,
    pub border: AnimationChannelProfile,
    pub window: AnimationChannelProfile,
    pub window_enter_style: WindowTransitionStyle,
    pub window_exit_style: WindowTransitionStyle,
    /// How one workspace gives way to another: `slide` (the old one goes
    /// out sideways as the new one comes in), `slide_vertical` (upwards
    /// and downwards), `fade` (the old one fades as the new one appears).
    /// On Windows, where a window is seen wherever it is, a workspace
    /// comes from a side on which no other display lies, and the old one
    /// goes out only where its way is clear of other displays too (else
    /// it is gone at once).
    pub workspace_style: WorkspaceTransitionStyle,
    /// On Windows: when one workspace gives way to another, pictures of
    /// the windows slide and the windows themselves stay where they are
    /// (unseen until the movement is over). Their programs are then not
    /// told of a new place sixty times a second, which costs less and is
    /// smoother with programs that are slow to follow. Off: the windows
    /// themselves are moved. (A window whose picture cannot be had is
    /// moved itself either way. On Linux the compositor draws every
    /// window itself and has no use for this.)
    pub workspace_slides_as_pictures: bool,
    /// On Windows: while a workspace's windows slide, their shadow and
    /// glow are left out, and are back when the windows have arrived.
    /// They are large see-through pictures, and carrying them along at
    /// every frame is most of what a change of workspace costs the
    /// graphics card. The border itself stays.
    pub workspace_slides_without_shadows: bool,
    /// The changes of the whole picture: between the desktop and the
    /// lock screen, and between the login and the desktop.
    pub session: SessionChangeProfile,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

/// How the desktop and the lock screen, and the login and the desktop,
/// change into each other: the picture goes under a veil and the other
/// comes out from under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SessionChangeProfile {
    /// Off: the lock screen and the desktop are there at once.
    pub enabled: bool,
    /// How long the desktop takes to go under the veil (the lock screen
    /// then comes out in about as long again; between login and desktop,
    /// through black, it is a little longer).
    pub duration_ms: u32,
    /// The veil is the wallpaper blurred (off: a plain dark one).
    pub blur: bool,
    /// The picture goes dark from its edges first and clears there last.
    pub vignette: bool,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for SessionChangeProfile {
    fn default() -> Self {
        Self {
            enabled: true,
            duration_ms: 480,
            blur: true,
            vignette: true,
            extra: Default::default(),
        }
    }
}

impl AnimationProfile {
    pub fn channels(&self) -> [(&'static str, &AnimationChannelProfile); 4] {
        [
            ("layout", &self.layout),
            ("workspace", &self.workspace),
            ("border", &self.border),
            ("window", &self.window),
        ]
    }

    /// How long something takes at `speed` that takes `ms` at 100.
    pub fn at_speed(&self, ms: u32) -> u32 {
        let speed = self.speed.clamp(25, 400);
        ((u64::from(ms) * 100 + u64::from(speed) / 2) / u64::from(speed)) as u32
    }

    /// This with every duration as long as `speed` makes it, and the speed
    /// then 100: what is carried out.
    pub fn scaled(&self) -> AnimationProfile {
        let mut scaled = self.clone();
        for channel in [
            &mut scaled.layout,
            &mut scaled.workspace,
            &mut scaled.border,
            &mut scaled.window,
        ] {
            channel.duration_ms = self.at_speed(channel.duration_ms);
        }
        scaled.session.duration_ms = self.at_speed(self.session.duration_ms);
        scaled.speed = 100;
        scaled
    }

    /// The time from one frame of a movement to the next that `fps` asks
    /// for; `None`: the display's own.
    pub fn frame_interval_ms(&self) -> Option<u32> {
        self.fps.map(|fps| (1000 / fps.max(1)).max(1))
    }
}

impl Default for AnimationProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            reduce_motion: false,
            speed: 100,
            fps: None,
            layout: AnimationChannelProfile::new(true, 180, AnimationCurve::EaseInOut),
            workspace: AnimationChannelProfile::new(true, 240, AnimationCurve::CubicOut),
            border: AnimationChannelProfile::new(true, 140, AnimationCurve::EaseOut),
            window: AnimationChannelProfile::new(true, 220, AnimationCurve::BackOut),
            window_enter_style: WindowTransitionStyle::Scale,
            window_exit_style: WindowTransitionStyle::Fade,
            workspace_style: WorkspaceTransitionStyle::Slide,
            workspace_slides_as_pictures: false,
            workspace_slides_without_shadows: false,
            session: SessionChangeProfile::default(),
        }
    }
}

/// How one workspace gives way to another.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceTransitionStyle {
    /// Sideways: the old one out, the new one in.
    #[default]
    Slide,
    /// Up and down.
    SlideVertical,
    /// The old one fades, the new one appears.
    Fade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WindowTransitionStyle {
    None,
    Fade,
    Slide,
    Scale,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum MonitorSelector {
    /// The primary display.
    #[default]
    Primary,
    /// A display by its place among the displays, from 0.
    Index(usize),
    /// A display by its name (its connector, `DP-1`, where it has one).
    Name(String),
    /// Every display. For a workspace: each display has one of its own
    /// by this name. For a scratchpad: the display that is in use.
    Any,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(default)]
pub struct ReservedArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ReservedArea {
    pub fn apply_to(self, rect: Rect) -> Rect {
        let left = self.left.max(0).min(rect.width.saturating_sub(1));
        let top = self.top.max(0).min(rect.height.saturating_sub(1));
        let remaining_width = (rect.width - left).max(1);
        let remaining_height = (rect.height - top).max(1);
        let right = self.right.max(0).min(remaining_width.saturating_sub(1));
        let bottom = self.bottom.max(0).min(remaining_height.saturating_sub(1));
        Rect::new(
            rect.x + left,
            rect.y + top,
            (remaining_width - right).max(1),
            (remaining_height - bottom).max(1),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MonitorProfile {
    pub enabled: bool,
    pub monitor: MonitorSelector,
    pub reserved: ReservedArea,
    /// Remap this monitor to a specific index in the monitor ring after
    /// discovery. Only honored on `Name` selectors, where
    /// the stable display name keys the preference; `None` keeps the default
    /// primary-then-geometry order.
    pub index_preference: Option<usize>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for MonitorProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            monitor: MonitorSelector::Primary,
            reserved: ReservedArea::default(),
            index_preference: None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
pub enum ScratchpadPosition {
    Top,
    Bottom,
    #[default]
    Center,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
#[derive(Default)]
pub struct LaunchProfile {
    pub program: String,
    pub args: Vec<String>,
    pub working_directory: Option<String>,
    pub environment: BTreeMap<String, String>,
    /// Hide the console window for console-subsystem applications on Windows.
    pub create_no_window: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StartupRestartPolicy {
    #[default]
    Never,
    OnFailure,
    Always,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct StartupProfile {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub launch: LaunchProfile,
    pub delay_ms: u32,
    pub restart: StartupRestartPolicy,
    pub restart_delay_ms: u32,
    /// None means unlimited automated restarts.
    pub max_restarts: Option<u32>,
    /// Stop and relaunch this process whenever the configuration is applied.
    pub restart_on_reload: bool,
    /// Terminate a still-running process when it is disabled, removed, or the WM exits.
    pub terminate_on_exit: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for StartupProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            id: "terminal".to_string(),
            name: "Terminal".to_string(),
            enabled: true,
            launch: LaunchProfile {
                program: "wt.exe".to_string(),
                ..LaunchProfile::default()
            },
            delay_ms: 0,
            restart: StartupRestartPolicy::Never,
            restart_delay_ms: 1_000,
            max_restarts: Some(3),
            restart_on_reload: false,
            terminate_on_exit: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ScratchpadProfile {
    pub id: String,
    pub enabled: bool,
    pub match_kind: MatchKind,
    pub match_strategy: MatchStrategy,
    pub pattern: String,
    pub case_sensitive: bool,
    pub launch: Option<LaunchProfile>,
    /// `Any` follows the active monitor at toggle time.
    pub monitor: MonitorSelector,
    pub width_percent: u8,
    pub height_percent: u8,
    pub position: ScratchpadPosition,
    pub hide_on_focus_loss: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for ScratchpadProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            id: "terminal".to_string(),
            enabled: true,
            match_kind: MatchKind::Exe,
            match_strategy: MatchStrategy::Contains,
            pattern: "WindowsTerminal.exe".to_string(),
            case_sensitive: false,
            launch: Some(LaunchProfile {
                program: "wt.exe".to_string(),
                ..LaunchProfile::default()
            }),
            monitor: MonitorSelector::Any,
            width_percent: 78,
            height_percent: 62,
            position: ScratchpadPosition::Top,
            hide_on_focus_loss: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WorkspaceProfile {
    pub enabled: bool,
    /// What the workspace is known by to everything that names it: the
    /// keys that show it, window rules, the session that is restored. It
    /// does not change when the workspace is given another title, so
    /// nothing that names it has to follow.
    pub name: String,
    /// What is shown of it (its tab on the panel, the overview, the
    /// studio), where that is something else than its name. A workspace
    /// is renamed by giving it a title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The display it is on. `Any`: every display has a workspace of its
    /// own by this name (the keys that show it show the one of the display
    /// in use). A display can have an entry of its own for a workspace
    /// that every display has (the same `name`, this display as
    /// `monitor`): on that display the entry of its own counts, whole,
    /// and the one for every display does not. So a display can call the
    /// workspace something else, lay it out another way, or (with
    /// `enabled` off) not have it.
    pub monitor: MonitorSelector,
    /// Its layout; not given: `desktop.layouts.layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutType>,
    pub default: bool,
    pub persistent: bool,
    /// Structured command launched whenever this profile is materialized as an
    /// empty workspace through a workspace switch.
    pub on_created_empty: Option<LaunchProfile>,
    /// Per-edge offset applied to this workspace's work area after the
    /// monitor reservations and the global work-area offset.
    pub work_area_offset: ReservedArea,
    /// The gaps and the layouts' settings this workspace has of its own
    /// (`gaps_in`, `master_ratio`, `sizes`, ...): each that is given
    /// overrides `desktop.layouts`; the others come from there, from the
    /// section of the layout the workspace has.
    #[serde(flatten)]
    pub overrides: LayoutOverrides,
    pub appearance_override: bool,
    pub border_enabled: bool,
    pub border_width: i32,
    pub border_offset: i32,
    pub border_style: BorderStyle,
    pub active_border_color: (u8, u8, u8),
    pub inactive_border_color: (u8, u8, u8),
    pub active_border_alpha: u8,
    pub inactive_border_alpha: u8,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for WorkspaceProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            title: None,
            enabled: true,
            name: "Workspace".to_string(),
            // Every display has the workspace, each its own: a display
            // beside the primary one is not left with a single workspace
            // while every name the keys know is on the primary. A
            // workspace meant for one display names it.
            monitor: MonitorSelector::Any,
            layout: None,
            default: false,
            persistent: true,
            on_created_empty: None,
            work_area_offset: ReservedArea::default(),
            overrides: LayoutOverrides::default(),
            appearance_override: true,
            border_enabled: true,
            border_width: 4,
            border_offset: -1,
            border_style: BorderStyle::Rounded,
            active_border_color: (0, 170, 255),
            inactive_border_color: (70, 80, 95),
            active_border_alpha: 255,
            inactive_border_alpha: 180,
        }
    }
}

/// The gaps, shares and sizes of a place of the configuration that has
/// layout settings (`desktop.layouts`, a workspace's own), each by its
/// name under that place, to be held to the same bounds.
#[derive(Default)]
struct LayoutChecks {
    gaps: Vec<(String, i32)>,
    ratios: Vec<(String, f32)>,
    counts: Vec<(String, usize)>,
    widths: Vec<(String, f32)>,
    places: Vec<(String, Vec<f32>)>,
    splits: Vec<(String, f32)>,
    /// Space: how near edges meet.
    snap: Option<i32>,
}

impl LayoutChecks {
    fn of_defaults(defaults: &LayoutDefaults) -> Self {
        let named = |name: &str| name.to_string();
        Self {
            gaps: vec![
                (named("gaps_in"), defaults.gaps_in),
                (named("gaps_out"), defaults.gaps_out),
            ],
            ratios: vec![
                (named("master.ratio"), defaults.master.ratio),
                (named("centered.ratio"), defaults.centered.ratio),
                (named("ultrawide.ratio"), defaults.ultrawide.ratio),
                (named("dwindle.ratio"), defaults.dwindle.ratio),
            ],
            counts: vec![
                (named("master.count"), defaults.master.count),
                (named("centered.count"), defaults.centered.count),
            ],
            widths: vec![(
                named("scrolling.column_width"),
                defaults.scrolling.column_width,
            )],
            places: vec![
                (named("columns.by_place"), defaults.columns.by_place.clone()),
                (named("rows.by_place"), defaults.rows.by_place.clone()),
                (
                    named("scrolling.by_place"),
                    defaults.scrolling.by_place.clone(),
                ),
            ],
            splits: [
                ("bsp.split", defaults.bsp.split),
                ("spiral.split", defaults.spiral.split),
            ]
            .into_iter()
            .filter_map(|(name, split)| Some((named(name), split?)))
            .collect(),
            snap: Some(defaults.space.snap),
        }
    }

    fn check(&self, path: &str, issues: &mut Vec<ConfigIssue>) {
        // Room between and around the windows: nothing less than none,
        // and nothing that leaves the windows no room at all.
        for (name, gap) in &self.gaps {
            if !(0..=500).contains(gap) {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    "A gap must be between 0 and 500 pixels",
                ));
            }
        }
        for (name, ratio) in &self.ratios {
            if !(0.1..=0.9).contains(ratio) {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    "Master ratio must be between 0.1 and 0.9",
                ));
            }
        }
        for (name, count) in &self.counts {
            if !(1..=8).contains(count) {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    "Master count must be between 1 and 8",
                ));
            }
        }
        let (least, most) = WindowSizes::RANGE;
        let sized = |share: f32| share.is_finite() && (least..=most).contains(&share);
        for (name, width) in &self.widths {
            if !sized(*width) {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    "A column's width must be between 0.1 and 1.0 of the display",
                ));
            }
        }
        for (name, places) in &self.places {
            if places.len() > WindowSizes::MOST_PLACES {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    format!(
                        "No more than {} places can be given a size of their own",
                        WindowSizes::MOST_PLACES
                    ),
                ));
            }
            for (place, share) in places.iter().enumerate() {
                if !sized(*share) {
                    issues.push(ConfigIssue::error(
                        format!("{path}.{name}.{place}"),
                        "A window's size must be between 0.1 and 1.0 of the display",
                    ));
                }
            }
        }
        let most = crate::layout::SpaceDefaults::FURTHEST_SNAP;
        if self.snap.is_some_and(|snap| !(0..=most).contains(&snap)) {
            issues.push(ConfigIssue::error(
                format!("{path}.space.snap"),
                format!("Edges meet from 0 to {most} pixels away"),
            ));
        }
        let (least, most) = WindowSizes::SPLIT_RANGE;
        for (name, split) in &self.splits {
            if !(split.is_finite() && (least..=most).contains(split)) {
                issues.push(ConfigIssue::error(
                    format!("{path}.{name}"),
                    "The share kept at a split must be between 0.1 and 0.9",
                ));
            }
        }
    }
}

impl WorkspaceProfile {
    /// The layout it has: its own, or the one every workspace has.
    pub fn layout_in(&self, defaults: &crate::layout::LayoutDefaults) -> LayoutType {
        self.layout.unwrap_or(defaults.layout)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct BindingProfile {
    pub name: String,
    pub enabled: bool,
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Super key (the Windows key on Windows). Written as `super`;
    /// `win` is accepted when loading older files.
    #[serde(rename = "super", alias = "win")]
    pub win: bool,
    pub device: BindingDevice,
    pub trigger: BindingTrigger,
    pub submap: String,
    /// Consume the matching input instead of passing it to the focused app.
    pub consume: bool,
    pub long_press_ms: u32,
    pub command: DispatchCommand,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl BindingProfile {
    /// (By the key's one name: `RETURN` and `ENTER` are one key, and two
    /// bindings on it are two bindings on one key.)
    pub fn normalized_key(&self) -> String {
        crate::keys::canonical_key_name(&self.key)
    }

    pub fn normalized_submap(&self) -> String {
        self.submap.trim().to_ascii_lowercase()
    }

    pub fn chord_key(&self) -> String {
        format!("{:?}:{}", self.trigger, self.input_key())
    }

    pub fn input_key(&self) -> String {
        format!(
            "{:?}:{}:{}:{}:{}:{}:{}",
            self.device,
            self.normalized_submap(),
            self.ctrl,
            self.alt,
            self.shift,
            self.win,
            self.normalized_key()
        )
    }
}

impl Default for BindingProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            name: "New binding".to_string(),
            enabled: true,
            key: String::new(),
            ctrl: false,
            alt: false,
            shift: false,
            win: true,
            device: BindingDevice::Keyboard,
            trigger: BindingTrigger::Press,
            submap: "default".to_string(),
            consume: true,
            long_press_ms: 500,
            command: DispatchCommand::FocusNext,
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BindingDevice {
    #[default]
    Keyboard,
    Mouse,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BindingTrigger {
    #[default]
    Press,
    Release,
    Repeat,
    LongPress,
}

/// The key gevrek's bindings are held with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainKey {
    /// The Windows key.
    #[default]
    Super,
    Alt,
}

impl MainKey {
    /// The keys a binding lies on, where the system or most programs
    /// use those themselves (held: Super, Alt, Ctrl, Shift): a binding
    /// there takes them away from what a person knows them to do.
    pub fn taken_by_others(held: (bool, bool, bool, bool), key: &str) -> Option<&'static str> {
        let key = key.trim().to_ascii_uppercase();
        match (held, key.as_str()) {
            // (Not Alt+Tab: gevrek's own switcher is on it on purpose,
            // where the system's would be.)
            ((false, true, false, false), "F4") => Some("Alt+F4"),
            ((false, true, false, false), "SPACE") => Some("Alt+Space"),
            ((false, true, false, false), "ESCAPE" | "ESC") => Some("Alt+Escape"),
            ((false, true, false, false), "ENTER" | "RETURN") => Some("Alt+Enter"),
            ((false, true, true, false), "DELETE" | "DEL") => Some("Ctrl+Alt+Delete"),
            ((true, false, false, false), "L") => Some("Super+L"),
            _ => None,
        }
    }
}

/// A corner of a display.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ScreenCorner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// What one corner of the displays does when the pointer is put into it.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct HotCorner {
    pub corner: ScreenCorner,
    pub enabled: bool,
    pub command: DispatchCommand,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for HotCorner {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            corner: ScreenCorner::TopLeft,
            enabled: true,
            command: DispatchCommand::ToggleExpose,
        }
    }
}

/// Hot corners: the pointer, put into a corner of a display and left
/// there for a moment, runs that corner's command. Every display has its
/// corners. Unless said otherwise there is one: the top left corner shows
/// the overview of the workspace's windows.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct HotCornersProfile {
    pub enabled: bool,
    /// How long the pointer has to stay in the corner, in milliseconds
    /// (up to 5000), so that one it only passes through does nothing.
    pub delay_ms: u32,
    /// How far from the very corner still counts, in pixels (1 to 64).
    pub size: u32,
    pub corners: Vec<HotCorner>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for HotCornersProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            delay_ms: 250,
            size: 4,
            corners: vec![HotCorner::default()],
        }
    }
}

impl HotCornersProfile {
    /// Whether the pointer has to be watched at all.
    pub fn watched(&self) -> bool {
        self.enabled && self.corners.iter().any(|corner| corner.enabled)
    }

    /// How long the pointer has to stay, in milliseconds, within bounds.
    pub fn delay(&self) -> u64 {
        u64::from(self.delay_ms.min(5000))
    }

    /// How far from the corner counts, in pixels, within bounds.
    pub fn reach(&self) -> i32 {
        self.size.clamp(1, 64) as i32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GestureSettings {
    pub enabled: bool,
    /// End an incomplete gesture after this many milliseconds without a frame.
    pub idle_timeout_ms: u32,
    /// Dominant-axis ratio required before direction is locked.
    pub axis_lock_ratio: f32,
    /// A sideways swipe with this many fingers moves the view along the
    /// strip of the scrolling layout, following the fingers (where the
    /// display under the pointer shows one; it comes before the profiles
    /// there). 0: no swipe does.
    pub scroll_fingers: u8,
    pub profiles: Vec<GestureProfile>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for GestureSettings {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            idle_timeout_ms: 350,
            axis_lock_ratio: 1.25,
            scroll_fingers: 3,
            profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GestureProfile {
    pub name: String,
    pub enabled: bool,
    pub fingers: u8,
    pub direction: GestureDirection,
    /// Required centroid travel as a percentage of the touchpad's logical range.
    pub distance_percent: f32,
    pub command: DispatchCommand,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for GestureProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            name: "New gesture".to_string(),
            enabled: true,
            fingers: 3,
            direction: GestureDirection::Left,
            distance_percent: 18.0,
            command: DispatchCommand::SwitchWorkspaceSelector {
                selector: WorkspaceSelector::Next,
            },
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GestureDirection {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

impl GestureDirection {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Up => "Up",
            Self::Down => "Down",
        }
    }

    pub fn config_name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
pub enum PredicateMode {
    #[default]
    All,
    Any,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct RulePredicate {
    pub kind: MatchKind,
    pub strategy: MatchStrategy,
    pub value: String,
    pub negate: bool,
    pub case_sensitive: bool,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for RulePredicate {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            kind: MatchKind::Class,
            strategy: MatchStrategy::Regex,
            value: ".*".to_string(),
            negate: false,
            case_sensitive: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum RuleMeasure {
    /// A device-independent pixel value.
    Pixels(i32),
    /// An integer percentage of the current monitor work area.
    Percent(i32),
}

impl RuleMeasure {
    pub fn resolve(&self, reference: i32) -> i32 {
        match self {
            Self::Pixels(value) => *value,
            Self::Percent(value) => ((i64::from(reference) * i64::from(*value)) / 100) as i32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum RuleColor {
    Default,
    Hidden,
    Rgb { r: u8, g: u8, b: u8 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(remote = "Self")]
pub enum RuleEffect {
    /// Something this version does not know (written by a newer gevrek, or
    /// mistyped): kept as it was read and written back unchanged. It does
    /// nothing when run; `validate` reports it.
    #[serde(skip)]
    Unknown(serde_json::Value),
    Float,
    Tile,
    Ignore,
    Manage,
    MoveToWorkspace {
        monitor_index: Option<usize>,
        workspace_index: usize,
    },
    AlwaysOnTop(bool),
    /// Prevent this window from taking focus when it first appears.
    NoInitialFocus(bool),
    /// Prevent this window from receiving focus at all.
    NoFocus(bool),
    /// Exclude this window from focus-follows-mouse while retaining explicit focus.
    NoFollowMouse(bool),
    /// Keep focus on this window while it remains visible.
    StayFocused(bool),
    /// Keep this window out of the pictures other programs take of the
    /// screen, screenshots and sharing alike; it is not given by itself
    /// either. (Linux. On Windows and macOS only a program can keep its
    /// own windows out.)
    HideFromCapture(bool),
    /// Remember and restore the floating size for matching future windows.
    PersistentSize(bool),
    Opacity(u8),
    /// Opt this window in to or out of inactive-window dimming.
    DimInactive(bool),
    /// Enable or disable the Windows compositor shadow for this window.
    Shadow(bool),
    /// Position relative to the current monitor work area's top-left corner.
    Move {
        x: RuleMeasure,
        y: RuleMeasure,
    },
    Resize {
        width: RuleMeasure,
        height: RuleMeasure,
    },
    /// Clamp a floating window to at least this size.
    MinSize {
        width: RuleMeasure,
        height: RuleMeasure,
    },
    /// Clamp a floating window to at most this size.
    MaxSize {
        width: RuleMeasure,
        height: RuleMeasure,
    },
    /// Preserve the floating window's aspect ratio during resize.
    KeepAspectRatio(bool),
    /// Center the window in its current monitor work area after resizing.
    Center,
    Maximize,
    Fullscreen,
    BorderColor(RuleColor),
    CaptionColor(RuleColor),
    Backdrop(SystemBackdrop),
    Corners(WindowCorner),
    AddTag(String),
    RemoveTag(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WindowRuleProfile {
    pub name: String,
    pub enabled: bool,
    /// Re-evaluate this rule when title, state, workspace, or tags change.
    pub dynamic: bool,
    pub mode: PredicateMode,
    pub predicates: Vec<RulePredicate>,
    pub effects: Vec<RuleEffect>,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for WindowRuleProfile {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            name: "New rule".to_string(),
            enabled: true,
            dynamic: true,
            mode: PredicateMode::All,
            predicates: vec![RulePredicate::default()],
            effects: vec![RuleEffect::Float],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum ConfigIssueSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConfigIssue {
    pub path: String,
    pub message: String,
    pub severity: ConfigIssueSeverity,
}

impl ConfigIssue {
    pub fn error(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            severity: ConfigIssueSeverity::Error,
        }
    }

    /// Something to know about that does not stop the configuration from
    /// being saved or applied.
    pub fn warning(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            severity: ConfigIssueSeverity::Warning,
        }
    }
}

/// A short, one-line form of a value this version does not know, for a
/// message.
pub(crate) fn unknown_summary(raw: &serde_json::Value) -> String {
    let text = raw.to_string();
    if text.chars().count() > 80 {
        format!("{}...", text.chars().take(77).collect::<String>())
    } else {
        text
    }
}

trait MatchKindExt {
    fn is_boolean_property(&self) -> bool;
}

impl MatchKindExt for MatchKind {
    fn is_boolean_property(&self) -> bool {
        matches!(
            self,
            MatchKind::HasParent
                | MatchKind::IsVisible
                | MatchKind::IsToolWindow
                | MatchKind::IsNoActivate
                | MatchKind::HasOwner
                | MatchKind::IsCloaked
                | MatchKind::IsLayered
                | MatchKind::IsShared
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_on_screen_display_shows_the_volume_unless_it_is_said_not_to() {
        let shell = |text: &str| -> ShellConfig { serde_json::from_str(text).expect("a shell") };
        assert!(shell("{}").osd.volume);
        assert!(shell(r#"{"osd": {}}"#).osd.volume);
        assert!(!shell(r#"{"osd": {"volume": false}}"#).osd.volume);
        // A file from before the setting had its place kept it among the
        // keys nobody knew: it is read into its place, and stays there.
        let read = shell(r#"{"osd": {"volume": false, "later": 1}}"#);
        assert!(read.extra.0.is_empty());
        let written = serde_json::to_value(&read).unwrap();
        assert_eq!(written["osd"]["volume"], false);
        assert_eq!(written["osd"]["later"], 1);
    }

    #[test]
    fn a_module_put_down_onto_another_stands_after_it_in_its_group() {
        use PanelModule::{Clock, Launcher, Layout, Separator, Sound, Title, Workspaces};
        let panel = || PanelProfile {
            left: vec![Launcher, Workspaces, Layout, Title],
            centre: Vec::new(),
            right: vec![Sound, Separator, Clock],
            ..Default::default()
        };
        let names = |panel: &PanelProfile| -> Vec<Vec<String>> {
            panel
                .groups
                .iter()
                .map(|group| group.modules.clone())
                .collect()
        };
        // Onto one in no group: a new group of the two, it after that one.
        let mut grouped = panel();
        assert!(grouped.group_onto((0, 0), (0, 2)));
        assert_eq!(grouped.left, [Workspaces, Layout, Launcher, Title]);
        assert_eq!(names(&grouped), [["layout", "launcher"]]);
        // Onto one of a group from another side: after it, in its group.
        assert!(grouped.group_onto((2, 2), (0, 1)));
        assert_eq!(grouped.left, [Workspaces, Layout, Clock, Launcher, Title]);
        assert_eq!(grouped.right, [Sound, Separator]);
        assert_eq!(names(&grouped), [["layout", "clock", "launcher"]]);
        // Within its own group: only its place there changes, and the
        // group keeps what it is (it folds).
        grouped.groups[0].fold = true;
        assert!(grouped.group_onto((0, 1), (0, 3)));
        assert_eq!(names(&grouped), [["clock", "launcher", "layout"]]);
        assert!(grouped.groups[0].fold);
        // Out of one group into another.
        assert!(grouped.group_onto((0, 0), (2, 0)));
        assert_eq!(
            names(&grouped),
            [
                vec!["clock", "launcher", "layout"],
                vec!["sound", "workspaces"]
            ]
        );
        // A line is grouped with nothing, nor anything with it; nor with
        // itself.
        let mut same = panel();
        assert!(!same.group_onto((2, 1), (2, 0)));
        assert!(!same.group_onto((2, 0), (2, 1)));
        assert!(!same.group_onto((2, 0), (2, 0)));
        assert!(!same.group_onto((0, 9), (2, 0)));
        assert_eq!(same, panel());
    }

    #[test]
    fn a_group_has_two_modules_each_in_it_once_and_no_gaps_or_lines() {
        let mut shell = ShellConfig::default();
        let mut panel = PanelProfile::default();
        let group = |names: &[&str]| PanelGroup {
            modules: names.iter().map(|name| name.to_string()).collect(),
            ..PanelGroup::default()
        };
        panel.groups = vec![
            group(&["clock"]),
            group(&["sound", "spacer", "sound"]),
            group(&["battery", "clock#2"]),
            PanelGroup {
                capsule: Some(PanelCapsule {
                    padding: 99,
                    ..PanelCapsule::default()
                }),
                ..group(&["battery", "network"])
            },
        ];
        shell.panels = vec![panel];
        let problems: Vec<String> = shell.problems().into_iter().map(|(at, _)| at).collect();
        let at = "desktop.shell.panels[0].groups";
        assert_eq!(
            problems,
            [
                format!("{at}[0].modules"),
                format!("{at}[1].modules[1]"),
                format!("{at}[1].modules[2]"),
                format!("{at}[3].capsule"),
                format!("{at}[3].modules[0]"),
            ]
        );
    }

    #[test]
    fn a_module_is_taken_from_one_place_of_a_panel_and_put_down_at_another() {
        use PanelModule::{Clock, Launcher, Layout, Sound, Title, Workspaces};
        let panel = || PanelProfile {
            left: vec![Launcher, Workspaces, Layout, Title],
            centre: Vec::new(),
            right: vec![Sound, Clock],
            ..Default::default()
        };
        // Within its side: before the one it is put down on.
        let mut moved = panel();
        assert!(moved.move_module((0, 3), (0, 1)));
        assert_eq!(moved.left, [Launcher, Title, Workspaces, Layout]);
        let mut moved = panel();
        assert!(moved.move_module((0, 0), (0, 3)));
        assert_eq!(moved.left, [Workspaces, Layout, Launcher, Title]);
        // To another side, and to a side's end.
        let mut moved = panel();
        assert!(moved.move_module((0, 3), (1, 0)));
        assert_eq!(moved.centre, [Title]);
        assert_eq!(moved.left.len(), 3);
        assert!(moved.move_module((2, 0), (0, 99)));
        assert_eq!(moved.left, [Launcher, Workspaces, Layout, Sound]);
        assert_eq!(moved.right, [Clock]);
        // Put down where it stands, or taken from where nothing is:
        // nothing stands elsewhere.
        let mut same = panel();
        assert!(!same.move_module((0, 1), (0, 1)));
        assert!(!same.move_module((0, 1), (0, 2)));
        assert!(!same.move_module((1, 0), (0, 0)));
        assert!(!same.move_module((3, 0), (0, 0)));
        assert_eq!(same, panel());
        // Taken elsewhere, it is out of its group.
        let mut grouped = panel();
        grouped.groups = vec![PanelGroup {
            modules: vec!["sound".into(), "clock".into()],
            ..PanelGroup::default()
        }];
        assert!(grouped.move_module((2, 1), (0, 0)));
        assert!(grouped.groups.is_empty(), "a group of one is none");
    }

    #[test]
    fn a_panel_is_on_the_displays_it_means() {
        let display = |name: &str, primary: bool| DisplayRef {
            names: vec![name.to_string()],
            index: None,
            primary,
        };
        let everywhere = PanelProfile {
            not_on: vec!["hdmi-a-1".to_string()],
            ..Default::default()
        };
        assert!(everywhere.is_on(&display("DP-2", false)));
        assert!(!everywhere.is_on(&display("HDMI-A-1", true)));
        let primary = PanelProfile {
            on: PanelOn::Primary,
            ..Default::default()
        };
        assert!(primary.is_on(&display("DP-2", true)));
        assert!(!primary.is_on(&display("DP-3", false)));
        let named = PanelProfile {
            on: PanelOn::Only,
            only_on: vec!["dp-3".to_string()],
            ..Default::default()
        };
        assert!(named.is_on(&display("DP-3", false)));
        assert!(!named.is_on(&display("DP-2", true)));
        // Switched off: on none.
        let off = PanelProfile {
            enabled: false,
            ..Default::default()
        };
        assert!(!off.is_on(&display("DP-2", true)));
    }

    #[test]
    fn panels_are_added_and_taken_away_by_their_ids() {
        let mut shell = ShellConfig::default();
        assert_eq!(shell.panels.len(), 1);
        assert_eq!(shell.panels[0].id, "main");
        // A second with the same id gets one of its own.
        let id = shell.add_panel(PanelProfile::default());
        assert_eq!(id, "main-2");
        let id = shell.add_panel(PanelProfile {
            id: "Side Rail!".to_string(),
            edge: PanelEdge::Left,
            ..Default::default()
        });
        assert_eq!(id, "side-rail");
        assert!(shell.problems().is_empty(), "{:?}", shell.problems());
        assert_eq!(
            shell.panel_of("SIDE-RAIL").map(|panel| panel.edge),
            Some(PanelEdge::Left)
        );
        assert!(shell.remove_panel("main-2"));
        assert!(!shell.remove_panel("main-2"));
        assert_eq!(shell.panels.len(), 2);
        // None at all is no panel, and `panel_mut` puts one there.
        shell.panels.clear();
        assert!(shell.panel().is_none());
        shell.panel_mut().height = 30;
        assert_eq!(shell.panels.len(), 1);
    }

    #[test]
    fn what_is_wrong_with_the_panels_is_said() {
        let mut shell = ShellConfig::default();
        shell.panels.push(PanelProfile::default());
        shell.panels.push(PanelProfile {
            id: "Not An Id".to_string(),
            ..Default::default()
        });
        shell.panels.push(PanelProfile {
            id: "named".to_string(),
            on: PanelOn::Only,
            ..Default::default()
        });
        let problems = shell.problems();
        let paths: Vec<&str> = problems.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "desktop.shell.panels[1].id",
                "desktop.shell.panels[2].id",
                "desktop.shell.panels[3].only_on"
            ],
            "{problems:?}"
        );
    }

    #[test]
    fn a_room_is_kept_only_for_a_panel_that_is_always_there() {
        let panel = PanelProfile::default();
        assert_eq!(panel.reserved(), 42);
        for other in [
            PanelProfile {
                floating: true,
                ..Default::default()
            },
            PanelProfile {
                hide: PanelHide::Always,
                ..Default::default()
            },
            PanelProfile {
                hide: PanelHide::Covered,
                ..Default::default()
            },
            PanelProfile {
                enabled: false,
                ..Default::default()
            },
        ] {
            assert_eq!(other.reserved(), 0);
        }
    }

    #[test]
    fn defaults_are_valid_and_backward_safe() {
        assert!(DesktopConfig::default().validate().is_empty());
    }

    #[test]
    fn unsupported_border_styles_fail_validation_loudly() {
        for style in [
            BorderStyle::Glow,
            BorderStyle::Shadow,
            BorderStyle::Gradient,
            BorderStyle::Native,
        ] {
            let mut config = DesktopConfig::default();
            config.appearance.border_style = style;
            let issue = config
                .validate()
                .into_iter()
                .find(|issue| issue.path == "desktop.appearance.border_style")
                .unwrap_or_else(|| panic!("{style:?} should fail validation"));
            assert!(
                issue.message.contains("Square, Rounded, Double, Dashed"),
                "error should name the supported styles: {}",
                issue.message
            );
        }
    }

    #[test]
    fn supported_border_styles_pass_validation() {
        for style in [
            BorderStyle::Square,
            BorderStyle::Rounded,
            BorderStyle::Double,
            BorderStyle::Dashed,
        ] {
            let mut config = DesktopConfig::default();
            config.appearance.border_style = style;
            assert!(config.validate().is_empty(), "{style:?} should be valid");
        }
    }

    #[test]
    fn workspace_border_style_validated_only_when_overriding_appearance() {
        let mut config = DesktopConfig::default();
        config.workspaces.push(WorkspaceProfile {
            border_style: BorderStyle::Gradient,
            appearance_override: true,
            ..WorkspaceProfile::default()
        });
        assert!(config
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.workspaces[0].border_style"));

        // Without an appearance override the workspace value is inert; the
        // global appearance style applies instead.
        config.workspaces[0].appearance_override = false;
        assert!(config.validate().is_empty());
    }

    #[test]
    fn targeted_focus_bindings_require_a_usable_selector() {
        let mut config = DesktopConfig {
            bindings: vec![BindingProfile {
                key: "F".to_string(),
                command: DispatchCommand::FocusWindow {
                    selector: WindowSelector::Tag(String::new()),
                },
                ..BindingProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(config
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.bindings[0].command"));

        config.bindings[0].command = DispatchCommand::FocusWindow {
            selector: WindowSelector::Tag("communication".to_string()),
        };
        assert!(config.validate().is_empty());
    }

    #[test]
    fn detects_binding_conflicts_and_invalid_rules() {
        let binding = BindingProfile {
            key: "K".to_string(),
            ..BindingProfile::default()
        };
        let mut config = DesktopConfig {
            bindings: vec![binding.clone(), binding],
            window_rules: vec![WindowRuleProfile {
                predicates: Vec::new(),
                effects: Vec::new(),
                ..WindowRuleProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert_eq!(
            config
                .validate()
                .iter()
                .filter(|issue| issue.severity == ConfigIssueSeverity::Error)
                .count(),
            3
        );

        config.bindings[1].key = "J".to_string();
        config.window_rules[0].enabled = false;
        assert!(config.validate().is_empty());
    }

    #[test]
    fn advanced_bindings_round_trip_and_validate_by_trigger_and_submap() {
        let enter = BindingProfile {
            key: "R".to_string(),
            command: DispatchCommand::SetBindingSubmap {
                name: "resize".to_string(),
            },
            ..BindingProfile::default()
        };
        let press = BindingProfile {
            name: "Move immediately".to_string(),
            key: "H".to_string(),
            win: false,
            submap: "resize".to_string(),
            trigger: BindingTrigger::Press,
            command: DispatchCommand::MoveActive {
                delta_x: -20,
                delta_y: 0,
            },
            ..BindingProfile::default()
        };
        let repeat = BindingProfile {
            name: "Keep moving".to_string(),
            trigger: BindingTrigger::Repeat,
            ..press.clone()
        };
        let release_mouse = BindingProfile {
            name: "Release mouse button".to_string(),
            key: "X1".to_string(),
            win: false,
            device: BindingDevice::Mouse,
            trigger: BindingTrigger::Release,
            consume: false,
            command: DispatchCommand::ToggleExpose,
            ..BindingProfile::default()
        };
        let config = DesktopConfig {
            bindings: vec![enter, press, repeat, release_mouse],
            ..DesktopConfig::default()
        };
        assert!(config.validate().is_empty(), "{:?}", config.validate());

        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.bindings[2].trigger, BindingTrigger::Repeat);
        assert_eq!(decoded.bindings[3].device, BindingDevice::Mouse);
        assert!(!decoded.bindings[3].consume);

        let invalid_wheel = DesktopConfig {
            bindings: vec![BindingProfile {
                key: "WHEEL_UP".to_string(),
                device: BindingDevice::Mouse,
                trigger: BindingTrigger::Release,
                ..BindingProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(invalid_wheel.validate().iter().any(|issue| {
            issue.path == "desktop.bindings[0].trigger"
                && issue.severity == ConfigIssueSeverity::Error
        }));
    }

    #[test]
    fn rejects_empty_named_workspace_selectors() {
        let config = DesktopConfig {
            bindings: vec![BindingProfile {
                key: "1".to_string(),
                command: DispatchCommand::SwitchWorkspaceSelector {
                    selector: WorkspaceSelector::Name(" ".to_string()),
                },
                ..BindingProfile::default()
            }],
            ..DesktopConfig::default()
        };

        assert!(config.validate().iter().any(|issue| {
            issue.path == "desktop.bindings[0].command.selector"
                && issue.severity == ConfigIssueSeverity::Error
        }));
    }

    #[test]
    fn older_configuration_gets_current_profile_defaults() {
        let config: DesktopConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
        assert_eq!(config.schema_version, 1);
        assert_eq!(config.appearance.window_opacity, 255);
        assert!(!config.appearance.dim_inactive);
        assert_eq!(config.appearance.inactive_window_opacity, 220);
        assert_eq!(config.platform.windows.shadow, ShadowPolicy::Default);
        assert_eq!(config.animations.layout.duration_ms, 180);
        assert_eq!(config.animations.workspace.duration_ms, 240);
        assert_eq!(config.animations.border.duration_ms, 140);
        assert_eq!(config.animations.window.duration_ms, 220);
        assert!(config.validate().is_empty());
    }

    #[test]
    fn the_main_key_of_the_bindings_is_changed_and_changed_back() {
        let binding = |name: &str, key: &str, held: (bool, bool, bool, bool)| BindingProfile {
            name: name.to_string(),
            key: key.to_string(),
            win: held.0,
            alt: held.1,
            ctrl: held.2,
            shift: held.3,
            ..BindingProfile::default()
        };
        let mut desktop = DesktopConfig {
            bindings: vec![
                binding("close", "Q", (true, false, false, false)),
                binding("terminal", "T", (true, false, false, false)),
                binding("fullscreen", "ENTER", (true, false, false, false)),
                binding("switcher", "TAB", (false, true, false, false)),
                binding("both", "X", (true, true, false, false)),
                binding("plain", "F9", (false, false, true, false)),
            ],
            ..DesktopConfig::default()
        };
        let before: Vec<(bool, bool, bool, bool)> = desktop
            .bindings
            .iter()
            .map(|binding| (binding.win, binding.alt, binding.ctrl, binding.shift))
            .collect();
        let held = |desktop: &DesktopConfig| -> Vec<(bool, bool, bool, bool)> {
            desktop
                .bindings
                .iter()
                .map(|binding| (binding.win, binding.alt, binding.ctrl, binding.shift))
                .collect()
        };
        assert_eq!(desktop.main_key(), MainKey::Super);
        // Already so: nothing changes, and nothing of the system's is taken.
        assert!(desktop.set_main_key(MainKey::Super).is_empty());
        assert_eq!(held(&desktop), before);

        // To Alt: the two keys change places in every binding; the other
        // keys stay. What then lies on keys of the system's is told.
        let taken = desktop.set_main_key(MainKey::Alt);
        assert_eq!(desktop.main_key(), MainKey::Alt);
        assert_eq!(
            held(&desktop),
            [
                (false, true, false, false),
                (false, true, false, false),
                (false, true, false, false),
                (true, false, false, false),
                (true, true, false, false),
                (false, false, true, false),
            ]
        );
        assert_eq!(taken, [("fullscreen".to_string(), "Alt+Enter".to_string())]);
        // No two bindings that were apart are on the same keys now.
        let chords: HashSet<((bool, bool, bool, bool), String)> = held(&desktop)
            .into_iter()
            .zip(desktop.bindings.iter().map(|binding| binding.key.clone()))
            .collect();
        assert_eq!(chords.len(), desktop.bindings.len());

        // And back: as it was.
        desktop.set_main_key(MainKey::Super);
        assert_eq!(desktop.main_key(), MainKey::Super);
        assert_eq!(held(&desktop), before);
    }

    #[test]
    fn animations_follow_the_display_unless_fps_is_given() {
        let config = DesktopConfig::default();
        assert_eq!(config.animations.fps, None);
        assert_eq!(config.animations.frame_interval_ms(), None);
        assert!(config.validate().is_empty());

        let fast = AnimationProfile {
            fps: Some(144),
            ..AnimationProfile::default()
        };
        assert_eq!(fast.frame_interval_ms(), Some(6));

        for fps in [29, 241] {
            let config = DesktopConfig {
                animations: AnimationProfile {
                    fps: Some(fps),
                    ..AnimationProfile::default()
                },
                ..DesktopConfig::default()
            };
            assert!(config
                .validate()
                .iter()
                .any(|issue| issue.path == "desktop.animations.fps"));
        }
        for fps in [30, 240] {
            let config = DesktopConfig {
                animations: AnimationProfile {
                    fps: Some(fps),
                    ..AnimationProfile::default()
                },
                ..DesktopConfig::default()
            };
            assert!(config.validate().is_empty());
        }
    }

    #[test]
    fn theme_validation_rejects_unknown_palette_and_accent() {
        let config = DesktopConfig::default();
        assert!(config.appearance.theme.palette.is_none());
        assert!(config.validate().is_empty());

        let unknown_palette = DesktopConfig {
            appearance: AppearanceProfile {
                theme: ThemeProfile {
                    palette: Some("dracula".to_string()),
                    accent: None,
                    ..ThemeProfile::default()
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(unknown_palette
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.appearance.theme.palette"));

        let unknown_accent = DesktopConfig {
            appearance: AppearanceProfile {
                theme: ThemeProfile {
                    palette: Some("Ocean".to_string()),
                    accent: Some("red".to_string()),
                    ..ThemeProfile::default()
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(unknown_accent
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.appearance.theme.accent"));

        let valid = DesktopConfig {
            appearance: AppearanceProfile {
                theme: ThemeProfile {
                    palette: Some("gruvbox-dark".to_string()),
                    accent: Some("base0b".to_string()),
                    ..ThemeProfile::default()
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(valid.validate().is_empty());
        let json = serde_json::to_string(&valid).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(
            decoded.appearance.theme.palette.as_deref(),
            Some("gruvbox-dark")
        );
        assert_eq!(decoded.appearance.theme.accent.as_deref(), Some("base0b"));
    }

    #[test]
    fn invisible_borders_size_validated_only_when_enabled() {
        let config = DesktopConfig::default();
        assert!(!config.appearance.invisible_borders.enabled);
        assert!(config.validate().is_empty());

        let invalid = DesktopConfig {
            appearance: AppearanceProfile {
                invisible_borders: InvisibleBordersProfile {
                    enabled: true,
                    size: 0,
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(invalid
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.appearance.invisible_borders.size"));

        let valid = DesktopConfig {
            appearance: AppearanceProfile {
                invisible_borders: InvisibleBordersProfile {
                    enabled: true,
                    size: 12,
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(valid.validate().is_empty());
        let json = serde_json::to_string(&valid).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert!(decoded.appearance.invisible_borders.enabled);
        assert_eq!(decoded.appearance.invisible_borders.size, 12);
    }

    #[test]
    fn monitor_index_preference_requires_a_named_selector_and_round_trips() {
        let valid = DesktopConfig {
            monitors: vec![MonitorProfile {
                monitor: MonitorSelector::Name("DELL U2723QE".to_string()),
                index_preference: Some(1),
                ..MonitorProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(valid.validate().is_empty());
        let json = serde_json::to_string(&valid).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.monitors[0].index_preference, Some(1));

        // Old configs without the field still parse.
        let legacy: MonitorProfile =
            serde_json::from_str(r#"{"monitor": {"Name": "DELL U2723QE"}}"#).unwrap();
        assert_eq!(legacy.index_preference, None);

        for selector in [MonitorSelector::Primary, MonitorSelector::Index(0)] {
            let invalid = DesktopConfig {
                monitors: vec![MonitorProfile {
                    monitor: selector,
                    index_preference: Some(0),
                    ..MonitorProfile::default()
                }],
                ..DesktopConfig::default()
            };
            assert!(invalid
                .validate()
                .iter()
                .any(|issue| issue.path == "desktop.monitors[0].index_preference"));
        }
    }

    #[test]
    fn workspace_profile_container_behaviour_defaults_to_column_and_round_trips() {
        let profile = WorkspaceProfile::default();
        assert_eq!(profile.overrides.window_container_behaviour, None);
        assert_eq!(
            LayoutDefaults::default().window_container_behaviour,
            crate::layout::WindowContainerBehaviour::Column
        );

        let append: WorkspaceProfile =
            serde_json::from_str(r#"{"window_container_behaviour": "append"}"#).unwrap();
        assert_eq!(
            append.overrides.window_container_behaviour,
            Some(crate::layout::WindowContainerBehaviour::Append)
        );
        let json = serde_json::to_string(&append).unwrap();
        assert!(json.contains(r#""window_container_behaviour":"append""#));
    }

    #[test]
    fn work_area_offsets_validate_and_round_trip() {
        let config = DesktopConfig::default();
        assert_eq!(config.work_area_offset, ReservedArea::default());
        assert!(config.validate().is_empty());

        let invalid_global = DesktopConfig {
            work_area_offset: ReservedArea {
                left: -5,
                ..ReservedArea::default()
            },
            ..DesktopConfig::default()
        };
        assert!(invalid_global
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.work_area_offset.left"));

        let invalid_workspace = DesktopConfig {
            workspaces: vec![WorkspaceProfile {
                name: "code".to_string(),
                work_area_offset: ReservedArea {
                    bottom: 20_000,
                    ..ReservedArea::default()
                },
                ..WorkspaceProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(invalid_workspace
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.workspaces[0].work_area_offset.bottom"));

        let valid = DesktopConfig {
            work_area_offset: ReservedArea {
                left: 10,
                top: 20,
                right: 30,
                bottom: 40,
            },
            workspaces: vec![WorkspaceProfile {
                name: "code".to_string(),
                work_area_offset: ReservedArea {
                    left: 1,
                    top: 2,
                    right: 3,
                    bottom: 4,
                },
                ..WorkspaceProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(valid.validate().is_empty());
        let json = serde_json::to_string(&valid).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.work_area_offset.left, 10);
        assert_eq!(decoded.work_area_offset.bottom, 40);
        assert_eq!(decoded.workspaces[0].work_area_offset.right, 3);
    }

    #[test]
    fn stackbar_defaults_off_and_round_trips() {
        let config: DesktopConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
        assert!(!config.appearance.stackbar.enabled);
        assert_eq!(config.appearance.stackbar.height, 30);
        assert!(config.validate().is_empty());

        let config = DesktopConfig {
            appearance: AppearanceProfile {
                stackbar: StackbarProfile {
                    extra: Default::default(),
                    enabled: true,
                    height: 32,
                    background_color: (10, 20, 30),
                    active_text_color: (200, 210, 220),
                    inactive_text_color: (90, 95, 100),
                    font: "Inter".to_string(),
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert!(decoded.validate().is_empty());
        assert!(decoded.appearance.stackbar.enabled);
        assert_eq!(decoded.appearance.stackbar.height, 32);
        assert_eq!(decoded.appearance.stackbar.background_color, (10, 20, 30));
        assert_eq!(
            decoded.appearance.stackbar.active_text_color,
            (200, 210, 220)
        );
        assert_eq!(
            decoded.appearance.stackbar.inactive_text_color,
            (90, 95, 100)
        );
        assert_eq!(decoded.appearance.stackbar.font, "Inter");
    }

    #[test]
    fn stackbar_height_is_validated() {
        for height in [0, 9, 201, -5] {
            let config = DesktopConfig {
                appearance: AppearanceProfile {
                    stackbar: StackbarProfile {
                        height,
                        ..StackbarProfile::default()
                    },
                    ..AppearanceProfile::default()
                },
                ..DesktopConfig::default()
            };
            assert!(
                config.validate().iter().any(|issue| {
                    issue.path == "desktop.appearance.stackbar.height"
                        && issue.severity == ConfigIssueSeverity::Error
                }),
                "height {height} should fail validation"
            );
        }
        for height in [10, 40, 200] {
            let config = DesktopConfig {
                appearance: AppearanceProfile {
                    stackbar: StackbarProfile {
                        height,
                        ..StackbarProfile::default()
                    },
                    ..AppearanceProfile::default()
                },
                ..DesktopConfig::default()
            };
            assert!(
                config.validate().is_empty(),
                "height {height} should pass validation"
            );
        }
    }

    #[test]
    fn focus_effects_and_rule_overrides_round_trip() {
        let config = DesktopConfig {
            appearance: AppearanceProfile {
                dim_inactive: true,
                inactive_window_opacity: 176,
                dim_fullscreen: true,
                ..AppearanceProfile::default()
            },
            platform: crate::platform::PlatformConfig {
                windows: crate::platform::windows::WindowsPlatformConfig {
                    shadow: ShadowPolicy::Enabled,
                    ..Default::default()
                },
                ..Default::default()
            },
            window_rules: vec![WindowRuleProfile {
                effects: vec![
                    RuleEffect::Opacity(210),
                    RuleEffect::DimInactive(false),
                    RuleEffect::Shadow(false),
                ],
                ..WindowRuleProfile::default()
            }],
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

        assert!(decoded.validate().is_empty());
        assert!(decoded.appearance.dim_inactive);
        assert_eq!(decoded.appearance.inactive_window_opacity, 176);
        assert_eq!(decoded.platform.windows.shadow, ShadowPolicy::Enabled);
        assert_eq!(
            decoded.window_rules[0].effects,
            vec![
                RuleEffect::Opacity(210),
                RuleEffect::DimInactive(false),
                RuleEffect::Shadow(false)
            ]
        );
    }

    #[test]
    fn startup_profiles_round_trip_and_bindings_reference_valid_ids() {
        let config = DesktopConfig {
            startup: vec![StartupProfile {
                id: "status-bar".to_string(),
                name: "Status bar".to_string(),
                launch: LaunchProfile {
                    program: "status-bar.exe".to_string(),
                    args: vec!["--compact".to_string()],
                    environment: BTreeMap::from([(
                        "GEVREK_MONITOR".to_string(),
                        "primary".to_string(),
                    )]),
                    create_no_window: true,
                    ..LaunchProfile::default()
                },
                delay_ms: 500,
                restart: StartupRestartPolicy::OnFailure,
                restart_delay_ms: 2_000,
                max_restarts: Some(5),
                restart_on_reload: true,
                terminate_on_exit: true,
                ..StartupProfile::default()
            }],
            bindings: vec![BindingProfile {
                key: "R".to_string(),
                command: DispatchCommand::RestartStartup {
                    id: "status-bar".to_string(),
                },
                ..BindingProfile::default()
            }],
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

        assert!(decoded.validate().is_empty(), "{:?}", decoded.validate());
        assert_eq!(decoded.startup[0].restart, StartupRestartPolicy::OnFailure);
        assert_eq!(decoded.startup[0].max_restarts, Some(5));
        assert_eq!(
            decoded.startup[0].launch.environment["GEVREK_MONITOR"],
            "primary"
        );
    }

    #[test]
    fn dwindle_workspace_profile_round_trips() {
        use crate::layout::DwindleDirection;
        let profile = WorkspaceProfile {
            layout: Some(LayoutType::Dwindle),
            overrides: LayoutOverrides {
                dwindle_direction: Some(DwindleDirection::Vertical),
                dwindle_preserve_split: Some(true),
                ..LayoutOverrides::default()
            },
            ..WorkspaceProfile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        let decoded: WorkspaceProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.layout, Some(LayoutType::Dwindle));
        assert_eq!(
            decoded.overrides.dwindle_direction,
            Some(DwindleDirection::Vertical)
        );
        assert_eq!(decoded.overrides.dwindle_preserve_split, Some(true));
    }

    #[test]
    fn workspace_lifecycle_hook_round_trips_and_is_validated() {
        let mut config = DesktopConfig {
            workspaces: vec![WorkspaceProfile {
                name: "Ephemeral notes".to_string(),
                persistent: false,
                on_created_empty: Some(LaunchProfile {
                    program: "notepad.exe".to_string(),
                    args: vec!["notes.txt".to_string()],
                    environment: BTreeMap::from([(
                        "GEVREK_WORKSPACE".to_string(),
                        "Ephemeral notes".to_string(),
                    )]),
                    ..LaunchProfile::default()
                }),
                ..WorkspaceProfile::default()
            }],
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        let launch = decoded.workspaces[0].on_created_empty.as_ref().unwrap();
        assert!(!decoded.workspaces[0].persistent);
        assert_eq!(launch.program, "notepad.exe");
        assert_eq!(launch.environment["GEVREK_WORKSPACE"], "Ephemeral notes");
        assert!(decoded.validate().is_empty());

        config.workspaces[0]
            .on_created_empty
            .as_mut()
            .unwrap()
            .program
            .clear();
        assert!(config
            .validate()
            .iter()
            .any(|issue| { issue.path == "desktop.workspaces[0].on_created_empty.program" }));
    }

    #[test]
    fn monitor_reservations_and_master_policy_round_trip() {
        let config = DesktopConfig {
            monitors: vec![MonitorProfile {
                monitor: MonitorSelector::Name("Studio Display".to_string()),
                reserved: ReservedArea {
                    left: 24,
                    top: 40,
                    right: 280,
                    bottom: 12,
                },
                ..MonitorProfile::default()
            }],
            workspaces: vec![WorkspaceProfile {
                layout: Some(LayoutType::MasterStack),
                overrides: LayoutOverrides {
                    master_position: Some(crate::layout::MasterPosition::Bottom),
                    new_window_placement: Some(crate::layout::NewWindowPlacement::Master),
                    ..LayoutOverrides::default()
                },
                ..WorkspaceProfile::default()
            }],
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

        assert!(decoded.validate().is_empty());
        assert_eq!(decoded.monitors[0].reserved.right, 280);
        assert_eq!(
            decoded.workspaces[0].overrides.master_position,
            Some(crate::layout::MasterPosition::Bottom)
        );
        assert_eq!(
            decoded.workspaces[0].overrides.new_window_placement,
            Some(crate::layout::NewWindowPlacement::Master)
        );
        assert_eq!(
            decoded.monitors[0]
                .reserved
                .apply_to(Rect::new(100, 200, 1920, 1080)),
            Rect::new(124, 240, 1616, 1028)
        );
    }

    #[test]
    fn animation_curves_preserve_endpoints() {
        for curve in [
            AnimationCurve::Linear,
            AnimationCurve::EaseIn,
            AnimationCurve::EaseOut,
            AnimationCurve::EaseInOut,
            AnimationCurve::CubicOut,
            AnimationCurve::BackOut,
        ] {
            assert!((curve.sample(0.0) - 0.0).abs() < f32::EPSILON);
            assert!((curve.sample(1.0) - 1.0).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn animation_channels_round_trip_and_validate_independently() {
        let mut config = DesktopConfig::default();
        config.animations.layout = AnimationChannelProfile::new(true, 90, AnimationCurve::Linear);
        config.animations.workspace =
            AnimationChannelProfile::new(false, 420, AnimationCurve::CubicOut);
        config.animations.border = AnimationChannelProfile::new(true, 75, AnimationCurve::EaseOut);
        config.animations.window = AnimationChannelProfile::new(true, 310, AnimationCurve::BackOut);
        config.animations.window_enter_style = WindowTransitionStyle::Slide;
        config.animations.window_exit_style = WindowTransitionStyle::Scale;

        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.animations, config.animations);
        assert_eq!(
            decoded.animations.window_enter_style,
            WindowTransitionStyle::Slide
        );
        assert!(decoded.validate().is_empty());

        config.animations.workspace.duration_ms = 5;
        assert!(config.validate().iter().any(|issue| {
            issue.path == "desktop.animations.workspace.duration_ms"
                && issue.severity == ConfigIssueSeverity::Error
        }));
    }

    #[test]
    fn geometry_rule_measures_round_trip_and_invalid_sizes_are_rejected() {
        let effect = RuleEffect::Move {
            x: RuleMeasure::Percent(75),
            y: RuleMeasure::Pixels(-20),
        };
        let json = serde_json::to_string(&effect).unwrap();
        assert_eq!(serde_json::from_str::<RuleEffect>(&json).unwrap(), effect);
        assert_eq!(RuleMeasure::Percent(25).resolve(1920), 480);
        assert_eq!(RuleMeasure::Pixels(-20).resolve(1920), -20);

        let config = DesktopConfig {
            window_rules: vec![WindowRuleProfile {
                effects: vec![RuleEffect::Resize {
                    width: RuleMeasure::Percent(0),
                    height: RuleMeasure::Pixels(400),
                }],
                ..WindowRuleProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(config.validate().iter().any(|issue| {
            issue.path == "desktop.window_rules[0].effects[0]"
                && issue.severity == ConfigIssueSeverity::Error
        }));
    }

    #[test]
    fn scratchpad_profiles_round_trip_with_structured_launches() {
        let profile = ScratchpadProfile {
            launch: Some(LaunchProfile {
                extra: Default::default(),
                program: "pwsh.exe".to_string(),
                args: vec!["-NoLogo".to_string(), "-NoProfile".to_string()],
                working_directory: Some(r"C:\dev".to_string()),
                environment: BTreeMap::from([("GEVREK_TEST".to_string(), "1".to_string())]),
                create_no_window: true,
            }),
            monitor: MonitorSelector::Name("DELL U2723QE".to_string()),
            position: ScratchpadPosition::BottomRight,
            hide_on_focus_loss: true,
            ..ScratchpadProfile::default()
        };
        let json = serde_json::to_string(&profile).unwrap();
        let decoded: ScratchpadProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(
            decoded.launch.as_ref().unwrap().args,
            ["-NoLogo", "-NoProfile"]
        );
        assert_eq!(
            decoded.launch.as_ref().unwrap().environment["GEVREK_TEST"],
            "1"
        );
        assert!(decoded.launch.as_ref().unwrap().create_no_window);
        assert_eq!(decoded.monitor, profile.monitor);
        assert_eq!(decoded.position, ScratchpadPosition::BottomRight);
        assert!(decoded.hide_on_focus_loss);
    }

    #[test]
    fn scratchpad_bindings_require_a_valid_profile() {
        let config = DesktopConfig {
            bindings: vec![BindingProfile {
                key: "Oem3".to_string(),
                command: DispatchCommand::ToggleScratchpad {
                    id: "terminal".to_string(),
                },
                ..BindingProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(config.validate().iter().any(|issue| {
            issue.path == "desktop.bindings[0].command.id"
                && issue.severity == ConfigIssueSeverity::Error
        }));

        let valid = DesktopConfig {
            scratchpads: vec![ScratchpadProfile::default()],
            ..config
        };
        assert!(valid.validate().is_empty());
    }

    #[test]
    fn gesture_profiles_round_trip_and_reject_ambiguous_swipes() {
        let profile = GestureProfile {
            name: "Workspace left".to_string(),
            fingers: 3,
            direction: GestureDirection::Left,
            distance_percent: 16.0,
            command: DispatchCommand::SwitchWorkspaceSelector {
                selector: WorkspaceSelector::Next,
            },
            ..GestureProfile::default()
        };
        let config = DesktopConfig {
            gestures: GestureSettings {
                idle_timeout_ms: 420,
                axis_lock_ratio: 1.4,
                profiles: vec![profile.clone()],
                ..GestureSettings::default()
            },
            ..DesktopConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
        assert!(decoded.validate().is_empty(), "{:?}", decoded.validate());
        assert_eq!(decoded.gestures.profiles[0].fingers, 3);
        assert_eq!(
            decoded.gestures.profiles[0].direction,
            GestureDirection::Left
        );
        assert_eq!(decoded.gestures.idle_timeout_ms, 420);

        let ambiguous = DesktopConfig {
            gestures: GestureSettings {
                profiles: vec![
                    profile.clone(),
                    GestureProfile {
                        name: "Duplicate direction".to_string(),
                        ..profile
                    },
                ],
                ..GestureSettings::default()
            },
            ..DesktopConfig::default()
        };
        assert!(ambiguous.validate().iter().any(|issue| {
            issue.path == "desktop.gestures.profiles[1]"
                && issue.severity == ConfigIssueSeverity::Error
        }));
    }
}

crate::tolerant_enum!(RuleEffect);

#[cfg(test)]
mod workspace_rename_tests {
    use crate::command::{DispatchCommand, WorkspaceSelector};

    #[test]
    fn a_renamed_workspace_keeps_its_entry_and_its_keys() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let shows = |desktop: &super::DesktopConfig, wanted: &str| {
            desktop.bindings.iter().any(|binding| {
                matches!(&binding.command, DispatchCommand::SwitchWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name),
                } if name == wanted)
            })
        };
        assert!(
            shows(&desktop, "1"),
            "the starting keys show workspace 1 by its name"
        );

        assert!(desktop.rename_workspace("1", " web "));
        assert!(desktop
            .workspaces
            .iter()
            .any(|profile| profile.name == "web"));
        assert!(!desktop.workspaces.iter().any(|profile| profile.name == "1"));
        // The key that showed it shows it still.
        assert!(shows(&desktop, "web") && !shows(&desktop, "1"));
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

        // No workspace by that name, a name that is taken, no name at all.
        assert!(!desktop.rename_workspace("1", "mail"));
        assert!(!desktop.rename_workspace("web", "2"));
        assert!(!desktop.rename_workspace("web", "  "));
        // Only its letters' case is another: still the same workspace.
        assert!(desktop.rename_workspace("web", "Web"));
    }
}

#[cfg(test)]
mod odd_value_tests {
    use super::*;

    #[test]
    fn every_animation_runs_at_the_speed_asked() {
        let mut animations = AnimationProfile::default();
        assert_eq!(animations.scaled(), animations);
        animations.speed = 200;
        let scaled = animations.scaled();
        assert_eq!(scaled.layout.duration_ms, animations.layout.duration_ms / 2);
        assert_eq!(scaled.window.duration_ms, animations.window.duration_ms / 2);
        assert_eq!(
            scaled.session.duration_ms,
            animations.session.duration_ms / 2
        );
        assert_eq!(scaled.speed, 100);
        // Within reason: a quarter to four times.
        animations.speed = 1;
        assert_eq!(animations.at_speed(100), 400);
        animations.speed = 10_000;
        assert_eq!(animations.at_speed(100), 25);
    }

    fn problems(desktop: &DesktopConfig) -> Vec<String> {
        desktop
            .validate()
            .into_iter()
            .map(|issue| issue.path)
            .collect()
    }

    #[test]
    fn a_key_by_its_other_name_is_the_same_key() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        assert!(problems(&desktop).is_empty(), "{:?}", desktop.validate());
        let mut first = BindingProfile {
            name: "one".to_string(),
            key: "ENTER".to_string(),
            win: true,
            ctrl: true,
            alt: true,
            ..BindingProfile::default()
        };
        first.enabled = true;
        let second = BindingProfile {
            name: "two".to_string(),
            key: "return".to_string(),
            ..first.clone()
        };
        assert_eq!(first.chord_key(), second.chord_key());
        desktop.bindings.push(first);
        desktop.bindings.push(second);
        assert!(
            !problems(&desktop).is_empty(),
            "two bindings on one key are told of"
        );
        assert_eq!(crate::keys::canonical_key_name(" esc "), "ESCAPE");
        assert_eq!(crate::keys::canonical_key_name("oem_minus"), "MINUS");
        assert_eq!(crate::keys::canonical_key_name("X1"), "X1");
    }

    #[test]
    fn values_no_desktop_can_have_are_told_of() {
        let good = crate::examples::starting_configuration().desktop;
        let told = |change: &dyn Fn(&mut DesktopConfig), place: &str| {
            let mut desktop = good.clone();
            change(&mut desktop);
            assert!(
                problems(&desktop).iter().any(|path| path.contains(place)),
                "{place}: {:?}",
                problems(&desktop)
            );
        };
        told(
            &|desktop| desktop.workspaces[0].overrides.gaps_in = Some(-4),
            "workspaces[0].gaps_in",
        );
        told(
            &|desktop| desktop.workspaces[0].overrides.gaps_out = Some(100_000),
            "gaps_out",
        );
        told(&|desktop| desktop.layouts.gaps_in = -1, "layouts.gaps_in");
        told(
            &|desktop| desktop.layouts.master.ratio = 0.95,
            "layouts.master.ratio",
        );
        told(
            &|desktop| desktop.layouts.centered.count = 0,
            "layouts.centered.count",
        );
        told(
            &|desktop| desktop.layouts.scrolling.column_width = 2.0,
            "layouts.scrolling.column_width",
        );
        told(
            &|desktop| desktop.layouts.space.snap = 500,
            "layouts.space.snap",
        );
        told(
            &|desktop| desktop.layouts.rows.by_place = vec![0.05],
            "layouts.rows.by_place.0",
        );
        told(
            &|desktop| desktop.layouts.bsp.split = Some(1.0),
            "layouts.bsp.split",
        );
        told(
            &|desktop| desktop.appearance.effects.shadow.radius = u32::MAX,
            "shadow.radius",
        );
        told(
            &|desktop| desktop.appearance.effects.shadow.offset_x = i32::MIN,
            "shadow.offset_x",
        );
        told(
            &|desktop| desktop.appearance.effects.glow.radius = 5000,
            "glow.radius",
        );
        told(
            &|desktop| desktop.animations.session.duration_ms = 600_000,
            "session.duration_ms",
        );
        // (And none of them overflows where it is used.)
        let mut desktop = good.clone();
        desktop.appearance.effects.shadow.enabled = true;
        desktop.appearance.effects.shadow.radius = u32::MAX;
        desktop.appearance.effects.shadow.offset_x = i32::MIN;
        assert_eq!(desktop.appearance.effects.margin(), 160);
    }

    #[test]
    fn a_pattern_that_cannot_be_read_is_told_of_wherever_it_is_written() {
        let command: DispatchCommand = serde_json::from_value(serde_json::json!({
            "command": "focus_window",
            "selector": {"kind": "title", "value": "re:(unclosed"}
        }))
        .expect("a command");
        assert!(selector_pattern_problem(&command).is_some());
        let command: DispatchCommand = serde_json::from_value(serde_json::json!({
            "command": "focus_window",
            "selector": {"kind": "title", "value": "re:^Mail"}
        }))
        .expect("a command");
        assert!(selector_pattern_problem(&command).is_none());
    }
}

#[cfg(test)]
mod workspace_per_display_tests {
    use super::*;
    use crate::command::{DispatchCommand, WorkspaceSelector};

    fn labels(desktop: &DesktopConfig, display: &str) -> Vec<String> {
        desktop
            .workspaces_on(&DisplayRef::named(display))
            .iter()
            .map(|profile| profile.label().to_string())
            .collect()
    }

    #[test]
    fn a_workspace_titled_on_one_display_keeps_its_name_everywhere() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let before = desktop.workspaces.len();
        let bindings = serde_json::to_value(&desktop.bindings).unwrap();
        let (one, two) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
        assert_eq!(
            desktop.title_workspace_on(&one, "1", "web"),
            Titled::Changed
        );
        // The entry for every display is as it was; this display has one
        // of its own for the same workspace, right after it.
        assert_eq!(desktop.workspaces.len(), before + 1);
        let shared = desktop
            .workspaces
            .iter()
            .position(|p| p.name == "1")
            .unwrap();
        let own = &desktop.workspaces[shared + 1];
        assert_eq!(
            (own.name.as_str(), own.title.as_deref()),
            ("1", Some("web"))
        );
        assert_eq!(own.monitor, MonitorSelector::Name("DP-1".to_string()));
        assert_eq!(desktop.workspaces[shared].title, None);
        // Nothing that names the workspace has changed, and nothing has to.
        assert_eq!(serde_json::to_value(&desktop.bindings).unwrap(), bindings);
        assert!(desktop.bindings.iter().any(|binding| matches!(
            &binding.command,
            DispatchCommand::SwitchWorkspaceSelector { selector: WorkspaceSelector::Name(name) } if name == "1"
        )));
        assert_eq!(labels(&desktop, "DP-1")[0], "web");
        assert_eq!(labels(&desktop, "DP-2")[0], "1");
        assert_eq!(
            labels(&desktop, "DP-1").len(),
            labels(&desktop, "DP-2").len()
        );
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

        // Titled again there, as often as one likes: the same entry.
        assert_eq!(
            desktop.title_workspace_on(&one, "1", "mail"),
            Titled::Changed
        );
        assert_eq!(
            desktop.title_workspace_on(&one, "1", " mail "),
            Titled::Same
        );
        assert_eq!(desktop.workspaces.len(), before + 1);
        assert_eq!(labels(&desktop, "DP-1")[0], "mail");
        // Another display has a title of its own for it.
        assert_eq!(
            desktop.title_workspace_on(&two, "1", "chat"),
            Titled::Changed
        );
        assert_eq!(desktop.workspaces.len(), before + 2);
        assert_eq!(
            (
                labels(&desktop, "DP-1")[0].as_str(),
                labels(&desktop, "DP-2")[0].as_str()
            ),
            ("mail", "chat")
        );
        // The same title on two displays is nobody's trouble.
        assert_eq!(
            desktop.title_workspace_on(&two, "2", "mail"),
            Titled::Changed
        );
        // What another workspace of the display is shown by or named,
        // and a workspace nobody has.
        assert_eq!(desktop.title_workspace_on(&one, "2", "mail"), Titled::Taken);
        assert_eq!(desktop.title_workspace_on(&one, "2", "3"), Titled::Taken);
        assert_eq!(
            desktop.title_workspace_on(&one, "nothing", "x"),
            Titled::Unknown
        );
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

        // The title given back: the display's own entry says nothing of
        // its own any more and is gone.
        assert_eq!(desktop.title_workspace_on(&one, "1", ""), Titled::Changed);
        assert_eq!(labels(&desktop, "DP-1")[0], "1");
        assert_eq!(desktop.workspaces.len(), before + 2);
        assert!(!desktop.workspaces.iter().any(|profile| {
            profile.name == "1" && profile.monitor == MonitorSelector::Name("DP-1".to_string())
        }));
    }

    #[test]
    fn a_title_for_every_display_is_written_in_every_entry() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let before = desktop.workspaces.len();
        let one = DisplayRef::named("DP-1");
        assert!(desktop.title_workspace_on(&one, "1", "web").changed());
        assert_eq!(desktop.title_workspace("1", "Mail"), Titled::Changed);
        // (The display's own entry said only its title: it is not needed.)
        assert_eq!(desktop.workspaces.len(), before);
        assert_eq!(labels(&desktop, "DP-1")[0], "Mail");
        assert_eq!(labels(&desktop, "DP-9")[0], "Mail");
        assert_eq!(desktop.title_workspace("2", "mail"), Titled::Taken);
        assert_eq!(desktop.title_workspace("nothing", "x"), Titled::Unknown);
        assert_eq!(desktop.title_workspace("1", "Mail"), Titled::Same);
    }

    #[test]
    fn a_display_has_its_own_entry_before_the_one_for_every_display() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let shared = desktop
            .workspaces
            .iter()
            .position(|p| p.name == "2")
            .unwrap();
        // DP-1 lays workspace 2 out another way, and does not have 3.
        let mut own = desktop.workspaces[shared].clone();
        own.monitor = MonitorSelector::Name("dp-1".to_string());
        own.layout = Some(crate::layout::LayoutType::Monocle);
        desktop.workspaces.push(own);
        let mut off = desktop
            .workspaces
            .iter()
            .find(|p| p.name == "3")
            .unwrap()
            .clone();
        off.monitor = MonitorSelector::Name("DP-1".to_string());
        off.enabled = false;
        desktop.workspaces.push(off);
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

        let one = DisplayRef::named("DP-1");
        let there: Vec<&str> = desktop
            .workspaces_on(&one)
            .iter()
            .map(|profile| profile.name.as_str())
            .collect();
        // In the order they are written in, the display's own in the
        // place of the one it stands for.
        assert_eq!(&there[..3], ["1", "2", "4"]);
        assert_eq!(
            desktop.workspace_on(&one, "2").unwrap().layout,
            Some(crate::layout::LayoutType::Monocle)
        );
        let two = DisplayRef::named("DP-2");
        assert_ne!(
            desktop.workspace_on(&two, "2").unwrap().layout,
            Some(crate::layout::LayoutType::Monocle)
        );
        assert!(desktop.workspace_on(&two, "3").is_some());

        // Twice for the same display: told of.
        let again = desktop.workspaces[shared].clone();
        desktop.workspaces.push(again);
        assert!(!desktop.validate().is_empty());
    }

    #[test]
    fn a_workspace_of_the_moment_is_written_down_for_its_display() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let one = DisplayRef::named("DP-1");
        assert!(desktop.keep_workspace_on(&one, "10", "music"));
        let kept = desktop.workspace_on(&one, "10").unwrap();
        assert_eq!(kept.label(), "music");
        assert!(kept.persistent && !kept.default);
        assert!(desktop
            .workspace_on(&DisplayRef::named("DP-2"), "10")
            .is_none());
        // It is the display's last, and one it has is not written twice.
        assert_eq!(desktop.workspaces_on(&one).last().unwrap().name, "10");
        assert!(!desktop.keep_workspace_on(&one, "10", "again"));
        assert!(!desktop.keep_workspace_on(&one, "1", "again"));
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
    }

    #[test]
    fn a_workspace_is_changed_for_one_display_or_for_all() {
        use crate::layout::LayoutType;
        let mut desktop = crate::examples::starting_configuration().desktop;
        let before = desktop.workspaces.len();
        let (one, two) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
        let layout = |desktop: &DesktopConfig, display: &DisplayRef, name: &str| {
            desktop
                .workspace_on(display, name)
                .map(|profile| profile.layout_in(&desktop.layouts))
        };
        let shared = layout(&desktop, &one, "2").unwrap();
        // (As every display's entry says it: its own, or none.)
        let shared_written = desktop.workspace_on(&one, "2").unwrap().layout;
        let other = if shared == LayoutType::Monocle {
            LayoutType::BSP
        } else {
            LayoutType::Monocle
        };

        // For one display: an entry of its own, and gone again when it
        // says what every display has.
        assert!(desktop.edit_workspace_on(&one, "2", |profile| profile.layout = Some(other)));
        assert_eq!(desktop.workspaces.len(), before + 1);
        assert_eq!(layout(&desktop, &one, "2"), Some(other));
        assert_eq!(layout(&desktop, &two, "2"), Some(shared));
        assert!(desktop.own_workspace_entry(&one, "2").is_some());
        // (Its name and its display are not `change`'s to touch.)
        assert!(desktop.edit_workspace_on(&one, "2", |profile| {
            profile.name = "x".to_string();
            profile.monitor = MonitorSelector::Any;
        }));
        assert_eq!(layout(&desktop, &one, "2"), Some(other));
        assert!(desktop.edit_workspace_on(&one, "2", |profile| profile.layout = shared_written));
        assert_eq!(desktop.workspaces.len(), before);
        assert!(!desktop.edit_workspace_on(&one, "nothing", |_| {}));

        // For every display: in every entry.
        assert!(desktop.title_workspace_on(&one, "2", "mail").changed());
        assert!(desktop.edit_workspace("2", |profile| profile.layout = Some(other)));
        assert_eq!(layout(&desktop, &one, "2"), Some(other));
        assert_eq!(layout(&desktop, &two, "2"), Some(other));
        // As every display has it again.
        assert!(desktop.share_workspace_on(&one, "2"));
        assert_eq!(desktop.workspace_on(&one, "2").unwrap().label(), "2");
        assert!(!desktop.share_workspace_on(&one, "2"));

        // Not on this display, and back.
        assert!(desktop.have_workspace_on(&one, "3", false));
        assert!(desktop.workspace_on(&one, "3").is_none());
        assert!(desktop.workspace_on(&two, "3").is_some());
        assert!(desktop.have_workspace_on(&one, "3", true));
        assert!(desktop.workspace_on(&one, "3").is_some());
        assert_eq!(desktop.workspaces.len(), before);

        // The one a display starts with: no other is that there.
        desktop.start_with_workspace(Some(&one), "2");
        let starts = |desktop: &DesktopConfig, display: &DisplayRef| -> Vec<String> {
            desktop
                .workspaces_on(display)
                .iter()
                .filter(|profile| profile.default)
                .map(|profile| profile.name.clone())
                .collect()
        };
        assert_eq!(starts(&desktop, &one), ["2"]);
        assert_eq!(starts(&desktop, &two), ["1"]);
        desktop.start_with_workspace(None, "4");
        assert_eq!(starts(&desktop, &one), ["4"]);
        assert_eq!(starts(&desktop, &two), ["4"]);
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
    }

    #[test]
    fn workspaces_are_added_taken_out_and_put_in_order() {
        let mut desktop = crate::examples::starting_configuration().desktop;
        let one = DisplayRef::named("DP-1");
        let names = |desktop: &DesktopConfig, display: &str| -> Vec<String> {
            desktop
                .workspaces_on(&DisplayRef::named(display))
                .iter()
                .map(|profile| profile.name.clone())
                .collect()
        };
        let before = names(&desktop, "DP-1");
        assert_eq!(&before[..4], ["1", "2", "3", "4"]);

        // A new one for every display, and one for a single display: the
        // lowest numbers that are free, after the others.
        let everywhere = desktop.add_workspace(None);
        let here = desktop.add_workspace(Some(&one));
        assert_eq!(everywhere, (before.len() + 1).to_string());
        assert_eq!(here, (before.len() + 2).to_string());
        assert_eq!(names(&desktop, "DP-1").len(), before.len() + 2);
        assert_eq!(names(&desktop, "DP-2").len(), before.len() + 1);
        let added = desktop.workspace_on(&one, &here).unwrap();
        assert!(added.persistent && !added.default && added.title.is_none());
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

        // Put in another order, with every entry a workspace has.
        assert!(desktop.title_workspace_on(&one, "3", "mail").changed());
        assert!(desktop.move_workspace("3", Some("1")));
        assert_eq!(&names(&desktop, "DP-1")[..4], ["3", "1", "2", "4"]);
        assert_eq!(&names(&desktop, "DP-2")[..4], ["3", "1", "2", "4"]);
        assert_eq!(desktop.workspace_on(&one, "3").unwrap().label(), "mail");
        assert!(desktop.move_workspace("3", None));
        assert_eq!(
            names(&desktop, "DP-1").last().map(String::as_str),
            Some("3")
        );
        assert!(!desktop.move_workspace("3", None));
        assert!(!desktop.move_workspace("3", Some("3")));

        // Taken out: every entry.
        assert!(desktop.remove_workspace("3"));
        assert!(!names(&desktop, "DP-1").contains(&"3".to_string()));
        assert!(!desktop.workspaces.iter().any(|profile| profile.name == "3"));
        assert!(!desktop.remove_workspace("3"));
        // One that only this display has, not wanted there: gone.
        assert!(desktop.have_workspace_on(&one, &here, false));
        assert!(!desktop
            .workspaces
            .iter()
            .any(|profile| profile.name == here));
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
    }

    #[test]
    fn a_display_of_the_state_is_named_as_the_configuration_names_it() {
        let monitor = serde_json::json!({
            "name": "Monitor ACM2702", "connector": r"\\?\DISPLAY#ACM", "is_primary": true
        });
        let display = DisplayRef::of_state(&monitor, Some(1));
        assert_eq!(display.name(), r"\\?\DISPLAY#ACM");
        assert!(display.is_called("monitor acm2702"));
        assert!(display.is_meant_by(&MonitorSelector::Primary));
        assert!(display.is_meant_by(&MonitorSelector::Index(1)));
        assert!(!display.is_meant_by(&MonitorSelector::Index(0)));
        assert!(display.is_meant_by(&MonitorSelector::Name("Monitor ACM2702".to_string())));
        let bare =
            DisplayRef::of_state(&serde_json::json!({"name": "eDP-1", "connector": ""}), None);
        assert_eq!(bare.name(), "eDP-1");
    }

    #[test]
    fn an_entry_in_the_place_of_another_becomes_that_workspaces_entry() {
        // (As a panel's renaming wrote it before version 25.)
        let config = crate::Config::from_json(
            r#"{"desktop": {"schema_version": 24, "workspaces": [
                {"name": "Saturn", "monitor": "Any"},
                {"name": "1", "also_called": ["Saturn"], "monitor": {"Name": "DP-1"}},
                {"name": "3", "monitor": "Any"}
            ]}}"#,
        )
        .expect("a configuration");
        let desktop = config.desktop;
        assert_eq!(desktop.schema_version, DESKTOP_CONFIG_SCHEMA_VERSION);
        assert_eq!(desktop.workspaces.len(), 3);
        assert_eq!(labels(&desktop, "DP-1"), ["1", "3"]);
        assert_eq!(labels(&desktop, "DP-2"), ["Saturn", "3"]);
        let own = desktop
            .workspace_on(&DisplayRef::named("DP-1"), "saturn")
            .unwrap();
        assert_eq!(
            (own.name.as_str(), own.title.as_deref()),
            ("Saturn", Some("1"))
        );
        assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
        // Written again, nothing of the old way is left.
        let text = serde_json::to_string(&desktop).unwrap();
        assert!(!text.contains("also_called"));
    }
}

#[cfg(test)]
mod module_copy_tests {
    use super::*;

    #[test]
    fn a_copy_is_a_module_with_a_suffix_and_has_settings_of_its_own() {
        let copy: PanelModule = serde_json::from_value(serde_json::json!("clock#2")).unwrap();
        assert_eq!(copy.copy_of(), Some((PanelModule::Clock, "2")));
        assert_eq!(copy.kind(), PanelModule::Clock);
        assert_eq!(copy.key(), "clock#2");
        assert_eq!(
            serde_json::to_value(&copy).unwrap(),
            serde_json::json!("clock#2")
        );
        assert_eq!(PanelModule::Clock.copy_named("2"), copy);
        // Not copies: of nothing this version knows, with no suffix, or
        // with another one than small letters, digits and '-'.
        for name in ["weather#2", "clock#", "clock#Big", "clock"] {
            let module = PanelModule::Other(name.to_string());
            assert_eq!(module.copy_of(), None, "{name}");
        }
        assert_eq!(PanelModule::Clock.kind(), PanelModule::Clock);

        let mut panel = PanelProfile {
            left: vec![PanelModule::Clock],
            right: vec![copy.clone()],
            clock_format: "%H:%M".to_string(),
            ..PanelProfile::default()
        };
        assert!(panel.shows(PanelModule::Clock));
        assert_eq!(panel.named(&PanelModule::Clock), ["clock", "clock#2"]);
        // A copy without settings of its own has the panel's.
        assert_eq!(panel.clock_format_of("clock#2"), "%H:%M");
        panel.copies.insert(
            "clock#2".to_string(),
            ModuleCopy {
                clock_format: Some("%d %b".to_string()),
                ..ModuleCopy::default()
            },
        );
        assert_eq!(panel.clock_format_of("clock#2"), "%d %b");
        assert_eq!(panel.clock_format_of("clock"), "%H:%M");
        assert_eq!(panel.custom_of("custom#2"), &panel.custom);

        // Taken off by its name, the module it is a copy of stays.
        panel.set_shown(copy.clone(), false);
        assert!(panel.shows(PanelModule::Clock));
        assert!(!panel.modules().any(|module| *module == copy));
        // Put on, it goes where a clock goes.
        panel.set_shown(copy.clone(), true);
        assert_eq!(panel.right.last(), Some(&copy));
    }

    #[test]
    fn a_copys_settings_are_checked_against_what_it_is_a_copy_of() {
        let mut shell = ShellConfig::default();
        let panel = &mut shell.panels[0];
        panel.copies.insert(
            "clock#2".to_string(),
            ModuleCopy {
                clock_format: Some("%H".to_string()),
                ..ModuleCopy::default()
            },
        );
        assert!(shell.problems().is_empty(), "{:?}", shell.problems());
        let panel = &mut shell.panels[0];
        panel
            .copies
            .insert("clock2".to_string(), ModuleCopy::default());
        panel.copies.insert(
            "sound#2".to_string(),
            ModuleCopy {
                clock_format: Some("%H".to_string()),
                ..ModuleCopy::default()
            },
        );
        let places: Vec<String> = shell
            .problems()
            .into_iter()
            .map(|(place, _)| place)
            .collect();
        assert!(
            places.iter().any(|place| place.ends_with("copies.clock2")),
            "{places:?}"
        );
        assert!(
            places
                .iter()
                .any(|place| place.ends_with("copies.sound#2.clock_format")),
            "{places:?}"
        );
    }

    #[test]
    fn the_first_panel_at_the_top_stands_beside_the_notch() {
        let panel = |id: &str, edge: PanelEdge| PanelProfile {
            id: id.to_string(),
            edge,
            fit: PanelFit::Content,
            ..PanelProfile::default()
        };
        let mut panels = vec![
            panel("dock", PanelEdge::Bottom),
            panel("main", PanelEdge::Top),
            panel("second", PanelEdge::Top),
        ];
        let found = PanelProfile::beside_notch(&panels).expect("on by default");
        assert_eq!(found.id, "main");
        let there = found.at_notch(50);
        assert_eq!((there.thickness(), there.gap()), (50, 0));
        assert_eq!(there.fit, PanelFit::Full);
        assert_eq!(there.corners, Some([0, 0, 10, 10]));
        // Not wanted: the second does not take its place.
        panels[1].apple_notch = false;
        assert!(PanelProfile::beside_notch(&panels).is_none());
        // A file from before it was there has it on.
        let old: PanelProfile = serde_json::from_str(r#"{"id": "main"}"#).unwrap();
        assert!(old.apple_notch);
    }
}
