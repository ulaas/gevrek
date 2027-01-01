//! A space that stays far away (`SpaceDefaults::stays_far`): it is seen as
//! in the overview (`far_view`) until a window of it is used, and again once
//! it is left.
//!
//! Which of the two it is, the workspace keeps (`Workspace::near`). What is
//! seen is made to match once in a pass, before the windows are laid out
//! (`settle_far_space`), whatever it was that changed it: another workspace,
//! a window that came or went, a window that was given the keyboard by a key,
//! a press in the panel or its own program.

use super::*;
use crate::far_view::Leaves;
use crate::outputs::MonitorHandle;

/// For so long after a space was asked to be seen from far away, a window of
/// it that has the keyboard was not gone to: it had it before, or was given
/// it as the workspace came.
const GOES_FAR: Duration = Duration::from_millis(500);

/// The space that is seen from far away, as the desktop was last told.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FarShown {
    monitor: MonitorHandle,
    workspace: usize,
    area: crate::container::Rect,
    windows: Vec<WindowHandle>,
}

impl Executor {
    /// Whether the space of this display is seen from far away, and stays
    /// so.
    pub(super) fn rests_far(&self, monitor: MonitorHandle) -> bool {
        self.far_shown
            .as_ref()
            .is_some_and(|shown| shown.monitor == monitor)
    }

    fn stays_far(&self, desktop: &dyn Desktop, workspace: &crate::workspace::Workspace) -> bool {
        self.layout_defaults.space.stays_far
            && Self::is_a_space(workspace)
            && desktop.spaces_can_stay_far()
    }

    /// What was asked for is long ago (tests).
    #[cfg(test)]
    pub(crate) fn a_moment_passes(&mut self) {
        self.going_far = None;
    }

    fn goes_far(&self, monitor: MonitorHandle) -> bool {
        self.going_far
            .is_some_and(|(going, since)| going == monitor && since.elapsed() < GOES_FAR)
    }

    /// The display's workspace gives way to another.
    pub(super) fn far_gives_way(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor: MonitorHandle,
    ) {
        if self.rests_far(monitor) {
            self.far_shown = None;
            window_manager.leave_space_far(Leaves::Away);
        }
        self.going_far = Some((monitor, Instant::now()));
    }

    /// A window of the display's workspace is to have the keyboard: where
    /// that is a space that stays far away, it is gone near to.
    pub(super) fn go_near(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        monitor: MonitorHandle,
        window: WindowHandle,
    ) {
        let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor) else {
            return;
        };
        if !self.stays_far(window_manager, workspace) {
            return;
        }
        workspace.near = true;
        self.going_far = None;
        if self.rests_far(monitor) {
            self.far_shown = None;
            window_manager.leave_space_far(Leaves::For(window));
            self.mark_layout_dirty(monitor);
        }
    }

    /// The overview's key on a space that stays far away: near to it, or
    /// far from it again. Returns whether it is one.
    pub(super) fn turn_far(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        monitor: MonitorHandle,
    ) -> bool {
        let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor) else {
            return false;
        };
        if !self.stays_far(window_manager, workspace) {
            return false;
        }
        workspace.near = !workspace.near;
        if workspace.near {
            self.going_far = None;
            if self.rests_far(monitor) {
                self.far_shown = None;
                window_manager.leave_space_far(Leaves::ForThePointed);
                self.mark_layout_dirty(monitor);
            }
        } else {
            self.going_far = Some((monitor, Instant::now()));
        }
        true
    }

    /// The person pressed the desktop itself, on this display: the ground
    /// of a space that stays far away, which is left by that.
    pub fn desktop_was_pressed(
        &mut self,
        window_manager: &dyn Desktop,
        monitor_manager: &mut MonitorManager,
        monitor: MonitorHandle,
    ) {
        let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor) else {
            return;
        };
        if workspace.near && self.stays_far(window_manager, workspace) {
            workspace.near = false;
            self.going_far = Some((monitor, Instant::now()));
        }
    }

    /// The display whose space is to be seen from far away. One at a time:
    /// the one with the keyboard, else the one that is seen so already.
    fn far_wanted(
        &self,
        window_manager: &dyn Desktop,
        monitor_manager: &MonitorManager,
    ) -> Option<MonitorHandle> {
        if self.desktop_shown() {
            return None;
        }
        let wanted = |monitor: &MonitorHandle| {
            monitor_manager
                .get_focused_workspace(*monitor)
                .is_some_and(|workspace| {
                    !workspace.near
                        && self.stays_far(window_manager, workspace)
                        && !workspace.all_windows().is_empty()
                })
        };
        self.focused_monitor
            .filter(wanted)
            .or_else(|| {
                let shown = self.far_shown.as_ref().map(|shown| shown.monitor);
                shown.filter(wanted)
            })
            .or_else(|| {
                let all = monitor_manager.get_monitors_with_handles();
                all.into_iter().map(|(monitor, _)| monitor).find(wanted)
            })
    }

    /// What is seen of the spaces that stay far away is as it is to be.
    pub(super) fn settle_far_space(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
    ) {
        if self.far_shown.is_none() && !self.layout_defaults.space.stays_far {
            return;
        }
        // (The desktop put it away itself: its windows were laid out.)
        if !window_manager.space_rests_far() {
            self.far_shown = None;
        }
        let wanted = self.far_wanted(window_manager, monitor_manager);
        if let Some(shown) = self
            .far_shown
            .take_if(|shown| Some(shown.monitor) != wanted)
        {
            window_manager.leave_space_far(Leaves::Away);
            self.mark_layout_dirty(shown.monitor);
        }
        let Some(monitor) = wanted else {
            return;
        };
        // A window of it has the keyboard, and not since before: it is the
        // one that is used now.
        let active = queries(window_manager).active_window();
        let used = active.filter(|window| {
            !self.goes_far(monitor)
                && monitor_manager
                    .get_focused_workspace(monitor)
                    .is_some_and(|workspace| workspace.all_windows().contains(window))
        });
        if let Some(window) = used {
            self.go_near(window_manager, monitor_manager, monitor, window);
            return;
        }
        let Some(area) = monitor_manager.get_adjusted_work_area(monitor, window_manager) else {
            return;
        };
        let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor) else {
            return;
        };
        // (Only counted: its windows are not moved by this.)
        if workspace.has_unplaced() {
            workspace.apply_layout(area);
            self.pending_layout_monitors.insert(monitor);
        }
        let far = Self::far_view(workspace, window_manager, area);
        let mut windows: Vec<WindowHandle> = far
            .iter()
            .flat_map(|far| far.windows().iter().map(|one| one.window))
            .collect();
        windows.sort_unstable();
        let shown = FarShown {
            monitor,
            workspace: workspace.id,
            area,
            windows,
        };
        if self.far_shown.as_ref() == Some(&shown) {
            return;
        }
        let keyboard = self.goes_far(monitor) || active.is_none();
        if far.is_some_and(|far| window_manager.rest_space_far(far, keyboard)) {
            log::debug!("The space of {monitor:?} is seen from far away");
            self.far_shown = Some(shown);
        } else if self.far_shown.take().is_some() {
            window_manager.leave_space_far(Leaves::Away);
            self.mark_layout_dirty(monitor);
        }
    }
}
