//! Layout selection and options (the algorithms live in the engine).

use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// An axis used by flip-layout and resize-axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayoutAxis {
    Horizontal,
    Vertical,
    HorizontalAndVertical,
}

impl LayoutAxis {
    pub fn config_name(&self) -> &'static str {
        match self {
            LayoutAxis::Horizontal => "horizontal",
            LayoutAxis::Vertical => "vertical",
            LayoutAxis::HorizontalAndVertical => "horizontal-and-vertical",
        }
    }

    /// The horizontal component of this axis, if any.
    pub fn includes_horizontal(&self) -> bool {
        matches!(
            self,
            LayoutAxis::Horizontal | LayoutAxis::HorizontalAndVertical
        )
    }

    /// The vertical component of this axis, if any.
    pub fn includes_vertical(&self) -> bool {
        matches!(
            self,
            LayoutAxis::Vertical | LayoutAxis::HorizontalAndVertical
        )
    }
}

impl FromStr for LayoutAxis {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        match normalized.as_str() {
            "horizontal" | "h" => Ok(Self::Horizontal),
            "vertical" | "v" => Ok(Self::Vertical),
            "horizontal-and-vertical" | "both" => Ok(Self::HorizontalAndVertical),
            _ => Err(format!(
                "Unknown axis '{value}'; use horizontal, vertical, or horizontal-and-vertical"
            )),
        }
    }
}

/// Grow/shrink direction for tiled resize commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sizing {
    Increase,
    Decrease,
}

impl Sizing {
    pub fn config_name(&self) -> &'static str {
        match self {
            Sizing::Increase => "increase",
            Sizing::Decrease => "decrease",
        }
    }

    /// Apply this sizing to a pixel delta, producing the signed delta.
    pub fn apply(&self, delta: i32) -> i32 {
        match self {
            Sizing::Increase => delta,
            Sizing::Decrease => -delta,
        }
    }
}

impl FromStr for Sizing {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "increase" | "inc" | "+" => Ok(Self::Increase),
            "decrease" | "dec" | "-" => Ok(Self::Decrease),
            _ => Err(format!(
                "Unknown sizing '{value}'; use increase or decrease"
            )),
        }
    }
}

/// Layout types supported by the window manager
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum LayoutType {
    /// Binary Space Partitioning
    BSP,
    /// Grid layout (evenly divided)
    Grid,
    /// Vertical columns
    Columns,
    /// Horizontal rows
    Rows,
    /// Single fullscreen window
    Monocle,
    /// Ultrawide vertical stack (master on left, stack on right)
    UltrawideVerticalStack,
    /// Master-Stack layout (master area with stack)
    MasterStack,
    /// Centered Master (master in center, stacks on sides)
    CenteredMaster,
    /// Spiral (Fibonacci) layout
    Spiral,
    /// Dwindle layout
    Dwindle,
    /// No tiling: every window of the workspace floats. One that opens
    /// there or is moved there is put in the middle of the display at its
    /// own size; the windows that were tiled when the layout was chosen
    /// stay where they are, and are tiled again when another is chosen.
    Floating,
    /// Columns side by side on a strip as long as it has to be, of which
    /// the display shows a part: a window that opens gets a column of its
    /// own and no other window changes its size; the view follows the
    /// keyboard.
    Scrolling,
    /// A canvas larger than the display, of which the display shows a
    /// part: every window has a place and a size of its own on it, one
    /// that opens gets the nearest free room beside the window with the
    /// keyboard and no other moves; the view follows the keyboard.
    Space,
}

impl LayoutType {
    pub fn all() -> Vec<LayoutType> {
        vec![
            LayoutType::BSP,
            LayoutType::Grid,
            LayoutType::Columns,
            LayoutType::Rows,
            LayoutType::Monocle,
            LayoutType::UltrawideVerticalStack,
            LayoutType::MasterStack,
            LayoutType::CenteredMaster,
            LayoutType::Spiral,
            LayoutType::Dwindle,
            LayoutType::Floating,
            LayoutType::Scrolling,
            LayoutType::Space,
        ]
    }

