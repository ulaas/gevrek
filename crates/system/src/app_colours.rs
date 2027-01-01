//! The theme's colours given to other programs
//! (`desktop.appearance.theme.apply_to`): their colour files written,
//! the line that brings each in added to their configuration, and what
//! they need told (a signal, a setting) done; and all of it taken back
//! when a program is no longer named.
//!
//! What was done is kept in a record (`state_dir/theme/applied.json`): a
//! file written (and what it held, so that one changed since by someone
//! else is left alone), a line added, a setting's earlier value. Nothing
//! of the user's own is written over: a configuration is only ever given
//! one line of gevrek's, and only taken that line again. A program that is
//! not there (its folder of settings missing) is passed by.
//!
//! All of it is done on a thread of its own: the shell says what it wants
//! (`Applier::want`), the last wish wins, and a wish the same as the last
//! one does nothing.

use gevrek_model::app_colours::{fill, hex, Colour, Colours};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The programs gevrek knows how to give its colours to, on this system.
pub fn known() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "beacon",
            "alacritty",
            "wezterm",
            "windows-terminal",
            "windows",
        ]
    } else {
        &[
            "gtk",
            "qt",
            "beacon",
            "kitty",
            "foot",
            "alacritty",
            "wezterm",
        ]
    }
}

/// Every name the configuration may give, on any system.
pub const ALL_KNOWN: &[&str] = &[
    "gtk",
    "qt",
    "beacon",
    "kitty",
    "foot",
    "alacritty",
    "wezterm",
    "windows-terminal",
    "windows",
];

/// Where things are, on this system (and in a test, in a folder of its own).
#[derive(Debug, Clone)]
pub struct Places {
    pub home: PathBuf,
    /// `~/.config` (`XDG_CONFIG_HOME`); on Windows the roaming AppData.
    pub config: PathBuf,
    /// `~/.local/share` (`XDG_DATA_HOME`); on Windows the local AppData.
    pub data: PathBuf,
    /// gevrek's own configuration folder (its `templates`).
    pub gevrek: PathBuf,
    /// The record of what was done.
    pub record: PathBuf,
    /// Programs are run (hooks, `gsettings`), and the system's own
    /// settings changed (not in a test).
    pub system: bool,
}

impl Places {
    pub fn of_this_system() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            config: dirs::config_dir().unwrap_or_else(|| home.join(".config")),
            data: if cfg!(windows) {
                dirs::data_local_dir()
            } else {
                dirs::data_dir()
            }
            .unwrap_or_else(|| home.join(".local/share")),
            home,
            gevrek: gevrek_model::paths::config_dir(),
            record: gevrek_model::paths::state_dir()
                .join("theme")
                .join("applied.json"),
            system: true,
        }
    }

    /// `~/...` made whole; others as they are.
    fn expand(&self, path: &str) -> PathBuf {
        match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            Some(rest) => self.home.join(rest),
            None if path == "~" => self.home.clone(),
            None => PathBuf::from(path),
        }
    }

    /// Where wezterm looks for its configuration (`~/.config/wezterm` on
    /// every system).
    fn wezterm(&self) -> PathBuf {
        self.home.join(".config").join("wezterm")
    }
}

/// Where a line goes in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Start,
    End,
    /// Right under the line given (a table's header).
    After(String),
}

/// A setting of another program's, or of the system's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Setting {
    /// A key of an INI file (`[section] key=value`).
    Ini {
        path: PathBuf,
        section: String,
        key: String,
    },
    /// A value in a JSON file, by its pointer (`/profiles/defaults/colorScheme`).
    Json { path: PathBuf, pointer: String },
    /// A GSettings key (`gsettings set <schema> <key>`).
    Gsettings { schema: String, key: String },
    /// KDE's colour scheme (`plasma-apply-colorscheme`).
    KdeScheme,
    /// A value of the user's registry (`HKEY_CURRENT_USER\<key>`).
    Registry { key: String, name: String },
}

/// What a setting holds, or held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    Text(String),
    Json(Value),
    Number(u32),
    Bytes(Vec<u8>),
}

