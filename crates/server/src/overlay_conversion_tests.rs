use super::*;
use gevrek_engine::outputs::MonitorHandle;
use gevrek_engine::overlay_data::{
    DetailedWindowInfo as CoreDetailedWindowInfo, GestureStateData, MonitorData, OverlayData,
    WorkspaceData,
};
use gevrek_engine::WindowHandle;

fn workspace(id: usize, name: &str) -> WorkspaceData {
    WorkspaceData {
        id,
        name: name.to_string(),
        layout_type: "Dwindle".to_string(),
        total_windows: 0,
        tiled_windows: 0,
        floating_windows: 0,
        container_count: 0,
        dwindle_direction: "alternate".to_string(),
        dwindle_preserve_split: true,
        pseudotiled_windows: 0,
        master_position: "Left".to_string(),
        new_window_placement: "StackEnd".to_string(),
        tiling_enabled: true,
        float_override: false,
        window_container_behaviour: "Column".to_string(),
        title: String::new(),
        configured: false,
        persistent: true,
        canvas: None,
        windows: Vec::new(),
        detailed_windows: Vec::new(),
    }
}

#[test]
fn state_snapshot_includes_inactive_workspaces_and_their_windows() {
    let active = workspace(10, "code");
    let mut inactive = workspace(11, "notes");
    inactive.layout_type = "Monocle".to_string();
    inactive.total_windows = 1;
    inactive.floating_windows = 1;
    inactive.detailed_windows.push(CoreDetailedWindowInfo {
        handle: WindowHandle(99),
        title: "Hidden notes".to_string(),
        class: "Notepad".to_string(),
        exe: "notepad.exe".to_string(),
        app_id: String::new(),
        icon: String::new(),
        pid: None,
        x: 40,
        y: 50,
        width: 800,
        height: 600,
        is_focused: false,
        is_minimized: false,
        is_maximized: false,
        is_managed: true,
        is_tiled: false,
        is_floating: true,
        group: Some(2),
        group_front: true,
        is_always_on_top: false,
        is_urgent: false,
        has_border: true,
        is_border_window: false,
        workspace_id: 11,
        tags: vec!["notes".to_string()],
        matched_rules: vec!["Notes float".to_string()],
        effective_rule_effects: vec!["floating".to_string()],
        effective_opacity: 230,
        is_dimmed: true,
        shadow_policy: "Enabled".to_string(),
    });
    let overlay = OverlayData {
        timestamp: SystemTime::now(),
        monitors: vec![MonitorData {
            scale: 1.0,
            detail: Default::default(),
            handle: MonitorHandle(1),
            name: "Test monitor".to_string(),
            connector: "TEST-1".to_string(),
            stable_id: "port:TEST-1".to_string(),
            is_primary: true,
            is_focused: true,
            workspace: active.clone(),
            workspaces: vec![active, inactive.clone()],
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            reserved_left: 0,
            reserved_top: 0,
            reserved_right: 0,
            reserved_bottom: 40,
            zones_room: Default::default(),
            bar: Some((6, 6, 1908, 36)),
            panels: vec![("main".to_string(), (6, 6, 1908, 36))],
        }],
        graph_node_count: 0,
        total_windows: 1,
        event_loop_fps: 60.0,
        last_event: None,
        active_animations: 0,
        active_binding_submap: "default".to_string(),
        tiling_suspended: false,
        desktop_shown: false,
        gesture: GestureStateData::default(),
        rule_states: Vec::new(),
        scratchpad_states: Vec::new(),
        startup_states: Vec::new(),
        metrics: None,
        notices: Vec::new(),
        accent: None,
        keyboard_layout: None,
        frames: Vec::new(),
        remote: Default::default(),
        statuses: Vec::new(),
    };

    let (workspaces, windows, monitors, active_workspace_id) = overlay_state_to_proto(&overlay);
    assert_eq!(workspaces.len(), 2);
    assert_eq!(windows.len(), 1);
    assert_eq!(monitors.len(), 1);
    assert!(monitors[0].is_focused);
    assert_eq!(active_workspace_id.as_deref(), Some("10"));
    assert_eq!(workspaces[1].window_ids, vec!["99"]);
    assert_eq!(windows[0].title, "Hidden notes");

    let inactive_overlay = workspace_overlay_to_proto(&inactive);
    assert_eq!(inactive_overlay.detailed_windows.len(), 1);
    assert_eq!(inactive_overlay.detailed_windows[0].effective_opacity, 230);
}

