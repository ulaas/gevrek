//! The state the clients read: the outputs and their workspaces, the
//! windows, the live submap, the rules, the startup programs, what there is
//! to tell the person at the machine.
//!
//! It is published into the slot the server hands out (`GetOverlayData`,
//! `QueryState`) whenever something was told or done
//! (`HostState::state_stale`), and where what no event tells of is other
//! than it was ([`Published::publish_when_due`]). Subscribers hear what changed of the outputs
//! (`overlay_data::changes`) and of the notices as it is published.

use super::WmHost;
use gevrek_engine::contract::WindowQueries;
use gevrek_engine::executor::RuntimeEventKind;
use gevrek_engine::overlay_data::{
    DisplayFrames, GestureProgressData, KeyboardLayoutNow, Notice, OverlayData, RuleStateData,
    StartupStateData,
};
use std::time::{Duration, Instant};

/// The state is published at least this often, whatever happened: for what
/// changes without anything saying so.
const AT_THE_LATEST: Duration = Duration::from_secs(10);

/// How often what no event tells of is looked at (a notice, a started
/// program that ended, the touchpad): it costs next to nothing.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How often the state is published at most for what goes on many times a
/// second (`HostState::state_soon`).
pub const SOON: Duration = Duration::from_millis(250);

/// What only the system knows of the published state.
#[derive(Debug, Clone, Default)]
pub struct SystemState {
    /// Passes of the loop a second.
    pub event_loop_fps: f64,
    pub active_animations: usize,
    /// The touchpad: whether swipes are delivered, by what, from how many
    /// devices, and the swipe going on.
    pub gestures_available: bool,
    pub gesture_backend: String,
    pub gesture_devices: u32,
    pub gesture: Option<GestureProgressData>,
    pub gesture_error: Option<String>,
    /// What there is to tell the person at the machine.
    pub notices: Vec<Notice>,
    pub keyboard_layout: Option<KeyboardLayoutNow>,
    /// The frames each display showed (where gevrek draws them).
    pub frames: Vec<DisplayFrames>,
}

/// The windows of these displays, as a program's status is concerned with
/// them.
pub(super) fn windows_seen(
    desktop: &impl gevrek_engine::Desktop,
    monitors: &[gevrek_engine::overlay_data::MonitorData],
) -> Vec<super::statuses::Seen> {
    // (The one with the keyboard; `is_focused` is the one each workspace
    // remembers.)
    let active = desktop.active_window();
    monitors
        .iter()
        .flat_map(|monitor| &monitor.workspaces)
        .flat_map(|workspace| &workspace.detailed_windows)
        .map(|window| super::statuses::Seen {
            id: window.handle,
            pid: desktop.pid(window.handle),
            focused: active == Some(window.handle),
        })
        .collect()
}

/// The host's publishing, for every backend.
pub trait Published: WmHost {
    /// At the end of a pass: publish the state where there is a reason to
    /// (`told`: the pass has one). Returns whether it was.
    ///
    /// (It used to be put together every second, on Linux four times a
    /// second, with every window asked about anew, on a desktop where
    /// nothing moved.)
    fn publish_when_due(&mut self, told: bool, why: Option<String>) -> bool {
        let host = self.host();
        let since = host.last_published.elapsed();
        let mut due = told || host.state_stale.get() || host.state_soon.get() && since >= SOON;
        if host.looked.elapsed() >= LOOK_EVERY {
            let looked = Some(self.looked_at());
            let host = self.parts().host;
            host.looked = Instant::now();
            due |= host.looked_before != looked || since >= AT_THE_LATEST;
            host.looked_before = looked;
        }
        if due {
            self.publish_state(why);
        }
        due
    }

