//! The shared host on the engine's fake desktop: what every backend's
//! host does, tried without a windowing system (and so on every system,
//! where the backends' own tests run only on theirs).

use super::bindings::{binding_id, Bindings};
use super::commands::Commands;
use super::configuration::Configuration;
use super::published::{Published, SystemState};
use super::reload::Reload;
use super::{HostState, Parts, WmHost};
use crate::config_store::{config_channel, ConfigRequest, FIRST_REVISION, REFUSED};
use gevrek_engine::core::WmCore;
use gevrek_engine::executor::{Executor, NodeExecutionEvent, RuntimeEventKind};
use gevrek_engine::focus_manager::FocusManager;
use gevrek_engine::input::{Hotkey, HotkeyEvent};
use gevrek_engine::outputs::{MonitorHandle, Outputs};
use gevrek_engine::rules::RuleEngine;
use gevrek_engine::testing::FakeDesktop;
use gevrek_engine::tile_swap::TileSwapper;
use gevrek_model::command::{DispatchCommand, ShellAction};
use gevrek_model::config::Config;
use gevrek_model::layout::LayoutType;
use gevrek_model::settings::{BindingDevice, BindingProfile, BindingTrigger};
use std::sync::{Arc, Mutex};

const OUTPUT: MonitorHandle = MonitorHandle(1);

/// A backend of the plainest kind: the real core on a fake desktop.
struct TestHost {
    config: Config,
    core: WmCore,
    desktop: FakeDesktop,
    host: HostState,
    rules: Arc<Mutex<RuleEngine>>,
    /// What it was last given to take.
    installed: Vec<(i32, Hotkey)>,
    settled: usize,
    /// Everything the event stream was told.
    events: Arc<Mutex<Vec<RuntimeEventKind>>>,
    notices: Vec<gevrek_engine::overlay_data::Notice>,
}

impl TestHost {
    fn new(config: Config) -> Self {
        let rules = Arc::new(Mutex::new(RuleEngine::new()));
        let executor = Executor::new(
            config.node_graph.clone(),
            Arc::new(Mutex::new(Vec::new())),
            rules.clone(),
        );
        let mut outputs = Outputs::with_workspace_count(1);
        outputs.add_test_monitor(OUTPUT, "Primary");
        let core = WmCore::new(
            executor,
            outputs,
            FocusManager::new(),
            TileSwapper::new(Default::default()),
        );
        let events = Arc::new(Mutex::new(Vec::new()));
        let told = events.clone();
        let host = HostState {
            events: Some(Arc::new(move |event| {
                if let NodeExecutionEvent::Runtime(event) = event {
                    told.lock().unwrap().push(event.kind);
                }
            })),
            overlay: Some(Arc::new(Mutex::new(None))),
            ..HostState::default()
        };
        Self {
            config,
            core,
            desktop: FakeDesktop::new(OUTPUT),
            host,
            rules,
            installed: Vec::new(),
            settled: 0,
            events,
            notices: Vec::new(),
        }
    }

    fn told(&self, kind: RuntimeEventKind) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|told| **told == kind)
            .count()
    }

    fn published(&self) -> gevrek_engine::overlay_data::OverlayData {
        self.host
            .overlay
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .clone()
            .map(|data| (*data).clone())
            .expect("published")
    }
}

impl WmHost for TestHost {
    type Desktop = FakeDesktop;

    fn parts(&mut self) -> Parts<'_, FakeDesktop> {
        Parts {
            config: &mut self.config,
            core: &mut self.core,
            desktop: &mut self.desktop,
            host: &mut self.host,
        }
    }
    fn host(&self) -> &HostState {
        &self.host
    }
    fn config(&self) -> &Config {
        &self.config
    }
    fn settle(&mut self) {
        self.settled += 1;
        self.core.flush_pending_layouts(&mut self.desktop).unwrap();
    }
    fn install_bindings(&mut self, bindings: Vec<(i32, Hotkey)>) -> anyhow::Result<()> {
        self.installed = bindings;
        Ok(())
    }
    fn apply_appearance(&mut self) {
        self.core
            .apply_workspace_appearance(&self.config.desktop.appearance);
    }
    fn set_animations(&mut self, _animations: &gevrek_model::settings::AnimationProfile) {}
    fn configure_monitors(&mut self) {
        gevrek_engine::config_apply::configure_monitor_profiles(
            &mut self.core.monitor_manager,
            &self.config.desktop,
        );
    }
    fn rules(&self) -> &Arc<Mutex<RuleEngine>> {
        &self.rules
    }
    fn system_state(&self) -> SystemState {
        SystemState {
            notices: self.notices.clone(),
            ..SystemState::default()
        }
    }
}