/// What is to be done for one program.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Files written whole: gevrek's own.
    pub files: Vec<(PathBuf, String)>,
    /// A line in a configuration of the user's, which may not be there
    /// yet (and is then made, with only that line in it).
    pub lines: Vec<(PathBuf, String, At)>,
    pub settings: Vec<(Setting, Held)>,
    /// Run when a file of `files` changed (the argument list).
    pub hooks: Vec<Vec<String>>,
    /// Asked of the system once anything changed (Windows: told that
    /// its colours changed).
    pub broadcast: bool,
    /// Things the user is to know (done by hand, for one).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Written {
    path: PathBuf,
    /// What it held as gevrek wrote it (FNV-1a).
    hash: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Added {
    path: PathBuf,
    line: String,
    /// The file was not there before.
    made: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Changed {
    setting: Setting,
    /// What it held before gevrek changed it (none: it was not set).
    before: Option<Held>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Done {
    files: Vec<Written>,
    lines: Vec<Added>,
    settings: Vec<Changed>,
}

/// The record of what was done, and how it went the last time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    done: BTreeMap<String, Done>,
    /// The programs given the colours the last time, and the palette's name.
    pub applied: Vec<String>,
    pub palette: Option<String>,
    /// What went wrong, or is to be done by hand, the last time.
    pub problems: Vec<String>,
}

impl Record {
    pub fn read(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        write_whole(path, &text)
    }
}

fn hash(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A file written so that it is never seen half written: beside it first,
/// then put in its place. A link is followed (the file it points at is
/// written); a file that was there keeps its permissions.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut beside = path.clone().into_os_string();
    beside.push(".gevrek-new");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, text)?;
    if let Ok(was) = std::fs::metadata(&path) {
        let _ = std::fs::set_permissions(&beside, was.permissions());
    }
    std::fs::rename(&beside, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

// --- What each program is given -------------------------------------------

fn rgb_list((red, green, blue): Colour) -> String {
    format!("{red},{green},{blue}")
}

fn mix(one: Colour, other: Colour, part: f64) -> Colour {
    let at = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * part).round() as u8;
    (at(one.0, other.0), at(one.1, other.1), at(one.2, other.2))
}

/// GTK 3 and 4: the colours libadwaita and Adwaita name.
pub fn gtk_css(colours: &Colours) -> String {
    let b = &colours.base;
    let pairs = [
        ("accent_color", colours.accent),
        ("accent_bg_color", colours.accent),
        ("accent_fg_color", colours.on_accent),
        ("window_bg_color", b[0x00]),
        ("window_fg_color", b[0x05]),
        ("view_bg_color", b[0x00]),
        ("view_fg_color", b[0x05]),
        ("headerbar_bg_color", b[0x01]),
        ("headerbar_fg_color", b[0x05]),
        ("headerbar_backdrop_color", b[0x00]),
        ("sidebar_bg_color", b[0x01]),
        ("sidebar_fg_color", b[0x05]),
        ("sidebar_backdrop_color", b[0x01]),
        ("secondary_sidebar_bg_color", b[0x01]),
        ("secondary_sidebar_fg_color", b[0x05]),
        ("card_bg_color", b[0x01]),
        ("card_fg_color", b[0x05]),
        ("dialog_bg_color", b[0x01]),
        ("dialog_fg_color", b[0x05]),
        ("popover_bg_color", b[0x01]),
        ("popover_fg_color", b[0x05]),
        ("thumbnail_bg_color", b[0x01]),
        ("thumbnail_fg_color", b[0x05]),
        ("destructive_bg_color", b[0x08]),
        (
            "destructive_fg_color",
            gevrek_model::app_colours::text_on(b[0x08]),
        ),
        ("destructive_color", b[0x08]),
        ("success_bg_color", b[0x0B]),
        ("success_color", b[0x0B]),
        ("warning_bg_color", b[0x0A]),
        ("warning_color", b[0x0A]),
        ("error_bg_color", b[0x08]),
        ("error_color", b[0x08]),
        // GTK 3's Adwaita.
        ("theme_bg_color", b[0x00]),
        ("theme_fg_color", b[0x05]),
        ("theme_base_color", b[0x00]),
        ("theme_text_color", b[0x05]),
        ("theme_selected_bg_color", colours.accent),
        ("theme_selected_fg_color", colours.on_accent),
        ("insensitive_bg_color", b[0x01]),
        ("insensitive_fg_color", b[0x03]),
        ("borders", b[0x02]),
    ];
    let mut css = String::from(
        "/* Written by gevrek from its theme's palette; written again when the theme\n   changes. */\n",
    );
    for (name, colour) in pairs {
        css.push_str(&format!("@define-color {name} {};\n", hex(colour)));
    }
    css
}

/// KDE's colour scheme (`Gevrek.colors`).
pub fn kde_colors(colours: &Colours) -> String {
    let b = &colours.base;
    let group = |name: &str, background: Colour, alternate: Colour| {
        format!(
            "[Colors:{name}]\nBackgroundNormal={}\nBackgroundAlternate={}\nForegroundNormal={}\n\
             ForegroundInactive={}\nForegroundActive={}\nForegroundLink={}\nForegroundVisited={}\n\
             ForegroundNegative={}\nForegroundNeutral={}\nForegroundPositive={}\n\
             DecorationFocus={}\nDecorationHover={}\n\n",
            rgb_list(background),
            rgb_list(alternate),
            rgb_list(b[0x05]),
            rgb_list(b[0x03]),
            rgb_list(colours.accent),
            rgb_list(colours.accent),
            rgb_list(b[0x0E]),
            rgb_list(b[0x08]),
            rgb_list(b[0x0A]),
            rgb_list(b[0x0B]),
            rgb_list(colours.accent),
            rgb_list(colours.accent),
        )
    };
    let mut text = String::new();
    text.push_str(&group("Window", b[0x00], b[0x01]));
    text.push_str(&group("View", b[0x00], b[0x01]));
    text.push_str(&group("Button", b[0x01], b[0x02]));
    text.push_str(&group("Tooltip", b[0x01], b[0x02]));
    text.push_str(&group("Header", b[0x01], b[0x00]));
    text.push_str(&group("Complementary", b[0x01], b[0x00]));
    text.push_str(&format!(
        "[Colors:Selection]\nBackgroundNormal={}\nBackgroundAlternate={}\nForegroundNormal={}\n\
         ForegroundInactive={}\nForegroundActive={}\nForegroundLink={}\nForegroundVisited={}\n\
         ForegroundNegative={}\nForegroundNeutral={}\nForegroundPositive={}\n\
         DecorationFocus={}\nDecorationHover={}\n\n",
        rgb_list(colours.accent),
        rgb_list(colours.accent),
        rgb_list(colours.on_accent),
        rgb_list(colours.on_accent),
        rgb_list(colours.on_accent),
        rgb_list(colours.on_accent),
        rgb_list(colours.on_accent),
        rgb_list(b[0x08]),
        rgb_list(b[0x0A]),
        rgb_list(b[0x0B]),
        rgb_list(colours.accent),
        rgb_list(colours.accent),
    ));
    text.push_str(&format!(
        "[WM]\nactiveBackground={}\nactiveForeground={}\ninactiveBackground={}\n\
         inactiveForeground={}\nactiveBlend={}\ninactiveBlend={}\n\n",
        rgb_list(b[0x01]),
        rgb_list(b[0x05]),
        rgb_list(b[0x00]),
        rgb_list(b[0x03]),
        rgb_list(b[0x05]),
        rgb_list(b[0x03]),
    ));
    text.push_str(&format!(
        "[General]\nColorScheme=Gevrek\nName=Gevrek\n\n[KDE]\ncontrast=4\n\n\
         # Written by gevrek from its theme's palette ({}).\n",
        colours.name
    ));
    text
}

/// qt5ct's and qt6ct's palette: Qt's colour roles in their order (qt6ct
/// has Qt 6's accent beside).
pub fn qtct_colors(colours: &Colours, with_accent: bool) -> String {
    let b = &colours.base;
    let argb = |colour: Colour| format!("#ff{}", &hex(colour)[1..]);
    let roles = |text: Colour| {
        let mut all = vec![
            text,                         // WindowText
            b[0x01],                      // Button
            mix(b[0x01], b[0x07], 0.25),  // Light
            mix(b[0x01], b[0x07], 0.12),  // Midlight
            mix(b[0x00], (0, 0, 0), 0.4), // Dark
            b[0x02],                      // Mid
            text,                         // Text
            b[0x07],                      // BrightText
            text,                         // ButtonText
            b[0x00],                      // Base
            b[0x00],                      // Window
            (0, 0, 0),                    // Shadow
            colours.accent,               // Highlight
            colours.on_accent,            // HighlightedText
            colours.accent,               // Link
            b[0x0E],                      // LinkVisited
            b[0x01],                      // AlternateBase
            b[0x00],                      // NoRole
            b[0x01],                      // ToolTipBase
            b[0x05],                      // ToolTipText
            b[0x03],                      // PlaceholderText
        ];
        if with_accent {
            all.push(colours.accent); // Accent
        }
        all.into_iter().map(argb).collect::<Vec<_>>().join(", ")
    };
    format!(
        "[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
        roles(b[0x05]),
        roles(b[0x03]),
        roles(b[0x05]),
    )
}

pub fn kitty_conf(colours: &Colours) -> String {
    let b = &colours.base;
    let mut text = format!(
        "# Written by gevrek from its theme's palette ({}).\nforeground {}\nbackground {}\n\
         selection_foreground {}\nselection_background {}\ncursor {}\ncursor_text_color {}\n\
         url_color {}\nactive_border_color {}\ninactive_border_color {}\n\
         active_tab_foreground {}\nactive_tab_background {}\ninactive_tab_foreground {}\n\
         inactive_tab_background {}\ntab_bar_background {}\n",
        colours.name,
        hex(b[0x05]),
        hex(b[0x00]),
        hex(b[0x05]),
        hex(b[0x02]),
        hex(b[0x05]),
        hex(b[0x00]),
        hex(colours.accent),
        hex(colours.accent),
        hex(b[0x02]),
        hex(colours.on_accent),
        hex(colours.accent),
        hex(b[0x04]),
        hex(b[0x01]),
        hex(b[0x01]),
    );
    for (index, colour) in colours.ansi().iter().enumerate() {
        text.push_str(&format!("color{index} {}\n", hex(*colour)));
    }
    text
}

pub fn foot_ini(colours: &Colours) -> String {
    let b = &colours.base;
    let plain = |colour: Colour| hex(colour)[1..].to_string();
    let ansi = colours.ansi();
    let mut text = format!(
        "# Written by gevrek from its theme's palette ({}).\n[colors]\nforeground={}\n\
         background={}\nselection-foreground={}\nselection-background={}\ncursor={} {}\nurls={}\n",
        colours.name,
        plain(b[0x05]),
        plain(b[0x00]),
        plain(b[0x05]),
        plain(b[0x02]),
        plain(b[0x00]),
        plain(b[0x05]),
        plain(colours.accent),
    );
    for (index, colour) in ansi[..8].iter().enumerate() {
        text.push_str(&format!("regular{index}={}\n", plain(*colour)));
    }
    for (index, colour) in ansi[8..].iter().enumerate() {
        text.push_str(&format!("bright{index}={}\n", plain(*colour)));
    }
    text
}

const ANSI_NAMES: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

pub fn alacritty_toml(colours: &Colours) -> String {
    let b = &colours.base;
    let ansi = colours.ansi();
    let mut text = format!(
        "# Written by gevrek from its theme's palette ({}).\n[colors.primary]\n\
         background = \"{}\"\nforeground = \"{}\"\n\n[colors.cursor]\ntext = \"{}\"\n\
         cursor = \"{}\"\n\n[colors.selection]\ntext = \"{}\"\nbackground = \"{}\"\n",
        colours.name,
        hex(b[0x00]),
        hex(b[0x05]),
        hex(b[0x00]),
        hex(b[0x05]),
        hex(b[0x05]),
        hex(b[0x02]),
    );
    for (table, from) in [("normal", 0), ("bright", 8)] {
        text.push_str(&format!("\n[colors.{table}]\n"));
        for (index, name) in ANSI_NAMES.iter().enumerate() {
            text.push_str(&format!("{name} = \"{}\"\n", hex(ansi[from + index])));
        }
    }
    text
}

/// Beacon's `theme.toml`, which it reads beside its settings: the window's
/// colours and the terminal's.
pub fn beacon_toml(colours: &Colours) -> String {
    let b = &colours.base;
    let mut text = format!(
        "# Written by gevrek from its theme's palette ({}).\n",
        colours.name
    );
    for (name, colour) in [
        ("background", b[0x00]),
        ("foreground", b[0x05]),
        ("cursor", b[0x05]),
        ("selection", b[0x02]),
        ("chrome", b[0x01]),
        ("tab", b[0x02]),
        ("panel", b[0x01]),
        ("text", b[0x05]),
        ("text-dim", b[0x04]),
        ("accent", colours.accent),
        ("danger", b[0x08]),
    ] {
        text.push_str(&format!("{name} = \"{}\"\n", hex(colour)));
    }
    text.push_str("\n[palette]\n");
    let ansi = colours.ansi();
    for (bright, from) in [("", 0), ("bright-", 8)] {
        for (index, name) in ANSI_NAMES.iter().enumerate() {
            let colour = hex(ansi[from + index]);
            text.push_str(&format!("{bright}{name} = \"{colour}\"\n"));
        }
    }
    text
}

pub fn wezterm_toml(colours: &Colours) -> String {
    let b = &colours.base;
    let ansi = colours.ansi();
    let list = |from: usize| {
        ansi[from..from + 8]
            .iter()
            .map(|colour| format!("\"{}\"", hex(*colour)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "# Written by gevrek from its theme's palette ({}).\n[colors]\nforeground = \"{}\"\n\
         background = \"{}\"\ncursor_bg = \"{}\"\ncursor_fg = \"{}\"\ncursor_border = \"{}\"\n\
         selection_fg = \"{}\"\nselection_bg = \"{}\"\nansi = [{}]\nbrights = [{}]\n\n\
         [metadata]\nname = \"gevrek\"\n",
        colours.name,
        hex(b[0x05]),
        hex(b[0x00]),
        hex(b[0x05]),
        hex(b[0x00]),
        hex(b[0x05]),
        hex(b[0x05]),
        hex(b[0x02]),
        list(0),
        list(8),
    )
}

/// Windows Terminal's colour scheme, called gevrek.
pub fn windows_terminal_scheme(colours: &Colours) -> Value {
    let b = &colours.base;
    let ansi = colours.ansi();
    let names = [
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "purple",
        "cyan",
        "white",
        "brightBlack",
        "brightRed",
        "brightGreen",
        "brightYellow",
        "brightBlue",
        "brightPurple",
        "brightCyan",
        "brightWhite",
    ];
    let mut scheme = serde_json::Map::new();
    scheme.insert("name".into(), "gevrek".into());
    scheme.insert("background".into(), hex(b[0x00]).into());
    scheme.insert("foreground".into(), hex(b[0x05]).into());
    scheme.insert("cursorColor".into(), hex(b[0x05]).into());
    scheme.insert("selectionBackground".into(), hex(b[0x02]).into());
    for (name, colour) in names.iter().zip(ansi) {
        scheme.insert((*name).into(), hex(colour).into());
    }
    serde_json::json!({ "schemes": [Value::Object(scheme)] })
}

/// The settings files of Windows Terminal there are (the Store's, its
/// preview's, and one unpackaged).
fn windows_terminal_settings(places: &Places) -> Vec<PathBuf> {
    [
        "Packages/Microsoft.WindowsTerminal_8wekyb3d8bbwe/LocalState/settings.json",
        "Packages/Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe/LocalState/settings.json",
        "Microsoft/Windows Terminal/settings.json",
    ]
    .iter()
    .map(|at| places.data.join(at))
    .filter(|path| path.is_file())
    .collect()
}

/// A template of the user's own (`templates/<name>.json` beside the
/// configuration).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Template {
    /// The template, beside this file (or a whole path).
    input: String,
    /// Where it is written, filled in.
    output: String,
    /// Done only where this is there (the program's folder, say).
    requires: Option<String>,
    /// Run (by the system's shell) when the output changed.
    post_hook: Option<String>,
}

/// A name the configuration gives that may be a template's: no folders,
/// nothing hidden.
fn template_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn shell_hook(command: &str) -> Vec<String> {
    if cfg!(windows) {
        vec!["cmd".into(), "/C".into(), command.into()]
    } else {
        vec!["sh".into(), "-c".into(), command.into()]
    }
}

/// What is to be done for one program. `Ok(None)`: it is not there (its
/// settings' folder is missing): nothing is done, nothing is wrong.
pub fn plan(name: &str, colours: &Colours, places: &Places) -> Result<Option<Plan>, String> {
    let mut plan = Plan::default();
    let on_windows = cfg!(windows);
    match name {
        "gtk" if !on_windows => {
            let css = gtk_css(colours);
            for version in ["gtk-3.0", "gtk-4.0"] {
                let folder = places.config.join(version);
                plan.files
                    .push((folder.join("gevrek-colours.css"), css.clone()));
                plan.lines.push((
                    folder.join("gtk.css"),
                    "@import url(\"gevrek-colours.css\");".to_string(),
                    At::Start,
                ));
            }
            plan.settings.push((
                Setting::Gsettings {
                    schema: "org.gnome.desktop.interface".into(),
                    key: "color-scheme".into(),
                },
                Held::Text(if colours.light {
                    "'prefer-light'".into()
                } else {
                    "'prefer-dark'".into()
                }),
            ));
        }
        "qt" if !on_windows => {
            let mut any = false;
            if places.config.join("kdeglobals").is_file() {
                any = true;
                plan.files.push((
                    places.data.join("color-schemes").join("Gevrek.colors"),
                    kde_colors(colours),
                ));
                plan.settings
                    .push((Setting::KdeScheme, Held::Text("Gevrek".into())));
            }
            for (tool, with_accent) in [("qt5ct", false), ("qt6ct", true)] {
                let folder = places.config.join(tool);
                let conf = folder.join(format!("{tool}.conf"));
                if !conf.is_file() {
                    continue;
                }
                any = true;
                let colours_file = folder.join("colors").join("gevrek.conf");
                plan.files
                    .push((colours_file.clone(), qtct_colors(colours, with_accent)));
                plan.settings.push((
                    Setting::Ini {
                        path: conf.clone(),
                        section: "Appearance".into(),
                        key: "color_scheme_path".into(),
                    },
                    Held::Text(colours_file.to_string_lossy().into_owned()),
                ));
                plan.settings.push((
                    Setting::Ini {
                        path: conf,
                        section: "Appearance".into(),
                        key: "custom_palette".into(),
                    },
                    Held::Text("true".into()),
                ));
            }
            if !any {
                return Ok(None);
            }
        }
        "kitty" if !on_windows => {
            let folder = places.config.join("kitty");
            if !folder.is_dir() {
                return Ok(None);
            }
            plan.files
                .push((folder.join("gevrek-colours.conf"), kitty_conf(colours)));
            plan.lines.push((
                folder.join("kitty.conf"),
                "include gevrek-colours.conf".into(),
                At::End,
            ));
            // (kitty reads its configuration again on SIGUSR1.)
            plan.hooks.push(vec![
                "pkill".into(),
                "-USR1".into(),
                "-x".into(),
                "kitty".into(),
            ]);
        }
        "foot" if !on_windows => {
            let folder = places.config.join("foot");
            if !folder.is_dir() {
                return Ok(None);
            }
            let file = folder.join("gevrek-colours.ini");
            plan.lines.push((
                folder.join("foot.ini"),
                format!("include={}", file.display()),
                At::Start,
            ));
            plan.files.push((file, foot_ini(colours)));
            plan.notes
                .push("foot: windows opened from now on have the colours.".into());
        }
        "beacon" => {
            // (It looks for the file itself, and takes it as it changes: its
            // settings need no line. Earlier than 1.0.10 it passes it by.)
            let folder = places.config.join(if cfg!(target_os = "linux") {
                "beacon"
            } else {
                "Beacon"
            });
            if !folder.is_dir() {
                return Ok(None);
            }
            plan.files
                .push((folder.join("theme.toml"), beacon_toml(colours)));
        }
        "alacritty" => {
            let folder = places.config.join("alacritty");
            if !folder.is_dir() {
                return Ok(None);
            }
            let file = folder.join("gevrek-colours.toml");
            let conf = folder.join("alacritty.toml");
            let import = format!("'{}'", file.display());
            let existing = std::fs::read_to_string(&conf).unwrap_or_default();
            if existing.contains("gevrek-colours.toml") {
                // (Brought in already, by gevrek or by hand.)
            } else if existing.lines().any(|line| line.trim() == "[general]") {
                if general_has_import(&existing) {
                    plan.notes.push(format!(
                        "alacritty: add {import} to the import list in {} by hand.",
                        conf.display()
                    ));
                } else {
                    plan.lines.push((
                        conf,
                        format!("import = [{import}]"),
                        At::After("[general]".into()),
                    ));
                }
            } else {
                plan.lines
                    .push((conf, format!("general.import = [{import}]"), At::Start));
            }
            plan.files.push((file, alacritty_toml(colours)));
        }
        "wezterm" => {
            let folder = places.wezterm();
            if !folder.is_dir() && !places.home.join(".wezterm.lua").is_file() {
                return Ok(None);
            }
            plan.files.push((
                folder.join("colors").join("gevrek.toml"),
                wezterm_toml(colours),
            ));
            plan.notes.push(
                "wezterm: set config.color_scheme = \"gevrek\" in its configuration to use the \
                 colours."
                    .into(),
            );
        }
        "windows-terminal" if on_windows || !places.system => {
            let settings = windows_terminal_settings(places);
            if settings.is_empty() {
                return Ok(None);
            }
            let fragment = places
                .data
                .join("Microsoft/Windows Terminal/Fragments/gevrek/colours.json");
            plan.files.push((
                fragment,
                serde_json::to_string_pretty(&windows_terminal_scheme(colours)).unwrap_or_default(),
            ));
            for path in settings {
                plan.settings.push((
                    Setting::Json {
                        path,
                        pointer: "/profiles/defaults/colorScheme".into(),
                    },
                    Held::Json("gevrek".into()),
                ));
            }
        }
        "windows" if on_windows => {
            let abgr = |(red, green, blue): Colour| {
                0xFF00_0000 | (u32::from(blue) << 16) | (u32::from(green) << 8) | u32::from(red)
            };
            let argb = |(red, green, blue): Colour| {
                0xC400_0000 | (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)
            };
            let shades = gevrek_model::app_colours::shades(colours.accent);
            let palette: Vec<u8> = shades
                .iter()
                .flat_map(|(red, green, blue)| [*red, *green, *blue, 0xFF])
                .collect();
            let dwm = r"Software\Microsoft\Windows\DWM";
            let accent = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
            let personal = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
            let registry = |key: &str, name: &str| Setting::Registry {
                key: key.into(),
                name: name.into(),
            };
            plan.settings.extend([
                // (Windows no longer takes the colour from the wallpaper
                // itself: gevrek gives it.)
                (
                    registry(r"Control Panel\Desktop", "AutoColorization"),
                    Held::Number(0),
                ),
                (
                    registry(dwm, "AccentColor"),
                    Held::Number(abgr(colours.accent)),
                ),
                (
                    registry(dwm, "ColorizationColor"),
                    Held::Number(argb(colours.accent)),
                ),
                (
                    registry(dwm, "ColorizationAfterglow"),
                    Held::Number(argb(colours.accent)),
                ),
                (registry(accent, "AccentPalette"), Held::Bytes(palette)),
                (
                    registry(accent, "AccentColorMenu"),
                    Held::Number(abgr(shades[3])),
                ),
                (
                    registry(accent, "StartColorMenu"),
                    Held::Number(abgr(shades[5])),
                ),
                (
                    registry(personal, "AppsUseLightTheme"),
                    Held::Number(u32::from(colours.light)),
                ),
            ]);
            plan.broadcast = true;
        }
        _ if ALL_KNOWN.contains(&name) => {
            return Err(format!("{name}: there is none of it on this system."));
        }
        _ => {
            if !template_name(name) {
                return Err(format!(
                    "{name}: no program of that name, and no template's name."
                ));
            }
            let folder = places.gevrek.join("templates");
            let file = folder.join(format!("{name}.json"));
            let Ok(text) = std::fs::read_to_string(&file) else {
                return Err(format!(
                    "{name}: no program of that name, nor a template at {}.",
                    file.display()
                ));
            };
            let template: Template = serde_json::from_str(&text)
                .map_err(|error| format!("{}: {error}", file.display()))?;
            if template.input.is_empty() || template.output.is_empty() {
                return Err(format!(
                    "{}: it needs its input and its output.",
                    file.display()
                ));
            }
            if let Some(requires) = &template.requires {
                if !places.expand(requires).exists() {
                    return Ok(None);
                }
            }
            let input = folder.join(places.expand(&template.input));
            let input_text = std::fs::read_to_string(&input)
                .map_err(|error| format!("{}: {error}", input.display()))?;
            let (filled, unknown) = fill(&input_text, colours);
            if !unknown.is_empty() {
                plan.notes.push(format!(
                    "{}: no colour is called {}.",
                    input.display(),
                    unknown.join(", ")
                ));
            }
            plan.files.push((places.expand(&template.output), filled));
            if let Some(hook) = &template.post_hook {
                plan.hooks.push(shell_hook(hook));
            }
        }
    }
    Ok(Some(plan))
}

/// Whether alacritty's `[general]` table has an `import` of its own.
fn general_has_import(text: &str) -> bool {
    let mut in_general = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_general = line == "[general]";
        } else if in_general && line.starts_with("import") {
            return true;
        }
    }
    false
}