#[tokio::test]
async fn a_lagging_event_subscriber_is_told_and_keeps_streaming() {
    let (events, receiver) = broadcast::channel(2);
    let log = |n: i64| ExecutionEvent {
        event: Some(execution_event::Event::LogEvent(
            gevrek_protocol::proto::LogEvent {
                message: n.to_string(),
                level: 0,
                timestamp_ms: n,
            },
        )),
    };
    for n in 0..5 {
        events.send(log(n)).unwrap();
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    tokio::spawn(forward_events(receiver, tx));

    let first = rx.recv().await.unwrap().unwrap();
    assert!(matches!(
        first.event,
        Some(execution_event::Event::EventsDropped(ref dropped)) if dropped.count == 3
    ));
    assert_eq!(rx.recv().await.unwrap().unwrap(), log(3));
    assert_eq!(rx.recv().await.unwrap().unwrap(), log(4));
    // Still subscribed after the lag.
    events.send(log(5)).unwrap();
    assert_eq!(rx.recv().await.unwrap().unwrap(), log(5));
}

/// Stands in for the runtime: applies every replacement by publishing it.
fn spawn_fake_runtime(
    receiver: std::sync::mpsc::Receiver<ConfigRequest>,
    publisher: gevrek_host::config_store::ConfigPublisher,
) {
    std::thread::spawn(move || {
        while let Ok(request) = receiver.recv() {
            let config = request.resolve(&publisher.current());
            publisher.publish_request(&config);
        }
    });
}

#[tokio::test]
async fn the_running_configuration_is_what_clients_read_and_push_onto() {
    let config_path = std::env::temp_dir().join(format!(
        "gevrek-config-owner-{}-{}.json",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let (config_sender, config_receiver) = std::sync::mpsc::channel();
    let (manual_sender, _manual_receiver) = std::sync::mpsc::channel();
    let (events, _) = tokio::sync::broadcast::channel(8);
    let (publisher, config_watch) = gevrek_host::config_store::config_channel(Config::new());

    // A runtime toggle (e.g. ToggleStackbar) changes the running config.
    let mut toggled = Config::new();
    toggled.desktop.appearance.stackbar.enabled = !toggled.desktop.appearance.stackbar.enabled;
    let stackbar = toggled.desktop.appearance.stackbar.enabled;
    publisher.publish(&toggled);
    spawn_fake_runtime(config_receiver, publisher);

    let server = WMServer::new(
        ConfigSource {
            config: config_watch,
            config_path: config_path.clone(),
            has_config_file: false,
            config_load_error: None,
        },
        RuntimeLinks {
            runtime_config_sender: config_sender,
            manual_command_sender: manual_sender,
            execution_paused: Arc::new(Mutex::new(false)),
            stop_flag: gevrek_host::stopping::Stop::new(),
            overlay_data: Arc::new(Mutex::new(None)),
            event_broadcaster: Arc::new(events),
            runtime_healthy: Arc::new(AtomicBool::new(true)),
            runtime_error: Arc::new(Mutex::new(None)),
        },
    );
    let read = |server: &WMServer| -> Config {
        serde_json::from_str(&server.running_config_json()).unwrap()
    };
    assert_eq!(read(&server).desktop.appearance.stackbar.enabled, stackbar);

    // Pushing a graph replaces only the graph of the running config.
    let mut graph = gevrek_model::graph::NodeGraph::new();
    graph.add_node(gevrek_model::graph::NodeType::OnStartup, [0.0, 0.0]);
    server
        .push_graph(Request::new(
            gevrek_protocol::conversions::node_graph_to_proto(&graph),
        ))
        .await
        .unwrap();
    let after = read(&server);
    assert_eq!(after.node_graph.nodes.len(), 1);
    assert_eq!(
        after.desktop.appearance.stackbar.enabled, stackbar,
        "a graph push reverted a runtime toggle"
    );
    assert_eq!(
        Config::load(&config_path)
            .unwrap()
            .desktop
            .appearance
            .stackbar
            .enabled,
        stackbar
    );
    let _ = std::fs::remove_file(&config_path);
}

#[tokio::test]
async fn unparsable_config_file_is_never_overwritten() {
    let dir = std::env::temp_dir().join(format!(
        "gevrek-readonly-config-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let config_path = dir.join("config.json");
    let broken = "{ \"schema_version\": 7, oops";
    std::fs::write(&config_path, broken).unwrap();
    let load_error = Config::load(&config_path).unwrap_err();

    let (config_sender, config_receiver) = std::sync::mpsc::channel();
    let (manual_sender, _manual_receiver) = std::sync::mpsc::channel();
    let (events, _) = tokio::sync::broadcast::channel(8);
    let (publisher, config_watch) =
        gevrek_host::config_store::config_channel(Config::with_default_graph());
    spawn_fake_runtime(config_receiver, publisher);
    let server = WMServer::new(
        ConfigSource {
            config: config_watch,
            config_path: config_path.clone(),
            has_config_file: false,
            config_load_error: Some(config_load_error_message(&config_path, &load_error)),
        },
        RuntimeLinks {
            runtime_config_sender: config_sender,
            manual_command_sender: manual_sender,
            execution_paused: Arc::new(Mutex::new(false)),
            stop_flag: gevrek_host::stopping::Stop::new(),
            overlay_data: Arc::new(Mutex::new(None)),
            event_broadcaster: Arc::new(events),
            runtime_healthy: Arc::new(AtomicBool::new(true)),
            runtime_error: Arc::new(Mutex::new(None)),
        },
    );
    let document = || {
        Request::new(ConfigurationDocument {
            json: serde_json::to_string(&Config::with_default_graph()).unwrap(),
            version: String::new(),
            ..Default::default()
        })
    };

    let error = server.update_configuration(document()).await.unwrap_err();
    assert_eq!(error.code(), tonic::Code::FailedPrecondition);
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), broken);
    let health = server
        .health_check(Request::new(Empty {}))
        .await
        .unwrap()
        .into_inner();
    assert!(health.healthy);
    assert!(health.message.unwrap().contains("read-only"));

    // Once the user repairs the file, applying works again without a restart.
    Config::with_default_graph().save(&config_path).unwrap();
    server.update_configuration(document()).await.unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn overlay_rpc_is_not_blocked_by_a_configuration_write() {
    let (config_sender, _config_receiver) = std::sync::mpsc::channel();
    let (manual_sender, _manual_receiver) = std::sync::mpsc::channel();
    let overlay_data = Arc::new(Mutex::new(None));
    let (events, _) = tokio::sync::broadcast::channel(8);
    let (_publisher, config_watch) = gevrek_host::config_store::config_channel(Config::new());
    let server = WMServer::new(
        ConfigSource {
            config: config_watch,
            config_path: PathBuf::from("unused-test-config.json"),
            has_config_file: false,
            config_load_error: None,
        },
        RuntimeLinks {
            runtime_config_sender: config_sender,
            manual_command_sender: manual_sender,
            execution_paused: Arc::new(Mutex::new(false)),
            stop_flag: gevrek_host::stopping::Stop::new(),
            overlay_data: Arc::clone(&overlay_data),
            event_broadcaster: Arc::new(events),
            runtime_healthy: Arc::new(AtomicBool::new(true)),
            runtime_error: Arc::new(Mutex::new(None)),
        },
    );

    // Reads use the published snapshot, so a writer waiting on the
    // runtime (it holds `config_write`) cannot make them fail or block.
    let _writer = server.config_write.lock().await;
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        server.get_overlay_data(Request::new(Empty {})),
    )
    .await
    .expect("overlay RPC must not wait for the configuration writer");
    if let Err(error) = result {
        assert!(
            !error.message().contains("Configuration"),
            "overlay RPC failed because of the configuration: {}",
            error.message()
        );
    }
    assert!(
        overlay_data.try_lock().is_ok(),
        "overlay RPC retained the live-state lock"
    );
}

#[test]
fn monitor_dispatch_requests_share_the_typed_selector_parser() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::FocusMonitor, "next")).unwrap(),
        DispatchCommand::FocusMonitor {
            target: MonitorTarget::Next
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(
            DispatchType::MoveWorkspaceToMonitor,
            "name:Side display"
        ))
        .unwrap(),
        DispatchCommand::MoveWorkspaceToMonitor {
            target: MonitorTarget::Name("Side display".to_string())
        }
    );
    assert!(
        dispatch_request_to_core(request(DispatchType::SwapActiveWorkspaces, "name:")).is_err()
    );

    let mut rename = request(DispatchType::RenameWorkspace, "name:web");
    rename.secondary_argument = "research".to_string();
    assert_eq!(
        dispatch_request_to_core(rename).unwrap(),
        DispatchCommand::RenameWorkspace {
            selector: WorkspaceSelector::Name("web".to_string()),
            name: "research".to_string(),
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::MoveToWorkspaceAndFollow, "next")).unwrap(),
        DispatchCommand::MoveToWorkspaceAndFollow {
            selector: WorkspaceSelector::Next,
        }
    );
    let mut set_floating = request(DispatchType::SetFloating, "");
    set_floating.x = 1;
    assert_eq!(
        dispatch_request_to_core(set_floating).unwrap(),
        DispatchCommand::SetFloating { enabled: true }
    );
    let mut invalid_boolean = request(DispatchType::SetPinned, "");
    invalid_boolean.x = 2;
    assert!(dispatch_request_to_core(invalid_boolean).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::CenterActive, "")).unwrap(),
        DispatchCommand::CenterActive
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ClearWindowTags, "")).unwrap(),
        DispatchCommand::ClearWindowTags
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::FocusWindow, "class:WindowsTerminal"))
            .unwrap(),
        DispatchCommand::FocusWindow {
            selector: WindowSelector::Class("WindowsTerminal".to_string())
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::FocusWindow, "title:")).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::FocusLast, "")).unwrap(),
        DispatchCommand::FocusLast
    );
    let mut move_window = request(DispatchType::MoveWindow, "tag:scratch");
    move_window.x = 40;
    move_window.y = -20;
    move_window.secondary_argument = "relative".to_string();
    assert_eq!(
        dispatch_request_to_core(move_window).unwrap(),
        DispatchCommand::MoveWindow {
            selector: WindowSelector::Tag("scratch".to_string()),
            x: 40,
            y: -20,
            relative: true,
        }
    );
    let mut set_floating = request(DispatchType::SetWindowFloating, "class:Dialog");
    set_floating.x = 1;
    assert_eq!(
        dispatch_request_to_core(set_floating).unwrap(),
        DispatchCommand::SetWindowFloating {
            selector: WindowSelector::Class("Dialog".to_string()),
            enabled: true,
        }
    );
    let mut invalid_mode = request(DispatchType::ResizeWindow, "tag:scratch");
    invalid_mode.secondary_argument = "diagonal".to_string();
    assert!(dispatch_request_to_core(invalid_mode).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleWindowFullscreen, "pid:4242"))
            .unwrap(),
        DispatchCommand::ToggleWindowFullscreen {
            selector: WindowSelector::ProcessId(4242),
        }
    );
    let mut tag = request(DispatchType::ToggleSelectedWindowTag, "tag:communication");
    tag.secondary_argument = "urgent".to_string();
    assert_eq!(
        dispatch_request_to_core(tag).unwrap(),
        DispatchCommand::ToggleSelectedWindowTag {
            selector: WindowSelector::Tag("communication".to_string()),
            tag: "urgent".to_string(),
        }
    );
    let invalid_tag = request(DispatchType::AddSelectedWindowTag, "class:Dialog");
    assert!(dispatch_request_to_core(invalid_tag).is_err());
    let mut move_selected = request(DispatchType::MoveSelectedToWorkspaceAndFollow, "pid:4242");
    move_selected.secondary_argument = "name:chat".to_string();
    assert_eq!(
        dispatch_request_to_core(move_selected).unwrap(),
        DispatchCommand::MoveWindowToWorkspaceAndFollow {
            window: WindowSelector::ProcessId(4242),
            workspace: WorkspaceSelector::Name("chat".to_string()),
        }
    );
    let mut cycle_group = request(DispatchType::CycleWindowGroup, "tag:tabs");
    cycle_group.x = 1;
    assert_eq!(
        dispatch_request_to_core(cycle_group).unwrap(),
        DispatchCommand::CycleWindowGroup {
            selector: WindowSelector::Tag("tabs".to_string()),
            forward: true,
        }
    );
    let mut focus_group = request(DispatchType::FocusWindowGroupIndex, "class:Browser");
    focus_group.x = 2;
    assert_eq!(
        dispatch_request_to_core(focus_group).unwrap(),
        DispatchCommand::FocusWindowGroupIndex {
            selector: WindowSelector::Class("Browser".to_string()),
            index: 2,
        }
    );
    let mut invalid_group_index = request(DispatchType::FocusWindowGroupIndex, "class:Browser");
    invalid_group_index.x = -1;
    assert!(dispatch_request_to_core(invalid_group_index).is_err());
}