    pub fn display_name(&self) -> &str {
        match self {
            LayoutType::BSP => "Binary Space Partition",
            LayoutType::Grid => "Grid",
            LayoutType::Columns => "Columns",
            LayoutType::Rows => "Rows",
            LayoutType::Monocle => "Monocle (Fullscreen)",
            LayoutType::UltrawideVerticalStack => "Ultrawide Vertical Stack",
            LayoutType::MasterStack => "Master-Stack",
            LayoutType::CenteredMaster => "Centered Master",
            LayoutType::Spiral => "Spiral (Fibonacci)",
            LayoutType::Dwindle => "Dwindle",
            LayoutType::Floating => "Floating",
            LayoutType::Scrolling => "Scrolling",
            LayoutType::Space => "Space",
        }
    }

    /// Get a short description of the layout
    pub fn description(&self) -> &str {
        match self {
            LayoutType::BSP => "Recursive binary splits alternating horizontal/vertical",
            LayoutType::Grid => "Equal-sized grid of windows",
            LayoutType::Columns => "Vertical columns side by side",
            LayoutType::Rows => "Horizontal rows stacked",
            LayoutType::Monocle => "Single focused window fullscreen",
            LayoutType::UltrawideVerticalStack => "Large master on left, vertical stack on right",
            LayoutType::MasterStack => "Configurable master area with stacked secondaries",
            LayoutType::CenteredMaster => "Master centered with stacks on both sides",
            LayoutType::Spiral => "Golden ratio spiral pattern",
            LayoutType::Dwindle => "Corner dwindle pattern",
            LayoutType::Floating => "No tiling: windows float, new ones in the middle",
            LayoutType::Scrolling => "Columns on an endless strip; the view follows the keyboard",
            LayoutType::Space => {
                "Windows at places of their own on a canvas larger than the display"
            }
        }
    }

    pub fn config_name(&self) -> &'static str {
        match self {
            LayoutType::BSP => "bsp",
            LayoutType::Grid => "grid",
            LayoutType::Columns => "columns",
            LayoutType::Rows => "rows",
            LayoutType::Monocle => "monocle",
            LayoutType::UltrawideVerticalStack => "ultrawide",
            LayoutType::MasterStack => "master",
            LayoutType::CenteredMaster => "centered",
            LayoutType::Spiral => "spiral",
            LayoutType::Dwindle => "dwindle",
            LayoutType::Floating => "floating",
            LayoutType::Scrolling => "scrolling",
            LayoutType::Space => "space",
        }
    }
}

impl FromStr for LayoutType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase().replace(['_', ' '], "-");
        match normalized.as_str() {
            "bsp" => Ok(Self::BSP),
            "grid" => Ok(Self::Grid),
            "columns" | "column" => Ok(Self::Columns),
            "rows" | "row" => Ok(Self::Rows),
            "monocle" => Ok(Self::Monocle),
            "ultrawide-vertical-stack" | "ultrawide" => Ok(Self::UltrawideVerticalStack),
            "master-stack" | "master" => Ok(Self::MasterStack),
            "centered-master" | "centered" => Ok(Self::CenteredMaster),
            "spiral" => Ok(Self::Spiral),
            "dwindle" => Ok(Self::Dwindle),
            "floating" | "float" => Ok(Self::Floating),
            "scrolling" | "scroll" => Ok(Self::Scrolling),
            "space" | "canvas" => Ok(Self::Space),
            _ => Err(format!(
                "Unknown layout '{value}'; use bsp, grid, columns, rows, monocle, ultrawide, master, centered, spiral, dwindle, floating, scrolling, or space"
            )),
        }
    }
}

/// Split direction preference for dwindle layout
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, Default,
)]
pub enum DwindleDirection {
    /// Always alternate horizontal/vertical
    #[default]
    Alternate,
    /// Prefer horizontal splits
    Horizontal,
    /// Prefer vertical splits
    Vertical,
}

impl DwindleDirection {
    pub fn config_name(self) -> &'static str {
        match self {
            Self::Alternate => "alternate",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Alternate => "Alternate",
            Self::Horizontal => "Force horizontal",
            Self::Vertical => "Force vertical",
        }
    }
}

impl FromStr for DwindleDirection {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "alternate" | "auto" => Ok(Self::Alternate),
            "horizontal" | "h" => Ok(Self::Horizontal),
            "vertical" | "v" => Ok(Self::Vertical),
            _ => Err(format!(
                "Unknown Dwindle split direction '{value}'; use alternate, horizontal, or vertical"
            )),
        }
    }
}