// --- Lines and settings of other files ---------------------------------------

/// The text with the line in it (where `at` says); `None`: it is there.
fn with_line(text: &str, line: &str, at: &At) -> Option<String> {
    if text.lines().any(|there| there.trim() == line.trim()) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + line.len() + 1);
    match at {
        At::Start => {
            out.push_str(line);
            out.push('\n');
            out.push_str(text);
        }
        At::End => {
            out.push_str(text);
            if !text.is_empty() && !text.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(line);
            out.push('\n');
        }
        At::After(header) => {
            let mut placed = false;
            for there in text.split_inclusive('\n') {
                out.push_str(there);
                if !placed && there.trim() == header.trim() {
                    if !there.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push_str(line);
                    out.push('\n');
                    placed = true;
                }
            }
            if !placed {
                return with_line(text, &format!("{header}\n{line}"), &At::End);
            }
        }
    }
    Some(out)
}

/// The text without the line (each time it is there).
fn without_line(text: &str, line: &str) -> String {
    text.split_inclusive('\n')
        .filter(|there| there.trim() != line.trim())
        .collect()
}

/// An INI key's value, and the text with it set to `value` (none: taken
/// out).
fn ini_set(text: &str, section: &str, key: &str, value: Option<&str>) -> (Option<String>, String) {
    let header = format!("[{section}]");
    let mut out = String::with_capacity(text.len() + 64);
    let mut old = None;
    let mut in_section = false;
    let mut seen_section = false;
    let mut placed = false;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_section && !placed {
                if let Some(value) = value {
                    out.push_str(&format!("{key}={value}\n"));
                }
                placed = true;
            }
            in_section = trimmed == header;
            seen_section |= in_section;
        } else if in_section {
            if let Some((name, there)) = trimmed.split_once('=') {
                if name.trim() == key {
                    old = Some(there.trim().to_string());
                    if !placed {
                        if let Some(value) = value {
                            out.push_str(&format!("{key}={value}\n"));
                        }
                        placed = true;
                    }
                    continue;
                }
            }
        }
        out.push_str(line);
        if lines.peek().is_none() && !line.ends_with('\n') {
            out.push('\n');
        }
    }
    if !placed {
        if let Some(value) = value {
            if !seen_section {
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push('\n');
                }
                out.push_str(&header);
                out.push('\n');
            }
            out.push_str(&format!("{key}={value}\n"));
        }
    }
    (old, out)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|_| {
        format!(
            "{}: it has comments or is not plain JSON; gevrek leaves it as it is.",
            path.display()
        )
    })
}

