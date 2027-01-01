//! Commands as the protocol names them, made into gevrek's own.

use super::*;

pub(super) fn dispatch_request_to_core(
    request: DispatchRequest,
) -> Result<DispatchCommand, Status> {
    let command = DispatchType::try_from(request.command)
        .map_err(|_| Status::invalid_argument("Unknown dispatcher"))?;
    let direction = || match Direction::try_from(request.direction)
        .map_err(|_| Status::invalid_argument("Unknown direction"))?
    {
        Direction::Left => Ok(CoreDirection::Left),
        Direction::Right => Ok(CoreDirection::Right),
        Direction::Up => Ok(CoreDirection::Up),
        Direction::Down => Ok(CoreDirection::Down),
        Direction::Unspecified => Err(Status::invalid_argument(
            "This dispatcher requires a direction",
        )),
    };
    let window_selector = || {
        request
            .argument
            .parse::<WindowSelector>()
            .map_err(Status::invalid_argument)
    };
    let relative = || match request
        .secondary_argument
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "relative" | "true" | "1" => Ok(true),
        "absolute" | "false" | "0" | "" => Ok(false),
        value => Err(Status::invalid_argument(format!(
            "Unknown coordinate mode '{value}'; use absolute or relative"
        ))),
    };

    Ok(match command {
        DispatchType::FocusNext => DispatchCommand::FocusNext,
        DispatchType::FocusPrevious => DispatchCommand::FocusPrevious,
        DispatchType::FocusLast => DispatchCommand::FocusLast,
        DispatchType::FocusWindow => DispatchCommand::FocusWindow {
            selector: request
                .argument
                .parse::<WindowSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::ForceFocusWindow => DispatchCommand::ForceFocusWindow {
            selector: request
                .argument
                .parse::<WindowSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::FocusDirection => DispatchCommand::FocusDirection {
            direction: direction()?,
        },
        DispatchType::SwapNext => DispatchCommand::SwapNext,
        DispatchType::SwapPrevious => DispatchCommand::SwapPrevious,
        DispatchType::SwapDirection => DispatchCommand::SwapDirection {
            direction: direction()?,
        },
        DispatchType::MoveActive => DispatchCommand::MoveActive {
            delta_x: request.x,
            delta_y: request.y,
        },
        DispatchType::MoveWindow => DispatchCommand::MoveWindow {
            selector: window_selector()?,
            x: request.x,
            y: request.y,
            relative: relative()?,
        },
        DispatchType::ResizeActive => DispatchCommand::ResizeActive {
            delta_width: request.x,
            delta_height: request.y,
        },
        DispatchType::ResizeWindow => DispatchCommand::ResizeWindow {
            selector: window_selector()?,
            width: request.x,
            height: request.y,
            relative: relative()?,
        },
        DispatchType::CloseActive => DispatchCommand::CloseActive,
        DispatchType::CloseWindow => DispatchCommand::CloseWindow {
            selector: window_selector()?,
        },
        DispatchType::MinimizeActive => DispatchCommand::MinimizeActive,
        DispatchType::ToggleMaximized => DispatchCommand::ToggleMaximized,
        DispatchType::ToggleFullscreen => DispatchCommand::ToggleFullscreen,
        DispatchType::ToggleWindowFullscreen => DispatchCommand::ToggleWindowFullscreen {
            selector: window_selector()?,
        },
        DispatchType::TogglePinned => DispatchCommand::TogglePinned,
        DispatchType::ToggleWindowPinned => DispatchCommand::ToggleWindowPinned {
            selector: window_selector()?,
        },
        DispatchType::ToggleFloating => DispatchCommand::ToggleFloating,
        DispatchType::ToggleWindowFloating => DispatchCommand::ToggleWindowFloating {
            selector: window_selector()?,
        },
        DispatchType::SetPinned => DispatchCommand::SetPinned {
            enabled: required_boolean(request.x, "SetPinned")?,
        },
        DispatchType::SetWindowMinimized => DispatchCommand::SetWindowMinimized {
            selector: window_selector()?,
            enabled: required_boolean(request.x, "SetWindowMinimized")?,
        },
        DispatchType::SetWindowPinned => DispatchCommand::SetWindowPinned {
            selector: window_selector()?,
            enabled: required_boolean(request.x, "SetWindowPinned")?,
        },
        DispatchType::SetFloating => DispatchCommand::SetFloating {
            enabled: required_boolean(request.x, "SetFloating")?,
        },
        DispatchType::SetWindowFloating => DispatchCommand::SetWindowFloating {
            selector: window_selector()?,
            enabled: required_boolean(request.x, "SetWindowFloating")?,
        },
        DispatchType::CenterActive => DispatchCommand::CenterActive,
        DispatchType::ToggleFloatingAside => DispatchCommand::ToggleFloatingAside,
        DispatchType::ShowDesktop => DispatchCommand::ShowDesktop {
            on: match request.argument.trim().to_ascii_lowercase().as_str() {
                "" | "toggle" => None,
                "on" => Some(true),
                "off" => Some(false),
                other => {
                    return Err(Status::invalid_argument(format!(
                        "ShowDesktop takes on, off or toggle, not '{other}'"
                    )))
                }
            },
        },
        DispatchType::CenterWindow => DispatchCommand::CenterWindow {
            selector: window_selector()?,
        },
        DispatchType::RaiseActive => DispatchCommand::RaiseActive,
        DispatchType::RaiseWindow => DispatchCommand::RaiseWindow {
            selector: window_selector()?,
        },
        DispatchType::LowerActive => DispatchCommand::LowerActive,
        DispatchType::LowerWindow => DispatchCommand::LowerWindow {
            selector: window_selector()?,
        },
        DispatchType::ClearWindowTags => DispatchCommand::ClearWindowTags,
        DispatchType::ClearSelectedWindowTags => DispatchCommand::ClearSelectedWindowTags {
            selector: window_selector()?,
        },
        DispatchType::AddWindowTag => DispatchCommand::AddWindowTag {
            tag: required_argument(&request.argument, "AddWindowTag")?,
        },
        DispatchType::AddSelectedWindowTag => DispatchCommand::AddSelectedWindowTag {
            selector: window_selector()?,
            tag: required_argument(&request.secondary_argument, "AddSelectedWindowTag")?,
        },
        DispatchType::RemoveWindowTag => DispatchCommand::RemoveWindowTag {
            tag: required_argument(&request.argument, "RemoveWindowTag")?,
        },
        DispatchType::RemoveSelectedWindowTag => DispatchCommand::RemoveSelectedWindowTag {
            selector: window_selector()?,
            tag: required_argument(&request.secondary_argument, "RemoveSelectedWindowTag")?,
        },
        DispatchType::ToggleWindowTag => DispatchCommand::ToggleWindowTag {
            tag: required_argument(&request.argument, "ToggleWindowTag")?,
        },
        DispatchType::ToggleSelectedWindowTag => DispatchCommand::ToggleSelectedWindowTag {
            selector: window_selector()?,
            tag: required_argument(&request.secondary_argument, "ToggleSelectedWindowTag")?,
        },
        DispatchType::EnableRule => DispatchCommand::EnableRule {
            name: required_argument(&request.argument, "EnableRule")?,
        },
        DispatchType::DisableRule => DispatchCommand::DisableRule {
            name: required_argument(&request.argument, "DisableRule")?,
        },
        DispatchType::ToggleRule => DispatchCommand::ToggleRule {
            name: required_argument(&request.argument, "ToggleRule")?,
        },
        DispatchType::SwitchWorkspace => DispatchCommand::SwitchWorkspaceSelector {
            selector: request
                .argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveToWorkspace => DispatchCommand::MoveToWorkspaceSelector {
            selector: request
                .argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveToWorkspaceAndFollow => DispatchCommand::MoveToWorkspaceAndFollow {
            selector: request
                .argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveSelectedToWorkspace => DispatchCommand::MoveWindowToWorkspace {
            window: window_selector()?,
            workspace: request
                .secondary_argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveSelectedToWorkspaceAndFollow => {
            DispatchCommand::MoveWindowToWorkspaceAndFollow {
                window: window_selector()?,
                workspace: request
                    .secondary_argument
                    .parse::<WorkspaceSelector>()
                    .map_err(Status::invalid_argument)?,
            }
        }
        DispatchType::RenameWorkspace => DispatchCommand::RenameWorkspace {
            selector: request
                .argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
            name: required_argument(&request.secondary_argument, "RenameWorkspace name")?,
        },
        DispatchType::FocusMonitor => DispatchCommand::FocusMonitor {
            target: request
                .argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveWorkspaceToMonitor => DispatchCommand::MoveWorkspaceToMonitor {
            target: request
                .argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::SwapActiveWorkspaces => DispatchCommand::SwapActiveWorkspaces {
            target: request
                .argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveWindowToMonitor => DispatchCommand::MoveWindowToMonitor {
            window: window_selector()?,
            target: request
                .secondary_argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::ToggleWindowCentered => DispatchCommand::ToggleWindowCentered {
            window: window_selector()?,
            target: request
                .secondary_argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::MoveWindowToMonitorAndFollow => {
            DispatchCommand::MoveWindowToMonitorAndFollow {
                window: window_selector()?,
                target: request
                    .secondary_argument
                    .parse::<MonitorTarget>()
                    .map_err(Status::invalid_argument)?,
            }
        }
        DispatchType::Retile => DispatchCommand::Retile,
        DispatchType::ToggleTiling => DispatchCommand::ToggleTiling,
        DispatchType::ToggleWorkspaceTiling => DispatchCommand::ToggleWorkspaceTiling {
            selector: request
                .argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::ToggleWorkspaceFloatOverride => {
            DispatchCommand::ToggleWorkspaceFloatOverride {
                selector: request
                    .argument
                    .parse::<WorkspaceSelector>()
                    .map_err(Status::invalid_argument)?,
            }
        }
        DispatchType::NewWorkspace => {
            let name = request.argument.trim();
            DispatchCommand::NewWorkspace {
                name: (!name.is_empty()).then(|| name.to_string()),
            }
        }
        DispatchType::CloseWorkspace => DispatchCommand::CloseWorkspace,
        DispatchType::EnsureWorkspaces => {
            if !(1..=128).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Workspace count must be between 1 and 128",
                ));
            }
            DispatchCommand::EnsureWorkspaces {
                target: request
                    .argument
                    .parse::<MonitorTarget>()
                    .map_err(Status::invalid_argument)?,
                count: request.x as usize,
            }
        }
        DispatchType::EnsureNamedWorkspace => DispatchCommand::EnsureNamedWorkspace {
            target: request
                .argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
            name: required_argument(&request.secondary_argument, "EnsureNamedWorkspace name")?,
            layout: None,
        },
        DispatchType::ToggleWindowContainerBehaviour => {
            DispatchCommand::ToggleWindowContainerBehaviour
        }
        DispatchType::ToggleWorkspaceWindowContainerBehaviour => {
            DispatchCommand::ToggleWorkspaceWindowContainerBehaviour {
                selector: request
                    .argument
                    .parse::<WorkspaceSelector>()
                    .map_err(Status::invalid_argument)?,
            }
        }
        DispatchType::ToggleTitleBar => DispatchCommand::ToggleTitleBar,
        DispatchType::ToggleWindowTitleBar => DispatchCommand::ToggleWindowTitleBar {
            selector: window_selector()?,
        },
        DispatchType::FocusMonitorAtCursor => DispatchCommand::FocusMonitorAtCursor,
        DispatchType::FocusMonitorWorkspace => DispatchCommand::FocusMonitorWorkspace {
            target: request
                .argument
                .parse::<MonitorTarget>()
                .map_err(Status::invalid_argument)?,
            workspace: request
                .secondary_argument
                .parse::<WorkspaceSelector>()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::ToggleMouseFollowsFocus => DispatchCommand::ToggleMouseFollowsFocus,
        DispatchType::ManageWindow => DispatchCommand::ManageWindow {
            selector: window_selector()?,
        },
        DispatchType::UnmanageWindow => DispatchCommand::UnmanageWindow {
            selector: window_selector()?,
        },
        DispatchType::RestoreWindows => DispatchCommand::RestoreWindows,
        DispatchType::ResizeEdge => DispatchCommand::ResizeEdge {
            edge: direction()?,
            sizing: request.argument.parse().map_err(Status::invalid_argument)?,
        },
        DispatchType::ResizeAxis => DispatchCommand::ResizeAxis {
            axis: request.argument.parse().map_err(Status::invalid_argument)?,
            sizing: request
                .secondary_argument
                .parse()
                .map_err(Status::invalid_argument)?,
        },
        DispatchType::SetResizeDelta => {
            if !(1..=1000).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Resize delta must be between 1 and 1000 pixels",
                ));
            }
            DispatchCommand::SetResizeDelta { pixels: request.x }
        }
        DispatchType::FlipLayout => DispatchCommand::FlipLayout {
            axis: request.argument.parse().map_err(Status::invalid_argument)?,
        },
        DispatchType::ToggleMonocle => DispatchCommand::ToggleMonocle,
        DispatchType::ToggleLayoutLock => DispatchCommand::ToggleLayoutLock,
        DispatchType::TidySpace => DispatchCommand::TidySpace,
        DispatchType::TileOnce => DispatchCommand::TileOnce {
            layout: match request.argument.trim() {
                "" => None,
                layout => Some(layout.parse().map_err(Status::invalid_argument)?),
            },
        },
        DispatchType::StackAll => DispatchCommand::StackAll,
        DispatchType::UnstackAll => DispatchCommand::UnstackAll,
        DispatchType::ToggleStackbar => DispatchCommand::ToggleStackbar,
        DispatchType::SaveResize => DispatchCommand::SaveResize {
            path: required_argument(&request.argument, "SaveResize")?,
        },
        DispatchType::LoadResize => DispatchCommand::LoadResize {
            path: required_argument(&request.argument, "LoadResize")?,
        },
        DispatchType::QuickSaveResize => DispatchCommand::QuickSaveResize,
        DispatchType::QuickLoadResize => DispatchCommand::QuickLoadResize,
        DispatchType::WatchConfiguration => DispatchCommand::WatchConfiguration {
            enabled: required_boolean(request.x, "WatchConfiguration")?,
        },
        DispatchType::ToggleTransparency => DispatchCommand::ToggleTransparency,
        DispatchType::SetTransparencyAlpha => {
            if !(20..=255).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Transparency alpha must be between 20 and 255",
                ));
            }
            DispatchCommand::SetTransparencyAlpha {
                alpha: request.x as u8,
            }
        }
        DispatchType::SetGlobalWorkAreaOffset => {
            let (left, top, right, bottom) =
                work_area_offset(&request.argument, "SetGlobalWorkAreaOffset")
                    .map_err(Status::invalid_argument)?;
            DispatchCommand::SetGlobalWorkAreaOffset {
                left,
                top,
                right,
                bottom,
            }
        }
        DispatchType::SetWorkspaceWorkAreaOffset => {
            let (left, top, right, bottom) =
                work_area_offset(&request.argument, "SetWorkspaceWorkAreaOffset")
                    .map_err(Status::invalid_argument)?;
            DispatchCommand::SetWorkspaceWorkAreaOffset {
                left,
                top,
                right,
                bottom,
            }
        }
        DispatchType::SetWorkspacePadding => {
            if !(0..=500).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Workspace padding must be between 0 and 500 pixels",
                ));
            }
            DispatchCommand::SetWorkspacePadding { padding: request.x }
        }
        DispatchType::AdjustWorkspacePadding => {
            DispatchCommand::AdjustWorkspacePadding { delta: request.x }
        }
        DispatchType::SetContainerPadding => {
            if !(0..=500).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Container padding must be between 0 and 500 pixels",
                ));
            }
            DispatchCommand::SetContainerPadding { padding: request.x }
        }
        DispatchType::AdjustContainerPadding => {
            DispatchCommand::AdjustContainerPadding { delta: request.x }
        }
        DispatchType::Promote => DispatchCommand::Promote,
        DispatchType::PromoteFocus => DispatchCommand::PromoteFocus,
        DispatchType::PromoteWindow => DispatchCommand::PromoteWindow {
            direction: direction()?,
        },
        DispatchType::CycleNextLayout => DispatchCommand::CycleNextLayout,
        DispatchType::CyclePreviousLayout => DispatchCommand::CyclePreviousLayout,
        DispatchType::SetLayout => DispatchCommand::SetLayout {
            layout: request.argument.parse().map_err(Status::invalid_argument)?,
        },
        DispatchType::SetLayoutRatio => {
            let ratio = request.x as f32 / 1000.0;
            if !(0.1..=0.9).contains(&ratio) {
                return Err(Status::invalid_argument(
                    "Layout ratio must be between 0.1 and 0.9",
                ));
            }
            DispatchCommand::SetLayoutRatio { ratio }
        }
        DispatchType::AdjustLayoutRatio => DispatchCommand::AdjustLayoutRatio {
            delta: request.x as f32 / 1000.0,
        },
        DispatchType::SetMasterCount => {
            if !(1..=8).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Master count must be between 1 and 8",
                ));
            }
            DispatchCommand::SetMasterCount {
                count: request.x as usize,
            }
        }
        DispatchType::AdjustMasterCount => DispatchCommand::AdjustMasterCount { delta: request.x },
        DispatchType::RotateLayout => DispatchCommand::RotateLayout,
        DispatchType::SetLayoutGap => {
            if !(0..=500).contains(&request.x) {
                return Err(Status::invalid_argument(
                    "Layout gap must be between 0 and 500 pixels",
                ));
            }
            DispatchCommand::SetLayoutGap { gap: request.x }
        }
        DispatchType::AdjustLayoutGap => DispatchCommand::AdjustLayoutGap { delta: request.x },
        DispatchType::PromoteToMaster => DispatchCommand::PromoteToMaster,
        DispatchType::SetDwindleDirection => DispatchCommand::SetDwindleDirection {
            direction: request.argument.parse().map_err(Status::invalid_argument)?,
        },
        DispatchType::CycleDwindleDirection => DispatchCommand::CycleDwindleDirection,
        DispatchType::ToggleDwindlePreserveSplit => DispatchCommand::ToggleDwindlePreserveSplit,
        DispatchType::TogglePseudotile => DispatchCommand::TogglePseudotile,
        DispatchType::ToggleWindowPseudotile => DispatchCommand::ToggleWindowPseudotile {
            selector: window_selector()?,
        },
        DispatchType::ToggleGroup => DispatchCommand::ToggleGroup,
        DispatchType::ToggleWindowGroup => DispatchCommand::ToggleWindowGroup {
            selector: window_selector()?,
        },
        DispatchType::ToggleGroupLock => DispatchCommand::ToggleGroupLock,
        DispatchType::ToggleWindowGroupLock => DispatchCommand::ToggleWindowGroupLock {
            selector: window_selector()?,
        },
        DispatchType::CycleGroupNext => DispatchCommand::CycleGroupNext,
        DispatchType::CycleGroupPrevious => DispatchCommand::CycleGroupPrevious,
        DispatchType::CycleWindowGroup => DispatchCommand::CycleWindowGroup {
            selector: window_selector()?,
            forward: required_boolean(request.x, "CycleWindowGroup")?,
        },
        DispatchType::FocusGroupIndex => DispatchCommand::FocusGroupIndex {
            index: usize::try_from(request.x)
                .map_err(|_| Status::invalid_argument("Group index cannot be negative"))?,
        },
        DispatchType::FocusWindowGroupIndex => DispatchCommand::FocusWindowGroupIndex {
            selector: window_selector()?,
            index: usize::try_from(request.x)
                .map_err(|_| Status::invalid_argument("Group index cannot be negative"))?,
        },
        DispatchType::MoveGroupWindow => DispatchCommand::MoveGroupWindow {
            forward: required_boolean(request.x, "MoveGroupWindow")?,
        },
        DispatchType::MoveWindowInGroup => DispatchCommand::MoveWindowInGroup {
            selector: window_selector()?,
            forward: required_boolean(request.x, "MoveWindowInGroup")?,
        },
        DispatchType::MergeGroupNext => DispatchCommand::MergeGroupNext,
        DispatchType::MergeGroupPrevious => DispatchCommand::MergeGroupPrevious,
        DispatchType::UngroupActive => DispatchCommand::UngroupActive,
        DispatchType::ToggleExpose => DispatchCommand::ToggleExpose,
        DispatchType::ShowShortcuts => DispatchCommand::ShowShortcuts,
        DispatchType::ToggleScratchpad => {
            if request.argument.trim().is_empty() {
                return Err(Status::invalid_argument(
                    "ToggleScratchpad requires a scratchpad ID",
                ));
            }
            DispatchCommand::ToggleScratchpad {
                id: request.argument,
            }
        }
        DispatchType::Exec => DispatchCommand::Exec {
            program: required_argument(&request.argument, "Exec")?,
            args: if request.secondary_argument.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str(&request.secondary_argument).map_err(|error| {
                    Status::invalid_argument(format!(
                        "Exec arguments must be a JSON array of strings: {error}"
                    ))
                })?
            },
        },
        DispatchType::LaunchStartup => DispatchCommand::LaunchStartup {
            id: required_argument(&request.argument, "LaunchStartup")?,
        },
        DispatchType::StopStartup => DispatchCommand::StopStartup {
            id: required_argument(&request.argument, "StopStartup")?,
        },
        DispatchType::RestartStartup => DispatchCommand::RestartStartup {
            id: required_argument(&request.argument, "RestartStartup")?,
        },
        DispatchType::SetBindingSubmap => DispatchCommand::SetBindingSubmap {
            name: required_argument(&request.argument, "SetBindingSubmap")?,
        },
        DispatchType::ResetBindingSubmap => DispatchCommand::ResetBindingSubmap,
        DispatchType::Unspecified => {
            return Err(Status::invalid_argument("A dispatcher must be selected"));
        }
    })
}