    /// What the published state has that no event tells of, as one number:
    /// another number, another state. (Not the passes a second, nor the
    /// frames a display was given: they are never the same twice, and no
    /// reason to tell anybody.)
    fn looked_at(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut system = self.system_state();
        system.event_loop_fps = 0.0;
        for display in &mut system.frames {
            display.direct = 0;
            display.composed = 0;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{system:?}{:?}", self.host().startup.states()).hash(&mut hasher);
        hasher.finish()
    }

    /// Publish the state the clients read, now; `last_event` says why.
    fn publish_state(&mut self, last_event: Option<String>) {
        self.host().state_stale.set(false);
        self.host().state_soon.set(false);
        if self.host().overlay.is_none() {
            return;
        }
        gevrek_engine::counts::count(gevrek_engine::counts::Counted::StatePublished);
        let (mut monitors, total_windows) = {
            let parts = self.parts();
            parts
                .core
                .monitor_data(parts.desktop, &parts.config.desktop)
        };
        self.adjust_published_monitors(&mut monitors);
        if !self.host().statuses.is_empty() {
            let parts = self.parts();
            let windows = windows_seen(parts.desktop, &monitors);
            let desktop = &*parts.desktop;
            let gone = parts.host.statuses.tidy(
                &windows,
                |id| desktop.is_tracked(id),
                std::time::SystemTime::now(),
            );
            parts
                .host
                .statuses
                .mark(&mut monitors, desktop.active_window());
            for status in gone {
                parts.host.emit(
                    RuntimeEventKind::StatusChanged,
                    status.window,
                    super::statuses::fields(&status),
                );
            }
        }
        // (Against what was published last: it is in the slot.)
        let before = self.host().overlay.as_ref().and_then(|slot| {
            slot.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        });
        let changes = gevrek_engine::overlay_data::changes(
            before.as_ref().map_or(&[][..], |data| &data.monitors),
            &monitors,
        );
        drop(before);
        for (kind, fields) in changes {
            self.host().emit(kind, None, fields);
        }
        // (What was just told is in what is published now: not a reason to
        // publish again.)
        self.host().state_stale.set(false);
        let system = self.system_state();
        let rule_states = self
            .rules()
            .lock()
            .map(|engine| {
                engine
                    .rule_states()
                    .into_iter()
                    .map(|(name, enabled, dynamic)| RuleStateData {
                        name,
                        enabled,
                        dynamic,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let parts = self.parts();
        parts.host.last_published = Instant::now();
        let gestures = &parts.config.desktop.gestures;
        let mut data = OverlayData {
            timestamp: std::time::SystemTime::now(),
            monitors,
            graph_node_count: parts.config.node_graph.nodes.len(),
            total_windows,
            event_loop_fps: system.event_loop_fps,
            last_event,
            active_animations: system.active_animations,
            active_binding_submap: parts.host.active_submap.clone(),
            tiling_suspended: parts.core.executor.tiling_suspended(),
            desktop_shown: parts.core.executor.desktop_shown(),
            gesture: gevrek_engine::overlay_data::GestureStateData {
                available: system.gestures_available,
                backend: system.gesture_backend,
                device_count: system.gesture_devices,
                configured_count: gestures
                    .profiles
                    .iter()
                    .filter(|profile| gestures.enabled && profile.enabled)
                    .count() as u32,
                active: system.gesture,
                last_error: system.gesture_error,
            },
            rule_states,
            scratchpad_states: parts.core.scratchpad_data(),
            startup_states: parts
                .host
                .startup
                .states()
                .into_iter()
                .map(|state| StartupStateData {
                    id: state.id,
                    name: state.name,
                    enabled: state.enabled,
                    status: state.status,
                    pid: state.pid,
                    restart_count: state.restart_count,
                    last_exit_code: state.last_exit_code,
                    last_error: state.last_error,
                })
                .collect(),
            metrics: None,
            notices: system.notices,
            accent: parts.core.wallpaper_accent,
            keyboard_layout: system.keyboard_layout,
            frames: system.frames,
            remote: parts.host.remote.status().clone(),
            statuses: parts.host.statuses.list(),
        };
        data.notices.extend(parts.host.remote.notice());
        data.notices.extend(parts.host.config_notice());
        // (The whole of each: a notice whose text changes is news too.)
        let notices = data.notices.clone();
        if let Some(overlay) = &parts.host.overlay {
            *overlay
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(std::sync::Arc::new(data));
        }
        // Whoever shows the notices (the panel) hears that they are others
        // now and asks for the state, instead of at its next question.
        if notices != parts.host.notices_told {
            let count = notices.len();
            parts.host.notices_told = notices;
            parts.host.emit(
                RuntimeEventKind::NoticesChanged,
                None,
                [("count".to_string(), count.to_string())],
            );
        }
    }
}

impl<T: WmHost + ?Sized> Published for T {}
