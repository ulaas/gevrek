//! Rules for windows.

use super::*;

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