/// Position of the master area
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, Default,
)]
pub enum MasterPosition {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

/// Where a newly tiled window enters a master-family workspace.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
pub enum NewWindowPlacement {
    /// Append after the existing stack, preserving the current master.
    #[default]
    StackEnd,
    /// Insert at index zero so the new window becomes the master.
    Master,
    /// Insert immediately after the currently focused container.
    AfterFocused,
}

/// How a workspace places a newly added tiled window.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WindowContainerBehaviour {
    /// Every new window gets its own container (the default column model).
    #[default]
    Column,
    /// New windows append to the currently focused container (auto-stack).
    Append,
}

impl WindowContainerBehaviour {
    pub fn toggled(self) -> Self {
        match self {
            Self::Column => Self::Append,
            Self::Append => Self::Column,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Column => "Column",
            Self::Append => "Append",
        }
    }
}

/// How big a workspace's windows are, where its layout lets them be
/// sized. Every size is a share of the display (`0.5`: half of it). The
/// master layouts and Dwindle are sized by the workspace's
/// `master_ratio` and `master_count`; Grid, Monocle and Floating have
/// nothing to size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct WindowSizes {
    /// Scrolling: how wide a column is when its window opens, as a share
    /// of the display's width (0.1 to 1.0). Columns wider than half leave
    /// the next one partly in view, cut off at the display's edge, until
    /// the view moves along the strip. Space: how wide a window is when it
    /// opens.
    pub column_width: f32,
    /// The sizes of the first windows, by their place (the first window,
    /// the second, ...), each a share of the display (0.1 to 1.0).
    /// Scrolling: the width of the column at each place in view, counted
    /// from the first column in view; as the view moves along the strip
    /// the columns take the widths of the places they come to (the first
    /// in view is always as wide as the first place). Columns before the
    /// view and past the places are `column_width` wide, or as wide as
    /// they were made. Columns: each column's width; Rows: each row's
    /// height; the windows past those given share what is left evenly, and
    /// when the shares come to more or less than the whole display they
    /// are scaled to fill it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub by_place: Vec<f32>,
    /// BSP and Spiral: the share of its room a window keeps when the next
    /// window splits it (0.1 to 0.9). Not given: BSP halves, Spiral keeps
    /// the golden share.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split: Option<f32>,
}

impl Default for WindowSizes {
    fn default() -> Self {
        Self {
            column_width: Self::COLUMN_WIDTH,
            by_place: Vec::new(),
            split: None,
        }
    }
}

impl WindowSizes {
    /// The width of a scrolling column until it is given another.
    pub const COLUMN_WIDTH: f32 = 0.5;
    /// The least and the most share a window can be given.
    pub const RANGE: (f32, f32) = (0.1, 1.0);
    /// The least and the most share a window keeps when it is split.
    pub const SPLIT_RANGE: (f32, f32) = (0.1, 0.9);
    /// How many places can be given a size of their own.
    pub const MOST_PLACES: usize = 16;

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn within(share: f32, (least, most): (f32, f32), otherwise: f32) -> f32 {
        if share.is_finite() {
            share.clamp(least, most)
        } else {
            otherwise
        }
    }

    /// Scrolling: the width of the column at `place` in view (0: the
    /// first in view), as a share of the display's width.
    pub fn column_width_at(&self, place: usize) -> f32 {
        let default = Self::within(self.column_width, Self::RANGE, Self::COLUMN_WIDTH);
        self.by_place
            .get(place)
            .map_or(default, |share| Self::within(*share, Self::RANGE, default))
    }

    /// Scrolling: how wide a column is when its window opens.
    pub fn new_column_width(&self) -> f32 {
        Self::within(self.column_width, Self::RANGE, Self::COLUMN_WIDTH)
    }

    /// Columns and Rows: the share of each of `count` windows, coming to
    /// the whole display. Empty when no place is given a size (every
    /// window has as much as the others).
    pub fn shares(&self, count: usize) -> Vec<f32> {
        let mut shares: Vec<f32> = self
            .by_place
            .iter()
            .take(count)
            .map(|share| Self::within(*share, Self::RANGE, 1.0 / count as f32))
            .collect();
        if shares.is_empty() {
            return shares;
        }
        let rest = count - shares.len();
        if rest > 0 {
            let used: f32 = shares.iter().sum();
            // (What is left, or a little each where nothing is.)
            let each = ((1.0 - used) / rest as f32).max(Self::RANGE.0);
            shares.extend(std::iter::repeat_n(each, rest));
        }
        let sum: f32 = shares.iter().sum();
        for share in &mut shares {
            *share /= sum;
        }
        shares
    }

