//! Programs that are started: at the start, and behind a key.

use super::*;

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