fn binding(key: &str, submap: &str, command: DispatchCommand) -> BindingProfile {
    BindingProfile {
        key: key.to_string(),
        submap: submap.to_string(),
        enabled: true,
        command,
        ..BindingProfile::default()
    }
}

/// A configuration with a binding in the submap `resize` (and one to get
/// there), on keys the standard bindings leave alone.
fn with_submap() -> Config {
    let mut config = Config::new();
    config.desktop.bindings = vec![
        binding(
            "F13",
            "default",
            DispatchCommand::SetBindingSubmap {
                name: "resize".to_string(),
            },
        ),
        binding("F14", "resize", DispatchCommand::ResetBindingSubmap),
    ];
    config
}

fn installed_keys(host: &TestHost) -> Vec<String> {
    host.installed
        .iter()
        .map(|(_, hotkey)| hotkey.key.clone())
        .collect()
}

#[test]
fn a_submap_is_taken_with_its_keys_and_told_at_once() {
    let mut host = TestHost::new(with_submap());
    host.refresh_bindings().unwrap();
    assert!(installed_keys(&host).contains(&"F13".to_string()));
    assert!(!installed_keys(&host).contains(&"F14".to_string()));

    host.run_command(DispatchCommand::SetBindingSubmap {
        name: "Resize ".to_string(),
    })
    .unwrap();
    assert_eq!(host.host.active_submap, "resize");
    assert!(installed_keys(&host).contains(&"F14".to_string()));
    assert!(!installed_keys(&host).contains(&"F13".to_string()));
    // Published before the command is answered: the panel shows the mode.
    assert_eq!(host.published().active_binding_submap, "resize");
    assert_eq!(host.told(RuntimeEventKind::DispatchSucceeded), 1);

    host.run_command(DispatchCommand::ResetBindingSubmap)
        .unwrap();
    assert_eq!(host.host.active_submap, "default");
}

#[test]
fn a_submap_the_configuration_has_not_is_refused_and_told() {
    let mut host = TestHost::new(with_submap());
    let error = host
        .run_command(DispatchCommand::SetBindingSubmap {
            name: "nowhere".to_string(),
        })
        .unwrap_err();
    assert!(error.to_string().contains("nowhere"), "{error}");
    assert_eq!(host.host.active_submap, "default");
    assert_eq!(host.told(RuntimeEventKind::DispatchFailed), 1);
}

#[test]
fn nothing_beyond_the_last_window_is_told_apart_from_a_fault() {
    use gevrek_engine::commands::NothingThere;
    let nothing = anyhow::Error::from(NothingThere("No window exists in the requested direction"));
    assert!(nothing.is::<NothingThere>());
    // (Who asked is told the same words.)
    assert!(nothing.to_string().contains("requested direction"));
    assert!(nothing.context("the key at the edge").is::<NothingThere>());
}

#[test]
fn a_key_runs_its_binding() {
    let mut host = TestHost::new(with_submap());
    host.refresh_bindings().unwrap();
    let (id, hotkey) = host
        .installed
        .iter()
        .find(|(_, hotkey)| hotkey.key == "F13")
        .cloned()
        .unwrap();
    let index = host
        .config
        .live_bindings()
        .iter()
        .position(|binding| binding.key == "F13")
        .unwrap();
    assert_eq!(id, binding_id(index));
    host.bindings_triggered(&HotkeyEvent {
        registration_ids: vec![id],
        key: hotkey.key,
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        device: BindingDevice::Keyboard,
        trigger: BindingTrigger::Press,
        held_ms: 0,
    });
    assert_eq!(host.host.active_submap, "resize");
    assert_eq!(host.told(RuntimeEventKind::BindingTriggered), 1);
}