#[test]
fn tiling_and_monitor_move_dispatch_requests_parse() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    let mut silent = request(DispatchType::MoveWindowToMonitor, "active");
    silent.secondary_argument = "next".to_string();
    assert_eq!(
        dispatch_request_to_core(silent).unwrap(),
        DispatchCommand::MoveWindowToMonitor {
            window: WindowSelector::Active,
            target: MonitorTarget::Next,
        }
    );
    let mut follow = request(DispatchType::MoveWindowToMonitorAndFollow, "handle:42");
    follow.secondary_argument = "name:Side display".to_string();
    assert_eq!(
        dispatch_request_to_core(follow).unwrap(),
        DispatchCommand::MoveWindowToMonitorAndFollow {
            window: WindowSelector::Handle(42),
            target: MonitorTarget::Name("Side display".to_string()),
        }
    );
    let mut invalid_target = request(DispatchType::MoveWindowToMonitor, "active");
    invalid_target.secondary_argument = "name:".to_string();
    assert!(dispatch_request_to_core(invalid_target).is_err());

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::Retile, "")).unwrap(),
        DispatchCommand::Retile
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleTiling, "")).unwrap(),
        DispatchCommand::ToggleTiling
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleWorkspaceTiling, "name:code"))
            .unwrap(),
        DispatchCommand::ToggleWorkspaceTiling {
            selector: WorkspaceSelector::Name("code".to_string()),
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleWorkspaceFloatOverride, "2")).unwrap(),
        DispatchCommand::ToggleWorkspaceFloatOverride {
            selector: WorkspaceSelector::Index(2),
        }
    );
    assert!(
        dispatch_request_to_core(request(DispatchType::ToggleWorkspaceTiling, "name:")).is_err()
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleTitleBar, "")).unwrap(),
        DispatchCommand::ToggleTitleBar
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleWindowTitleBar, "pid:4242")).unwrap(),
        DispatchCommand::ToggleWindowTitleBar {
            selector: WindowSelector::ProcessId(4242),
        }
    );
}