    /// BSP and Spiral: the share a window keeps when it is split, when one
    /// is given.
    pub fn split_share(&self) -> Option<f32> {
        self.split
            .filter(|share| share.is_finite())
            .map(|share| share.clamp(Self::SPLIT_RANGE.0, Self::SPLIT_RANGE.1))
    }
}

/// The layout settings of every workspace, where the workspace does not
/// give them itself (`WorkspaceProfile`, whose own settings of these are
/// overrides). The gaps and the layout first, then each layout's own:
/// what a workspace has under one layout is what that layout's section
/// says, and when it is given another layout it has what the other's
/// says, but for what the workspace gives itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LayoutDefaults {
    /// The layout of a workspace that names none.
    pub layout: LayoutType,
    /// The room between two windows, in pixels (0 to 500).
    pub gaps_in: i32,
    /// The room between the windows and the edges of the display, in
    /// pixels (0 to 500).
    pub gaps_out: i32,
    /// Whether a new window gets a container of its own (`column`) or
    /// joins the one with the keyboard as a tab (`append`).
    pub window_container_behaviour: WindowContainerBehaviour,
    /// Master-Stack.
    pub master: MasterDefaults,
    /// Centered Master.
    pub centered: CenteredDefaults,
    /// Ultrawide Vertical Stack.
    pub ultrawide: UltrawideDefaults,
    /// Dwindle.
    pub dwindle: DwindleDefaults,
    /// Binary Space Partition.
    pub bsp: SplitDefaults,
    /// Spiral.
    pub spiral: SplitDefaults,
    /// Columns: each column's width by its place.
    pub columns: PlacesDefaults,
    /// Rows: each row's height by its place.
    pub rows: PlacesDefaults,
    /// Scrolling.
    pub scrolling: ScrollingDefaults,
    /// Space.
    pub space: SpaceDefaults,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for LayoutDefaults {
    fn default() -> Self {
        Self {
            layout: LayoutType::BSP,
            gaps_in: 5,
            gaps_out: 10,
            window_container_behaviour: WindowContainerBehaviour::Column,
            master: MasterDefaults::default(),
            centered: CenteredDefaults::default(),
            ultrawide: UltrawideDefaults::default(),
            dwindle: DwindleDefaults::default(),
            bsp: SplitDefaults::default(),
            spiral: SplitDefaults::default(),
            columns: PlacesDefaults::default(),
            rows: PlacesDefaults::default(),
            scrolling: ScrollingDefaults::default(),
            space: SpaceDefaults::default(),
            extra: Default::default(),
        }
    }
}

/// Master-Stack's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MasterDefaults {
    /// The master area's share of the display (0.1 to 0.9).
    pub ratio: f32,
    /// How many windows the master area holds (1 to 8).
    pub count: usize,
    /// Which edge the master area is at.
    pub position: MasterPosition,
    /// Where a new window goes.
    pub new_window_placement: NewWindowPlacement,
}

impl Default for MasterDefaults {
    fn default() -> Self {
        Self {
            ratio: 0.5,
            count: 1,
            position: MasterPosition::Left,
            new_window_placement: NewWindowPlacement::StackEnd,
        }
    }
}

/// Centered Master's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct CenteredDefaults {
    /// The middle's share of the display (0.1 to 0.9).
    pub ratio: f32,
    /// How many windows the middle holds (1 to 8).
    pub count: usize,
    /// Where a new window goes.
    pub new_window_placement: NewWindowPlacement,
}

impl Default for CenteredDefaults {
    fn default() -> Self {
        Self {
            ratio: 0.5,
            count: 1,
            new_window_placement: NewWindowPlacement::StackEnd,
        }
    }
}

/// Ultrawide Vertical Stack's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct UltrawideDefaults {
    /// The large window's share of the display (0.1 to 0.9).
    pub ratio: f32,
    /// Where a new window goes.
    pub new_window_placement: NewWindowPlacement,
}

impl Default for UltrawideDefaults {
    fn default() -> Self {
        Self {
            ratio: 0.5,
            new_window_placement: NewWindowPlacement::StackEnd,
        }
    }
}