/// A JSON value set at a pointer (the objects on the way made), or taken
/// out (`None`).
fn json_set(document: &mut Value, pointer: &str, value: Option<Value>) {
    let parts: Vec<String> = pointer
        .split('/')
        .skip(1)
        .map(|part| part.replace("~1", "/").replace("~0", "~"))
        .collect();
    let Some((last, way)) = parts.split_last() else {
        return;
    };
    let mut at = document;
    for part in way {
        if !at.is_object() {
            return;
        }
        at = at
            .as_object_mut()
            .expect("an object")
            .entry(part.clone())
            .or_insert_with(|| Value::Object(Default::default()));
    }
    if let Some(object) = at.as_object_mut() {
        match value {
            Some(value) => {
                object.insert(last.clone(), value);
            }
            None => {
                object.remove(last);
            }
        }
    }
}

/// What a setting holds now.
fn read_setting(setting: &Setting, places: &Places) -> Result<Option<Held>, String> {
    match setting {
        Setting::Ini { path, section, key } => {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            Ok(ini_set(&text, section, key, None).0.map(Held::Text))
        }
        Setting::Json { path, pointer } => {
            Ok(read_json(path)?.pointer(pointer).cloned().map(Held::Json))
        }
        Setting::Gsettings { schema, key } => {
            if !places.system {
                return Ok(None);
            }
            let out = std::process::Command::new("gsettings")
                .args(["get", schema, key])
                .output()
                .map_err(|error| format!("gsettings: {error}"))?;
            Ok(out
                .status
                .success()
                .then(|| Held::Text(String::from_utf8_lossy(&out.stdout).trim().to_string())))
        }
        Setting::KdeScheme => {
            let text =
                std::fs::read_to_string(places.config.join("kdeglobals")).unwrap_or_default();
            Ok(ini_set(&text, "General", "ColorScheme", None)
                .0
                .map(Held::Text))
        }
        Setting::Registry { key, name } => registry::read(key, name, places.system),
    }
}