#[test]
fn layout_depth_dispatch_requests_parse() {
    use gevrek_engine::layouts::{LayoutAxis, Sizing};

    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    let mut edge = request(DispatchType::ResizeEdge, "increase");
    edge.direction = Direction::Right as i32;
    assert_eq!(
        dispatch_request_to_core(edge).unwrap(),
        DispatchCommand::ResizeEdge {
            edge: CoreDirection::Right,
            sizing: Sizing::Increase,
        }
    );
    let mut invalid_edge = request(DispatchType::ResizeEdge, "sideways");
    invalid_edge.direction = Direction::Left as i32;
    assert!(dispatch_request_to_core(invalid_edge).is_err());
    let mut missing_direction = request(DispatchType::ResizeEdge, "increase");
    missing_direction.direction = Direction::Unspecified as i32;
    assert!(dispatch_request_to_core(missing_direction).is_err());

    let mut axis = request(DispatchType::ResizeAxis, "horizontal-and-vertical");
    axis.secondary_argument = "decrease".to_string();
    assert_eq!(
        dispatch_request_to_core(axis).unwrap(),
        DispatchCommand::ResizeAxis {
            axis: LayoutAxis::HorizontalAndVertical,
            sizing: Sizing::Decrease,
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::ResizeAxis, "diagonal")).is_err());

    let mut delta = request(DispatchType::SetResizeDelta, "");
    delta.x = 80;
    assert_eq!(
        dispatch_request_to_core(delta).unwrap(),
        DispatchCommand::SetResizeDelta { pixels: 80 }
    );
    let mut invalid_delta = request(DispatchType::SetResizeDelta, "");
    invalid_delta.x = 0;
    assert!(dispatch_request_to_core(invalid_delta).is_err());

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::FlipLayout, "vertical")).unwrap(),
        DispatchCommand::FlipLayout {
            axis: LayoutAxis::Vertical,
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::FlipLayout, "spin")).is_err());

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleMonocle, "")).unwrap(),
        DispatchCommand::ToggleMonocle
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleLayoutLock, "")).unwrap(),
        DispatchCommand::ToggleLayoutLock
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::TidySpace, "")).unwrap(),
        DispatchCommand::TidySpace
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::TileOnce, "")).unwrap(),
        DispatchCommand::TileOnce { layout: None }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::TileOnce, "columns")).unwrap(),
        DispatchCommand::TileOnce {
            layout: Some(gevrek_model::layout::LayoutType::Columns)
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::TileOnce, "heap")).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::StackAll, "")).unwrap(),
        DispatchCommand::StackAll
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::UnstackAll, "")).unwrap(),
        DispatchCommand::UnstackAll
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleStackbar, "")).unwrap(),
        DispatchCommand::ToggleStackbar
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::Promote, "")).unwrap(),
        DispatchCommand::Promote
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::PromoteFocus, "")).unwrap(),
        DispatchCommand::PromoteFocus
    );
    let mut promote_window = request(DispatchType::PromoteWindow, "");
    promote_window.direction = Direction::Up as i32;
    assert_eq!(
        dispatch_request_to_core(promote_window).unwrap(),
        DispatchCommand::PromoteWindow {
            direction: CoreDirection::Up,
        }
    );
}