/// Dwindle's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct DwindleDefaults {
    /// Which way the room is split.
    pub direction: DwindleDirection,
    /// Each split keeps the way it was split when the windows change.
    pub preserve_split: bool,
    /// The share the first window keeps at the first split (0.1 to 0.9).
    pub ratio: f32,
}

impl Default for DwindleDefaults {
    fn default() -> Self {
        Self {
            direction: DwindleDirection::Alternate,
            preserve_split: false,
            ratio: 0.5,
        }
    }
}

/// BSP's or Spiral's settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SplitDefaults {
    /// The share of its room a window keeps when the next window splits
    /// it (0.1 to 0.9). Not given: BSP halves, Spiral keeps the golden
    /// share.
    pub split: Option<f32>,
}

/// Columns' or Rows' settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PlacesDefaults {
    /// The sizes of the first windows, by their place, each a share of
    /// the display (0.1 to 1.0); the windows past those given share what
    /// is left evenly.
    pub by_place: Vec<f32>,
}

/// Scrolling's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ScrollingDefaults {
    /// How wide a column is when its window opens, as a share of the
    /// display's width (0.1 to 1.0).
    pub column_width: f32,
    /// The width of the column at each place in view, counted from the
    /// first column in view (0.1 to 1.0 each).
    pub by_place: Vec<f32>,
}

impl Default for ScrollingDefaults {
    fn default() -> Self {
        Self {
            column_width: WindowSizes::COLUMN_WIDTH,
            by_place: Vec::new(),
        }
    }
}

/// Space's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SpaceDefaults {
    /// The edges of a window that is let go of this near to another's
    /// edges, in pixels, meet them (0 to 200; 0: it stays exactly where
    /// it was let go of).
    pub snap: i32,
    /// The space is seen from far away, as in the overview, for as long as
    /// no window of it is used: a press on a window goes to it at full
    /// size, and the overview's key or a press on the desktop goes back.
    /// (On Windows; one display at a time.)
    pub stays_far: bool,
}

impl SpaceDefaults {
    /// No window is caught from further away.
    pub const FURTHEST_SNAP: i32 = 200;
}

impl Default for SpaceDefaults {
    fn default() -> Self {
        Self {
            snap: 16,
            stays_far: false,
        }
    }
}

/// The layout settings one workspace gives itself (`WorkspaceProfile`):
/// each that is given is the workspace's whatever its layout; each that
/// is not comes from `LayoutDefaults`, from the section of the layout the
/// workspace has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LayoutOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps_in: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps_out: Option<i32>,
    /// Whether new windows on this workspace get their own container
    /// (Column) or append to the focused container (Append).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_container_behaviour: Option<WindowContainerBehaviour>,
    /// The master area's share (Master-Stack, Centered Master, Ultrawide)
    /// or the first split's (Dwindle).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master_ratio: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master_position: Option<MasterPosition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_window_placement: Option<NewWindowPlacement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dwindle_direction: Option<DwindleDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dwindle_preserve_split: Option<bool>,
    /// How big the windows are where the layout lets them be sized:
    /// scrolling columns' widths, the widths of columns and heights of
    /// rows by their place, the share BSP and Spiral keep at a split.
    #[serde(skip_serializing_if = "SizesOverride::is_empty")]
    pub sizes: SizesOverride,
}

impl LayoutOverrides {
    /// Nothing is given: the workspace has the defaults.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The sizes one workspace gives itself (`WindowSizes`, each part that
/// is given).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SizesOverride {
    /// Scrolling: how wide a column is when its window opens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_width: Option<f32>,
    /// The sizes of the first windows by their place (Columns, Rows,
    /// Scrolling).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_place: Option<Vec<f32>>,
    /// BSP and Spiral: the share a window keeps when it is split.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split: Option<f32>,
}

impl SizesOverride {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Every part given: a workspace that has these sizes, whatever the
    /// defaults are.
    pub fn all_of(sizes: &WindowSizes) -> Self {
        Self {
            column_width: Some(sizes.column_width),
            by_place: Some(sizes.by_place.clone()),
            split: sizes.split,
        }
    }
}

/// The layout settings a workspace has under one layout: what it gives
/// itself, and the rest from the defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutValues {
    pub gaps_in: i32,
    pub gaps_out: i32,
    pub window_container_behaviour: WindowContainerBehaviour,
    pub master_ratio: f32,
    pub master_count: usize,
    pub master_position: MasterPosition,
    pub new_window_placement: NewWindowPlacement,
    pub dwindle_direction: DwindleDirection,
    pub dwindle_preserve_split: bool,
    pub sizes: WindowSizes,
}

