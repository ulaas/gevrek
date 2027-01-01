//! The shell: what it shows and how its parts look.

use super::*;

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
    /// The map of a space (the layout Space) in a corner of its display.
    pub space_map: SpaceMapProfile,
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
            space_map: Default::default(),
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
        if !(120..=480).contains(&self.space_map.width) {
            problems.push((
                "desktop.shell.space_map.width".to_string(),
                "The map of a space is 120 to 480 pixels wide".to_string(),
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

/// When the map of a space is shown.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMapShown {
    /// While one of its windows is out of view, or partly.
    #[default]
    Needed,
    /// Whenever the workspace is a space with windows.
    Always,
    Never,
}

/// The map of a space: its windows on the canvas, small, and the part of it
/// that is in view, over the windows in a corner of the display. A press on
/// a window there goes to it. Not shown while the space itself is seen from
/// far away (the overview of its windows), nor over a fullscreen window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SpaceMapProfile {
    pub shown: SpaceMapShown,
    pub corner: ScreenCorner,
    /// How wide it is at most, in logical pixels: 120 to 480.
    pub width: u32,
    /// Keys this version does not know: kept, and written back as they were.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for SpaceMapProfile {
    fn default() -> Self {
        Self {
            shown: SpaceMapShown::Needed,
            corner: ScreenCorner::BottomRight,
            width: 220,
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
