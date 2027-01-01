//! What the window manager knows, as the protocol says it.

use super::*;

pub(super) fn gesture_state_to_proto(
    state: &gevrek_engine::overlay_data::GestureStateData,
) -> gevrek_protocol::GestureState {
    gevrek_protocol::GestureState {
        available: state.available,
        backend: state.backend.clone(),
        device_count: state.device_count,
        configured_count: state.configured_count,
        active: state
            .active
            .as_ref()
            .map(|progress| gevrek_protocol::GestureProgress {
                phase: progress.phase.clone(),
                fingers: u32::from(progress.fingers),
                direction: progress.direction.clone(),
                progress: progress.progress,
                delta_x: progress.delta_x,
                delta_y: progress.delta_y,
            }),
        last_error: state.last_error.clone(),
    }
}

pub(super) fn workspace_overlay_to_proto(
    workspace: &gevrek_engine::overlay_data::WorkspaceData,
) -> WorkspaceOverlayData {
    WorkspaceOverlayData {
        id: workspace.id as u32,
        name: workspace.name.clone(),
        layout_type: workspace.layout_type.clone(),
        total_windows: workspace.total_windows as u32,
        tiled_windows: workspace.tiled_windows as u32,
        floating_windows: workspace.floating_windows as u32,
        container_count: workspace.container_count as u32,
        windows: workspace
            .windows
            .iter()
            .map(|window| WindowInfo {
                window_id: window.handle.0 as u64,
                title: window.title.clone(),
                class: String::new(),
                exe: String::new(),
                position: Some(Position {
                    x: window.x as f32,
                    y: window.y as f32,
                }),
                size: Some(Size {
                    width: window.width,
                    height: window.height,
                }),
                is_focused: false,
                is_minimized: window.is_minimized,
                is_maximized: window.is_maximized,
                tags: Vec::new(),
                matched_rules: Vec::new(),
                effective_rule_effects: Vec::new(),
                effective_opacity: 255,
                is_dimmed: false,
                shadow_policy: "Default".to_string(),
                app_id: String::new(),
            })
            .collect(),
        detailed_windows: workspace
            .detailed_windows
            .iter()
            .map(|window| DetailedWindowInfo {
                window_id: window.handle.0 as u64,
                title: window.title.clone(),
                class: window.class.clone(),
                exe: window.exe.clone(),
                position: Some(Position {
                    x: window.x as f32,
                    y: window.y as f32,
                }),
                size: Some(Size {
                    width: window.width,
                    height: window.height,
                }),
                is_focused: window.is_focused,
                is_minimized: window.is_minimized,
                is_maximized: window.is_maximized,
                is_managed: window.is_managed,
                is_tiled: window.is_tiled,
                is_floating: window.is_floating,
                group: window.group.unwrap_or(0),
                group_front: window.group_front,
                is_always_on_top: window.is_always_on_top,
                is_urgent: window.is_urgent,
                has_border: window.has_border,
                is_border_window: window.is_border_window,
                workspace_id: window.workspace_id as u32,
                tags: window.tags.clone(),
                matched_rules: window.matched_rules.clone(),
                effective_rule_effects: window.effective_rule_effects.clone(),
                effective_opacity: window.effective_opacity as u32,
                is_dimmed: window.is_dimmed,
                shadow_policy: window.shadow_policy.clone(),
                app_id: window.app_id.clone(),
                icon: window.icon.clone(),
                pid: window.pid.unwrap_or(0),
            })
            .collect(),
        master_position: workspace.master_position.clone(),
        new_window_placement: workspace.new_window_placement.clone(),
        tiling_enabled: workspace.tiling_enabled,
        float_override: workspace.float_override,
        window_container_behaviour: workspace.window_container_behaviour.clone(),
        title: workspace.title.clone(),
        configured: workspace.configured,
        persistent: workspace.persistent,
        canvas: workspace.canvas.as_ref().map(canvas_state),
    }
}