#[test]
fn focus_manage_and_restore_dispatch_requests_parse() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::FocusMonitorAtCursor, "")).unwrap(),
        DispatchCommand::FocusMonitorAtCursor
    );
    let mut combined = request(DispatchType::FocusMonitorWorkspace, "1");
    combined.secondary_argument = "name:code".to_string();
    assert_eq!(
        dispatch_request_to_core(combined).unwrap(),
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Index(1),
            workspace: WorkspaceSelector::Name("code".to_string()),
        }
    );
    let mut invalid_combined = request(DispatchType::FocusMonitorWorkspace, "1");
    invalid_combined.secondary_argument = "name:".to_string();
    assert!(dispatch_request_to_core(invalid_combined).is_err());

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleMouseFollowsFocus, "")).unwrap(),
        DispatchCommand::ToggleMouseFollowsFocus
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ManageWindow, "handle:42")).unwrap(),
        DispatchCommand::ManageWindow {
            selector: WindowSelector::Handle(42),
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::UnmanageWindow, "active")).unwrap(),
        DispatchCommand::UnmanageWindow {
            selector: WindowSelector::Active,
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::ManageWindow, "mystery:1")).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::RestoreWindows, "")).unwrap(),
        DispatchCommand::RestoreWindows
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ForceFocusWindow, "handle:42")).unwrap(),
        DispatchCommand::ForceFocusWindow {
            selector: WindowSelector::Handle(42),
        }
    );
    assert!(
        dispatch_request_to_core(request(DispatchType::ForceFocusWindow, "mystery:1")).is_err()
    );
}

