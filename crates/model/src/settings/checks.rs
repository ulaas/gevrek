//! What is wrong with a configuration, told to the person.

use super::*;

/// What is wrong with the pattern in a command's window selector, where
/// it has one that cannot be read (`re:` and what follows is a regular
/// expression). A selector read from words on a command line is checked
/// as it is read; one out of a file was not checked at all.
pub(super) fn selector_pattern_problem(command: &DispatchCommand) -> Option<String> {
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

pub(super) fn window_selector_is_empty(selector: &WindowSelector) -> bool {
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

/// Border styles the live GDI border renderer actually renders
/// (`dwm/window_manager.rs::apply_border_window_region`). Anything else used
/// to be silently rendered as a solid square, so it is rejected here instead.
pub(super) fn is_supported_border_style(style: &BorderStyle) -> bool {
    matches!(
        style,
        BorderStyle::Square | BorderStyle::Rounded | BorderStyle::Double | BorderStyle::Dashed
    )
}

pub(super) fn unsupported_border_style_message(style: &BorderStyle) -> String {
    format!(
        "Border style {:?} is not supported by the border renderer; supported styles: Square, Rounded, Double, Dashed",
        style
    )
}

pub(super) fn validate_launch_profile(
    launch: &LaunchProfile,
    path: &str,
    issues: &mut Vec<ConfigIssue>,
) {
    if launch.program.trim().is_empty() {
        issues.push(ConfigIssue::error(
            format!("{path}.program"),
            "Launch program cannot be empty",
        ));
    }
    validate_launch_environment(launch, path, issues);
}

pub(super) fn validate_launch_environment(
    launch: &LaunchProfile,
    path: &str,
    issues: &mut Vec<ConfigIssue>,
) {
    for name in launch.environment.keys() {
        if name.trim().is_empty() || name.contains('=') || name.contains('\0') {
            issues.push(ConfigIssue::error(
                format!("{path}.environment"),
                "Environment variable names cannot be empty or contain '=' or NUL",
            ));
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

pub(super) trait MatchKindExt {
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

impl DesktopConfig {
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
