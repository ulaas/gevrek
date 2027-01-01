//! Saved workflows opened again: their programs are started, and each
//! window that opens is taken to the workspace, and to its place there.

use super::*;
use gevrek_model::workflow::Workflow;

/// How long a program's window is waited for.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// A window of a workflow that is on its way.
pub(super) struct Awaited {
    /// The workspace, by its id.
    workspace: usize,
    process: u32,
    app: String,
    floating: bool,
    place: Option<gevrek_model::geometry::Rect>,
    group: Option<u32>,
    in_front: bool,
    since: std::time::Instant,
    /// The window that came for it. (Where that goes soon, it was a splash
    /// screen, and the next one is the program's.)
    window: Option<WindowHandle>,
}

impl Executor {
    /// Open a workflow: on the workspace of its name, which is made where
    /// there is none. One that has windows already is open: it is shown.
    pub(super) fn open_workflow(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        workflow: Workflow,
    ) -> Result<()> {
        let name = workflow.name.trim().to_string();
        if name.is_empty() {
            anyhow::bail!("A workflow needs a name: its workspace has it");
        }
        let there = monitor_manager
            .get_all_monitors()
            .into_iter()
            .find_map(|monitor| {
                let workspaces = monitor_manager.get_workspaces(monitor.handle)?;
                let index = workspaces
                    .elements()
                    .iter()
                    .position(|workspace| workspace.is_called(&name))?;
                Some((monitor.handle, index))
            });
        let (monitor, index) = match there {
            Some(there) => there,
            None => {
                let monitor = self
                    .active_monitor(window_manager, monitor_manager)
                    .ok_or_else(|| anyhow::anyhow!("Could not determine the active monitor"))?;
                let index = self.create_workspace_for_selector(
                    monitor_manager,
                    monitor,
                    name.clone(),
                    workflow.layout,
                    false,
                )?;
                (monitor, index)
            }
        };
        let workspace = monitor_manager
            .get_workspaces_mut(monitor)
            .and_then(|workspaces| workspaces.get_mut(index))
            .ok_or_else(|| anyhow::anyhow!("The workspace '{name}' is not there"))?;
        let id = workspace.id;
        let open = workspace
            .containers
            .iter()
            .any(|container| !container.windows.is_empty())
            || !workspace.floating_windows.is_empty();
        if let (false, Some(layout)) = (open, workflow.layout) {
            workspace.set_layout(layout);
        }
        self.switch_workspace_on(
            window_manager,
            monitor_manager,
            monitor,
            WorkspaceSelector::Index(index),
        )?;
        self.forget_awaited(window_manager);
        // (Asked for twice in a row, its programs are on their way.)
        let on_its_way = self
            .awaited
            .iter()
            .any(|one| one.workspace == id && one.window.is_none());
        if open || on_its_way {
            log::info!("The workflow '{name}' is open already");
            return Ok(());
        }
        let mut failed = Vec::new();
        for window in &workflow.windows {
            let launch = window.started();
            match window_manager.launch(&launch) {
                Ok(process) => self.awaited.push(Awaited {
                    workspace: id,
                    process,
                    app: window.app.clone(),
                    floating: window.floating,
                    place: window.place,
                    group: window.group,
                    in_front: window.in_front,
                    since: std::time::Instant::now(),
                    window: None,
                }),
                Err(error) => failed.push(format!("'{}': {error}", launch.program)),
            }
        }
        log::info!(
            "Opened the workflow '{name}': {} of {} programs started",
            workflow.windows.len() - failed.len(),
            workflow.windows.len()
        );
        if !failed.is_empty() {
            anyhow::bail!("Could not start {}", failed.join(", "));
        }
        Ok(())
    }

    fn forget_awaited(&mut self, window_manager: &dyn Desktop) {
        // (One whose window stays is kept as long as others of its
        // workspace are on their way: it tells them their places.)
        let waiting: HashSet<usize> = self
            .awaited
            .iter()
            .filter(|one| one.since.elapsed() < PATIENCE)
            .map(|one| one.workspace)
            .collect();
        self.awaited.retain(|one| waiting.contains(&one.workspace));
        for one in &mut self.awaited {
            if one
                .window
                .is_some_and(|window| !queries(window_manager).exists(window))
            {
                one.window = None;
            }
        }
    }