/// A setting given a value (none: taken out, or put back as it was).
fn write_setting(setting: &Setting, value: Option<&Held>, places: &Places) -> Result<(), String> {
    match (setting, value) {
        (Setting::Ini { path, section, key }, value) => {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            let value = match value {
                Some(Held::Text(text)) => Some(text.as_str()),
                _ => None,
            };
            let (_, new) = ini_set(&text, section, key, value);
            write_whole(path, &new).map_err(|error| format!("{}: {error}", path.display()))
        }
        (Setting::Json { path, pointer }, value) => {
            let mut document = read_json(path)?;
            let value = match value {
                Some(Held::Json(value)) => Some(value.clone()),
                Some(Held::Text(text)) => Some(Value::String(text.clone())),
                _ => None,
            };
            json_set(&mut document, pointer, value);
            let text = serde_json::to_string_pretty(&document).unwrap_or_default();
            write_whole(path, &text).map_err(|error| format!("{}: {error}", path.display()))
        }
        (Setting::Gsettings { schema, key }, value) => {
            if !places.system {
                return Ok(());
            }
            let mut command = std::process::Command::new("gsettings");
            match value {
                Some(Held::Text(text)) => command.args(["set", schema, key, text]),
                _ => command.args(["reset", schema, key]),
            };
            run(&mut command)
        }
        (Setting::KdeScheme, value) => {
            if !places.system {
                return Ok(());
            }
            let name = match value {
                Some(Held::Text(text)) => text.clone(),
                _ => "BreezeLight".to_string(),
            };
            let name = if name.is_empty() {
                "BreezeLight".into()
            } else {
                name
            };
            run(std::process::Command::new("plasma-apply-colorscheme").arg(name))
        }
        (Setting::Registry { key, name }, value) => {
            registry::write(key, name, value, places.system)
        }
    }
}

/// A program run, waited for a while (ten seconds at most), its output
/// let be.
fn run(command: &mut std::process::Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("{name}: {error}"))?;
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            // (A child is waited for with a limit only by looking.)
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                return Err(format!("{name}: still running after ten seconds; let be."));
            }
            Err(error) => return Err(format!("{name}: {error}")),
        }
    }
}