pub(super) fn required_argument(value: &str, dispatcher: &str) -> Result<String, Status> {
    let value = value.trim();
    if value.is_empty() {
        Err(Status::invalid_argument(format!(
            "{dispatcher} requires a non-empty argument"
        )))
    } else {
        Ok(value.to_string())
    }
}

pub(super) fn required_boolean(value: i32, dispatcher: &str) -> Result<bool, Status> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Status::invalid_argument(format!(
            "{dispatcher} requires x to be 0 (off) or 1 (on)"
        ))),
    }
}

/// Parse a comma-separated `left,top,right,bottom` work-area offset
///. Returns the
/// message for an `invalid_argument` status on malformed input.
pub(super) fn work_area_offset(
    value: &str,
    dispatcher: &str,
) -> Result<(i32, i32, i32, i32), String> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(format!(
            "{dispatcher} requires four comma-separated edges (left,top,right,bottom)"
        ));
    }
    let mut edges = [0i32; 4];
    for (edge, part) in edges.iter_mut().zip(parts) {
        *edge = part
            .parse::<i32>()
            .map_err(|_| format!("{dispatcher} edges must be integers: '{part}'"))?;
    }
    Ok((edges[0], edges[1], edges[2], edges[3]))
}

pub(super) fn dispatcher_argument_kind(command: DispatchType) -> &'static str {
    match command {
        DispatchType::FocusDirection | DispatchType::SwapDirection => "direction",
        DispatchType::FocusWindow | DispatchType::ForceFocusWindow => "window_selector",
        DispatchType::CloseWindow
        | DispatchType::ToggleWindowPinned
        | DispatchType::ToggleWindowFloating
        | DispatchType::ToggleWindowFullscreen
        | DispatchType::ToggleWindowPseudotile
        | DispatchType::ToggleWindowGroup
        | DispatchType::ToggleWindowGroupLock
        | DispatchType::ToggleWindowTitleBar
        | DispatchType::ClearSelectedWindowTags
        | DispatchType::CenterWindow
        | DispatchType::RaiseWindow
        | DispatchType::LowerWindow => "window_selector",
        DispatchType::AddSelectedWindowTag
        | DispatchType::RemoveSelectedWindowTag
        | DispatchType::ToggleSelectedWindowTag => "window_selector_and_tag",
        DispatchType::CycleWindowGroup | DispatchType::MoveWindowInGroup => {
            "window_selector_and_boolean"
        }
        DispatchType::FocusWindowGroupIndex => "window_selector_and_integer",
        DispatchType::FocusGroupIndex => "integer",
        DispatchType::MoveGroupWindow => "boolean",
        DispatchType::SetWindowPinned
        | DispatchType::SetWindowMinimized
        | DispatchType::SetWindowFloating => "window_selector_and_boolean",
        DispatchType::MoveWindow | DispatchType::ResizeWindow => {
            "window_selector_xy_and_coordinate_mode"
        }
        DispatchType::MoveSelectedToWorkspace | DispatchType::MoveSelectedToWorkspaceAndFollow => {
            "window_selector_and_workspace_selector"
        }
        DispatchType::MoveWindowToMonitor
        | DispatchType::ToggleWindowCentered
        | DispatchType::MoveWindowToMonitorAndFollow => "window_selector_and_monitor_selector",
        DispatchType::FocusMonitorWorkspace => "monitor_selector_and_workspace_selector",
        DispatchType::ManageWindow | DispatchType::UnmanageWindow => "window_selector",
        DispatchType::MoveActive | DispatchType::ResizeActive => "x_y_pixels",
        DispatchType::SwitchWorkspace | DispatchType::MoveToWorkspace => "workspace_selector",
        DispatchType::MoveToWorkspaceAndFollow => "workspace_selector",
        DispatchType::ToggleWorkspaceTiling | DispatchType::ToggleWorkspaceFloatOverride => {
            "workspace_selector"
        }
        DispatchType::ToggleWorkspaceWindowContainerBehaviour => "workspace_selector",
        DispatchType::NewWorkspace => "optional_workspace_name",
        DispatchType::EnsureWorkspaces => "monitor_selector_and_integer",
        DispatchType::EnsureNamedWorkspace => "monitor_selector_and_name",
        DispatchType::RenameWorkspace => "workspace_selector_and_name",
        DispatchType::FocusMonitor
        | DispatchType::MoveWorkspaceToMonitor
        | DispatchType::SwapActiveWorkspaces => "monitor_selector",
        DispatchType::SetLayout => "layout",
        DispatchType::TileOnce => "optional_layout",
        DispatchType::ResizeEdge => "direction_and_sizing",
        DispatchType::ResizeAxis => "axis_and_sizing",
        DispatchType::SetResizeDelta => "pixels",
        DispatchType::FlipLayout => "axis",
        DispatchType::PromoteWindow => "direction",
        DispatchType::SetLayoutRatio | DispatchType::AdjustLayoutRatio => "ratio_thousandths",
        DispatchType::SetMasterCount | DispatchType::AdjustMasterCount => "integer",
        DispatchType::SetLayoutGap | DispatchType::AdjustLayoutGap => "pixels",
        DispatchType::SetDwindleDirection => "dwindle_direction",
        DispatchType::SetPinned | DispatchType::SetFloating => "boolean",
        DispatchType::WatchConfiguration => "boolean",
        DispatchType::SetTransparencyAlpha => "integer",
        DispatchType::SetGlobalWorkAreaOffset | DispatchType::SetWorkspaceWorkAreaOffset => {
            "work_area_offsets"
        }
        DispatchType::SetWorkspacePadding
        | DispatchType::AdjustWorkspacePadding
        | DispatchType::SetContainerPadding
        | DispatchType::AdjustContainerPadding => "pixels",
        DispatchType::SaveResize | DispatchType::LoadResize => "path",
        DispatchType::AddWindowTag
        | DispatchType::RemoveWindowTag
        | DispatchType::ToggleWindowTag => "window_tag",
        DispatchType::EnableRule | DispatchType::DisableRule | DispatchType::ToggleRule => {
            "rule_name"
        }
        DispatchType::ToggleScratchpad => "scratchpad_id",
        DispatchType::SetBindingSubmap => "submap_name",
        DispatchType::Exec => "program",
        DispatchType::ShowDesktop => "optional_on_off",
        DispatchType::LaunchStartup | DispatchType::StopStartup | DispatchType::RestartStartup => {
            "startup_id"
        }
        _ => "none",
    }
}

pub(super) fn dispatcher_display_name(command: DispatchType) -> String {
    command
        .as_str_name()
        .trim_start_matches("DISPATCH_TYPE_")
        .split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| {
                    first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
                })
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