pub(super) fn canvas_state(
    canvas: &gevrek_engine::overlay_data::CanvasData,
) -> gevrek_protocol::proto::CanvasState {
    let place =
        |window_id: u64, rect: &gevrek_model::geometry::Rect| gevrek_protocol::proto::CanvasPlace {
            window_id,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        };
    gevrek_protocol::proto::CanvasState {
        view: Some(place(0, &canvas.view)),
        windows: canvas
            .windows
            .iter()
            .map(|(window, rect)| place(window.0 as u64, rect))
            .collect(),
        from_far: canvas.from_far,
    }
}

pub(super) type StateSnapshot = (
    Vec<gevrek_protocol::proto::WorkspaceState>,
    Vec<WindowInfo>,
    Vec<gevrek_protocol::proto::MonitorInfo>,
    Option<String>,
);

pub(super) fn overlay_state_to_proto(
    data: &gevrek_engine::overlay_data::OverlayData,
) -> StateSnapshot {
    use gevrek_protocol::proto::{MonitorInfo, WorkspaceState};

    let mut windows = Vec::new();
    let mut monitors = Vec::new();
    let mut workspaces = Vec::new();
    let mut active_workspace_id = None;
    let mut primary_workspace_id = None;

    for monitor in &data.monitors {
        if monitor.is_primary {
            primary_workspace_id = Some(monitor.workspace.id.to_string());
        }
        if monitor.is_focused {
            active_workspace_id = Some(monitor.workspace.id.to_string());
        }
        monitors.push(MonitorInfo {
            name: monitor.name.clone(),
            output_id: monitor.handle.0 as u64,
            connector: monitor.connector.clone(),
            stable_id: monitor.stable_id.clone(),
            position: Some(Position {
                x: monitor.x as f32,
                y: monitor.y as f32,
            }),
            size: Some(Size {
                width: monitor.width,
                height: monitor.height,
            }),
            is_primary: monitor.is_primary,
            work_position: Some(Position {
                x: monitor.work_x as f32,
                y: monitor.work_y as f32,
            }),
            work_size: Some(Size {
                width: monitor.work_width,
                height: monitor.work_height,
            }),
            reserved_left: monitor.reserved_left,
            reserved_top: monitor.reserved_top,
            reserved_right: monitor.reserved_right,
            reserved_bottom: monitor.reserved_bottom,
            zones_room: Some(Sides {
                left: monitor.zones_room.left,
                top: monitor.zones_room.top,
                right: monitor.zones_room.right,
                bottom: monitor.zones_room.bottom,
            }),
            is_focused: monitor.is_focused,
        });

        for workspace in &monitor.workspaces {
            workspaces.push(WorkspaceState {
                id: workspace.id.to_string(),
                name: workspace.name.clone(),
                monitor_id: monitor.handle.0.to_string(),
                window_ids: workspace
                    .detailed_windows
                    .iter()
                    .map(|window| window.handle.0.to_string())
                    .collect(),
                layout_type: workspace.layout_type.clone(),
                dwindle_direction: workspace.dwindle_direction.clone(),
                dwindle_preserve_split: workspace.dwindle_preserve_split,
                pseudotiled_windows: workspace.pseudotiled_windows as u32,
                master_position: workspace.master_position.clone(),
                new_window_placement: workspace.new_window_placement.clone(),
                tiling_enabled: workspace.tiling_enabled,
                float_override: workspace.float_override,
                window_container_behaviour: workspace.window_container_behaviour.clone(),
                title: workspace.title.clone(),
                configured: workspace.configured,
                persistent: workspace.persistent,
                canvas: workspace.canvas.as_ref().map(canvas_state),
            });
            windows.extend(workspace.detailed_windows.iter().map(|window| WindowInfo {
                window_id: window.handle.0 as u64,
                title: window.title.clone(),
                class: window.class.clone(),
                exe: window.exe.clone(),
                position: Some(Position {
                    x: window.x as f32,
                    y: window.y as f32,
                }),
                size: Some(Size {
                    width: window.width,
                    height: window.height,
                }),
                is_focused: window.is_focused,
                is_minimized: window.is_minimized,
                is_maximized: window.is_maximized,
                tags: window.tags.clone(),
                matched_rules: window.matched_rules.clone(),
                effective_rule_effects: window.effective_rule_effects.clone(),
                effective_opacity: window.effective_opacity as u32,
                is_dimmed: window.is_dimmed,
                shadow_policy: window.shadow_policy.clone(),
                app_id: window.app_id.clone(),
            }));
        }
    }

    (
        workspaces,
        windows,
        monitors,
        active_workspace_id.or(primary_workspace_id),
    )
}

