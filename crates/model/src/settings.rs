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

mod animations;
mod appearance;
mod bindings;
mod checks;
mod launcher;
mod launches;
mod notifications;
mod panel;
mod shell;
mod window_rules;
mod workspaces;

pub use animations::*;
pub use appearance::*;
pub use bindings::*;
pub use checks::*;
pub use launcher::*;
pub use launches::*;
pub use notifications::*;
pub use panel::*;
pub use shell::*;
pub use window_rules::*;
pub use workspaces::*;

pub const DESKTOP_CONFIG_SCHEMA_VERSION: u32 = 31;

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

crate::tolerant_enum!(RuleEffect);

#[cfg(test)]
mod curve_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod workspace_rename_tests;

#[cfg(test)]
mod odd_value_tests;

#[cfg(test)]
mod workspace_per_display_tests;

#[cfg(test)]
mod module_copy_tests;