#[test]
fn a_submap_a_reload_takes_out_falls_back_to_default() {
    let mut host = TestHost::new(with_submap());
    host.run_command(DispatchCommand::SetBindingSubmap {
        name: "resize".to_string(),
    })
    .unwrap();
    let mut without = with_submap();
    without.desktop.bindings.pop();
    host.reload_configuration(without);
    assert_eq!(host.host.active_submap, "default");
    assert!(installed_keys(&host).contains(&"F13".to_string()));
}

#[test]
fn a_panel_is_hidden_for_now_and_published_without_its_file() {
    let mut config = Config::new();
    config.desktop.shell.panels = vec![
        gevrek_model::settings::PanelProfile {
            id: "top".to_string(),
            ..Default::default()
        },
        gevrek_model::settings::PanelProfile {
            id: "dock".to_string(),
            ..Default::default()
        },
    ];
    let mut host = TestHost::new(config);
    let (publisher, watch) = config_channel(host.config.clone());
    host.host.publish_to(publisher, &host.config);
    let panel = |id: Option<&str>, change| DispatchCommand::Panel {
        action: gevrek_model::command::PanelAction {
            panel: id.map(str::to_string),
            change,
        },
    };
    use gevrek_model::command::PanelChange;
    host.run_command(panel(Some("dock"), PanelChange::Hide))
        .unwrap();
    host.publish_config_if_changed();
    let shown: Vec<bool> = watch
        .borrow()
        .config
        .desktop
        .shell
        .panels
        .iter()
        .map(|panel| panel.enabled)
        .collect();
    assert_eq!(shown, vec![true, false]);
    // Every panel's room, then back.
    host.run_command(panel(None, PanelChange::FreeRoom))
        .unwrap();
    assert!(host
        .config
        .desktop
        .shell
        .panels
        .iter()
        .all(|panel| panel.floating));
    host.run_command(panel(None, PanelChange::ToggleRoom))
        .unwrap();
    assert!(host
        .config
        .desktop
        .shell
        .panels
        .iter()
        .all(|panel| !panel.floating));
    // One there is not: said.
    let error = host
        .run_command(panel(Some("nowhere"), PanelChange::Show))
        .unwrap_err();
    assert!(error.to_string().contains("nowhere"), "{error}");
}

#[test]
fn a_toggle_is_kept_in_the_configuration_and_published() {
    let mut host = TestHost::new(Config::new());
    let (publisher, watch) = config_channel(host.config.clone());
    host.host.publish_to(publisher, &host.config);
    let before = watch.borrow().revision;
    let transparency = host.config.desktop.appearance.transparency_enabled;

    host.run_command(DispatchCommand::ToggleTransparency)
        .unwrap();
    assert!(host.host.config_dirty);
    host.publish_config_if_changed();
    let snapshot = watch.borrow().clone();
    assert_eq!(snapshot.revision, before + 1);
    assert_eq!(
        snapshot.config.desktop.appearance.transparency_enabled,
        !transparency
    );
    // A reload of what runs (as the file watcher would) does not undo it.
    let running = host.config.clone();
    host.reload_configuration(running);
    assert_eq!(
        host.config.desktop.appearance.transparency_enabled,
        !transparency
    );
}