/// The state as it is answered to those who ask for it (`GetOverlayData`):
/// what the runtime published, in the protocol's message. `appearance`
/// and `shadow`: of the configuration that runs.
pub(super) fn statuses_to_proto(
    data: &gevrek_engine::overlay_data::OverlayData,
) -> Vec<gevrek_protocol::proto::ProgramStatus> {
    data.statuses
        .iter()
        .map(|status| gevrek_protocol::proto::ProgramStatus {
            id: status.id.clone(),
            state: status.state.word().to_string(),
            text: status.text.clone(),
            progress: status.progress.map(u32::from),
            window_id: status.window.map(|window| window.0 as u64),
            since_ms: status
                .since
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64,
        })
        .collect()
}

pub fn overlay_response(
    data: &gevrek_engine::overlay_data::OverlayData,
    appearance: &gevrek_model::settings::AppearanceProfile,
    shadow: impl std::fmt::Debug,
) -> OverlayDataResponse {
    // Convert core OverlayData to proto OverlayDataResponse
    let timestamp_ms = data
        .timestamp
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;

    let monitors = data
        .monitors
        .iter()
        .map(|m| MonitorOverlayData {
            name: m.name.clone(),
            output_id: m.handle.0 as u64,
            connector: m.connector.clone(),
            stable_id: m.stable_id.clone(),
            is_primary: m.is_primary,
            position: Some(Position {
                x: m.x as f32,
                y: m.y as f32,
            }),
            size: Some(Size {
                width: m.width,
                height: m.height,
            }),
            work_position: Some(Position {
                x: m.work_x as f32,
                y: m.work_y as f32,
            }),
            work_size: Some(Size {
                width: m.work_width,
                height: m.work_height,
            }),
            reserved_left: m.reserved_left,
            reserved_top: m.reserved_top,
            reserved_right: m.reserved_right,
            reserved_bottom: m.reserved_bottom,
            zones_room: Some(Sides {
                left: m.zones_room.left,
                top: m.zones_room.top,
                right: m.zones_room.right,
                bottom: m.zones_room.bottom,
            }),
            workspace: Some(workspace_overlay_to_proto(&m.workspace)),
            workspaces: m
                .workspaces
                .iter()
                .map(workspace_overlay_to_proto)
                .collect(),
            active_workspace_id: m.workspace.id as u32,
            is_focused: m.is_focused,
            bar_position: m.bar.map(|(x, y, _, _)| Position {
                x: x as f32,
                y: y as f32,
            }),
            bar_size: m.bar.map(|(_, _, width, height)| Size { width, height }),
            panels: m
                .panels
                .iter()
                .map(
                    |(id, (x, y, width, height))| gevrek_protocol::proto::PanelPlace {
                        id: id.clone(),
                        position: Some(Position {
                            x: *x as f32,
                            y: *y as f32,
                        }),
                        size: Some(Size {
                            width: *width,
                            height: *height,
                        }),
                    },
                )
                .collect(),
            scale: m.scale,
            refresh_millihertz: m.detail.refresh_millihertz,
            notch: m.detail.notch.map(|notch| gevrek_protocol::proto::Notch {
                height: notch.height,
                left: notch.left,
                width: notch.width,
            }),
            modes: m
                .detail
                .modes
                .iter()
                .map(|mode| gevrek_protocol::proto::OutputModeInfo {
                    width: mode.width,
                    height: mode.height,
                    refresh_millihertz: mode.refresh_millihertz,
                    preferred: mode.preferred,
                    current: mode.current,
                })
                .collect(),
        })
        .collect();

    OverlayDataResponse {
        statuses: statuses_to_proto(data),
        timestamp_ms,
        monitors,
        graph_node_count: data.graph_node_count as u32,
        total_windows: data.total_windows as u32,
        event_loop_fps: data.event_loop_fps,
        last_event: data.last_event.clone(),
        scratchpads: data
            .scratchpad_states
            .iter()
            .map(|scratchpad| gevrek_protocol::proto::ScratchpadState {
                id: scratchpad.id.clone(),
                enabled: scratchpad.enabled,
                window_id: scratchpad.handle.map(|handle| handle.0 as u64),
                visible: scratchpad.visible,
                pending_spawn: scratchpad.pending_spawn,
            })
            .collect(),
        active_binding_submap: data.active_binding_submap.clone(),
        dim_inactive: appearance.dim_inactive,
        inactive_window_opacity: appearance.inactive_window_opacity as u32,
        dim_fullscreen: appearance.dim_fullscreen,
        shadow_policy: format!("{:?}", shadow),
        startup: data
            .startup_states
            .iter()
            .map(|state| gevrek_protocol::proto::StartupState {
                id: state.id.clone(),
                name: state.name.clone(),
                enabled: state.enabled,
                status: state.status.clone(),
                pid: state.pid,
                restart_count: state.restart_count,
                last_exit_code: state.last_exit_code,
                last_error: state.last_error.clone(),
            })
            .collect(),
        gesture: Some(gesture_state_to_proto(&data.gesture)),
        notices: data
            .notices
            .iter()
            .map(|notice| gevrek_protocol::proto::Notice {
                id: notice.id.clone(),
                title: notice.title.clone(),
                text: notice.text.clone(),
            })
            .collect(),
        accent_rgb: data.accent.map(|(red, green, blue)| {
            (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)
        }),
        keyboard_layout: data.keyboard_layout.as_ref().map(|layout| {
            gevrek_protocol::proto::KeyboardLayoutState {
                short: layout.short.clone(),
                name: layout.name.clone(),
                index: layout.index,
                count: layout.count,
            }
        }),
        frames: data
            .frames
            .iter()
            .map(|frames| gevrek_protocol::proto::DisplayFrames {
                output: frames.output.clone(),
                direct: frames.direct,
                composed: frames.composed,
                direct_now: frames.direct_now,
            })
            .collect(),
        remote: Some(remote_state_to_proto(&data.remote)),
    }
}

pub(super) fn remote_state_to_proto(
    remote: &gevrek_model::remote::RemoteStatus,
) -> gevrek_protocol::proto::RemoteDesktopState {
    gevrek_protocol::proto::RemoteDesktopState {
        state: remote.state.name().to_string(),
        error: remote.error.clone(),
        port: remote.port.into(),
        addresses: remote.addresses.clone(),
        display_ports: remote
            .display_ports
            .iter()
            .map(
                |(display, port)| gevrek_protocol::proto::RemoteDisplayPort {
                    display: display.clone(),
                    port: (*port).into(),
                },
            )
            .collect(),
        fingerprint: remote.fingerprint.clone(),
        viewers: remote
            .viewers
            .iter()
            .map(|viewer| gevrek_protocol::proto::RemoteViewer {
                address: viewer.address.clone(),
                shows: viewer.shows.clone(),
                encrypted: viewer.encrypted,
                number: viewer.number,
                client: viewer.client.clone(),
                name: viewer.name.clone(),
            })
            .collect(),
    }
}