#[test]
fn show_desktop_dispatch_requests_parse() {
    let request = |argument: &str| DispatchRequest {
        command: DispatchType::ShowDesktop as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };
    for (argument, on) in [
        ("", None),
        ("toggle", None),
        ("on", Some(true)),
        (" OFF ", Some(false)),
    ] {
        assert_eq!(
            dispatch_request_to_core(request(argument)).unwrap(),
            DispatchCommand::ShowDesktop { on },
            "{argument:?}"
        );
    }
    assert!(dispatch_request_to_core(request("sometimes")).is_err());
    assert_eq!(
        dispatcher_argument_kind(DispatchType::ShowDesktop),
        "optional_on_off"
    );
}

#[test]
fn workspace_lifecycle_and_container_behaviour_dispatch_requests_parse() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::NewWorkspace, "")).unwrap(),
        DispatchCommand::NewWorkspace { name: None }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::NewWorkspace, "mail")).unwrap(),
        DispatchCommand::NewWorkspace {
            name: Some("mail".to_string()),
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::CloseWorkspace, "")).unwrap(),
        DispatchCommand::CloseWorkspace
    );

    let mut ensure = request(DispatchType::EnsureWorkspaces, "name:Side display");
    ensure.x = 3;
    assert_eq!(
        dispatch_request_to_core(ensure).unwrap(),
        DispatchCommand::EnsureWorkspaces {
            target: MonitorTarget::Name("Side display".to_string()),
            count: 3,
        }
    );
    let mut invalid_count = request(DispatchType::EnsureWorkspaces, "primary");
    invalid_count.x = 0;
    assert!(dispatch_request_to_core(invalid_count).is_err());

    let mut named = request(DispatchType::EnsureNamedWorkspace, "primary");
    named.secondary_argument = "chat".to_string();
    assert_eq!(
        dispatch_request_to_core(named).unwrap(),
        DispatchCommand::EnsureNamedWorkspace {
            target: MonitorTarget::Primary,
            name: "chat".to_string(),
            layout: None,
        }
    );
    let mut missing_name = request(DispatchType::EnsureNamedWorkspace, "primary");
    missing_name.secondary_argument = "  ".to_string();
    assert!(dispatch_request_to_core(missing_name).is_err());

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleWindowContainerBehaviour, ""))
            .unwrap(),
        DispatchCommand::ToggleWindowContainerBehaviour
    );
    assert_eq!(
        dispatch_request_to_core(request(
            DispatchType::ToggleWorkspaceWindowContainerBehaviour,
            "name:code"
        ))
        .unwrap(),
        DispatchCommand::ToggleWorkspaceWindowContainerBehaviour {
            selector: WorkspaceSelector::Name("code".to_string()),
        }
    );
}

