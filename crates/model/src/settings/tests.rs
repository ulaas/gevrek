use super::*;

#[test]
fn links_from_elsewhere_leave_ones_own_as_they_are() {
    let link = |keyword: &str, address: &str| LauncherLink {
        keyword: keyword.to_string(),
        name: keyword.to_string(),
        address: address.to_string(),
    };
    let mut launcher = LauncherProfile {
        links: vec![link("g", "https://own.example/{query}")],
        ..Default::default()
    };
    let more = [
        link("G", "https://other.example/{query}"),
        link("same", "https://own.example/{query}"),
        link("new", "https://new.example/"),
        link("new", "https://twice.example/"),
    ];
    assert_eq!(launcher.take_links(&more), 1);
    assert_eq!(launcher.take_links(&more), 0);
    let words: Vec<_> = launcher
        .links
        .iter()
        .map(|one| one.keyword.as_str())
        .collect();
    assert_eq!(words, ["g", "new"]);
    assert_eq!(launcher.links[0].address, "https://own.example/{query}");
}

#[test]
fn the_on_screen_display_shows_the_volume_unless_it_is_said_not_to() {
    let shell = |text: &str| -> ShellConfig { serde_json::from_str(text).expect("a shell") };
    assert!(shell("{}").osd.volume);
    assert!(shell(r#"{"osd": {}}"#).osd.volume);
    assert!(!shell(r#"{"osd": {"volume": false}}"#).osd.volume);
    // A file from before the setting had its place kept it among the
    // keys nobody knew: it is read into its place, and stays there.
    let read = shell(r#"{"osd": {"volume": false, "later": 1}}"#);
    assert!(read.extra.0.is_empty());
    let written = serde_json::to_value(&read).unwrap();
    assert_eq!(written["osd"]["volume"], false);
    assert_eq!(written["osd"]["later"], 1);
}

#[test]
fn a_module_put_down_onto_another_stands_after_it_in_its_group() {
    use PanelModule::{Clock, Launcher, Layout, Separator, Sound, Title, Workspaces};
    let panel = || PanelProfile {
        left: vec![Launcher, Workspaces, Layout, Title],
        centre: Vec::new(),
        right: vec![Sound, Separator, Clock],
        ..Default::default()
    };
    let names = |panel: &PanelProfile| -> Vec<Vec<String>> {
        panel
            .groups
            .iter()
            .map(|group| group.modules.clone())
            .collect()
    };
    // Onto one in no group: a new group of the two, it after that one.
    let mut grouped = panel();
    assert!(grouped.group_onto((0, 0), (0, 2)));
    assert_eq!(grouped.left, [Workspaces, Layout, Launcher, Title]);
    assert_eq!(names(&grouped), [["layout", "launcher"]]);
    // Onto one of a group from another side: after it, in its group.
    assert!(grouped.group_onto((2, 2), (0, 1)));
    assert_eq!(grouped.left, [Workspaces, Layout, Clock, Launcher, Title]);
    assert_eq!(grouped.right, [Sound, Separator]);
    assert_eq!(names(&grouped), [["layout", "clock", "launcher"]]);
    // Within its own group: only its place there changes, and the
    // group keeps what it is (it folds).
    grouped.groups[0].fold = true;
    assert!(grouped.group_onto((0, 1), (0, 3)));
    assert_eq!(names(&grouped), [["clock", "launcher", "layout"]]);
    assert!(grouped.groups[0].fold);
    // Out of one group into another.
    assert!(grouped.group_onto((0, 0), (2, 0)));
    assert_eq!(
        names(&grouped),
        [
            vec!["clock", "launcher", "layout"],
            vec!["sound", "workspaces"]
        ]
    );
    // A line is grouped with nothing, nor anything with it; nor with
    // itself.
    let mut same = panel();
    assert!(!same.group_onto((2, 1), (2, 0)));
    assert!(!same.group_onto((2, 0), (2, 1)));
    assert!(!same.group_onto((2, 0), (2, 0)));
    assert!(!same.group_onto((0, 9), (2, 0)));
    assert_eq!(same, panel());
}

#[test]
fn a_group_has_two_modules_each_in_it_once_and_no_gaps_or_lines() {
    let mut shell = ShellConfig::default();
    let mut panel = PanelProfile::default();
    let group = |names: &[&str]| PanelGroup {
        modules: names.iter().map(|name| name.to_string()).collect(),
        ..PanelGroup::default()
    };
    panel.groups = vec![
        group(&["clock"]),
        group(&["sound", "spacer", "sound"]),
        group(&["battery", "clock#2"]),
        PanelGroup {
            capsule: Some(PanelCapsule {
                padding: 99,
                ..PanelCapsule::default()
            }),
            ..group(&["battery", "network"])
        },
    ];
    shell.panels = vec![panel];
    let problems: Vec<String> = shell.problems().into_iter().map(|(at, _)| at).collect();
    let at = "desktop.shell.panels[0].groups";
    assert_eq!(
        problems,
        [
            format!("{at}[0].modules"),
            format!("{at}[1].modules[1]"),
            format!("{at}[1].modules[2]"),
            format!("{at}[3].capsule"),
            format!("{at}[3].modules[0]"),
        ]
    );
}

#[test]
fn a_module_is_taken_from_one_place_of_a_panel_and_put_down_at_another() {
    use PanelModule::{Clock, Launcher, Layout, Sound, Title, Workspaces};
    let panel = || PanelProfile {
        left: vec![Launcher, Workspaces, Layout, Title],
        centre: Vec::new(),
        right: vec![Sound, Clock],
        ..Default::default()
    };
    // Within its side: before the one it is put down on.
    let mut moved = panel();
    assert!(moved.move_module((0, 3), (0, 1)));
    assert_eq!(moved.left, [Launcher, Title, Workspaces, Layout]);
    let mut moved = panel();
    assert!(moved.move_module((0, 0), (0, 3)));
    assert_eq!(moved.left, [Workspaces, Layout, Launcher, Title]);
    // To another side, and to a side's end.
    let mut moved = panel();
    assert!(moved.move_module((0, 3), (1, 0)));
    assert_eq!(moved.centre, [Title]);
    assert_eq!(moved.left.len(), 3);
    assert!(moved.move_module((2, 0), (0, 99)));
    assert_eq!(moved.left, [Launcher, Workspaces, Layout, Sound]);
    assert_eq!(moved.right, [Clock]);
    // Put down where it stands, or taken from where nothing is:
    // nothing stands elsewhere.
    let mut same = panel();
    assert!(!same.move_module((0, 1), (0, 1)));
    assert!(!same.move_module((0, 1), (0, 2)));
    assert!(!same.move_module((1, 0), (0, 0)));
    assert!(!same.move_module((3, 0), (0, 0)));
    assert_eq!(same, panel());
    // Taken elsewhere, it is out of its group.
    let mut grouped = panel();
    grouped.groups = vec![PanelGroup {
        modules: vec!["sound".into(), "clock".into()],
        ..PanelGroup::default()
    }];
    assert!(grouped.move_module((2, 1), (0, 0)));
    assert!(grouped.groups.is_empty(), "a group of one is none");
}

#[test]
fn a_panel_is_on_the_displays_it_means() {
    let display = |name: &str, primary: bool| DisplayRef {
        names: vec![name.to_string()],
        index: None,
        primary,
    };
    let everywhere = PanelProfile {
        not_on: vec!["hdmi-a-1".to_string()],
        ..Default::default()
    };
    assert!(everywhere.is_on(&display("DP-2", false)));
    assert!(!everywhere.is_on(&display("HDMI-A-1", true)));
    let primary = PanelProfile {
        on: PanelOn::Primary,
        ..Default::default()
    };
    assert!(primary.is_on(&display("DP-2", true)));
    assert!(!primary.is_on(&display("DP-3", false)));
    let named = PanelProfile {
        on: PanelOn::Only,
        only_on: vec!["dp-3".to_string()],
        ..Default::default()
    };
    assert!(named.is_on(&display("DP-3", false)));
    assert!(!named.is_on(&display("DP-2", true)));
    // Switched off: on none.
    let off = PanelProfile {
        enabled: false,
        ..Default::default()
    };
    assert!(!off.is_on(&display("DP-2", true)));
}

#[test]
fn panels_are_added_and_taken_away_by_their_ids() {
    let mut shell = ShellConfig::default();
    assert_eq!(shell.panels.len(), 1);
    assert_eq!(shell.panels[0].id, "main");
    // A second with the same id gets one of its own.
    let id = shell.add_panel(PanelProfile::default());
    assert_eq!(id, "main-2");
    let id = shell.add_panel(PanelProfile {
        id: "Side Rail!".to_string(),
        edge: PanelEdge::Left,
        ..Default::default()
    });
    assert_eq!(id, "side-rail");
    assert!(shell.problems().is_empty(), "{:?}", shell.problems());
    assert_eq!(
        shell.panel_of("SIDE-RAIL").map(|panel| panel.edge),
        Some(PanelEdge::Left)
    );
    assert!(shell.remove_panel("main-2"));
    assert!(!shell.remove_panel("main-2"));
    assert_eq!(shell.panels.len(), 2);
    // None at all is no panel, and `panel_mut` puts one there.
    shell.panels.clear();
    assert!(shell.panel().is_none());
    shell.panel_mut().height = 30;
    assert_eq!(shell.panels.len(), 1);
}

#[test]
fn what_is_wrong_with_the_panels_is_said() {
    let mut shell = ShellConfig::default();
    shell.panels.push(PanelProfile::default());
    shell.panels.push(PanelProfile {
        id: "Not An Id".to_string(),
        ..Default::default()
    });
    shell.panels.push(PanelProfile {
        id: "named".to_string(),
        on: PanelOn::Only,
        ..Default::default()
    });
    let problems = shell.problems();
    let paths: Vec<&str> = problems.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "desktop.shell.panels[1].id",
            "desktop.shell.panels[2].id",
            "desktop.shell.panels[3].only_on"
        ],
        "{problems:?}"
    );
}

#[test]
fn a_room_is_kept_only_for_a_panel_that_is_always_there() {
    let panel = PanelProfile::default();
    assert_eq!(panel.reserved(), 42);
    for other in [
        PanelProfile {
            floating: true,
            ..Default::default()
        },
        PanelProfile {
            hide: PanelHide::Always,
            ..Default::default()
        },
        PanelProfile {
            hide: PanelHide::Covered,
            ..Default::default()
        },
        PanelProfile {
            enabled: false,
            ..Default::default()
        },
    ] {
        assert_eq!(other.reserved(), 0);
    }
}

#[test]
fn defaults_are_valid_and_backward_safe() {
    assert!(DesktopConfig::default().validate().is_empty());
}

#[test]
fn unsupported_border_styles_fail_validation_loudly() {
    for style in [
        BorderStyle::Glow,
        BorderStyle::Shadow,
        BorderStyle::Gradient,
        BorderStyle::Native,
    ] {
        let mut config = DesktopConfig::default();
        config.appearance.border_style = style;
        let issue = config
            .validate()
            .into_iter()
            .find(|issue| issue.path == "desktop.appearance.border_style")
            .unwrap_or_else(|| panic!("{style:?} should fail validation"));
        assert!(
            issue.message.contains("Square, Rounded, Double, Dashed"),
            "error should name the supported styles: {}",
            issue.message
        );
    }
}

#[test]
fn supported_border_styles_pass_validation() {
    for style in [
        BorderStyle::Square,
        BorderStyle::Rounded,
        BorderStyle::Double,
        BorderStyle::Dashed,
    ] {
        let mut config = DesktopConfig::default();
        config.appearance.border_style = style;
        assert!(config.validate().is_empty(), "{style:?} should be valid");
    }
}

#[test]
fn workspace_border_style_validated_only_when_overriding_appearance() {
    let mut config = DesktopConfig::default();
    config.workspaces.push(WorkspaceProfile {
        border_style: BorderStyle::Gradient,
        appearance_override: true,
        ..WorkspaceProfile::default()
    });
    assert!(config
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.workspaces[0].border_style"));

    // Without an appearance override the workspace value is inert; the
    // global appearance style applies instead.
    config.workspaces[0].appearance_override = false;
    assert!(config.validate().is_empty());
}

#[test]
fn targeted_focus_bindings_require_a_usable_selector() {
    let mut config = DesktopConfig {
        bindings: vec![BindingProfile {
            key: "F".to_string(),
            command: DispatchCommand::FocusWindow {
                selector: WindowSelector::Tag(String::new()),
            },
            ..BindingProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(config
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.bindings[0].command"));

    config.bindings[0].command = DispatchCommand::FocusWindow {
        selector: WindowSelector::Tag("communication".to_string()),
    };
    assert!(config.validate().is_empty());
}

#[test]
fn detects_binding_conflicts_and_invalid_rules() {
    let binding = BindingProfile {
        key: "K".to_string(),
        ..BindingProfile::default()
    };
    let mut config = DesktopConfig {
        bindings: vec![binding.clone(), binding],
        window_rules: vec![WindowRuleProfile {
            predicates: Vec::new(),
            effects: Vec::new(),
            ..WindowRuleProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert_eq!(
        config
            .validate()
            .iter()
            .filter(|issue| issue.severity == ConfigIssueSeverity::Error)
            .count(),
        3
    );

    config.bindings[1].key = "J".to_string();
    config.window_rules[0].enabled = false;
    assert!(config.validate().is_empty());
}

#[test]
fn advanced_bindings_round_trip_and_validate_by_trigger_and_submap() {
    let enter = BindingProfile {
        key: "R".to_string(),
        command: DispatchCommand::SetBindingSubmap {
            name: "resize".to_string(),
        },
        ..BindingProfile::default()
    };
    let press = BindingProfile {
        name: "Move immediately".to_string(),
        key: "H".to_string(),
        win: false,
        submap: "resize".to_string(),
        trigger: BindingTrigger::Press,
        command: DispatchCommand::MoveActive {
            delta_x: -20,
            delta_y: 0,
        },
        ..BindingProfile::default()
    };
    let repeat = BindingProfile {
        name: "Keep moving".to_string(),
        trigger: BindingTrigger::Repeat,
        ..press.clone()
    };
    let release_mouse = BindingProfile {
        name: "Release mouse button".to_string(),
        key: "X1".to_string(),
        win: false,
        device: BindingDevice::Mouse,
        trigger: BindingTrigger::Release,
        consume: false,
        command: DispatchCommand::ToggleExpose,
        ..BindingProfile::default()
    };
    let config = DesktopConfig {
        bindings: vec![enter, press, repeat, release_mouse],
        ..DesktopConfig::default()
    };
    assert!(config.validate().is_empty(), "{:?}", config.validate());

    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.bindings[2].trigger, BindingTrigger::Repeat);
    assert_eq!(decoded.bindings[3].device, BindingDevice::Mouse);
    assert!(!decoded.bindings[3].consume);

    let invalid_wheel = DesktopConfig {
        bindings: vec![BindingProfile {
            key: "WHEEL_UP".to_string(),
            device: BindingDevice::Mouse,
            trigger: BindingTrigger::Release,
            ..BindingProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(invalid_wheel.validate().iter().any(|issue| {
        issue.path == "desktop.bindings[0].trigger" && issue.severity == ConfigIssueSeverity::Error
    }));
}

#[test]
fn rejects_empty_named_workspace_selectors() {
    let config = DesktopConfig {
        bindings: vec![BindingProfile {
            key: "1".to_string(),
            command: DispatchCommand::SwitchWorkspaceSelector {
                selector: WorkspaceSelector::Name(" ".to_string()),
            },
            ..BindingProfile::default()
        }],
        ..DesktopConfig::default()
    };

    assert!(config.validate().iter().any(|issue| {
        issue.path == "desktop.bindings[0].command.selector"
            && issue.severity == ConfigIssueSeverity::Error
    }));
}

#[test]
fn older_configuration_gets_current_profile_defaults() {
    let config: DesktopConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
    assert_eq!(config.schema_version, 1);
    assert_eq!(config.appearance.window_opacity, 255);
    assert!(!config.appearance.dim_inactive);
    assert_eq!(config.appearance.inactive_window_opacity, 220);
    assert_eq!(config.platform.windows.shadow, ShadowPolicy::Default);
    assert_eq!(config.animations.layout.duration_ms, 180);
    assert_eq!(config.animations.workspace.duration_ms, 240);
    assert_eq!(config.animations.border.duration_ms, 140);
    assert_eq!(config.animations.window.duration_ms, 220);
    assert!(config.validate().is_empty());
}

#[test]
fn the_main_key_of_the_bindings_is_changed_and_changed_back() {
    let binding = |name: &str, key: &str, held: (bool, bool, bool, bool)| BindingProfile {
        name: name.to_string(),
        key: key.to_string(),
        win: held.0,
        alt: held.1,
        ctrl: held.2,
        shift: held.3,
        ..BindingProfile::default()
    };
    let mut desktop = DesktopConfig {
        bindings: vec![
            binding("close", "Q", (true, false, false, false)),
            binding("terminal", "T", (true, false, false, false)),
            binding("fullscreen", "ENTER", (true, false, false, false)),
            binding("switcher", "TAB", (false, true, false, false)),
            binding("both", "X", (true, true, false, false)),
            binding("plain", "F9", (false, false, true, false)),
        ],
        ..DesktopConfig::default()
    };
    let before: Vec<(bool, bool, bool, bool)> = desktop
        .bindings
        .iter()
        .map(|binding| (binding.win, binding.alt, binding.ctrl, binding.shift))
        .collect();
    let held = |desktop: &DesktopConfig| -> Vec<(bool, bool, bool, bool)> {
        desktop
            .bindings
            .iter()
            .map(|binding| (binding.win, binding.alt, binding.ctrl, binding.shift))
            .collect()
    };
    assert_eq!(desktop.main_key(), MainKey::Super);
    // Already so: nothing changes, and nothing of the system's is taken.
    assert!(desktop.set_main_key(MainKey::Super).is_empty());
    assert_eq!(held(&desktop), before);

    // To Alt: the two keys change places in every binding; the other
    // keys stay. What then lies on keys of the system's is told.
    let taken = desktop.set_main_key(MainKey::Alt);
    assert_eq!(desktop.main_key(), MainKey::Alt);
    assert_eq!(
        held(&desktop),
        [
            (false, true, false, false),
            (false, true, false, false),
            (false, true, false, false),
            (true, false, false, false),
            (true, true, false, false),
            (false, false, true, false),
        ]
    );
    assert_eq!(taken, [("fullscreen".to_string(), "Alt+Enter".to_string())]);
    // No two bindings that were apart are on the same keys now.
    let chords: HashSet<((bool, bool, bool, bool), String)> = held(&desktop)
        .into_iter()
        .zip(desktop.bindings.iter().map(|binding| binding.key.clone()))
        .collect();
    assert_eq!(chords.len(), desktop.bindings.len());

    // And back: as it was.
    desktop.set_main_key(MainKey::Super);
    assert_eq!(desktop.main_key(), MainKey::Super);
    assert_eq!(held(&desktop), before);
}

#[test]
fn animations_follow_the_display_unless_fps_is_given() {
    let config = DesktopConfig::default();
    assert_eq!(config.animations.fps, None);
    assert_eq!(config.animations.frame_interval_ms(), None);
    assert!(config.validate().is_empty());

    let fast = AnimationProfile {
        fps: Some(144),
        ..AnimationProfile::default()
    };
    assert_eq!(fast.frame_interval_ms(), Some(6));

    for fps in [29, 241] {
        let config = DesktopConfig {
            animations: AnimationProfile {
                fps: Some(fps),
                ..AnimationProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(config
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.animations.fps"));
    }
    for fps in [30, 240] {
        let config = DesktopConfig {
            animations: AnimationProfile {
                fps: Some(fps),
                ..AnimationProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(config.validate().is_empty());
    }
}

#[test]
fn theme_validation_rejects_unknown_palette_and_accent() {
    let config = DesktopConfig::default();
    assert!(config.appearance.theme.palette.is_none());
    assert!(config.validate().is_empty());

    let unknown_palette = DesktopConfig {
        appearance: AppearanceProfile {
            theme: ThemeProfile {
                palette: Some("dracula".to_string()),
                accent: None,
                ..ThemeProfile::default()
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    assert!(unknown_palette
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.appearance.theme.palette"));

    let unknown_accent = DesktopConfig {
        appearance: AppearanceProfile {
            theme: ThemeProfile {
                palette: Some("Ocean".to_string()),
                accent: Some("red".to_string()),
                ..ThemeProfile::default()
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    assert!(unknown_accent
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.appearance.theme.accent"));

    let valid = DesktopConfig {
        appearance: AppearanceProfile {
            theme: ThemeProfile {
                palette: Some("gruvbox-dark".to_string()),
                accent: Some("base0b".to_string()),
                ..ThemeProfile::default()
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    assert!(valid.validate().is_empty());
    let json = serde_json::to_string(&valid).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(
        decoded.appearance.theme.palette.as_deref(),
        Some("gruvbox-dark")
    );
    assert_eq!(decoded.appearance.theme.accent.as_deref(), Some("base0b"));
}

#[test]
fn invisible_borders_size_validated_only_when_enabled() {
    let config = DesktopConfig::default();
    assert!(!config.appearance.invisible_borders.enabled);
    assert!(config.validate().is_empty());

    let invalid = DesktopConfig {
        appearance: AppearanceProfile {
            invisible_borders: InvisibleBordersProfile {
                enabled: true,
                size: 0,
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    assert!(invalid
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.appearance.invisible_borders.size"));

    let valid = DesktopConfig {
        appearance: AppearanceProfile {
            invisible_borders: InvisibleBordersProfile {
                enabled: true,
                size: 12,
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    assert!(valid.validate().is_empty());
    let json = serde_json::to_string(&valid).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert!(decoded.appearance.invisible_borders.enabled);
    assert_eq!(decoded.appearance.invisible_borders.size, 12);
}

#[test]
fn monitor_index_preference_requires_a_named_selector_and_round_trips() {
    let valid = DesktopConfig {
        monitors: vec![MonitorProfile {
            monitor: MonitorSelector::Name("DELL U2723QE".to_string()),
            index_preference: Some(1),
            ..MonitorProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(valid.validate().is_empty());
    let json = serde_json::to_string(&valid).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.monitors[0].index_preference, Some(1));

    // Old configs without the field still parse.
    let legacy: MonitorProfile =
        serde_json::from_str(r#"{"monitor": {"Name": "DELL U2723QE"}}"#).unwrap();
    assert_eq!(legacy.index_preference, None);

    for selector in [MonitorSelector::Primary, MonitorSelector::Index(0)] {
        let invalid = DesktopConfig {
            monitors: vec![MonitorProfile {
                monitor: selector,
                index_preference: Some(0),
                ..MonitorProfile::default()
            }],
            ..DesktopConfig::default()
        };
        assert!(invalid
            .validate()
            .iter()
            .any(|issue| issue.path == "desktop.monitors[0].index_preference"));
    }
}

#[test]
fn workspace_profile_container_behaviour_defaults_to_column_and_round_trips() {
    let profile = WorkspaceProfile::default();
    assert_eq!(profile.overrides.window_container_behaviour, None);
    assert_eq!(
        LayoutDefaults::default().window_container_behaviour,
        crate::layout::WindowContainerBehaviour::Column
    );

    let append: WorkspaceProfile =
        serde_json::from_str(r#"{"window_container_behaviour": "append"}"#).unwrap();
    assert_eq!(
        append.overrides.window_container_behaviour,
        Some(crate::layout::WindowContainerBehaviour::Append)
    );
    let json = serde_json::to_string(&append).unwrap();
    assert!(json.contains(r#""window_container_behaviour":"append""#));
}

#[test]
fn work_area_offsets_validate_and_round_trip() {
    let config = DesktopConfig::default();
    assert_eq!(config.work_area_offset, ReservedArea::default());
    assert!(config.validate().is_empty());

    let invalid_global = DesktopConfig {
        work_area_offset: ReservedArea {
            left: -5,
            ..ReservedArea::default()
        },
        ..DesktopConfig::default()
    };
    assert!(invalid_global
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.work_area_offset.left"));

    let invalid_workspace = DesktopConfig {
        workspaces: vec![WorkspaceProfile {
            name: "code".to_string(),
            work_area_offset: ReservedArea {
                bottom: 20_000,
                ..ReservedArea::default()
            },
            ..WorkspaceProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(invalid_workspace
        .validate()
        .iter()
        .any(|issue| issue.path == "desktop.workspaces[0].work_area_offset.bottom"));

    let valid = DesktopConfig {
        work_area_offset: ReservedArea {
            left: 10,
            top: 20,
            right: 30,
            bottom: 40,
        },
        workspaces: vec![WorkspaceProfile {
            name: "code".to_string(),
            work_area_offset: ReservedArea {
                left: 1,
                top: 2,
                right: 3,
                bottom: 4,
            },
            ..WorkspaceProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(valid.validate().is_empty());
    let json = serde_json::to_string(&valid).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.work_area_offset.left, 10);
    assert_eq!(decoded.work_area_offset.bottom, 40);
    assert_eq!(decoded.workspaces[0].work_area_offset.right, 3);
}

#[test]
fn stackbar_defaults_off_and_round_trips() {
    let config: DesktopConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
    assert!(!config.appearance.stackbar.enabled);
    assert_eq!(config.appearance.stackbar.height, 30);
    assert!(config.validate().is_empty());

    let config = DesktopConfig {
        appearance: AppearanceProfile {
            stackbar: StackbarProfile {
                extra: Default::default(),
                enabled: true,
                height: 32,
                background_color: (10, 20, 30),
                active_text_color: (200, 210, 220),
                inactive_text_color: (90, 95, 100),
                font: "Inter".to_string(),
            },
            ..AppearanceProfile::default()
        },
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert!(decoded.validate().is_empty());
    assert!(decoded.appearance.stackbar.enabled);
    assert_eq!(decoded.appearance.stackbar.height, 32);
    assert_eq!(decoded.appearance.stackbar.background_color, (10, 20, 30));
    assert_eq!(
        decoded.appearance.stackbar.active_text_color,
        (200, 210, 220)
    );
    assert_eq!(
        decoded.appearance.stackbar.inactive_text_color,
        (90, 95, 100)
    );
    assert_eq!(decoded.appearance.stackbar.font, "Inter");
}

#[test]
fn stackbar_height_is_validated() {
    for height in [0, 9, 201, -5] {
        let config = DesktopConfig {
            appearance: AppearanceProfile {
                stackbar: StackbarProfile {
                    height,
                    ..StackbarProfile::default()
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(
            config.validate().iter().any(|issue| {
                issue.path == "desktop.appearance.stackbar.height"
                    && issue.severity == ConfigIssueSeverity::Error
            }),
            "height {height} should fail validation"
        );
    }
    for height in [10, 40, 200] {
        let config = DesktopConfig {
            appearance: AppearanceProfile {
                stackbar: StackbarProfile {
                    height,
                    ..StackbarProfile::default()
                },
                ..AppearanceProfile::default()
            },
            ..DesktopConfig::default()
        };
        assert!(
            config.validate().is_empty(),
            "height {height} should pass validation"
        );
    }
}

#[test]
fn focus_effects_and_rule_overrides_round_trip() {
    let config = DesktopConfig {
        appearance: AppearanceProfile {
            dim_inactive: true,
            inactive_window_opacity: 176,
            dim_fullscreen: true,
            ..AppearanceProfile::default()
        },
        platform: crate::platform::PlatformConfig {
            windows: crate::platform::windows::WindowsPlatformConfig {
                shadow: ShadowPolicy::Enabled,
                ..Default::default()
            },
            ..Default::default()
        },
        window_rules: vec![WindowRuleProfile {
            effects: vec![
                RuleEffect::Opacity(210),
                RuleEffect::DimInactive(false),
                RuleEffect::Shadow(false),
            ],
            ..WindowRuleProfile::default()
        }],
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

    assert!(decoded.validate().is_empty());
    assert!(decoded.appearance.dim_inactive);
    assert_eq!(decoded.appearance.inactive_window_opacity, 176);
    assert_eq!(decoded.platform.windows.shadow, ShadowPolicy::Enabled);
    assert_eq!(
        decoded.window_rules[0].effects,
        vec![
            RuleEffect::Opacity(210),
            RuleEffect::DimInactive(false),
            RuleEffect::Shadow(false)
        ]
    );
}

#[test]
fn startup_profiles_round_trip_and_bindings_reference_valid_ids() {
    let config = DesktopConfig {
        startup: vec![StartupProfile {
            id: "status-bar".to_string(),
            name: "Status bar".to_string(),
            launch: LaunchProfile {
                program: "status-bar.exe".to_string(),
                args: vec!["--compact".to_string()],
                environment: BTreeMap::from([(
                    "GEVREK_MONITOR".to_string(),
                    "primary".to_string(),
                )]),
                create_no_window: true,
                ..LaunchProfile::default()
            },
            delay_ms: 500,
            restart: StartupRestartPolicy::OnFailure,
            restart_delay_ms: 2_000,
            max_restarts: Some(5),
            restart_on_reload: true,
            terminate_on_exit: true,
            ..StartupProfile::default()
        }],
        bindings: vec![BindingProfile {
            key: "R".to_string(),
            command: DispatchCommand::RestartStartup {
                id: "status-bar".to_string(),
            },
            ..BindingProfile::default()
        }],
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

    assert!(decoded.validate().is_empty(), "{:?}", decoded.validate());
    assert_eq!(decoded.startup[0].restart, StartupRestartPolicy::OnFailure);
    assert_eq!(decoded.startup[0].max_restarts, Some(5));
    assert_eq!(
        decoded.startup[0].launch.environment["GEVREK_MONITOR"],
        "primary"
    );
}

#[test]
fn dwindle_workspace_profile_round_trips() {
    use crate::layout::DwindleDirection;
    let profile = WorkspaceProfile {
        layout: Some(LayoutType::Dwindle),
        overrides: LayoutOverrides {
            dwindle_direction: Some(DwindleDirection::Vertical),
            dwindle_preserve_split: Some(true),
            ..LayoutOverrides::default()
        },
        ..WorkspaceProfile::default()
    };
    let json = serde_json::to_string(&profile).unwrap();
    let decoded: WorkspaceProfile = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.layout, Some(LayoutType::Dwindle));
    assert_eq!(
        decoded.overrides.dwindle_direction,
        Some(DwindleDirection::Vertical)
    );
    assert_eq!(decoded.overrides.dwindle_preserve_split, Some(true));
}

#[test]
fn workspace_lifecycle_hook_round_trips_and_is_validated() {
    let mut config = DesktopConfig {
        workspaces: vec![WorkspaceProfile {
            name: "Ephemeral notes".to_string(),
            persistent: false,
            on_created_empty: Some(LaunchProfile {
                program: "notepad.exe".to_string(),
                args: vec!["notes.txt".to_string()],
                environment: BTreeMap::from([(
                    "GEVREK_WORKSPACE".to_string(),
                    "Ephemeral notes".to_string(),
                )]),
                ..LaunchProfile::default()
            }),
            ..WorkspaceProfile::default()
        }],
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    let launch = decoded.workspaces[0].on_created_empty.as_ref().unwrap();
    assert!(!decoded.workspaces[0].persistent);
    assert_eq!(launch.program, "notepad.exe");
    assert_eq!(launch.environment["GEVREK_WORKSPACE"], "Ephemeral notes");
    assert!(decoded.validate().is_empty());

    config.workspaces[0]
        .on_created_empty
        .as_mut()
        .unwrap()
        .program
        .clear();
    assert!(config
        .validate()
        .iter()
        .any(|issue| { issue.path == "desktop.workspaces[0].on_created_empty.program" }));
}

#[test]
fn monitor_reservations_and_master_policy_round_trip() {
    let config = DesktopConfig {
        monitors: vec![MonitorProfile {
            monitor: MonitorSelector::Name("Studio Display".to_string()),
            reserved: ReservedArea {
                left: 24,
                top: 40,
                right: 280,
                bottom: 12,
            },
            ..MonitorProfile::default()
        }],
        workspaces: vec![WorkspaceProfile {
            layout: Some(LayoutType::MasterStack),
            overrides: LayoutOverrides {
                master_position: Some(crate::layout::MasterPosition::Bottom),
                new_window_placement: Some(crate::layout::NewWindowPlacement::Master),
                ..LayoutOverrides::default()
            },
            ..WorkspaceProfile::default()
        }],
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();

    assert!(decoded.validate().is_empty());
    assert_eq!(decoded.monitors[0].reserved.right, 280);
    assert_eq!(
        decoded.workspaces[0].overrides.master_position,
        Some(crate::layout::MasterPosition::Bottom)
    );
    assert_eq!(
        decoded.workspaces[0].overrides.new_window_placement,
        Some(crate::layout::NewWindowPlacement::Master)
    );
    assert_eq!(
        decoded.monitors[0]
            .reserved
            .apply_to(Rect::new(100, 200, 1920, 1080)),
        Rect::new(124, 240, 1616, 1028)
    );
}

#[test]
fn animation_curves_preserve_endpoints() {
    for curve in [
        AnimationCurve::Linear,
        AnimationCurve::EaseIn,
        AnimationCurve::EaseOut,
        AnimationCurve::EaseInOut,
        AnimationCurve::CubicOut,
        AnimationCurve::BackOut,
    ] {
        assert!((curve.sample(0.0) - 0.0).abs() < f32::EPSILON);
        assert!((curve.sample(1.0) - 1.0).abs() < f32::EPSILON);
    }
}

#[test]
fn animation_channels_round_trip_and_validate_independently() {
    let mut config = DesktopConfig::default();
    config.animations.layout = AnimationChannelProfile::new(true, 90, AnimationCurve::Linear);
    config.animations.workspace =
        AnimationChannelProfile::new(false, 420, AnimationCurve::CubicOut);
    config.animations.border = AnimationChannelProfile::new(true, 75, AnimationCurve::EaseOut);
    config.animations.window = AnimationChannelProfile::new(true, 310, AnimationCurve::BackOut);
    config.animations.window_enter_style = WindowTransitionStyle::Slide;
    config.animations.window_exit_style = WindowTransitionStyle::Scale;

    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.animations, config.animations);
    assert_eq!(
        decoded.animations.window_enter_style,
        WindowTransitionStyle::Slide
    );
    assert!(decoded.validate().is_empty());

    config.animations.workspace.duration_ms = 5;
    assert!(config.validate().iter().any(|issue| {
        issue.path == "desktop.animations.workspace.duration_ms"
            && issue.severity == ConfigIssueSeverity::Error
    }));
}

#[test]
fn geometry_rule_measures_round_trip_and_invalid_sizes_are_rejected() {
    let effect = RuleEffect::Move {
        x: RuleMeasure::Percent(75),
        y: RuleMeasure::Pixels(-20),
    };
    let json = serde_json::to_string(&effect).unwrap();
    assert_eq!(serde_json::from_str::<RuleEffect>(&json).unwrap(), effect);
    assert_eq!(RuleMeasure::Percent(25).resolve(1920), 480);
    assert_eq!(RuleMeasure::Pixels(-20).resolve(1920), -20);

    let config = DesktopConfig {
        window_rules: vec![WindowRuleProfile {
            effects: vec![RuleEffect::Resize {
                width: RuleMeasure::Percent(0),
                height: RuleMeasure::Pixels(400),
            }],
            ..WindowRuleProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(config.validate().iter().any(|issue| {
        issue.path == "desktop.window_rules[0].effects[0]"
            && issue.severity == ConfigIssueSeverity::Error
    }));
}

#[test]
fn scratchpad_profiles_round_trip_with_structured_launches() {
    let profile = ScratchpadProfile {
        launch: Some(LaunchProfile {
            extra: Default::default(),
            program: "pwsh.exe".to_string(),
            args: vec!["-NoLogo".to_string(), "-NoProfile".to_string()],
            working_directory: Some(r"C:\dev".to_string()),
            environment: BTreeMap::from([("GEVREK_TEST".to_string(), "1".to_string())]),
            create_no_window: true,
        }),
        monitor: MonitorSelector::Name("DELL U2723QE".to_string()),
        position: ScratchpadPosition::BottomRight,
        hide_on_focus_loss: true,
        ..ScratchpadProfile::default()
    };
    let json = serde_json::to_string(&profile).unwrap();
    let decoded: ScratchpadProfile = serde_json::from_str(&json).unwrap();
    assert_eq!(
        decoded.launch.as_ref().unwrap().args,
        ["-NoLogo", "-NoProfile"]
    );
    assert_eq!(
        decoded.launch.as_ref().unwrap().environment["GEVREK_TEST"],
        "1"
    );
    assert!(decoded.launch.as_ref().unwrap().create_no_window);
    assert_eq!(decoded.monitor, profile.monitor);
    assert_eq!(decoded.position, ScratchpadPosition::BottomRight);
    assert!(decoded.hide_on_focus_loss);
}

#[test]
fn scratchpad_bindings_require_a_valid_profile() {
    let config = DesktopConfig {
        bindings: vec![BindingProfile {
            key: "Oem3".to_string(),
            command: DispatchCommand::ToggleScratchpad {
                id: "terminal".to_string(),
            },
            ..BindingProfile::default()
        }],
        ..DesktopConfig::default()
    };
    assert!(config.validate().iter().any(|issue| {
        issue.path == "desktop.bindings[0].command.id"
            && issue.severity == ConfigIssueSeverity::Error
    }));

    let valid = DesktopConfig {
        scratchpads: vec![ScratchpadProfile::default()],
        ..config
    };
    assert!(valid.validate().is_empty());
}

#[test]
fn gesture_profiles_round_trip_and_reject_ambiguous_swipes() {
    let profile = GestureProfile {
        name: "Workspace left".to_string(),
        fingers: 3,
        direction: GestureDirection::Left,
        distance_percent: 16.0,
        command: DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Next,
        },
        ..GestureProfile::default()
    };
    let config = DesktopConfig {
        gestures: GestureSettings {
            idle_timeout_ms: 420,
            axis_lock_ratio: 1.4,
            profiles: vec![profile.clone()],
            ..GestureSettings::default()
        },
        ..DesktopConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let decoded: DesktopConfig = serde_json::from_str(&json).unwrap();
    assert!(decoded.validate().is_empty(), "{:?}", decoded.validate());
    assert_eq!(decoded.gestures.profiles[0].fingers, 3);
    assert_eq!(
        decoded.gestures.profiles[0].direction,
        GestureDirection::Left
    );
    assert_eq!(decoded.gestures.idle_timeout_ms, 420);

    let ambiguous = DesktopConfig {
        gestures: GestureSettings {
            profiles: vec![
                profile.clone(),
                GestureProfile {
                    name: "Duplicate direction".to_string(),
                    ..profile
                },
            ],
            ..GestureSettings::default()
        },
        ..DesktopConfig::default()
    };
    assert!(ambiguous.validate().iter().any(|issue| {
        issue.path == "desktop.gestures.profiles[1]" && issue.severity == ConfigIssueSeverity::Error
    }));
}
