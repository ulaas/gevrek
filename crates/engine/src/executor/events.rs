//! Reacting to window events from the backend: created, destroyed, focused, moved,
//! minimized, drags, and changes of the monitor set.

use super::*;

/// How long after a window was taken into a workspace a maximizing by the
/// system is its program's (it opens its window so), not the person's.
const OPENS_MAXIMIZED_WITHIN: Duration = Duration::from_secs(2);

impl Executor {
    /// Window-state guards shared by the `Moved` and `Resized` handlers
    /// (a maximize or restore can surface as either event). Takes a window
    /// the system maximized its own way into gevrek's maximizing, and
    /// retiles when a minimized window has
    /// come back without a MINIMIZEEND event. Returns true when the event was
    /// fully handled. Callers skip it while the workspace is in expose mode.
    pub(super) fn handle_window_state_change(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<bool> {
        // A window of a workspace that the system maximized its own way
        // (a double press on its title bar, the box in it) is taken back
        // out of that and maximized as gevrek maximizes, tiled or
        // floating; or, where it was maximized so already, is so no
        // longer: the press that maximizes is the press that undoes it.
        // (The system's way puts it under the panel, whose room the
        // system knows nothing of, and leaves a window that is not to be
        // moved. One in no workspace at all, a scratchpad or one gevrek
        // leaves alone, is the system's to maximize.)
        if let Some((monitor, _)) = monitor_manager.find_window(handle) {
            // (Just taken in: its program opened it so. It is a window
            // like any other, in its tile or where it floats.)
            let opens_so = self
                .window_state
                .get(handle)
                .taken_at
                .is_some_and(|at| at.elapsed() < OPENS_MAXIMIZED_WITHIN);
            if let Some(wanted) = window_manager.own_maximize_taken_back(handle, !opens_so) {
                if wanted && opens_so {
                    log::debug!("{handle:?} opened maximized: it is taken as any other window");
                    self.mark_layout_dirty(monitor);
                } else {
                    log::debug!(
                        "{handle:?} was maximized the system's way: it is {} as gevrek does it",
                        if wanted {
                            "maximized"
                        } else {
                            "no longer maximized"
                        }
                    );
                    self.set_maximized(window_manager, monitor_manager, handle, wanted)?;
                }
                return Ok(true);
            }
        }

        // A restore whose EVENT_SYSTEM_MINIMIZEEND never arrived.
        if self.window_state.get(handle).minimized && !queries(window_manager).is_minimized(handle)
        {
            log::debug!("🔼 Window restored (detected via LOCATIONCHANGE)");
            self.on_window_restored(window_manager, monitor_manager, handle)?;
            // Don't process the normal move event for a restored window
            return Ok(true);
        }

        Ok(false)
    }

    /// A window came back from minimized. A tiled window that left the layout
    /// returns to its workspace if that one is visible, otherwise it joins
    /// the visible workspace of the monitor it reappears on (never a hidden
    /// workspace, which would hide it again). A window that was never managed
    /// (minimized when the WM started) is adopted now.
    pub(super) fn on_window_restored(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        // A scratchpad's window is on no workspace and stays on none.
        // (One that was minimized when the scratchpad took it was put
        // back on the workspace it had left, and was the scratchpad's
        // still.)
        if self.scratchpads.is_scratchpad_window(handle) {
            return Ok(());
        }
        let fallback = monitor_of(window_manager, monitor_manager, handle)
            .map(|monitor| monitor.handle)
            .or_else(|| self.active_monitor(window_manager, monitor_manager));
        let restore = lifecycle::restored(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            handle,
            fallback,
        );
        if restore == Restore::NeedsAdoption {
            self.adopt_window_by_default(window_manager, monitor_manager, handle)?;
        }

        let mut changes = Changes::default();
        let settled = lifecycle::restored_settle(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            handle,
            &mut changes,
        );
        if settled.is_some() {
            // (One that comes back maximized the system's way is taken
            // out of that; one gevrek maximized comes back as it was.)
            let _ = window_manager.own_maximize_taken_back(handle, false);
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Visible(true),
                },
            );
        }
        self.apply_changes(window_manager, changes);
        self.reevaluate_dynamic_rules(window_manager, monitor_manager, handle)
    }

    /// Periodic cleanup of stale tracking data
    /// Call this every few seconds to prevent memory leaks from windows that were
    /// destroyed without us receiving the Destroyed event
    ///
    /// Liveness is `IsWindow`, never the visible-only window snapshot: windows
    /// on hidden workspaces, hidden group tabs, and hidden scratchpads are
    /// alive and must keep their tracking state.
    pub fn cleanup_stale_tracking(&mut self, window_manager: &dyn Desktop) {
        self.cleanup_stale_tracking_in(window_manager);
    }

    /// As `cleanup_stale_tracking`, and a window that is gone also leaves
    /// its workspace (its end was never told: without this its tile stays
    /// empty until the configuration is next read), which is laid out
    /// again.
    pub fn cleanup_stale_members(
        &mut self,
        window_manager: &dyn Desktop,
        monitor_manager: &mut MonitorManager,
    ) {
        let gone: Vec<WindowHandle> = crate::reload::managed_windows(monitor_manager)
            .into_iter()
            .filter(|window| !queries(window_manager).exists(*window))
            .collect();
        for window in gone {
            if let Some((output, _)) = monitor_manager.find_and_remove_window(window) {
                log::info!(
                    "{window:?} is gone without its end being told: it leaves its workspace"
                );
                self.mark_layout_dirty(output);
            }
            self.rule_metadata.forget(window);
            monitor_manager.forget_canvas_place(window);
        }
        self.cleanup_stale_tracking_in(window_manager);
    }

    fn cleanup_stale_tracking_in(&mut self, window_manager: &dyn Desktop) {
        // Liveness of every tracked window, not only adopted ones: a dead
        // handle's state must not carry over to a new window that reuses it.
        let stale_known: Vec<WindowHandle> = self
            .window_state
            .ids_where(|_| true)
            .into_iter()
            .filter(|h| !queries(window_manager).exists(*h))
            .collect();
        for handle in &stale_known {
            self.suppressed_windows.remove(handle);
            self.window_state.forget(*handle);
        }
        self.scratchpads
            .retain_existing(|handle| queries(window_manager).exists(handle));

        if !stale_known.is_empty() {
            log::debug!(
                "Cleaned up tracking data for {} stale windows",
                stale_known.len()
            );
        }
    }

    /// Apply a display reconciliation: carry monitor-keyed state over to new
    /// handles, show/hide windows that moved between visible and hidden
    /// workspaces, and lay every monitor out again.
    pub fn apply_monitor_changes(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &MonitorManager,
        changes: &crate::outputs::MonitorChanges,
    ) {
        let live = |monitor: MonitorHandle| monitor_manager.get_monitor(monitor).is_some();
        if let Some(focused) = self.focused_monitor {
            self.focused_monitor = changes
                .remap(focused)
                .or(Some(focused))
                .filter(|m| live(*m));
        }
        // A display came or went (or windows were carried onto a workspace
        // that is shown): what the desktop put away is on other workspaces
        // and displays than it was, and it is not shown any more. (A
        // display that only changed its size or its room leaves it shown.)
        if self.desktop_shown()
            && (changes.topology_changed() || !changes.windows_to_show.is_empty())
        {
            self.end_show_desktop(
                window_manager,
                monitor_manager,
                None,
                true,
                desktop::DesktopEnds::Displays,
            );
        }
        self.pending_layout_monitors = self
            .pending_layout_monitors
            .iter()
            .map(|monitor| changes.remap(*monitor).unwrap_or(*monitor))
            .filter(|monitor| live(*monitor))
            .collect();
        self.locked_groups = self
            .locked_groups
            .iter()
            .map(|(monitor, workspace, container)| {
                (
                    changes.remap(*monitor).unwrap_or(*monitor),
                    *workspace,
                    *container,
                )
            })
            .filter(|(monitor, _, _)| live(*monitor))
            .collect();
        for drag in self
            .window_state
            .iter_mut()
            .filter_map(|(_, state)| state.drag.as_mut())
        {
            if let Some(original) = drag.original_monitor {
                drag.original_monitor = changes
                    .remap(original)
                    .or(Some(original))
                    .filter(|m| live(*m));
            }
        }

        // The displays are other than they were: a window that was seen
        // on another display than its workspace's is not taken there for
        // what was true before.
        for (_, state) in self.window_state.iter_mut() {
            state.moved_across = None;
        }

        for handle in &changes.windows_to_show {
            if queries(window_manager).exists(*handle) {
                try_effect(
                    window_manager,
                    Effect::SetVisible {
                        id: *handle,
                        visible: true,
                    },
                );
            }
            self.window_state.get_mut(*handle).hidden_by_wm = false;
        }
        for handle in &changes.windows_to_hide {
            if queries(window_manager).exists(*handle) {
                let _ = self.hide_workspace_window(window_manager, *handle);
            }
        }
        for monitor in monitor_manager.get_all_monitors() {
            self.mark_layout_dirty(monitor.handle);
        }
    }

    /// Process pending drags - detects when windows stop moving and re-tiles them
    /// Call this periodically from the runtime event loop (fallback for missed DragEnded events)
    pub fn process_pending_drags(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        tile_swapper: &mut TileSwapper,
    ) -> Result<()> {
        const DRAG_END_TIMEOUT: Duration = Duration::from_millis(500);
        let now = Instant::now();
        let mut completed_drags = Vec::new();

        // A drag with no recent movement is only "completed" once the mouse
        // button has been released. While the button is still held, a
        // stationary window is a PAUSED drag and the real DragEnded event is
        // still coming; finalizing now would drop the drag state (making that
        // DragEnded a no-op) and could zone-snap a window the user is still
        // holding.
        let primary_button_down = window_manager.primary_button_down();

        // Find drags that have timed out (window stopped moving)
        for (handle, drag_state) in self
            .window_state
            .iter()
            .filter_map(|(handle, state)| state.drag.as_ref().map(|drag| (handle, drag)))
        {
            if now.duration_since(drag_state.last_move_time) > DRAG_END_TIMEOUT
                && !primary_button_down
            {
                completed_drags.push(handle);
            }
        }

        // Process completed drags
        if !completed_drags.is_empty() {
            Self::clear_swap_hints(window_manager, tile_swapper);
        }
        for handle in completed_drags {
            if let Some(drag_state) = self.window_state.get_mut(handle).drag.take() {
                log::debug!("Drag timeout - processing as completed drag");
                self.window_state.get_mut(handle).dropped_at =
                    queries(window_manager).rect(handle).ok();

                // EARLY EXIT: Floating and unmanaged windows stay where dropped
                let is_floating = monitor_manager.is_window_floating(handle);
                let is_unmanaged = monitor_manager.find_window(handle).is_none();
                if is_floating || is_unmanaged {
                    log::debug!(
                        "📍 Floating/unmanaged window - keeping at current position (drag timeout)"
                    );
                    // (As when the drag's end is told: on another output
                    // it is that output's workspace's. Left out here, it
                    // stayed listed for the output it had left.)
                    if is_floating {
                        let dropped_on = Self::display_dropped_on(
                            window_manager,
                            monitor_manager,
                            handle,
                            drag_state.original_rect,
                        )
                        .map(|monitor| monitor.handle);
                        self.floating_window_is_on(
                            window_manager,
                            monitor_manager,
                            handle,
                            dropped_on,
                        );
                    }
                    try_effect(
                        window_manager,
                        Effect::Border {
                            id: handle,
                            change: BorderChange::Follow,
                        },
                    );
                    continue;
                }

                // --- Tiled window only: trading places, or back to its tile ---
                let current_monitor = monitor_of(window_manager, monitor_manager, handle);

                if let Some(current_monitor_info) = current_monitor {
                    let current_monitor_handle = current_monitor_info.handle;
                    let swapped = self.swap_on_drop(
                        window_manager,
                        monitor_manager,
                        tile_swapper,
                        handle,
                        drag_state.is_resizing,
                    )?;
                    if !swapped {
                        let kept = Self::keep_where_dropped(
                            window_manager,
                            monitor_manager,
                            handle,
                            drag_state.original_rect,
                            current_monitor_handle,
                        );
                        self.retile_window_on_monitor(
                            window_manager,
                            monitor_manager,
                            handle,
                            current_monitor_handle,
                        )?;
                        // (The view may have gone after it.)
                        if kept {
                            self.settle_visibility(window_manager, monitor_manager)?;
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Handle live resize - adjust adjacent windows while user resizes
    pub(super) fn handle_live_resize(
        &mut self,
        handle: WindowHandle,
        old_rect: &crate::container::Rect,
        new_rect: &crate::container::Rect,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
    ) -> Result<()> {
        // Find which monitor and workspace this window belongs to
        let monitor_handle = match monitor_of(window_manager, monitor_manager, handle) {
            Some(m) => m.handle,
            None => return Ok(()),
        };

        // Check if workspace exists
        if monitor_manager
            .get_focused_workspace(monitor_handle)
            .is_none()
        {
            return Ok(());
        }

        // Find the container index for this window
        let container_idx = match monitor_manager
            .get_focused_workspace(monitor_handle)
            .and_then(|ws| ws.find_container(handle))
        {
            Some(idx) => idx,
            None => return Ok(()),
        };

        // Calculate the resize delta
        let width_delta = new_rect.width - old_rect.width;
        let height_delta = new_rect.height - old_rect.height;

        log::trace!(
            "Live resize: width_delta={}, height_delta={}",
            width_delta,
            height_delta
        );

        // Get workspace layout type
        let (layout_type, container_count) =
            match monitor_manager.get_focused_workspace(monitor_handle) {
                Some(workspace) => (workspace.layout, workspace.container_count()),
                None => return Ok(()),
            };

        use crate::layouts::LayoutType;
        // On the canvas a window has its place by itself: it is told when
        // the window is let go (`keep_where_dropped`).
        if layout_type == LayoutType::Space {
            return Ok(());
        }
        // On the strip a column's width is its own: the column takes the
        // width its window was given, and no other column gives or takes.
        if layout_type == LayoutType::Scrolling {
            if width_delta != 0 {
                let work_area =
                    monitor_manager.get_adjusted_work_area(monitor_handle, window_manager);
                let resized = work_area.is_some_and(|work_area| {
                    monitor_manager
                        .get_focused_workspace_mut(monitor_handle)
                        .is_some_and(|workspace| {
                            workspace.set_column_width(container_idx, new_rect.width, work_area)
                        })
                });
                if resized {
                    self.mark_layout_dirty(monitor_handle);
                }
            }
            return Ok(());
        }

        // Only adjust adjacent windows if we have multiple containers
        if container_count <= 1 {
            return Ok(());
        }

        // Find and resize adjacent containers based on layout type
        match layout_type {
            LayoutType::BSP
            | LayoutType::Columns
            | LayoutType::Rows
            | LayoutType::Grid
            | LayoutType::Spiral
            | LayoutType::Dwindle => {
                // For these layouts, we need to find adjacent containers and resize them
                self.resize_adjacent_containers(
                    monitor_handle,
                    super::layout::Resized {
                        index: container_idx,
                        width_delta,
                        height_delta,
                        old: old_rect,
                        new: new_rect,
                    },
                    window_manager,
                    monitor_manager,
                )?;
            }
            LayoutType::Monocle
            | LayoutType::Floating
            | LayoutType::Scrolling
            | LayoutType::Space => {
                // Monocle doesn't have adjacent windows; a floating
                // workspace has no tiles at all. (The scrolling layout
                // and the space were seen to above.)
            }
            LayoutType::UltrawideVerticalStack
            | LayoutType::MasterStack
            | LayoutType::CenteredMaster => {
                // Handle master-based layouts resize specially
                self.resize_ultrawide_containers(
                    monitor_handle,
                    container_idx,
                    width_delta,
                    height_delta,
                    window_manager,
                    monitor_manager,
                )?;
            }
        }

        Ok(())
    }

    pub fn execute_window_event(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        tile_swapper: &mut TileSwapper,
        focus_manager: &mut FocusManager,
        event: WindowEvent,
    ) -> Result<()> {
        self.release_placed_scratchpads(monitor_manager);
        match event {
            WindowEvent::Created(handle) => {
                self.on_window_created(window_manager, monitor_manager, focus_manager, handle)
            }
            WindowEvent::Destroyed(handle) => {
                // (One that goes while it is dragged takes what was shown
                // of the zones for it along.)
                if self.window_state.get_mut(handle).drag.is_some() {
                    Self::clear_swap_hints(window_manager, tile_swapper);
                }
                let result = self.on_window_destroyed(window_manager, monitor_manager, handle);
                // What the graph was told of the window is not kept: a
                // key pressed next would hand a window that has gone to
                // the nodes behind it.
                self.pin_values.retain(|_, value| match value {
                    Value::WindowHandle(window) => *window != handle,
                    Value::WindowList(windows) => {
                        windows.retain(|window| *window != handle);
                        true
                    }
                    _ => true,
                });
                result
            }
            WindowEvent::Focused(handle) => {
                self.on_window_focused(window_manager, monitor_manager, focus_manager, handle)
            }
            WindowEvent::Moved(handle, x, y) => {
                let result = self.on_window_moved(window_manager, monitor_manager, handle, x, y);
                self.update_swap_hints(window_manager, monitor_manager, tile_swapper, handle);
                result
            }
            WindowEvent::Resized(handle, width, height) => {
                self.on_window_resized(window_manager, monitor_manager, handle, width, height)
            }
            WindowEvent::DragStarted(handle) => {
                self.on_drag_started(window_manager, monitor_manager, handle)
            }
            WindowEvent::DragEnded(handle) => {
                Self::clear_swap_hints(window_manager, tile_swapper);
                let result =
                    self.on_drag_ended(window_manager, monitor_manager, tile_swapper, handle);
                // The window with the keyboard was dropped on another
                // output: the keyboard is on that output now, and what is
                // asked for next (a layout, a workspace) is asked of it.
                if queries(window_manager).active_window() == Some(handle) {
                    if let Some((output, _)) = monitor_manager.find_window(handle) {
                        self.focused_monitor = Some(output);
                    }
                }
                result
            }
            WindowEvent::Minimized(handle) => {
                self.on_window_minimized(window_manager, monitor_manager, handle)
            }
            WindowEvent::Restored(handle) => {
                self.on_window_restored_event(window_manager, monitor_manager, handle)
            }
            WindowEvent::Unmapped(handle) => {
                self.on_window_unmapped(window_manager, monitor_manager, handle)
            }
            WindowEvent::MetadataChanged(handle) => {
                self.on_window_metadata_changed(window_manager, monitor_manager, handle)
            }
        }
    }

    /// A window appeared (or became visible again).
    fn on_window_created(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        focus_manager: &mut FocusManager,
        handle: WindowHandle,
    ) -> Result<()> {
        // A window that is gone by the time its opening is told (it was
        // shown for a moment, or the telling was held back) is no window
        // to take: every question about it would be answered with nothing,
        // and nothing reads as a window like any other.
        if !queries(window_manager).exists(handle) {
            log::debug!("{handle:?} is gone before it was told of as opened");
            return Ok(());
        }

        // CRITICAL: Skip events for windows that should be ignored (like Gevrek's own windows)
        if queries(window_manager).ignored_by_rules(handle) {
            log::trace!("{handle:?} opened, but the rules leave it alone");
            return Ok(());
        }

        // CRITICAL: Skip duplicate Created events for windows we've already processed
        // EVENT_OBJECT_SHOW can fire multiple times for the same window
        if self.window_state.get(handle).known {
            log::trace!("{handle:?} is told of as opened again: it is known already");
            // (Its program may show it again while it is put away with its
            // workspace, after it was given the keyboard.)
            if queries(window_manager).active_window() == Some(handle) {
                self.follow_window_its_program_brought(window_manager, monitor_manager, handle)?;
            }
            return Ok(());
        }

        // Track this window as known
        self.window_state.get_mut(handle).known = true;
        let had_keyboard = queries(window_manager).active_window() == Some(handle);

        // Find all OnWindowCreated nodes and set their output values
        let mut event_nodes: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.node_type, NodeType::OnWindowCreated))
            .map(|(id, _)| *id)
            .collect();
        // (In the order of the nodes: the same on every start.)
        event_nodes.sort_unstable();
        let _run = super::graph::GraphRun::start("OnWindowCreated", event_nodes.len(), false);

        if !event_nodes.is_empty() {
            self.window_state.get_mut(handle).opening_baseline = Some(
                Self::capture_dynamic_rule_baseline(window_manager, monitor_manager, handle),
            );
        }

        // (While the graph runs, and the taking of the window after it,
        // this is the window that is opening: `join_parent_out_of_sight`.)
        self.opening = Some(handle);
        self.opened_out_of_sight = false;
        let mut graph_ran = Ok(());
        for node_id in event_nodes {
            // Set window handle output (output index 1)
            self.set_output_value(node_id, 1, Value::WindowHandle(handle));
            let mut visited = HashSet::new();
            graph_ran = self.execute_node(window_manager, monitor_manager, node_id, &mut visited);
            if graph_ran.is_err() {
                break;
            }
        }
        if let Err(error) = graph_ran {
            self.opening = None;
            return Err(error);
        }

        // (Whatever comes of taking it, it is the window that is opening
        // no longer. Where its rules or its scratchpad could not be
        // carried out it stayed that for good, or until the next window
        // opened: a window that is opening is left in sight when the
        // desktop is shown, and so was this one, every time.)
        let adopted = (|| {
            self.apply_initial_window_rules(window_manager, monitor_manager, handle)?;
            self.arm_initial_focus_suppression(
                window_manager,
                monitor_manager,
                focus_manager,
                handle,
            )?;
            self.adopt_pending_scratchpad(window_manager, monitor_manager, handle)?;
            if self.scratchpads.is_scratchpad_window(handle) {
                Ok(false)
            } else {
                self.adopt_new_window(window_manager, monitor_manager, handle)
            }
        })();
        self.opening = None;
        if adopted? {
            // The rules were applied above, before the window was in a
            // workspace: what they say of a workspace (move it to
            // another) had nothing to act on then. Now it has.
            self.apply_initial_window_rules(window_manager, monitor_manager, handle)?;
        }
        // (After the rules and the graph: it goes back to where it was.)
        self.place_awaited(window_manager, monitor_manager, handle)?;
        // A new window on a workspace that is shown: the desktop is not
        // shown any more, and the other windows come back with it. (It
        // has its tile among theirs: alone it would stand in a part of a
        // workspace that seems empty. Windows itself shows a new window
        // alone and leaves the others minimized.) It takes the keyboard
        // as a new window does.
        let on_a_shown_workspace =
            monitor_manager
                .find_window(handle)
                .is_some_and(|(output, index)| {
                    monitor_manager
                        .get_workspaces(output)
                        .is_some_and(|workspaces| workspaces.focused_idx() == index)
                });
        if self.desktop_shown() && on_a_shown_workspace {
            self.end_show_desktop(
                window_manager,
                monitor_manager,
                None,
                false,
                desktop::DesktopEnds::Window,
            );
        }
        // A window that opened on the workspace of the window it belongs
        // to, out of sight: the keyboard is where it was. (The window took
        // it as it opened, as a new window does, and hiding the window
        // gave it to nobody, or to whatever the system thought of next.)
        let out_of_sight = std::mem::take(&mut self.opened_out_of_sight)
            && self.window_state.get(handle).hidden_by_wm;
        if out_of_sight && had_keyboard {
            self.hand_keyboard_back(window_manager, monitor_manager, focus_manager, handle)?;
        }
        // Started by `flush_pending_layouts`, once the window is tiled.
        // (Not for one that opened out of sight: it does not come in.)
        if !out_of_sight {
            self.pending_window_enters.push(handle);
        }
        // The window of a program the person just started has the
        // keyboard, where the system left it with the window before it.
        self.keyboard_for_a_started_program(window_manager, monitor_manager, handle)?;
        // A window can have the keyboard before it is told of as opened
        // (Windows tells of the two in either order). What follows the
        // keyboard was then carried out for a window that was not in a
        // workspace and had no border yet: the workspace still held the
        // window before it as its focused one, and no border was drawn as
        // focused. Now that it has its place, it is carried out again.
        // (Not for a window whose rules keep the keyboard from it: that
        // was answered above.)
        if queries(window_manager).active_window() == Some(handle)
            && monitor_manager.find_window(handle).is_some()
            && !self.no_initial_focus_enabled(handle)
            && !self.no_focus_enabled(handle)
        {
            self.on_window_focused(window_manager, monitor_manager, focus_manager, handle)?;
        }
        Ok(())
    }

    /// A window is gone.
    fn on_window_destroyed(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        log::trace!("{handle:?} is gone");

        if self.window_state.get(handle).drag.is_some() {
            log::debug!("Cleaned up drag state for destroyed window {:?}", handle);
        }
        self.suppressed_windows.remove(&handle);
        self.scratchpads.forget_window(handle);

        // Remove border if this window has one
        try_effect(
            window_manager,
            Effect::Border {
                id: handle,
                change: BorderChange::Remove,
            },
        );
        window_manager.untrack_window(handle);
        self.rule_metadata.forget(handle);
        monitor_manager.forget_canvas_place(handle);

        // Expose mode: handle window destruction while expose is active
        if let Some((monitor_handle, ws_idx)) = monitor_manager.find_window(handle) {
            // Get work area before mutable borrow of workspace
            let work_area = monitor_manager.get_adjusted_work_area(monitor_handle, window_manager);

            if let Some(workspace) = monitor_manager
                .get_workspaces_mut(monitor_handle)
                .and_then(|ws| ws.get_mut(ws_idx))
            {
                let ws_id = workspace.id;
                if self.expose_workspaces.contains(&ws_id) {
                    match expose::window_destroyed(workspace, handle, work_area) {
                        AfterDestroy::NotActive => {}
                        AfterDestroy::Ended => {
                            self.expose_workspaces.remove(&ws_id);
                            // (The borders are back with the overview's
                            // end, as when it is left by its key.)
                            try_effect(window_manager, Effect::DecorationsVisible(true));
                            log::debug!("Expose mode auto-deactivated: no windows remaining");
                        }
                        AfterDestroy::Regrid(ops) => {
                            if !ops.is_empty() {
                                let _ =
                                    Self::batch_move_resize_and_sync_borders(window_manager, &ops);
                                self.last_expose_transition = Instant::now();
                            }
                            if work_area.is_some() {
                                log::debug!("Expose grid recalculated after window destruction");
                            }
                        }
                    }
                }
            }
        }

        // Drop all tracking state and the workspace membership.
        let mut changes = Changes::default();
        let removal = lifecycle::destroyed(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            handle,
            &mut changes,
        );
        // The visible workspace is laid out by the once-per-wake
        // flush (which also skips expose).
        self.apply_changes(window_manager, changes);
        let removed_from = match removal {
            Removal::NotManaged => None,
            Removal::Visible(output) => Some(output),
            Removal::Hidden { output, .. } => Some(output),
        };
        if let Some(monitor_handle) = removed_from {
            log::debug!("{handle:?} is gone: it left its workspace, which is laid out again");
            let work_area = monitor_manager.get_adjusted_work_area(monitor_handle, window_manager);
            // The flush only lays out the focused workspace, so a
            // hidden one is laid out here. (An output without a work area,
            // one that has just gone, is laid out by nobody; the graph is
            // told of the window's end all the same.)
            if let (Removal::Hidden { workspace, .. }, Some(work_area)) = (removal, work_area) {
                if let Some(workspace) = monitor_manager
                    .get_workspaces_mut(monitor_handle)
                    .and_then(|workspaces| workspaces.get_mut(workspace))
                {
                    if !self.expose_workspaces.contains(&workspace.id) {
                        self.apply_workspace_layout_and_position(
                            workspace,
                            work_area,
                            window_manager,
                        )?;
                        log::debug!(
                            "Layout reapplied and windows repositioned after window removal"
                        );
                    }
                }
            }
        }

        let mut event_nodes: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.node_type, NodeType::OnWindowDestroyed))
            .map(|(id, _)| *id)
            .collect();
        // (In the order of the nodes: the same on every start.)
        event_nodes.sort_unstable();
        let _run = super::graph::GraphRun::start("OnWindowDestroyed", event_nodes.len(), false);

        for node_id in event_nodes {
            self.set_output_value(node_id, 1, Value::WindowHandle(handle));
            let mut visited = HashSet::new();
            self.execute_node(window_manager, monitor_manager, node_id, &mut visited)?;
        }
        Ok(())
    }

    /// A window got the keyboard focus.
    /// A window of a workspace that is not shown, which its program showed
    /// again and gave the keyboard (a press on a notification of the
    /// program): its workspace is shown, as when the window is picked in
    /// the panel. Left alone it stood on the screen with no border, over
    /// the workspace that is shown, and taken for one of the other.
    /// Returns whether the workspace was shown.
    fn follow_window_its_program_brought(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<bool> {
        let Some((output, index)) = monitor_manager.find_window(handle) else {
            return Ok(false);
        };
        let shown = monitor_manager
            .get_workspaces(output)
            .is_some_and(|workspaces| workspaces.focused_idx() == index);
        if shown || !window_manager.shown_while_put_away(handle) {
            return Ok(false);
        }
        log::debug!(
            "{handle:?} was brought forward by its program while its workspace was put away: that workspace is shown"
        );
        self.focus_managed_window(window_manager, monitor_manager, handle)?;
        Ok(true)
    }

    fn on_window_focused(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        focus_manager: &mut FocusManager,
        handle: WindowHandle,
    ) -> Result<()> {
        // A window of a workspace was given the keyboard (a press on its
        // button in the panel, Alt+Tab, a key): the person works with the
        // windows again, and the desktop is not shown any more. The window
        // keeps the keyboard it was given.
        if self.desktop_shown() && monitor_manager.find_window(handle).is_some() {
            self.end_show_desktop(
                window_manager,
                monitor_manager,
                None,
                false,
                super::desktop::DesktopEnds::Focus,
            );
        }
        let decision = focus::on_focused(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            focus_manager,
            handle,
            |candidate| {
                queries(window_manager).exists(candidate)
                    && queries(window_manager).is_visible(candidate)
            },
        );
        match decision {
            FocusDecision::Enforce(target) => {
                log::debug!("{handle:?} took the keyboard, but {target:?} takes it back: its rules keep the keyboard on it");
                self.focus_managed_window(window_manager, monitor_manager, target)?;
                return Ok(());
            }
            FocusDecision::Reject { restore } => {
                log::debug!("{handle:?} does not keep the keyboard: its rules keep it from it");
                let restored = self.restore_previous_focus(
                    window_manager,
                    monitor_manager,
                    focus_manager,
                    handle,
                    restore,
                )?;
                if !restored {
                    try_effect(window_manager, Effect::Focus(None));
                }
                focus_manager.remove_window(handle);
                return Ok(());
            }
            FocusDecision::SuppressInitial { restore } => {
                log::debug!("{handle:?} does not take the keyboard as it opens: its rules say so");
                let _ = self.restore_previous_focus(
                    window_manager,
                    monitor_manager,
                    focus_manager,
                    handle,
                    restore,
                )?;
                return Ok(());
            }
            // The workspace focus already follows the window.
            FocusDecision::Accept { output } => {
                self.follow_window_its_program_brought(window_manager, monitor_manager, handle)?;
                // A window that has the keyboard before it was told of as
                // opened (Windows tells of the two in either order) stands
                // where the system put it, not where it was asked for: the
                // keyboard's output stays, and the window is brought to it
                // when it is adopted (`adopt_new_window`).
                let not_yet_opened = output.is_none()
                    && window_manager.new_windows_go_where_the_keyboard_is()
                    && !self.window_state.get(handle).known
                    && !queries(window_manager).ignored_by_rules(handle);
                if not_yet_opened {
                    log::debug!("{handle:?} has the keyboard before it opened; the output stays");
                }
                let output = output.or_else(|| {
                    if not_yet_opened {
                        return None;
                    }
                    monitor_of(window_manager, monitor_manager, handle)
                        .map(|monitor| monitor.handle)
                });
                if let Some(output) = output {
                    self.focused_monitor = Some(output);
                    // Under the scrolling layout and the space the view
                    // follows the keyboard.
                    let scrolls =
                        monitor_manager
                            .get_focused_workspace(output)
                            .is_some_and(|workspace| {
                                workspace.view_follows()
                                    && workspace.find_container(handle).is_some()
                            });
                    if scrolls {
                        self.mark_layout_dirty(output);
                    }
                }
            }
        }
        for scratchpad_handle in self.scratchpads.hide_on_focus_loss(handle) {
            if queries(window_manager).exists(scratchpad_handle) {
                log::debug!("the scratchpad window {scratchpad_handle:?} is put away: the keyboard went elsewhere");
                try_effect(
                    window_manager,
                    Effect::SetVisible {
                        id: scratchpad_handle,
                        visible: false,
                    },
                );
            }
        }

        // Update border focus states - O(1) instead of O(n)
        // Skip during expose mode (borders are hidden)
        let focus_in_expose = if let Some((mh, _)) = monitor_manager.find_window(handle) {
            monitor_manager
                .get_focused_workspace(mh)
                .is_some_and(|ws| self.expose_workspaces.contains(&ws.id))
        } else {
            false
        };
        if !focus_in_expose {
            if let Some(prev) = self.last_focused_window {
                if prev != handle {
                    try_effect(
                        window_manager,
                        Effect::Border {
                            id: prev,
                            change: BorderChange::Focused(false),
                        },
                    );
                }
            }
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Focused(true),
                },
            );
        }
        self.last_focused_window = Some(handle);

        // In the overview of a workspace's windows, a window that takes
        // the keyboard is the one that was chosen (a press on its
        // picture): the overview is over, every window is where it was,
        // and this one is on top, with the keyboard. (As where the
        // desktop shows the overview itself, `toggle_window_overview`.
        // It used to be brought to the middle of the overview, which
        // then had to be left by its key.)
        if let Some((monitor_handle, _)) = monitor_manager.find_window(handle) {
            if let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor_handle) {
                let chosen = self.expose_workspaces.contains(&workspace.id)
                    && workspace
                        .expose_state
                        .as_ref()
                        .is_some_and(|overview| overview.grid_rects.contains_key(&handle));
                if chosen {
                    let workspace_id = workspace.id;
                    let back = expose::deactivate(workspace);
                    if !back.is_empty() {
                        let _ = Self::batch_move_resize_and_sync_borders(window_manager, &back);
                        // (What the windows say of their way back is not
                        // a move of the person's.)
                        self.last_expose_transition = Instant::now();
                    }
                    self.expose_workspaces.remove(&workspace_id);
                    // (The view of a space goes to the one chosen, and what
                    // is out of view then is hidden again.)
                    if workspace.view_follows() {
                        self.mark_layout_dirty(monitor_handle);
                    }
                    try_effect(window_manager, Effect::DecorationsVisible(true));
                    try_effect(
                        window_manager,
                        Effect::Stack {
                            id: handle,
                            op: StackOp::Raise,
                        },
                    );
                    log::debug!(
                        "The overview of workspace {workspace_id} is over: a window was chosen"
                    );
                }
            }
        }

        let mut event_nodes: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.node_type, NodeType::OnWindowFocused))
            .map(|(id, _)| *id)
            .collect();
        // (In the order of the nodes: the same on every start.)
        event_nodes.sort_unstable();
        let _run = super::graph::GraphRun::start("OnWindowFocused", event_nodes.len(), true);

        for node_id in event_nodes {
            self.set_output_value(node_id, 1, Value::WindowHandle(handle));
            let mut visited = HashSet::new();
            self.execute_node(window_manager, monitor_manager, node_id, &mut visited)?;
        }
        Ok(())
    }

    /// A window moved.
    fn on_window_moved(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
        x: i32,
        y: i32,
    ) -> Result<()> {
        // Skip tiling-related move handling when expose mode is active —
        // expose manages window positions directly and retiling would destroy the grid
        let in_expose = self.is_in_expose(monitor_manager, handle);

        // Expose mode: skip normal tiling and handle expose-specific logic
        if in_expose {
            // During the 300ms after a promote/demote transition, suppress ALL
            // recenter/snap logic to prevent the feedback loop caused by
            // GetWindowRect returning the full rect (with invisible frame) while
            // batch_move_resize targets the visible rect
            if self.last_expose_transition.elapsed() > Duration::from_millis(300) {
                if let Some((mh, _)) = monitor_manager.find_window(handle) {
                    let work_area = monitor_manager.get_adjusted_work_area(mh, window_manager);
                    if let Some(workspace) = monitor_manager.get_focused_workspace_mut(mh) {
                        let correction = expose::correct_move(workspace, handle, work_area, || {
                            queries(window_manager)
                                .rect(handle)
                                .map_err(anyhow::Error::msg)
                                .ok()
                        });
                        if let Some(op) = correction {
                            let _ = Self::batch_move_resize_and_sync_borders(window_manager, &[op]);
                            self.last_expose_transition = Instant::now();
                        }
                    }
                }
            }
            return Ok(());
        }

        if self.handle_window_state_change(window_manager, monitor_manager, handle)? {
            return Ok(());
        }

        // Runtime animation frames generate normal Windows location
        // events. Keep them out of user-authored move automations and
        // drag/retile handling until the transition settles.
        if window_manager.is_animation_event_suppressed(handle) {
            self.forget_moved_across(handle);
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Follow,
                },
            );
            return Ok(());
        }

        // Check if this is a suppressed window (we caused this move)
        if self.suppressed_windows.remove(&handle) {
            self.forget_moved_across(handle);
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Follow,
                },
            );
            log::trace!("Ignoring move event for suppressed window (self-triggered)");
            return Ok(());
        }

        // Update border position if this window has one
        try_effect(
            window_manager,
            Effect::Border {
                id: handle,
                change: BorderChange::Follow,
            },
        );

        // A floating window that nobody is dragging and that lies on
        // another display now is that display's once it has come to rest
        // (`settle_moved_windows`).
        self.note_moved_across(window_manager, monitor_manager, handle);

        // Note: Drag tracking is now handled via WM_ENTERSIZEMOVE/WM_EXITSIZEMOVE events
        // We no longer track drags based on move events (was too aggressive)

        // Execute any OnWindowMoved event nodes (if configured)
        let mut event_nodes: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.node_type, NodeType::OnWindowMoved))
            .map(|(id, _)| *id)
            .collect();
        // (In the order of the nodes: the same on every start.)
        event_nodes.sort_unstable();
        let _run = super::graph::GraphRun::start("OnWindowMoved", event_nodes.len(), true);

        for node_id in event_nodes {
            self.set_output_value(node_id, 1, Value::WindowHandle(handle));
            self.set_output_value(node_id, 2, Value::Number(x as f64));
            self.set_output_value(node_id, 3, Value::Number(y as f64));
            let mut visited = HashSet::new();
            self.execute_node(window_manager, monitor_manager, node_id, &mut visited)?;
        }
        Ok(())
    }

    /// A window changed size.
    fn on_window_resized(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
        width: i32,
        height: i32,
    ) -> Result<()> {
        if !self.is_in_expose(monitor_manager, handle)
            && self.handle_window_state_change(window_manager, monitor_manager, handle)?
        {
            return Ok(());
        }
        let (width, height) =
            self.enforce_size_constraints(window_manager, monitor_manager, handle, width, height)?;
        if window_manager.is_animation_event_suppressed(handle) {
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Follow,
                },
            );
            return Ok(());
        }

        // Check if this is a suppressed window (we caused this resize)
        if self.suppressed_windows.remove(&handle) {
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Follow,
                },
            );
            log::trace!("Ignoring resize event for suppressed window (self-triggered)");
            return Ok(());
        }

        self.remember_persistent_window_size(
            window_manager,
            monitor_manager,
            handle,
            width,
            height,
        );

        // Check if this window is being dragged - if so, it's a user resize operation
        // Extract the data we need before calling handle_live_resize to avoid double mutable borrow
        let (should_handle_resize, last_rect_clone) =
            if let Some(drag_state) = self.window_state.get(handle).drag.as_ref() {
                if let Some(last_rect) = &drag_state.last_known_rect {
                    (true, Some(*last_rect))
                } else {
                    (false, None)
                }
            } else {
                (false, None)
            };

        if should_handle_resize {
            if let Ok(current_rect) = queries(window_manager)
                .rect(handle)
                .map_err(anyhow::Error::msg)
            {
                if let Some(last_rect) = last_rect_clone {
                    if current_rect.width != last_rect.width
                        || current_rect.height != last_rect.height
                    {
                        // This is a resize operation!
                        let is_first_resize =
                            if let Some(drag_state) = self.window_state.get(handle).drag.as_ref() {
                                !drag_state.is_resizing
                            } else {
                                false
                            };

                        if is_first_resize {
                            log::debug!("🔧 User is RESIZING window (size changed during drag)");
                        }

                        // Handle live resize - adjust adjacent windows
                        self.handle_live_resize(
                            handle,
                            &last_rect,
                            &current_rect,
                            window_manager,
                            monitor_manager,
                        )?;
                    }
                }

                // Update drag state after handle_live_resize completes
                if let Some(drag_state) = self.window_state.get_mut(handle).drag.as_mut() {
                    if current_rect.width
                        != drag_state
                            .last_known_rect
                            .as_ref()
                            .map(|r| r.width)
                            .unwrap_or(0)
                        || current_rect.height
                            != drag_state
                                .last_known_rect
                                .as_ref()
                                .map(|r| r.height)
                                .unwrap_or(0)
                    {
                        drag_state.is_resizing = true;
                    }
                    drag_state.last_known_rect = Some(current_rect);
                    drag_state.last_move_time = Instant::now();
                }
            }
        }

        // Update border position/size if this window has one
        try_effect(
            window_manager,
            Effect::Border {
                id: handle,
                change: BorderChange::Follow,
            },
        );

        // Execute any OnWindowResized event nodes (if configured)
        let mut event_nodes: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter(|(_, node)| matches!(node.node_type, NodeType::OnWindowResized))
            .map(|(id, _)| *id)
            .collect();
        // (In the order of the nodes: the same on every start.)
        event_nodes.sort_unstable();
        let _run = super::graph::GraphRun::start("OnWindowResized", event_nodes.len(), true);

        for node_id in event_nodes {
            self.set_output_value(node_id, 1, Value::WindowHandle(handle));
            self.set_output_value(node_id, 2, Value::Number(width as f64));
            self.set_output_value(node_id, 3, Value::Number(height as f64));
            let mut visited = HashSet::new();
            self.execute_node(window_manager, monitor_manager, node_id, &mut visited)?;
        }
        Ok(())
    }

    /// The tiles of the workspace a dragged window is a tile of, each by
    /// its place in the layout, its own place, and the place of the tile
    /// it would trade places with were it let go now: the one under the
    /// pointer (or, where the backend does not say where that is, under
    /// the window's middle). None for a window that is no tile of a
    /// workspace on screen.
    fn swap_candidates(
        window_manager: &dyn Desktop,
        monitor_manager: &MonitorManager,
        handle: WindowHandle,
    ) -> Option<(
        MonitorHandle,
        usize,
        Option<usize>,
        Vec<crate::container::Rect>,
    )> {
        let (monitor, index) = monitor_manager.find_window(handle)?;
        if monitor_manager.get_workspaces(monitor)?.focused_idx() != index {
            return None;
        }
        let workspace = monitor_manager.get_focused_workspace(monitor)?;
        let own = workspace.find_container(handle)?;
        let tiles: Vec<(usize, crate::container::Rect)> = workspace
            .containers
            .iter()
            .enumerate()
            .filter(|(_, container)| !container.offscreen)
            .map(|(place, container)| (place, container.rect))
            .collect();
        let point = window_manager.pointer().or_else(|| {
            queries(window_manager)
                .rect(handle)
                .ok()
                .map(|rect| (rect.x + rect.width / 2, rect.y + rect.height / 2))
        })?;
        let target = crate::tile_swap::tile_under(&tiles, point, own);
        Some((
            monitor,
            own,
            target,
            tiles.into_iter().map(|(_, rect)| rect).collect(),
        ))
    }

    /// A window of a space was let go on its own display: where it was put,
    /// and as large as it was made, is its place on the canvas from then
    /// on. Whether its place changed.
    fn keep_where_dropped(
        window_manager: &dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
        from: Option<crate::container::Rect>,
        monitor: MonitorHandle,
    ) -> bool {
        let (Some(from), Ok(to)) = (from, queries(window_manager).rect(handle)) else {
            return false;
        };
        let Some(work_area) = monitor_manager.get_adjusted_work_area(monitor, window_manager)
        else {
            return false;
        };
        monitor_manager
            .get_focused_workspace_mut(monitor)
            .is_some_and(|workspace| {
                // (Its edges meet those they were let go of near to.)
                let snap = workspace.seen(workspace.canvas_snap());
                workspace.moved_on_canvas(handle, from, to, snap, work_area)
            })
    }

    /// A tiled window was let go: with tile swapping's key held over
    /// another tile of its workspace, the two windows trade places (as
    /// `SwapDirection` has them do) and both stay tiles. Whether they did.
    fn swap_on_drop(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        tile_swapper: &mut TileSwapper,
        handle: WindowHandle,
        resizing: bool,
    ) -> Result<bool> {
        if resizing || !tile_swapper.is_armed() || self.is_in_expose(monitor_manager, handle) {
            return Ok(false);
        }
        let Some((monitor, own, Some(target), _)) =
            Self::swap_candidates(window_manager, monitor_manager, handle)
        else {
            return Ok(false);
        };
        let Some(work_area) = monitor_manager
            .get_adjusted_work_area(monitor, window_manager)
            .or_else(|| {
                monitor_manager
                    .get_all_monitors()
                    .iter()
                    .find(|info| info.handle == monitor)
                    .map(|info| info.work_area_rect())
            })
        else {
            return Ok(false);
        };
        let Some(workspace) = monitor_manager.get_focused_workspace_mut(monitor) else {
            return Ok(false);
        };
        workspace.trade_places(own, target);
        self.suppressed_windows.insert(handle);
        let laid_out =
            self.apply_workspace_layout_and_position(workspace, work_area, window_manager);
        self.suppressed_windows.remove(&handle);
        laid_out?;
        self.settle_visibility(window_manager, monitor_manager)?;
        effect(window_manager, Effect::Focus(Some(handle)))?;
        Ok(true)
    }

    /// Show what tile swapping asks for while a window is moved: the tile
    /// it would trade places with were it let go now, and the tiles of its
    /// workspace. Only for a window that is dragged (not made larger or
    /// smaller) and is a tile, and not in the overview; for any other,
    /// nothing. The backend is asked only when what is to be shown is
    /// another than before.
    fn update_swap_hints(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        tile_swapper: &mut TileSwapper,
        handle: WindowHandle,
    ) {
        let dragged = self
            .window_state
            .get_mut(handle)
            .drag
            .as_ref()
            .map(|drag| !drag.is_resizing);
        let Some(moving) = dragged else {
            // (Not dragged: moved by the window manager, or by itself.)
            return;
        };
        let candidates = (moving && !self.is_in_expose(monitor_manager, handle))
            .then(|| Self::swap_candidates(window_manager, monitor_manager, handle))
            .flatten();
        let hints = candidates
            .map(|(_, _, target, tiles)| {
                tile_swapper.hints(&tiles, target.and_then(|place| tiles.get(place).copied()))
            })
            .unwrap_or_default();
        if tile_swapper.show_hints(&hints) {
            try_effect(window_manager, Effect::SwapHints(hints));
        }
    }

    /// Nothing is shown for tile swapping any more (the drag is over).
    fn clear_swap_hints(window_manager: &mut dyn Desktop, tile_swapper: &mut TileSwapper) {
        let none = crate::contract::SwapHints::default();
        if tile_swapper.show_hints(&none) {
            try_effect(window_manager, Effect::SwapHints(none));
        }
    }

    /// The user started dragging or resizing a window.
    fn on_drag_started(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        // User started dragging this window
        log::debug!("User started dragging window");

        // Track original monitor for cross-monitor detection
        let original_monitor =
            monitor_of(window_manager, monitor_manager, handle).map(|m| m.handle);

        // Capture initial window rect for resize detection
        let original_rect = queries(window_manager)
            .rect(handle)
            .map_err(anyhow::Error::msg)
            .ok();

        // (Where it goes is the drag's end to say from here on.)
        self.forget_moved_across(handle);

        // Start tracking this drag
        self.window_state.get_mut(handle).drag = Some(DragState {
            window: handle,
            last_move_time: Instant::now(),
            original_monitor,
            original_rect,
            is_resizing: false,
            last_known_rect: original_rect,
        });
        Ok(())
    }

    /// The user let go of a window.
    /// The display a window was dropped on. Where it was moved, that is
    /// the display the pointer is on: there is where the person put it.
    /// (Most of a large window still lies on the display it came from
    /// when it is let go just beyond the edge; asked where most of it
    /// was, it had not gone anywhere, and it took a few tries to get a
    /// window to the display beside.) Where it was only made another
    /// size, it is the display most of it is on.
    fn display_dropped_on(
        window_manager: &dyn Desktop,
        monitor_manager: &MonitorManager,
        handle: WindowHandle,
        was: Option<gevrek_model::geometry::Rect>,
    ) -> Option<crate::outputs::MonitorInfo> {
        let now = queries(window_manager)
            .rect(handle)
            .map_err(anyhow::Error::msg)
            .ok();
        let sized = was.zip(now).is_some_and(|(was, now)| {
            (was.width - now.width).abs() > 10 || (was.height - now.height).abs() > 10
        });
        if !sized {
            if let Some(under_pointer) = monitor_at_cursor(window_manager, monitor_manager) {
                return Some(under_pointer);
            }
        }
        monitor_of(window_manager, monitor_manager, handle)
    }

    /// The display a floating window has gone to without a drag, where it
    /// is to join that display's workspace: it is a floating window of a
    /// workspace that is shown, in sight (not hidden by gevrek, not
    /// minimized), neither maximized nor fullscreen, not put out of the
    /// way and not in an overview, and most of it lies on another display
    /// than its workspace's (`display_gone_to`). `None` for every other
    /// window: a tiled one is where its tile is, and what a hidden window
    /// says of its place is where it was put away.
    fn display_moved_to(
        &self,
        window_manager: &dyn Desktop,
        monitor_manager: &MonitorManager,
        handle: WindowHandle,
    ) -> Option<MonitorHandle> {
        let (home, index) = monitor_manager.find_window(handle)?;
        let workspaces = monitor_manager.get_workspaces(home)?;
        if workspaces.focused_idx() != index {
            return None;
        }
        let workspace = workspaces.focused()?;
        if !workspace.floats(handle)
            || workspace.aside.contains_key(&handle)
            || self.expose_workspaces.contains(&workspace.id)
        {
            return None;
        }
        let state = self.window_state.get(handle);
        if state.hidden_by_wm || state.minimized || window_manager.is_hidden_by_backend(handle) {
            return None;
        }
        let window = queries(window_manager);
        if !window.is_visible(handle)
            || window.is_minimized(handle)
            || window.is_maximized(handle)
            || window.is_fullscreen(handle)
        {
            return None;
        }
        let rect = window.rect(handle).ok()?;
        display_gone_to(monitor_manager, &rect, home)
            .filter(|to| monitor_manager.get_focused_workspace(*to).is_some())
    }

    /// A window was told of as moved: where it is a floating window that
    /// lies on another display than its workspace's now, and nobody holds
    /// it (a drag's end says where a dragged window went, by where the
    /// pointer is), the moment is kept. `settle_moved_windows` takes it to
    /// that display once it has stayed there.
    fn note_moved_across(
        &mut self,
        window_manager: &dyn Desktop,
        monitor_manager: &MonitorManager,
        handle: WindowHandle,
    ) {
        let held =
            self.window_state.get(handle).drag.is_some() || window_manager.primary_button_down();
        // (Told of once more where a drag left it: nothing new.)
        if let Some(dropped_at) = self.window_state.get(handle).dropped_at {
            if queries(window_manager).rect(handle).ok() == Some(dropped_at) {
                self.forget_moved_across(handle);
                return;
            }
            self.window_state.get_mut(handle).dropped_at = None;
        }
        if !held
            && self
                .display_moved_to(window_manager, monitor_manager, handle)
                .is_some()
        {
            self.window_state.get_mut(handle).moved_across = Some(Instant::now());
        } else {
            self.forget_moved_across(handle);
        }
    }

    /// The window is not waited for any longer (it was moved by gevrek, or
    /// is on its workspace's display again).
    fn forget_moved_across(&mut self, handle: WindowHandle) {
        if self.window_state.get(handle).moved_across.is_some() {
            self.window_state.get_mut(handle).moved_across = None;
        }
    }

    /// Whether a window was moved to another display and has still to come
    /// to rest there (`settle_moved_windows` is to be called).
    pub fn waits_for_rest(&self) -> bool {
        self.window_state
            .iter()
            .any(|(_, state)| state.moved_across.is_some())
    }

    /// How long a window has to have stayed where it was moved to before
    /// it is taken as having come to rest there.
    const AT_REST: Duration = Duration::from_millis(250);

    /// The floating windows that were moved to another display without a
    /// drag (by their program, or by the system for a key: Win+Shift+arrow)
    /// and have come to rest there join the workspace that display shows,
    /// as one that was dragged there does: listed there, hidden and shown
    /// with it. Returns them: their host publishes the state, and the
    /// panels hear of it (`window.workspace_changed`).
    ///
    /// Called every now and then with the time (the hosts do, beside
    /// `process_pending_drags`). A window that is still on its way (it was
    /// told of as moved a moment ago, or the desktop is moving it itself)
    /// waits for the next time; one that is held by the pointer is left to
    /// the drag's end.
    pub fn settle_moved_windows(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        now: Instant,
    ) -> Vec<WindowHandle> {
        let mut waiting: Vec<(WindowHandle, Instant)> = self
            .window_state
            .iter()
            .filter_map(|(handle, state)| state.moved_across.map(|since| (handle, since)))
            .collect();
        if waiting.is_empty() {
            return Vec::new();
        }
        waiting.sort_by_key(|(handle, _)| handle.0);
        let button_down = window_manager.primary_button_down();
        let mut joined = Vec::new();
        for (handle, since) in waiting {
            if !queries(window_manager).exists(handle)
                || button_down
                || self.window_state.get(handle).drag.is_some()
            {
                self.forget_moved_across(handle);
                continue;
            }
            if window_manager.is_animation_event_suppressed(handle)
                || now.saturating_duration_since(since) < Self::AT_REST
            {
                continue;
            }
            self.forget_moved_across(handle);
            let Some(to) = self.display_moved_to(window_manager, monitor_manager, handle) else {
                continue;
            };
            self.floating_window_is_on(window_manager, monitor_manager, handle, Some(to));
            if monitor_manager
                .find_window(handle)
                .map(|(output, _)| output)
                != Some(to)
            {
                continue;
            }
            joined.push(handle);
            if let Err(error) =
                self.reevaluate_dynamic_rules(window_manager, monitor_manager, handle)
            {
                log::debug!("The rules of {handle:?} after it changed display: {error:#}");
            }
        }
        joined
    }

    /// A floating window that was put on another output than the one
    /// its workspace is on belongs to the workspace that output shows
    /// from now on: it is listed there (by that output's panel, and by no
    /// other), hidden and shown with it. It stays where it was put.
    /// Nothing happens where it is that output's already, or where the
    /// output shows no workspace.
    fn floating_window_is_on(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
        output: Option<MonitorHandle>,
    ) {
        let registered = monitor_manager
            .find_window(handle)
            .map(|(output, _)| output);
        let (Some(from), Some(to)) = (registered, output) else {
            return;
        };
        if from == to || monitor_manager.get_focused_workspace(to).is_none() {
            return;
        }
        monitor_manager.find_and_remove_window(handle);
        if let Some(workspace) = monitor_manager.get_focused_workspace_mut(to) {
            workspace.add_floating_window(handle);
            log::debug!(
                "Floating window on another output: now on workspace '{}'",
                workspace.name
            );
        }
        // One that was out of sight with the workspace it left (moved by
        // its program, or the workspace was changed while it was put away
        // for the desktop) is on a workspace that is shown now: it is
        // shown as a window moved there by a command is. (While the
        // desktop is shown it stays away with the others: `apply_changes`.)
        if self.window_state.get(handle).hidden_by_wm && !self.window_state.get(handle).minimized {
            let mut changes = Changes::default();
            workspaces::show_windows(&mut self.window_state, &[handle], &mut changes);
            self.apply_changes(window_manager, changes);
        }
        if queries(window_manager).active_window() == Some(handle) {
            self.focused_monitor = Some(to);
        }
    }

    fn on_drag_ended(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        tile_swapper: &mut TileSwapper,
        handle: WindowHandle,
    ) -> Result<()> {
        log::debug!("🎯 DRAG ENDED - User released window");

        // In the overview the windows lie where the overview put them:
        // a drag there ends without the workspace being laid out as tiles.
        if self.is_in_expose(monitor_manager, handle) {
            self.window_state.get_mut(handle).drag = None;
            return Ok(());
        }

        if let Some(drag_state) = self.window_state.get_mut(handle).drag.take() {
            self.window_state.get_mut(handle).dropped_at =
                queries(window_manager).rect(handle).ok();
            // EARLY EXIT: Floating and unmanaged windows just stay where the user dropped them.
            // No retiling, no zone snapping, no resize ratio updates.
            let is_floating = monitor_manager.is_window_floating(handle);
            let is_unmanaged = monitor_manager.find_window(handle).is_none();
            if is_floating || is_unmanaged {
                log::debug!(
                    "📍 Window is {} - keeping at drop position",
                    if is_floating { "floating" } else { "unmanaged" }
                );
                // Dropped on another output, a floating window belongs to
                // the workspace that output shows: it is listed there, hidden
                // and shown with it, and no longer with the one it left. It
                // stays where it was dropped.
                if is_floating {
                    let dropped_on = Self::display_dropped_on(
                        window_manager,
                        monitor_manager,
                        handle,
                        drag_state.original_rect,
                    )
                    .map(|monitor| monitor.handle);
                    self.floating_window_is_on(window_manager, monitor_manager, handle, dropped_on);
                }
                // Just update border position
                try_effect(
                    window_manager,
                    Effect::Border {
                        id: handle,
                        change: BorderChange::Follow,
                    },
                );
                // Skip all tiling/zone logic
            } else {
                // --- Tiled window drag logic ---
                let current_monitor = Self::display_dropped_on(
                    window_manager,
                    monitor_manager,
                    handle,
                    drag_state.original_rect,
                );

                if let Some(current_monitor_info) = current_monitor {
                    let current_monitor_handle = current_monitor_info.handle;

                    let monitor_changed = drag_state
                        .original_monitor
                        .map(|orig| orig != current_monitor_handle)
                        .unwrap_or(false);

                    let current_rect = queries(window_manager)
                        .rect(handle)
                        .map_err(anyhow::Error::msg)
                        .ok();
                    let was_resized = drag_state
                        .original_rect
                        .as_ref()
                        .zip(current_rect.as_ref())
                        .map(|(orig, curr)| {
                            (orig.width - curr.width).abs() > 10
                                || (orig.height - curr.height).abs() > 10
                        })
                        .unwrap_or(false);

                    if was_resized && !monitor_changed {
                        log::debug!("📐 Tiled window RESIZED - updating split ratios");
                        if let Some(workspace) =
                            monitor_manager.get_focused_workspace_mut(current_monitor_handle)
                        {
                            if workspace.layout_locked {
                                log::debug!(
                                    "Layout of workspace '{}' is locked - keeping ratios",
                                    workspace.name
                                );
                            } else if let Some(container_idx) = workspace.find_container(handle) {
                                if let Some(current_rect) = current_rect {
                                    let work_area_width = current_monitor_info.work_width;
                                    let work_area_height = current_monitor_info.work_height;

                                    // The shares lie along the width for
                                    // columns and along the height for
                                    // rows, and the other way round where
                                    // the layout is turned a quarter. (A
                                    // turned layout's window, as wide as
                                    // the display, was given nine tenths.)
                                    let columns = match workspace.layout {
                                        crate::layouts::LayoutType::Columns => Some(true),
                                        crate::layouts::LayoutType::Rows => Some(false),
                                        _ => None,
                                    };
                                    let turned = workspace.layout_rotation % 2 == 1;
                                    match columns.map(|columns| columns != turned) {
                                        Some(true) => workspace.update_split_ratios_from_resize(
                                            container_idx,
                                            current_rect.width,
                                            work_area_width,
                                            false,
                                        ),
                                        Some(false) => workspace.update_split_ratios_from_resize(
                                            container_idx,
                                            current_rect.height,
                                            work_area_height,
                                            true,
                                        ),
                                        None => {}
                                    }
                                }
                            }
                        }
                    }

                    // Let go over another tile of its workspace with the
                    // key held: the two trade places. Else back to its tile.
                    let swapped = !was_resized
                        && !monitor_changed
                        && self.swap_on_drop(
                            window_manager,
                            monitor_manager,
                            tile_swapper,
                            handle,
                            drag_state.is_resizing,
                        )?;

                    if !swapped {
                        let kept = Self::keep_where_dropped(
                            window_manager,
                            monitor_manager,
                            handle,
                            drag_state.original_rect,
                            current_monitor_handle,
                        );
                        self.retile_window_on_monitor(
                            window_manager,
                            monitor_manager,
                            handle,
                            current_monitor_handle,
                        )?;
                        // (The view may have gone after it.)
                        if kept {
                            self.settle_visibility(window_manager, monitor_manager)?;
                        }
                    }
                } else {
                    log::warn!("Could not determine monitor for dropped tiled window");
                }
            } // end tiled window branch
        } else {
            log::warn!("Drag ended but no drag state found - was this drag tracked?");
        }
        self.reevaluate_dynamic_rules(window_manager, monitor_manager, handle)?;
        Ok(())
    }

    /// A window was minimized.
    fn on_window_minimized(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        try_effect(
            window_manager,
            Effect::Border {
                id: handle,
                change: BorderChange::Visible(false),
            },
        );

        let mut changes = Changes::default();
        let minimize = lifecycle::minimized(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            handle,
            &mut changes,
        );
        match minimize {
            Minimize::HiddenByWm => {
                log::debug!(
                    "Window {:?} was hidden by Gevrek (workspace switch) - allowing minimize",
                    handle
                );
                return Ok(());
            }
            Minimize::Kept => {
                log::debug!("Floating or unmanaged window {:?} minimized", handle)
            }
            // A minimized tiled window leaves the layout until it is
            // restored.
            Minimize::LeftLayout(_) => {
                try_effect(window_manager, Effect::HideStackbar(handle));
                log::debug!(
                    "🔽 Tiled window {:?} minimized; removed from the layout",
                    handle
                );
            }
        }
        self.apply_changes(window_manager, changes);
        self.reevaluate_dynamic_rules(window_manager, monitor_manager, handle)?;
        Ok(())
    }

    /// A window came back from being minimized.
    fn on_window_restored_event(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        log::debug!("🔼 Window restored (via event)");
        // A window of a workspace brought back from the taskbar after it
        // was minimized is one the person works with: the desktop is not
        // shown any more (and the window is not put away as it comes).
        let ours = monitor_manager.find_window(handle).is_some()
            || self.window_state.get(handle).minimized;
        if self.desktop_shown() && ours {
            self.end_show_desktop(
                window_manager,
                monitor_manager,
                None,
                false,
                desktop::DesktopEnds::Focus,
            );
        }
        self.on_window_restored(window_manager, monitor_manager, handle)?;
        Ok(())
    }

    /// The application hid a window itself.
    fn on_window_unmapped(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        if !queries(window_manager).hidden_by_app(handle) {
            return Ok(());
        }
        // The app hid its own window (e.g. minimize to tray). It stops
        // being managed and leaves the layout; when the app shows it
        // again, the show event adopts it like a new window.
        let mut changes = Changes::default();
        let left = lifecycle::unmapped(
            &mut World {
                outputs: monitor_manager,
                windows: &mut self.window_state,
            },
            handle,
            &mut changes,
        );
        if left.is_some() {
            log::debug!(
                "Window {:?} was hidden by its app; removing it from the layout",
                handle
            );
            try_effect(
                window_manager,
                Effect::Border {
                    id: handle,
                    change: BorderChange::Visible(false),
                },
            );
            try_effect(window_manager, Effect::HideStackbar(handle));
        }
        self.apply_changes(window_manager, changes);
        Ok(())
    }

    /// A window's title or other facts changed.
    fn on_window_metadata_changed(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        log::trace!("Window metadata changed for {:?}", handle);
        self.reevaluate_dynamic_rules(window_manager, monitor_manager, handle)?;
        // A title change must refresh the stackbar tab text when the
        // window lives in a group.
        self.refresh_stackbar_titles(window_manager, monitor_manager, handle);
        Ok(())
    }
}
