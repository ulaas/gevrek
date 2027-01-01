//! Keys, gestures and corners.

use super::*;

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

impl DesktopConfig {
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
}