#[cfg(windows)]
mod registry {
    use super::Held;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WPARAM};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY,
        REG_DWORD, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };

    pub fn read(key: &str, name: &str, system: bool) -> Result<Option<Held>, String> {
        if !system {
            return Ok(None);
        }
        let (key_w, name_w) = (HSTRING::from(key), HSTRING::from(name));
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY: the strings live through the call; no data is asked for,
        // only its size.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key_w.as_ptr()),
                PCWSTR(name_w.as_ptr()),
                RRF_RT_REG_DWORD | RRF_RT_REG_BINARY,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if found == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if found != ERROR_SUCCESS {
            return Err(format!("{key}\\{name}: {found:?}"));
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: `data` holds `size` bytes, as the call is told.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key_w.as_ptr()),
                PCWSTR(name_w.as_ptr()),
                RRF_RT_REG_DWORD | RRF_RT_REG_BINARY,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if read != ERROR_SUCCESS {
            return Err(format!("{key}\\{name}: {read:?}"));
        }
        data.truncate(size as usize);
        Ok(Some(if kind == REG_DWORD && data.len() == 4 {
            Held::Number(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
        } else {
            Held::Bytes(data)
        }))
    }

    pub fn write(key: &str, name: &str, value: Option<&Held>, system: bool) -> Result<(), String> {
        if !system {
            return Ok(());
        }
        let (key_w, name_w) = (HSTRING::from(key), HSTRING::from(name));
        // SAFETY: the strings and the data live through the call, and each
        // is as long as the call is told.
        let done = unsafe {
            match value {
                Some(Held::Number(number)) => RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key_w.as_ptr()),
                    PCWSTR(name_w.as_ptr()),
                    REG_DWORD.0,
                    Some((number as *const u32).cast()),
                    4,
                ),
                Some(Held::Bytes(bytes)) => RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key_w.as_ptr()),
                    PCWSTR(name_w.as_ptr()),
                    REG_BINARY.0,
                    Some(bytes.as_ptr().cast()),
                    bytes.len() as u32,
                ),
                _ => {
                    let gone = RegDeleteKeyValueW(
                        HKEY_CURRENT_USER,
                        PCWSTR(key_w.as_ptr()),
                        PCWSTR(name_w.as_ptr()),
                    );
                    if gone == ERROR_FILE_NOT_FOUND {
                        ERROR_SUCCESS
                    } else {
                        gone
                    }
                }
            }
        };
        if done == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("{key}\\{name}: {done:?}"))
        }
    }

    /// Every window told that the colours changed.
    pub fn broadcast() {
        let what = HSTRING::from("ImmersiveColorSet");
        // SAFETY: `what` lives through the call (which waits, two seconds
        // at most, for every window).
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(what.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                2000,
                None,
            );
        }
    }
}

#[cfg(not(windows))]
mod registry {
    use super::Held;

    pub fn read(_: &str, _: &str, _: bool) -> Result<Option<Held>, String> {
        Ok(None)
    }

    pub fn write(_: &str, _: &str, _: Option<&Held>, _: bool) -> Result<(), String> {
        Ok(())
    }

    pub fn broadcast() {}
}

// --- Doing and taking back ---------------------------------------------------

/// Gevrek's file taken away, unless it was changed since by another.
fn take_file(written: &Written, problems: &mut Vec<String>) {
    match std::fs::read_to_string(&written.path) {
        Ok(text) if hash(&text) == written.hash => {
            if let Err(error) = std::fs::remove_file(&written.path) {
                problems.push(format!("{}: {error}", written.path.display()));
            }
        }
        Ok(_) => problems.push(format!(
            "{}: changed since gevrek wrote it; left as it is.",
            written.path.display()
        )),
        Err(_) => {}
    }
}

fn take_line(added: &Added, problems: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(&added.path) else {
        return;
    };
    let rest = without_line(&text, &added.line);
    let outcome = if added.made && rest.trim().is_empty() {
        std::fs::remove_file(&added.path)
    } else if rest != text {
        write_whole(&added.path, &rest)
    } else {
        Ok(())
    };
    if let Err(error) = outcome {
        problems.push(format!("{}: {error}", added.path.display()));
    }
}

/// All that was done for one program taken back.
fn take_back(done: &Done, places: &Places, problems: &mut Vec<String>) -> bool {
    let mut broadcast = false;
    for changed in &done.settings {
        if let Err(problem) = write_setting(&changed.setting, changed.before.as_ref(), places) {
            problems.push(problem);
        }
        broadcast |= matches!(changed.setting, Setting::Registry { .. });
    }
    for added in &done.lines {
        take_line(added, problems);
    }
    for written in &done.files {
        take_file(written, problems);
    }
    broadcast
}

/// The programs given the colours (the others named before taken back).
/// `None`: no palette: everything taken back. Returns the record.
pub fn carry_out(colours: Option<&Colours>, wanted: &[String], places: &Places) -> Record {
    let mut record = Record::read(&places.record);
    let mut problems = Vec::new();
    let mut broadcast = false;
    let wanted: Vec<&String> = match colours {
        Some(_) => wanted.iter().collect(),
        None => Vec::new(),
    };
    // Those no longer named: taken back.
    let gone: Vec<String> = record
        .done
        .keys()
        .filter(|name| !wanted.iter().any(|wanted| wanted == name))
        .cloned()
        .collect();
    for name in gone {
        if let Some(done) = record.done.remove(&name) {
            broadcast |= take_back(&done, places, &mut problems);
        }
    }
    let mut applied = Vec::new();
    if let Some(colours) = colours {
        for name in wanted {
            let plan = match plan(name, colours, places) {
                Ok(Some(plan)) => plan,
                Ok(None) => {
                    // Not there (any more): what was done is taken back.
                    if let Some(done) = record.done.remove(name) {
                        broadcast |= take_back(&done, places, &mut problems);
                    }
                    continue;
                }
                Err(problem) => {
                    problems.push(problem);
                    continue;
                }
            };
            let mut done = record.done.remove(name).unwrap_or_default();
            let changed = carry_out_plan(&plan, &mut done, places, &mut problems);
            broadcast |= changed && plan.broadcast;
            problems.extend(plan.notes.iter().cloned());
            record.done.insert(name.clone(), done);
            applied.push(name.clone());
        }
    }
    if broadcast && places.system {
        registry::broadcast();
    }
    record.applied = applied;
    record.palette = colours.map(|colours| colours.name.clone());
    record.problems = problems;
    for problem in &record.problems {
        log::info!("theme for other programs: {problem}");
    }
    if let Err(error) = record.write(&places.record) {
        log::warn!(
            "theme for other programs: {}: {error}",
            places.record.display()
        );
    }
    record
}

