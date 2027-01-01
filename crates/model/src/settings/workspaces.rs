//! The workspaces and the displays they are on.

use super::*;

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

pub(super) fn same_name(one: &str, other: &str) -> bool {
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
pub(super) struct LayoutChecks {
    pub(super) gaps: Vec<(String, i32)>,
    pub(super) ratios: Vec<(String, f32)>,
    pub(super) counts: Vec<(String, usize)>,
    pub(super) widths: Vec<(String, f32)>,
    pub(super) places: Vec<(String, Vec<f32>)>,
    pub(super) splits: Vec<(String, f32)>,
    /// Space: how near edges meet.
    pub(super) snap: Option<i32>,
}

impl LayoutChecks {
    pub(super) fn of_defaults(defaults: &LayoutDefaults) -> Self {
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

    pub(super) fn check(&self, path: &str, issues: &mut Vec<ConfigIssue>) {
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
    pub(super) fn drop_needless_entry(&mut self, display: &DisplayRef, at: usize) {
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
}