    /// A window has opened: where a workflow waits for it, it is taken to
    /// its workspace and its place there.
    pub(super) fn place_awaited(
        &mut self,
        window_manager: &mut dyn Desktop,
        monitor_manager: &mut MonitorManager,
        handle: WindowHandle,
    ) -> Result<()> {
        if self.awaited.is_empty() {
            return Ok(());
        }
        self.forget_awaited(window_manager);
        // (A dialog, or a window gevrek leaves alone, is not the one.)
        let Some(from) = monitor_manager.find_window(handle) else {
            return Ok(());
        };
        if queries(window_manager).parent(handle).is_some() {
            return Ok(());
        }
        let process = queries(window_manager).pid(handle);
        let app = queries(window_manager).app_id(handle);
        let free = |one: &Awaited| one.window.is_none() && one.since.elapsed() < PATIENCE;
        let found = self
            .awaited
            .iter()
            .position(|one| free(one) && Some(one.process) == process)
            .or_else(|| {
                self.awaited.iter().position(|one| {
                    free(one) && !app.is_empty() && one.app.eq_ignore_ascii_case(&app)
                })
            });
        let Some(at) = found else {
            return Ok(());
        };
        let (workspace_id, floating, place) = {
            let one = &self.awaited[at];
            (one.workspace, one.floating, one.place)
        };
        let to = monitor_manager
            .get_all_monitors()
            .into_iter()
            .find_map(|monitor| {
                monitor_manager
                    .get_workspaces(monitor.handle)?
                    .elements()
                    .iter()
                    .position(|workspace| workspace.id == workspace_id)
                    .map(|index| (monitor.handle, index))
            });
        // (Its workspace was closed meanwhile: the window is one like any.)
        let Some((monitor, index)) = to else {
            self.awaited.retain(|one| one.workspace != workspace_id);
            return Ok(());
        };
        self.awaited[at].window = Some(handle);
        if from != (monitor, index) {
            self.move_window_to_workspace(
                window_manager,
                monitor_manager,
                handle,
                monitor,
                index,
                floating,
            )?;
        }
        // (Under the Floating layout it floats as all there do, until the
        // layout is another.)
        let all_float = monitor_manager
            .get_workspaces(monitor)
            .and_then(|workspaces| workspaces.get(index))
            .is_some_and(|workspace| {
                workspace.layout == crate::layouts::LayoutType::Floating || workspace.float_override
            });
        if !all_float {
            self.set_window_floating(window_manager, monitor_manager, handle, floating)?;
        }
        // Those of the workflow that stand before it, and are here.
        let before: Vec<WindowHandle> = self.awaited[..at]
            .iter()
            .filter(|one| one.workspace == workspace_id)
            .filter_map(|one| one.window)
            .collect();
        let after: Vec<WindowHandle> = self.awaited[at + 1..]
            .iter()
            .filter(|one| one.workspace == workspace_id)
            .filter_map(|one| one.window)
            .collect();
        // Those it shares its place with, as tabs, and all in their order.
        let group = self.awaited[at].group;
        let in_front = self.awaited[at].in_front;
        let tabs: Vec<WindowHandle> = self
            .awaited
            .iter()
            .filter(|one| one.workspace == workspace_id && one.group == group)
            .filter_map(|one| one.window)
            .collect();
        let work_area = monitor_manager.get_adjusted_work_area(monitor, window_manager);
        let Some(workspace) = monitor_manager
            .get_workspaces_mut(monitor)
            .and_then(|workspaces| workspaces.get_mut(index))
        else {
            return Ok(());
        };
        if workspace.floats(handle) {
            if let (Some(place), Some(area)) = (place, work_area) {
                workspace.arrivals.retain(|arrived| *arrived != handle);
                // (The display may be a smaller one than it was.)
                let width = place.width.clamp(1, area.width.max(1));
                let height = place.height.clamp(1, area.height.max(1));
                let rect = gevrek_model::geometry::Rect {
                    x: area.x + place.x.clamp(0, (area.width - width).max(0)),
                    y: area.y + place.y.clamp(0, (area.height - height).max(0)),
                    width,
                    height,
                };
                try_effect(
                    window_manager,
                    Effect::Configure {
                        id: handle,
                        rect,
                        states: WindowStates::default(),
                    },
                );
            }
        } else {
            // (One of them that the person made float meanwhile is none.)
            let beside = tabs
                .iter()
                .find(|tab| group.is_some() && **tab != handle && !workspace.floats(**tab));
            if beside
                .is_some_and(|beside| groups::join(workspace, handle, *beside, in_front, &tabs))
            {
                let seen = workspace
                    .find_container(handle)
                    .and_then(|at| workspace.containers.get(at)?.focused_window());
                if let Some(area) = work_area {
                    self.apply_workspace_layout_and_position(workspace, area, window_manager)?;
                }
                if groups::locate(monitor_manager, handle)?.visible {
                    // (Those behind the tab that is seen are put out of
                    // sight, and the keyboard is not left with one.)
                    let workspace = monitor_manager
                        .get_workspaces(monitor)
                        .and_then(|workspaces| workspaces.get(index));
                    if let Some(workspace) = workspace {
                        self.sync_group_visibility(workspace, window_manager)?;
                    }
                    if window_manager.active_window() == Some(handle) && seen != Some(handle) {
                        effect(window_manager, Effect::Focus(seen))?;
                    }
                }
                self.mark_layout_dirty(monitor);
                return Ok(());
            }
            if let Some(place) =
                place.filter(|_| workspace.layout == crate::layouts::LayoutType::Space)
            {
                workspace.canvas.insert(handle, place);
            }
            let position = |workspace: &crate::workspace::Workspace, window: &WindowHandle| {
                workspace
                    .containers
                    .iter()
                    .position(|container| container.contains_window(*window))
            };
            let now = position(workspace, &handle);
            let last_before = before
                .iter()
                .filter_map(|window| position(workspace, window))
                .max();
            let first_after = after
                .iter()
                .filter_map(|window| position(workspace, window))
                .min();
            let (Some(now), true) = (
                now,
                last_before > now || first_after.is_some_and(|after| Some(after) < now),
            ) else {
                self.mark_layout_dirty(monitor);
                return Ok(());
            };
            // (Before the first of those after it: where it was taken out
            // in front of that one, the place is one less.)
            let to = match (first_after, last_before) {
                (Some(after), _) => after - usize::from(now < after),
                (None, Some(before)) => before + 1 - usize::from(now < before),
                (None, None) => now,
            };
            workspace.move_container(now, to);
        }
        self.mark_layout_dirty(monitor);
        Ok(())
    }
}