#[test]
fn an_apply_based_on_a_revision_that_no_longer_runs_is_refused() {
    let mut host = TestHost::new(Config::new());
    let (sender, receiver) = std::sync::mpsc::channel();
    host.host.config_receiver = Some(receiver);
    let (publisher, watch) = config_channel(host.config.clone());
    host.host.publish_to(publisher, &host.config);
    let published = watch.borrow().revision;
    assert!(published >= FIRST_REVISION);

    // A key toggles the stackbar: changed here, not yet published.
    let stackbar = !host.config.desktop.appearance.stackbar.enabled;
    host.config.desktop.appearance.stackbar.enabled = stackbar;
    host.host.config_dirty = true;

    // The editor's configuration was made from `published`.
    let mut edited = Config::new();
    edited.desktop.focus.history_size += 5;
    let wanted = edited.desktop.focus.history_size;
    sender
        .send(ConfigRequest::ReplaceFrom {
            config: Box::new(edited.clone()),
            base_revision: published,
        })
        .unwrap();
    host.apply_configuration_changes();
    let snapshot = watch.borrow().clone();
    assert_eq!(
        snapshot.revision,
        published + 1,
        "the toggle got its revision"
    );
    assert_eq!(
        (snapshot.requests_applied, snapshot.last_request_revision),
        (1, REFUSED)
    );
    assert_eq!(host.config.desktop.appearance.stackbar.enabled, stackbar);
    assert_ne!(host.config.desktop.focus.history_size, wanted);

    // What is only tried runs, and nothing is said of the file.
    let running = host.config.clone();
    let mut tried = running.clone();
    tried.desktop.focus.history_size += 9;
    let now = watch.borrow().revision;
    for (config, base_revision) in [(&tried, now), (&running, now + 1)] {
        let request = ConfigRequest::Try {
            config: Box::new(config.clone()),
            base_revision,
        };
        assert!(!request.is_saved());
        sender.send(request).unwrap();
        host.apply_configuration_changes();
        assert_eq!(
            host.config.desktop.focus.history_size,
            config.desktop.focus.history_size
        );
    }
    let published = published + 2;

    // Made again from the revision that runs now, it is applied.
    edited.desktop.appearance.stackbar.enabled = stackbar;
    sender
        .send(ConfigRequest::ReplaceFrom {
            config: Box::new(edited),
            base_revision: published + 1,
        })
        .unwrap();
    host.apply_configuration_changes();
    let snapshot = watch.borrow().clone();
    assert_eq!(
        (snapshot.requests_applied, snapshot.last_request_revision),
        (4, published + 2)
    );
    assert_eq!(host.config.desktop.focus.history_size, wanted);
    assert_eq!(host.told(RuntimeEventKind::ConfigurationReloaded), 3);
}