/// One program's plan carried out, `done` kept up with it; what it no
/// longer has taken back. Whether anything changed.
fn carry_out_plan(
    plan: &Plan,
    done: &mut Done,
    places: &Places,
    problems: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    // Files of gevrek's own.
    let mut files = Vec::new();
    for (path, text) in &plan.files {
        let same = std::fs::read_to_string(path).is_ok_and(|there| there == *text);
        if !same {
            if let Err(error) = write_whole(path, text) {
                problems.push(format!("{}: {error}", path.display()));
                continue;
            }
            changed = true;
        }
        files.push(Written {
            path: path.clone(),
            hash: hash(text),
        });
    }
    for old in &done.files {
        if !files.iter().any(|new| new.path == old.path) {
            take_file(old, problems);
        }
    }
    done.files = files;
    // Lines in the user's own.
    let mut lines = Vec::new();
    for (path, line, at) in &plan.lines {
        let was = std::fs::read_to_string(path).ok();
        let made = done
            .lines
            .iter()
            .find(|added| added.path == *path && added.line == *line)
            .map_or(was.is_none(), |added| added.made);
        if let Some(new) = with_line(was.as_deref().unwrap_or(""), line, at) {
            if let Err(error) = write_whole(path, &new) {
                problems.push(format!("{}: {error}", path.display()));
                continue;
            }
            changed = true;
        }
        lines.push(Added {
            path: path.clone(),
            line: line.clone(),
            made,
        });
    }
    for old in &done.lines {
        if !lines
            .iter()
            .any(|new| new.path == old.path && new.line == old.line)
        {
            take_line(old, problems);
        }
    }
    done.lines = lines;
    // Settings: what they held first is kept, to be put back.
    let mut settings = Vec::new();
    for (setting, value) in &plan.settings {
        let earlier = done
            .settings
            .iter()
            .find(|changed| changed.setting == *setting);
        let now = match read_setting(setting, places) {
            Ok(now) => now,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let before = match earlier {
            Some(earlier) => earlier.before.clone(),
            None => now.clone(),
        };
        if now.as_ref() != Some(value) {
            if let Err(problem) = write_setting(setting, Some(value), places) {
                problems.push(problem);
                continue;
            }
            changed = true;
        }
        settings.push(Changed {
            setting: setting.clone(),
            before,
        });
    }
    for old in &done.settings {
        if !settings.iter().any(|new| new.setting == old.setting) {
            if let Err(problem) = write_setting(&old.setting, old.before.as_ref(), places) {
                problems.push(problem);
            }
        }
    }
    done.settings = settings;
    if changed && places.system {
        for hook in &plan.hooks {
            if let Some((program, arguments)) = hook.split_first() {
                if let Err(problem) = run(std::process::Command::new(program).args(arguments)) {
                    problems.push(problem);
                }
            }
        }
    }
    // (Windows Terminal reads its fragments again when its settings
    // change: they are touched.)
    if changed {
        for (setting, _) in &plan.settings {
            if let Setting::Json { path, .. } = setting {
                if let Ok(file) = std::fs::File::options().append(true).open(path) {
                    let _ = file.set_modified(std::time::SystemTime::now());
                }
            }
        }
    }
    changed
}

/// What the shell wants done, carried out on a thread of its own.
pub struct Applier {
    sender: Option<mpsc::Sender<(Option<Colours>, Vec<String>)>>,
    last: Option<(Option<Colours>, Vec<String>)>,
}

impl Default for Applier {
    fn default() -> Self {
        Self::new()
    }
}

impl Applier {
    pub fn new() -> Self {
        Self {
            sender: None,
            last: None,
        }
    }

    /// The colours given to the programs named (none: to none, and what
    /// was done taken back). The same as last time: nothing is done.
    pub fn want(&mut self, colours: Option<Colours>, programs: &[String]) {
        let programs = if colours.is_some() {
            programs.to_vec()
        } else {
            Vec::new()
        };
        let wish = (colours, programs);
        if self.last.as_ref() == Some(&wish) {
            return;
        }
        // (Nothing asked, and nothing asked before: nothing to start.)
        if self.last.is_none() && wish.1.is_empty() {
            let record = Record::read(&Places::of_this_system().record);
            if record.done.is_empty() {
                self.last = Some(wish);
                return;
            }
        }
        self.last = Some(wish.clone());
        let sender = self.sender.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel::<(Option<Colours>, Vec<String>)>();
            let _ = std::thread::Builder::new()
                .name("gevrek-app-colours".into())
                .spawn(move || {
                    let places = Places::of_this_system();
                    while let Ok(mut wish) = receiver.recv() {
                        // The last wish is the one carried out.
                        while let Ok(later) = receiver.try_recv() {
                            wish = later;
                        }
                        carry_out(wish.0.as_ref(), &wish.1, &places);
                    }
                });
            sender
        });
        let _ = sender.send(wish);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gevrek_model::settings::ThemeProfile;

    fn ocean() -> Colours {
        gevrek_model::app_colours::colours_of(
            &ThemeProfile {
                palette: Some("Ocean".into()),
                ..ThemeProfile::default()
            },
            None,
        )
        .unwrap()
    }

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn places(name: &str) -> (Folder, Places) {
        let root =
            std::env::temp_dir().join(format!("gevrek-app-colours-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let places = Places {
            home: root.join("home"),
            config: root.join("home/.config"),
            data: root.join("home/.local/share"),
            gevrek: root.join("gevrek"),
            record: root.join("state/applied.json"),
            system: false,
        };
        (Folder(root), places)
    }

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_line_goes_where_it_is_asked_once() {
        assert_eq!(with_line("a\n", "x", &At::Start).as_deref(), Some("x\na\n"));
        assert_eq!(with_line("a", "x", &At::End).as_deref(), Some("a\nx\n"));
        assert_eq!(with_line("a\n x \n", "x", &At::End), None);
        assert_eq!(
            with_line(
                "[a]\nk=1\n[general]\nlive=true\n",
                "import = []",
                &At::After("[general]".into())
            )
            .as_deref(),
            Some("[a]\nk=1\n[general]\nimport = []\nlive=true\n")
        );
        assert_eq!(without_line("x\na\nx\n", "x"), "a\n");
    }

    #[test]
    fn an_ini_key_is_set_and_put_back() {
        let text = "[Appearance]\nstyle=Fusion\ncolor_scheme_path=/a\n\n[Fonts]\nfixed=x\n";
        let (old, set) = ini_set(text, "Appearance", "color_scheme_path", Some("/g"));
        assert_eq!(old.as_deref(), Some("/a"));
        assert_eq!(
            set,
            "[Appearance]\nstyle=Fusion\ncolor_scheme_path=/g\n\n[Fonts]\nfixed=x\n"
        );
        let (old, added) = ini_set(text, "Appearance", "custom_palette", Some("true"));
        assert_eq!(old, None);
        assert_eq!(
            added,
            "[Appearance]\nstyle=Fusion\ncolor_scheme_path=/a\n\ncustom_palette=true\n[Fonts]\nfixed=x\n"
        );
        let (_, gone) = ini_set(&added, "Appearance", "custom_palette", None);
        assert!(!gone.contains("custom_palette"));
        let (_, made) = ini_set("", "Appearance", "k", Some("v"));
        assert_eq!(made, "[Appearance]\nk=v\n");
    }

    // (kitty is none of Windows'.)
    #[cfg(not(windows))]
    #[test]
    fn a_program_is_given_the_colours_and_has_them_taken_back() {
        let (_folder, places) = places("kitty");
        let kitty = places.config.join("kitty");
        std::fs::create_dir_all(&kitty).unwrap();
        std::fs::write(kitty.join("kitty.conf"), "font_size 12\n").unwrap();
        // Not there: nothing is done for it.
        let record = carry_out(Some(&ocean()), &names(&["kitty", "foot"]), &places);
        assert_eq!(record.applied, names(&["kitty"]));
        assert!(record.problems.is_empty(), "{:?}", record.problems);
        let conf = std::fs::read_to_string(kitty.join("kitty.conf")).unwrap();
        assert_eq!(conf, "font_size 12\ninclude gevrek-colours.conf\n");
        let colours = std::fs::read_to_string(kitty.join("gevrek-colours.conf")).unwrap();
        assert!(colours.contains("background #2b303b"));
        // Again: the same, and nothing written twice.
        carry_out(Some(&ocean()), &names(&["kitty"]), &places);
        assert_eq!(
            std::fs::read_to_string(kitty.join("kitty.conf")).unwrap(),
            conf
        );
        // No longer named: the line and the file go, the user's stays.
        let record = carry_out(Some(&ocean()), &[], &places);
        assert!(record.applied.is_empty());
        assert_eq!(
            std::fs::read_to_string(kitty.join("kitty.conf")).unwrap(),
            "font_size 12\n"
        );
        assert!(!kitty.join("gevrek-colours.conf").exists());
    }

    #[test]
    fn beacon_is_given_a_file_of_its_own_and_its_settings_are_not_touched() {
        let (_folder, places) = places("beacon");
        let name = if cfg!(target_os = "linux") {
            "beacon"
        } else {
            "Beacon"
        };
        let folder = places.config.join(name);
        // Not there: nothing is made for it.
        let record = carry_out(Some(&ocean()), &names(&["beacon"]), &places);
        assert!(record.applied.is_empty() && !folder.exists());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config.toml"), "[font]\nsize = 14.0\n").unwrap();
        let record = carry_out(Some(&ocean()), &names(&["beacon"]), &places);
        assert_eq!(record.applied, names(&["beacon"]));
        let given = std::fs::read_to_string(folder.join("theme.toml")).unwrap();
        assert!(given.contains("background = \"#2b303b\""));
        // No longer named: its own colours again.
        carry_out(Some(&ocean()), &[], &places);
        assert!(!folder.join("theme.toml").exists());
        let settings = std::fs::read_to_string(folder.join("config.toml")).unwrap();
        assert_eq!(settings, "[font]\nsize = 14.0\n");
    }

    #[test]
    fn a_file_changed_by_another_is_left_and_one_made_for_a_line_goes() {
        let (_folder, places) = places("gtk");
        std::fs::create_dir_all(&places.config).unwrap();
        if cfg!(windows) {
            // (GTK is none of Windows': said so.)
            let record = carry_out(Some(&ocean()), &names(&["gtk"]), &places);
            assert_eq!(record.problems.len(), 1);
            return;
        }
        carry_out(Some(&ocean()), &names(&["gtk"]), &places);
        let gtk3 = places.config.join("gtk-3.0");
        assert_eq!(
            std::fs::read_to_string(gtk3.join("gtk.css")).unwrap(),
            "@import url(\"gevrek-colours.css\");\n"
        );
        std::fs::write(gtk3.join("gevrek-colours.css"), "/* mine now */").unwrap();
        let record = carry_out(None, &names(&["gtk"]), &places);
        assert!(record
            .problems
            .iter()
            .any(|problem| problem.contains("changed since")));
        assert!(gtk3.join("gevrek-colours.css").exists());
        // The gtk.css gevrek made, with only its line in it, is gone.
        assert!(!gtk3.join("gtk.css").exists());
        assert!(!places.config.join("gtk-4.0/gevrek-colours.css").exists());
    }

    #[test]
    fn alacritty_is_given_its_import_where_its_file_allows() {
        let (_folder, places) = places("alacritty");
        let folder = places.config.join("alacritty");
        std::fs::create_dir_all(&folder).unwrap();
        let conf = folder.join("alacritty.toml");
        std::fs::write(&conf, "[window]\nopacity = 0.9\n").unwrap();
        carry_out(Some(&ocean()), &names(&["alacritty"]), &places);
        let text = std::fs::read_to_string(&conf).unwrap();
        assert!(text.starts_with("general.import = ['"), "{text}");
        carry_out(None, &[], &places);
        assert_eq!(
            std::fs::read_to_string(&conf).unwrap(),
            "[window]\nopacity = 0.9\n"
        );
        // A [general] table: under it.
        std::fs::write(&conf, "[general]\nlive_config_reload = true\n").unwrap();
        carry_out(Some(&ocean()), &names(&["alacritty"]), &places);
        let text = std::fs::read_to_string(&conf).unwrap();
        assert!(text.starts_with("[general]\nimport = ['"), "{text}");
        carry_out(None, &[], &places);
        // One with its own imports: said to be done by hand.
        std::fs::write(&conf, "[general]\nimport = ['a.toml']\n").unwrap();
        let record = carry_out(Some(&ocean()), &names(&["alacritty"]), &places);
        assert!(record
            .problems
            .iter()
            .any(|problem| problem.contains("by hand")));
        assert_eq!(
            std::fs::read_to_string(&conf).unwrap(),
            "[general]\nimport = ['a.toml']\n"
        );
    }

    #[test]
    fn windows_terminal_has_its_scheme_and_its_earlier_one_back() {
        let (_folder, places) = places("terminal");
        let settings = places
            .data
            .join("Packages/Microsoft.WindowsTerminal_8wekyb3d8bbwe/LocalState/settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(
            &settings,
            r#"{"profiles": {"defaults": {"colorScheme": "Campbell", "font": {"size": 11}}, "list": []}}"#,
        )
        .unwrap();
        carry_out(Some(&ocean()), &names(&["windows-terminal"]), &places);
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            now.pointer("/profiles/defaults/colorScheme"),
            Some(&"gevrek".into())
        );
        assert_eq!(
            now.pointer("/profiles/defaults/font/size"),
            Some(&11.into())
        );
        let fragment = places
            .data
            .join("Microsoft/Windows Terminal/Fragments/gevrek/colours.json");
        let scheme: Value =
            serde_json::from_str(&std::fs::read_to_string(&fragment).unwrap()).unwrap();
        assert_eq!(
            scheme.pointer("/schemes/0/background"),
            Some(&"#2b303b".into())
        );
        carry_out(None, &[], &places);
        let back: Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            back.pointer("/profiles/defaults/colorScheme"),
            Some(&"Campbell".into())
        );
        assert!(!fragment.exists());
    }

    #[test]
    fn a_template_of_ones_own_is_filled_in() {
        let (_folder, places) = places("template");
        let templates = places.gevrek.join("templates");
        std::fs::create_dir_all(&templates).unwrap();
        std::fs::write(templates.join("bar.txt"), "bg={{base00-hex}} {{nope}}").unwrap();
        std::fs::write(
            templates.join("bar.json"),
            r#"{"input": "bar.txt", "output": "~/out/bar.conf"}"#,
        )
        .unwrap();
        let record = carry_out(Some(&ocean()), &names(&["bar", "../x", "missing"]), &places);
        assert_eq!(
            std::fs::read_to_string(places.home.join("out/bar.conf")).unwrap(),
            "bg=2b303b {{nope}}"
        );
        assert_eq!(record.applied, names(&["bar"]));
        assert_eq!(record.problems.len(), 3, "{:?}", record.problems);
        // Wanting it where its program is not: passed by.
        std::fs::write(
            templates.join("bar.json"),
            r#"{"input": "bar.txt", "output": "~/out/bar.conf", "requires": "~/nothing"}"#,
        )
        .unwrap();
        carry_out(Some(&ocean()), &names(&["bar"]), &places);
        assert!(!places.home.join("out/bar.conf").exists());
    }

    #[test]
    fn every_program_is_given_text_that_names_its_colours() {
        let colours = ocean();
        assert!(gtk_css(&colours).contains("@define-color accent_bg_color #8fa1b3;"));
        assert!(kde_colors(&colours).contains("BackgroundNormal=43,48,59"));
        assert_eq!(
            qtct_colors(&colours, false)
                .lines()
                .nth(1)
                .unwrap()
                .matches('#')
                .count(),
            21
        );
        assert_eq!(
            qtct_colors(&colours, true)
                .lines()
                .nth(1)
                .unwrap()
                .matches('#')
                .count(),
            22
        );
        assert!(foot_ini(&colours).contains("regular1=bf616a"));
        assert!(alacritty_toml(&colours).contains("[colors.bright]"));
        assert!(wezterm_toml(&colours).contains("name = \"gevrek\""));
        let beacon = beacon_toml(&colours);
        assert!(beacon.contains("\naccent = \"#8fa1b3\"\n"));
        assert!(beacon.contains("\nbackground = \"#2b303b\"\n"));
        assert!(beacon.contains("[palette]\nblack = ") && beacon.contains("\nbright-white = "));
    }
}