impl LayoutDefaults {
    /// What a workspace that gives itself `own` has under `layout`.
    pub fn values(&self, layout: LayoutType, own: &LayoutOverrides) -> LayoutValues {
        // (The share and the count of the layouts that have a master
        // area; one that has none keeps Master-Stack's, which it does not
        // use.)
        let (ratio, count, placement) = match layout {
            LayoutType::CenteredMaster => (
                self.centered.ratio,
                self.centered.count,
                self.centered.new_window_placement,
            ),
            LayoutType::UltrawideVerticalStack => (
                self.ultrawide.ratio,
                self.master.count,
                self.ultrawide.new_window_placement,
            ),
            LayoutType::Dwindle => (
                self.dwindle.ratio,
                self.master.count,
                self.master.new_window_placement,
            ),
            _ => (
                self.master.ratio,
                self.master.count,
                self.master.new_window_placement,
            ),
        };
        let by_place = match layout {
            LayoutType::Columns => &self.columns.by_place,
            LayoutType::Rows => &self.rows.by_place,
            LayoutType::Scrolling => &self.scrolling.by_place,
            _ => &Vec::new(),
        };
        let split = match layout {
            LayoutType::BSP => self.bsp.split,
            LayoutType::Spiral => self.spiral.split,
            _ => None,
        };
        LayoutValues {
            gaps_in: own.gaps_in.unwrap_or(self.gaps_in),
            gaps_out: own.gaps_out.unwrap_or(self.gaps_out),
            window_container_behaviour: own
                .window_container_behaviour
                .unwrap_or(self.window_container_behaviour),
            master_ratio: own.master_ratio.unwrap_or(ratio),
            master_count: own.master_count.unwrap_or(count),
            master_position: own.master_position.unwrap_or(self.master.position),
            new_window_placement: own.new_window_placement.unwrap_or(placement),
            dwindle_direction: own.dwindle_direction.unwrap_or(self.dwindle.direction),
            dwindle_preserve_split: own
                .dwindle_preserve_split
                .unwrap_or(self.dwindle.preserve_split),
            sizes: WindowSizes {
                // (A scrolling column's width whatever the layout: the
                // columns keep it when the workspace is given Scrolling.)
                column_width: own
                    .sizes
                    .column_width
                    .unwrap_or(self.scrolling.column_width),
                by_place: own
                    .sizes
                    .by_place
                    .clone()
                    .unwrap_or_else(|| by_place.clone()),
                split: own.sizes.split.or(split),
            },
        }
    }
}

#[cfg(test)]
mod layout_defaults_tests {
    use super::*;

    #[test]
    fn a_workspace_has_its_layouts_defaults_but_for_what_it_gives_itself() {
        let mut defaults = LayoutDefaults {
            gaps_in: 12,
            ..LayoutDefaults::default()
        };
        defaults.master.ratio = 0.6;
        defaults.centered.ratio = 0.4;
        defaults.dwindle.ratio = 0.55;
        defaults.bsp.split = Some(0.7);
        defaults.columns.by_place = vec![0.6];
        defaults.scrolling.column_width = 0.8;
        let nothing = LayoutOverrides::default();

        let master = defaults.values(LayoutType::MasterStack, &nothing);
        assert_eq!((master.gaps_in, master.gaps_out), (12, 10));
        assert_eq!(master.master_ratio, 0.6);
        assert_eq!(master.sizes.column_width, 0.8);
        assert!(master.sizes.by_place.is_empty());
        assert_eq!(
            defaults
                .values(LayoutType::CenteredMaster, &nothing)
                .master_ratio,
            0.4
        );
        assert_eq!(
            defaults.values(LayoutType::Dwindle, &nothing).master_ratio,
            0.55
        );
        assert_eq!(
            defaults.values(LayoutType::BSP, &nothing).sizes.split,
            Some(0.7)
        );
        assert_eq!(
            defaults.values(LayoutType::Spiral, &nothing).sizes.split,
            None
        );
        assert_eq!(
            defaults
                .values(LayoutType::Columns, &nothing)
                .sizes
                .by_place,
            vec![0.6]
        );
        assert!(defaults
            .values(LayoutType::Rows, &nothing)
            .sizes
            .by_place
            .is_empty());

        // What the workspace gives itself is its under every layout.
        let own = LayoutOverrides {
            gaps_in: Some(0),
            master_ratio: Some(0.3),
            sizes: SizesOverride {
                by_place: Some(vec![0.2]),
                ..SizesOverride::default()
            },
            ..LayoutOverrides::default()
        };
        for layout in [
            LayoutType::MasterStack,
            LayoutType::CenteredMaster,
            LayoutType::Dwindle,
        ] {
            let values = defaults.values(layout, &own);
            assert_eq!((values.gaps_in, values.master_ratio), (0, 0.3));
            assert_eq!(values.sizes.by_place, vec![0.2]);
        }
    }