#[test]
fn what_the_tutorial_has_is_neither_told_of_nor_written_down() {
    use gevrek_model::lent;
    let mut host = TestHost::new(with_submap());
    let (publisher, watch) = config_channel(host.config.clone());
    host.host.publish_to(publisher, &host.config);
    let path = std::env::temp_dir().join(format!("gevrek-lent-{}.json", std::process::id()));
    host.config.save(&path).unwrap();
    host.host.watch_configuration_file(path.clone(), true);
    let before = watch.borrow().revision;
    let bound = host.installed.len();

    host.run_command(DispatchCommand::TutorialLend { on: true })
        .unwrap();
    assert!(lent::take_off(&mut host.config.clone()));
    // Its keys are live, and nobody is told of another configuration.
    assert!(host.installed.len() >= bound + 2, "{:?}", host.installed);
    host.publish_config_if_changed();
    assert_eq!(watch.borrow().revision, before);
    // A change made meanwhile is told and written, without any of it.
    host.run_command(DispatchCommand::ToggleTransparency)
        .unwrap();
    host.publish_config_if_changed();
    host.save_running_configuration();
    assert_eq!(watch.borrow().revision, before + 1);
    assert!(!lent::take_off(&mut (*watch.borrow().config).clone()));
    assert!(!lent::take_off(&mut Config::load(&path).unwrap()));
    // It comes off, and the change stays.
    let transparency = host.config.desktop.appearance.transparency_enabled;
    host.run_command(DispatchCommand::TutorialLend { on: false })
        .unwrap();
    assert!(!lent::take_off(&mut host.config));
    assert_eq!(
        host.config.desktop.appearance.transparency_enabled,
        transparency
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_file_that_cannot_be_read_is_told_until_it_can() {
    let mut host = TestHost::new(with_submap());
    let path = std::env::temp_dir().join(format!("gevrek-fault-{}.json", std::process::id()));
    std::fs::write(&path, "{ \"desktop\": ").unwrap();
    host.host.watch_configuration_file(path.clone(), true);
    let notice = host.host.config_notice().expect("a notice");
    assert_eq!(notice.id, "configuration-fault");
    assert!(notice.text.contains(&path.display().to_string()));
    // Put right by hand: read, and the notice is gone.
    host.config.save(&path).unwrap();
    let begun = std::time::Instant::now();
    while host.host.config_fault.is_some() {
        host.apply_configuration_changes();
        assert!(begun.elapsed().as_secs() < 20, "it is told for ever");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(host.host.config_notice().is_none());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reloading_the_running_configuration_changes_nothing_and_says_so() {
    let mut host = TestHost::new(with_submap());
    let running = host.config.clone();
    host.reload_configuration(running);
    assert_eq!(host.told(RuntimeEventKind::ConfigurationReloaded), 1);
    // Nothing was applied, nor laid out.
    assert_eq!(host.settled, 0);
    assert!(host.installed.is_empty());
}

#[test]
fn quit_stops_the_loop_through_the_server() {
    let mut host = TestHost::new(Config::new());
    let stop = crate::stopping::Stop::new();
    host.host.stop_flag = Some(stop.clone());
    host.run_command(DispatchCommand::Quit).unwrap();
    assert!(stop.is_asked());
    assert!(host.host.stop_requested());
}

#[test]
fn what_a_system_cannot_do_it_says() {
    let mut host = TestHost::new(Config::new());
    for command in [
        DispatchCommand::PickWindow,
        DispatchCommand::WorkspaceOverview,
        DispatchCommand::ShortcutsInhibit,
        DispatchCommand::NightLightPreview {
            temperature: 3000,
            seconds: 4,
        },
    ] {
        let error = host.run_command(command.clone()).unwrap_err();
        assert!(
            error.to_string().contains("not possible on this system"),
            "{command:?}: {error}"
        );
    }
    assert!(host
        .run_command(DispatchCommand::OutputTrial {
            answer: gevrek_model::command::TrialAnswer::Keep,
        })
        .is_err());
}

#[test]
fn the_night_light_key_switches_it_and_says_what_that_does() {
    let mut host = TestHost::new(Config::new());
    let on = host.config.desktop.night_light.enabled;
    host.run_command(DispatchCommand::Shell {
        action: ShellAction::NightLight,
    })
    .unwrap();
    assert_eq!(host.config.desktop.night_light.enabled, !on);
    assert!(host.host.config_dirty);
    // Told to the shell twice: the action, and what to show on the screen.
    assert_eq!(host.told(RuntimeEventKind::ShellCommand), 2);
}

#[test]
fn other_notices_are_told_once_as_they_are_published() {
    let mut host = TestHost::new(Config::new());
    host.publish_state(None);
    assert_eq!(host.told(RuntimeEventKind::NoticesChanged), 0);
    host.notices = vec![gevrek_engine::overlay_data::Notice {
        id: "display".to_string(),
        title: "A display".to_string(),
        text: "is not as asked".to_string(),
    }];
    host.publish_state(None);
    host.publish_state(None);
    assert_eq!(host.told(RuntimeEventKind::NoticesChanged), 1);
    assert_eq!(host.published().notices.len(), 1);
    assert!(!host.host.state_stale.get());
}

#[test]
fn every_command_settles_the_desktop() {
    let mut host = TestHost::new(Config::new());
    let before = host.settled;
    host.run_command(DispatchCommand::ToggleStackbar).unwrap();
    let _ = host.run_command(DispatchCommand::PickWindow);
    assert_eq!(host.settled, before + 2);
}

#[test]
fn a_program_that_waits_has_its_window_ask_for_attention() {
    let mut host = TestHost::new(Config::new());
    host.core
        .monitor_manager
        .create_workspace(OUTPUT, "1".to_string(), LayoutType::BSP)
        .unwrap();
    host.core.monitor_manager.focus_workspace_at(OUTPUT, 0);
    let mut open = |title: &str| {
        let id = host.desktop.open(title, "terminal.exe");
        host.core
            .handle_window_event(
                &mut host.desktop,
                gevrek_engine::events::WindowEvent::Created(id),
            )
            .unwrap();
        host.core.flush_pending_layouts(&mut host.desktop).unwrap();
        id
    };
    let (build, notes) = (open("build"), open("notes"));
    // (The fake desktop's windows are of the process of their own number.)
    let say = |state: &str| -> DispatchCommand {
        serde_json::from_value(serde_json::json!({
            "command": "program_status", "state": state, "text": "Deploy?",
            "processes": [999_999, build.0],
        }))
        .unwrap()
    };
    let urgent = |host: &mut TestHost| -> Vec<_> {
        host.publish_state(None);
        let data = host.published();
        let windows = &data.monitors[0].workspace.detailed_windows;
        let urgent = windows.iter().filter(|window| window.is_urgent);
        urgent.map(|window| window.handle).collect()
    };
    host.run_command(say("working")).unwrap();
    assert!(urgent(&mut host).is_empty());
    host.run_command(say("waiting")).unwrap();
    host.run_command(say("waiting")).unwrap();
    assert_eq!(host.told(RuntimeEventKind::StatusChanged), 2);
    assert_eq!(urgent(&mut host), [build]);
    let statuses = host.published().statuses;
    assert_eq!((statuses.len(), statuses[0].window), (1, Some(build)));
    assert_ne!(build, notes);

    host.run_command(say("clear")).unwrap();
    assert!(urgent(&mut host).is_empty());
    assert!(host.published().statuses.is_empty());
    assert_eq!(host.told(RuntimeEventKind::StatusChanged), 3);
}

#[test]
fn a_status_of_a_workspace_out_of_sight_is_seen_once_it_is_come_back_to() {
    let mut host = TestHost::new(Config::new());
    let mut windows = Vec::new();
    for (index, name) in ["1", "2"].into_iter().enumerate() {
        let monitors = &mut host.core.monitor_manager;
        monitors
            .create_workspace(OUTPUT, name.to_string(), LayoutType::BSP)
            .unwrap();
        monitors.focus_workspace_at(OUTPUT, index);
        let id = host.desktop.open(name, "terminal.exe");
        let created = gevrek_engine::events::WindowEvent::Created(id);
        host.core
            .handle_window_event(&mut host.desktop, created)
            .unwrap();
        host.core.flush_pending_layouts(&mut host.desktop).unwrap();
        windows.push(id);
    }
    host.desktop.focused = Some(windows[1]);
    let say = |host: &mut TestHost, state: &str| {
        let command = serde_json::json!({
            "command": "program_status", "state": state, "processes": [windows[0].0],
        });
        host.run_command(serde_json::from_value(command).unwrap())
            .unwrap();
        host.publish_state(None);
    };
    let urgent = |host: &TestHost| -> Vec<_> {
        let data = host.published();
        let all = data.monitors[0].workspaces.iter();
        all.flat_map(|workspace| workspace.detailed_windows.clone())
            .filter(|window| window.is_urgent)
            .map(|window| window.handle)
            .collect()
    };
    // (It is the window its workspace remembers.)
    say(&mut host, "waiting");
    assert_eq!(urgent(&host), [windows[0]]);
    say(&mut host, "done");
    assert!(urgent(&host).is_empty());
    assert_eq!(host.published().statuses.len(), 1);
    host.desktop.focused = Some(windows[0]);
    host.publish_state(None);
    assert!(host.published().statuses.is_empty(), "it was seen");
}

#[test]
fn a_notice_whose_text_changes_is_told_again() {
    let mut host = TestHost::new(Config::new());
    let notice = |text: &str| gevrek_engine::overlay_data::Notice {
        id: "display".to_string(),
        title: "A display".to_string(),
        text: text.to_string(),
    };
    host.notices = vec![notice("is not as asked")];
    host.publish_state(None);
    host.notices = vec![notice("was refused: its mode is not there")];
    host.publish_state(None);
    assert_eq!(host.told(RuntimeEventKind::NoticesChanged), 2);
}

#[test]
fn a_batch_of_commands_settles_once_after_the_last() {
    let mut host = TestHost::new(Config::new());
    let (sender, receiver) = std::sync::mpsc::channel();
    host.host.command_receiver = Some(receiver);
    let (response, answer) = tokio::sync::oneshot::channel();
    sender
        .send(crate::command::ManualCommand {
            command: crate::command::RuntimeCommand::DispatchBatch {
                commands: vec![
                    DispatchCommand::ToggleStackbar,
                    DispatchCommand::ToggleStackbar,
                ],
                stop_on_error: false,
            },
            response,
        })
        .unwrap();
    let before = host.settled;
    assert!(host.run_queued_commands());
    assert_eq!(host.settled, before + 1);
    assert_eq!(host.told(RuntimeEventKind::DispatchSucceeded), 2);
    drop(answer);
}