#[test]
fn resize_persistence_and_watch_dispatch_requests_parse() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::SaveResize, "C:\\layouts\\m.json")).unwrap(),
        DispatchCommand::SaveResize {
            path: "C:\\layouts\\m.json".to_string(),
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::LoadResize, "resume.json")).unwrap(),
        DispatchCommand::LoadResize {
            path: "resume.json".to_string(),
        }
    );
    assert!(dispatch_request_to_core(request(DispatchType::SaveResize, "")).is_err());
    assert!(dispatch_request_to_core(request(DispatchType::LoadResize, "  ")).is_err());
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::QuickSaveResize, "")).unwrap(),
        DispatchCommand::QuickSaveResize
    );
    assert_eq!(
        dispatch_request_to_core(request(DispatchType::QuickLoadResize, "")).unwrap(),
        DispatchCommand::QuickLoadResize
    );

    let mut enable_watch = request(DispatchType::WatchConfiguration, "");
    enable_watch.x = 1;
    assert_eq!(
        dispatch_request_to_core(enable_watch).unwrap(),
        DispatchCommand::WatchConfiguration { enabled: true }
    );
    let disable_watch = request(DispatchType::WatchConfiguration, "");
    assert_eq!(
        dispatch_request_to_core(disable_watch).unwrap(),
        DispatchCommand::WatchConfiguration { enabled: false }
    );
    let mut invalid_watch = request(DispatchType::WatchConfiguration, "");
    invalid_watch.x = 2;
    assert!(dispatch_request_to_core(invalid_watch).is_err());
}