    #[test]
    fn the_built_in_defaults_are_what_a_workspace_had_before() {
        let values = LayoutDefaults::default().values(LayoutType::BSP, &LayoutOverrides::default());
        assert_eq!((values.gaps_in, values.gaps_out), (5, 10));
        assert_eq!((values.master_ratio, values.master_count), (0.5, 1));
        assert_eq!(values.sizes, WindowSizes::default());
    }

    #[test]
    fn a_workspaces_own_settings_are_written_and_read_as_they_were() {
        let own: LayoutOverrides = serde_json::from_value(serde_json::json!({
            "gaps_in": 20, "master_ratio": 0.625, "sizes": { "split": 0.75 }
        }))
        .unwrap();
        assert_eq!(own.gaps_in, Some(20));
        assert_eq!(own.gaps_out, None);
        assert_eq!(own.sizes.split, Some(0.75));
        assert_eq!(own.sizes.column_width, None);
        assert_eq!(
            serde_json::to_value(&own).unwrap(),
            serde_json::json!({ "gaps_in": 20, "master_ratio": 0.625, "sizes": { "split": 0.75 } })
        );
        assert_eq!(
            serde_json::to_value(LayoutOverrides::default()).unwrap(),
            serde_json::json!({})
        );
    }
}

#[cfg(test)]
mod window_sizes_tests {
    use super::WindowSizes;

    fn close(one: &[f32], other: &[f32]) -> bool {
        one.len() == other.len() && one.iter().zip(other).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn a_scrolling_column_is_as_wide_as_its_place_says() {
        let sizes = WindowSizes {
            column_width: 0.4,
            by_place: vec![0.7],
            split: None,
        };
        assert_eq!(sizes.column_width_at(0), 0.7);
        assert_eq!(sizes.column_width_at(1), 0.4);
        assert_eq!(sizes.column_width_at(9), 0.4);
        assert_eq!(WindowSizes::default().column_width_at(0), 0.5);
        // Nothing past the range, and nothing that is not a number.
        let wild = WindowSizes {
            column_width: f32::NAN,
            by_place: vec![3.0, 0.0],
            split: Some(2.0),
        };
        assert_eq!(wild.column_width_at(0), 1.0);
        assert_eq!(wild.column_width_at(1), 0.1);
        assert_eq!(wild.column_width_at(2), 0.5);
        assert_eq!(wild.split_share(), Some(0.9));
    }

    #[test]
    fn columns_and_rows_share_the_whole_display() {
        assert!(WindowSizes::default().shares(3).is_empty());
        let sizes = WindowSizes {
            by_place: vec![0.6],
            ..WindowSizes::default()
        };
        // The first has its share, the others what is left.
        assert!(close(&sizes.shares(3), &[0.6, 0.2, 0.2]));
        assert!(close(&sizes.shares(1), &[1.0]));
        assert!(close(&sizes.shares(0), &[]));
        // More than the whole: scaled to fill it.
        let over = WindowSizes {
            by_place: vec![0.8, 0.8],
            ..WindowSizes::default()
        };
        assert!(close(&over.shares(2), &[0.5, 0.5]));
        let crowded = over.shares(3);
        assert!(crowded[2] > 0.0 && (crowded.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn sizes_left_as_they_are_are_not_written() {
        let text = serde_json::to_string(&WindowSizes {
            column_width: 0.6,
            ..WindowSizes::default()
        })
        .unwrap();
        assert_eq!(text, r#"{"column_width":0.6}"#);
        let read: WindowSizes = serde_json::from_str("{}").unwrap();
        assert!(read.is_default());
    }
}