#[test]
fn transparency_padding_and_offset_dispatch_requests_parse() {
    let request = |command: DispatchType, argument: &str| DispatchRequest {
        command: command as i32,
        argument: argument.to_string(),
        ..DispatchRequest::default()
    };

    assert_eq!(
        dispatch_request_to_core(request(DispatchType::ToggleTransparency, "")).unwrap(),
        DispatchCommand::ToggleTransparency
    );

    let mut alpha = request(DispatchType::SetTransparencyAlpha, "");
    alpha.x = 180;
    assert_eq!(
        dispatch_request_to_core(alpha).unwrap(),
        DispatchCommand::SetTransparencyAlpha { alpha: 180 }
    );
    let mut invalid_alpha = request(DispatchType::SetTransparencyAlpha, "");
    invalid_alpha.x = 10;
    assert!(dispatch_request_to_core(invalid_alpha).is_err());

    assert_eq!(
        dispatch_request_to_core(request(
            DispatchType::SetGlobalWorkAreaOffset,
            "10,20,30,40"
        ))
        .unwrap(),
        DispatchCommand::SetGlobalWorkAreaOffset {
            left: 10,
            top: 20,
            right: 30,
            bottom: 40,
        }
    );
    assert_eq!(
        dispatch_request_to_core(request(
            DispatchType::SetWorkspaceWorkAreaOffset,
            "1, 2, 3, 4"
        ))
        .unwrap(),
        DispatchCommand::SetWorkspaceWorkAreaOffset {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        }
    );
    assert!(
        dispatch_request_to_core(request(DispatchType::SetGlobalWorkAreaOffset, "10,20,30"))
            .is_err()
    );
    assert!(dispatch_request_to_core(request(
        DispatchType::SetWorkspaceWorkAreaOffset,
        "10,20,30,nope"
    ))
    .is_err());

    let mut padding = request(DispatchType::SetWorkspacePadding, "");
    padding.x = 12;
    assert_eq!(
        dispatch_request_to_core(padding).unwrap(),
        DispatchCommand::SetWorkspacePadding { padding: 12 }
    );
    let mut invalid_padding = request(DispatchType::SetWorkspacePadding, "");
    invalid_padding.x = 600;
    assert!(dispatch_request_to_core(invalid_padding).is_err());

    let mut adjust_workspace = request(DispatchType::AdjustWorkspacePadding, "");
    adjust_workspace.x = -5;
    assert_eq!(
        dispatch_request_to_core(adjust_workspace).unwrap(),
        DispatchCommand::AdjustWorkspacePadding { delta: -5 }
    );

    let mut container_padding = request(DispatchType::SetContainerPadding, "");
    container_padding.x = 8;
    assert_eq!(
        dispatch_request_to_core(container_padding).unwrap(),
        DispatchCommand::SetContainerPadding { padding: 8 }
    );
    let mut invalid_container = request(DispatchType::SetContainerPadding, "");
    invalid_container.x = -1;
    assert!(dispatch_request_to_core(invalid_container).is_err());

    let mut adjust_container = request(DispatchType::AdjustContainerPadding, "");
    adjust_container.x = 3;
    assert_eq!(
        dispatch_request_to_core(adjust_container).unwrap(),
        DispatchCommand::AdjustContainerPadding { delta: 3 }
    );
}
