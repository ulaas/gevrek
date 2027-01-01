//! What the window manager says, as the panel has it.

use super::*;

/// One workspace as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// What the workspace is known by to the window manager (what a
    /// command names it by). It stays when the workspace is renamed.
    pub name: String,
    /// What stands on its button: its title, or its name where it has
    /// none (its number where that is only a placeholder).
    pub label: String,
    /// The configuration has it for this display (one it has not is
    /// there for the moment, and goes when it is left empty).
    pub configured: bool,
    /// It is the one the display shows.
    pub shown: bool,
    pub windows: usize,
    /// A window of it asks for attention.
    pub urgent: bool,
}

/// One window of the shown workspace, as the taskbar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub class: String,
    /// What its picture is looked for by: the one its program gave the
    /// window itself (a name, or a file's path), else the program's own
    /// (see [`task_icon`]). Empty: no picture, the words alone.
    pub icon: String,
    /// It is the one its workspace gives the keyboard to.
    pub focused: bool,
    /// Its workspace is the one the display shows.
    pub shown: bool,
    /// The person minimized it: its button is drawn apart from the
    /// others (`task_look`), and a press brings it back.
    pub minimized: bool,
    /// It floats (is not in the layout): only such a window can be kept
    /// on top.
    pub floating: bool,
    /// It is kept above the other windows (always on top): its button
    /// has a sign of that in its corner.
    pub on_top: bool,
    /// It asks for attention (its program wants the person to look): its
    /// button bounces, then glows, until it has the keyboard.
    pub urgent: bool,
    /// What it says of the program it belongs to (to find its pin).
    pub facts: gevrek_system::pins::Facts,
    /// The installed program it belongs to, by id, where the shell found
    /// one (see `crate::pins`); empty otherwise.
    pub app: String,
}

/// What the panel of one display shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub tabs: Vec<Tab>,
    pub layout: String,
    /// The shown workspace does not tile its windows.
    pub floating: bool,
    /// The title of the focused window on the shown workspace.
    pub title: String,
    /// The display has the keyboard's window.
    pub focused: bool,
    /// The display, as the window manager and the configuration name it.
    pub place: gevrek_model::settings::DisplayRef,
    /// The windows of the shown workspace, in the order the state has
    /// them (the taskbar's buttons).
    pub tasks: Vec<Task>,
    /// The windows of every workspace of the display, workspace by
    /// workspace (the taskbar's buttons where it is set to show all).
    pub all_tasks: Vec<Task>,
    /// The canvas of the shown workspace, where it is a space.
    pub map: Option<crate::canvas_map::CanvasMap>,
    /// The panel stands beside the display's notch: where the camera's
    /// housing begins and ends along it, in points. Nothing stands there.
    pub camera: Option<(f32, f32)>,
}

/// The notch of a display (its camera's housing), in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Notch {
    /// How high the room beside it is.
    pub height: u32,
    /// Where it begins and ends, from the display's left.
    pub from: f32,
    pub to: f32,
}

/// The notch of this display of the state (none: it has none, or its
/// picture begins below it).
pub fn notch_of(monitor: &Value) -> Option<Notch> {
    let notch = &monitor["notch"];
    let scale = monitor["scale"]
        .as_f64()
        .filter(|scale| scale.is_finite() && *scale >= 0.5)
        .unwrap_or(1.0);
    let points = |key: &str| Some(notch[key].as_f64()? / scale);
    let (height, left) = (points("height")?, points("left").unwrap_or(0.0));
    let width = points("width").unwrap_or(0.0);
    (height > 0.0).then(|| Notch {
        height: height.ceil() as u32,
        from: left as f32,
        to: (left + width) as f32,
    })
}

/// How far from a display's left the panel `id` begins: the panels down
/// that side which come before it keep their room.
pub fn begins_at<'a>(panels: impl IntoIterator<Item = &'a PanelProfile>, id: &str) -> f32 {
    panels
        .into_iter()
        .take_while(|panel| panel.id != id)
        .filter(|panel| panel.edge == PanelEdge::Left)
        .map(|panel| panel.reserved() as f32)
        .sum()
}

/// Something the window manager has to tell its user.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// What the window manager knows it by: the same for as long as the
    /// notice holds, so that it is told once.
    pub id: String,
    pub title: String,
    pub text: String,
}

/// The name a workspace is shown by: its own, unless that is only a
/// placeholder (`Workspace 4`, or none at all), then its number.
pub fn tab_label(name: &str, index: usize) -> String {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("workspace") {
        (index + 1).to_string()
    } else if let Some(number) = name
        .strip_prefix("Workspace ")
        .filter(|rest| !rest.is_empty() && rest.chars().all(|letter| letter.is_ascii_digit()))
    {
        number.to_string()
    } else {
        name.to_string()
    }
}

/// The name a display has in the window manager's state: its connector
/// where it has one (Linux), else its name (`Monitor ACM2702 (2)`).
pub fn name_of(monitor: &Value) -> Option<&str> {
    monitor["connector"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| monitor["name"].as_str())
        .filter(|name| !name.is_empty())
}

/// Read a display's part of the window manager's state. `None` when the
/// display is not in it.
///
/// The display is the one with that connector; only where none has it,
/// the one of that name. (Asked for both at once, the first display of
/// the state that answered to either was taken: a display named as
/// another's connector is would have had that other's panel.)
pub fn view(state: &Value, output: &str) -> Option<View> {
    let (index, monitor) = monitor_of(state, output)?;
    Some(view_at(monitor, Some(index)))
}

/// The display of the state that `output` means, and its place among
/// the displays: by its connector before any name.
pub fn monitor_of<'a>(state: &'a Value, output: &str) -> Option<(usize, &'a Value)> {
    let monitors = state["monitors"].as_array()?;
    let by = |key: &str| {
        monitors
            .iter()
            .enumerate()
            .find(|(_, monitor)| monitor[key].as_str() == Some(output))
    };
    by("connector").or_else(|| by("name"))
}

/// The keyboard layout in use, as the state tells it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyboardLayout {
    pub short: String,
    pub name: String,
    pub index: u32,
    pub count: u32,
}

/// The keyboard layout the state names, if it names one.
pub fn keyboard_layout(state: &Value) -> Option<KeyboardLayout> {
    let told = state.get("keyboard_layout")?;
    let short = told["short"].as_str()?.to_string();
    Some(KeyboardLayout {
        name: told["name"].as_str().unwrap_or(&short).to_string(),
        short,
        index: told["index"].as_u64().unwrap_or(0) as u32,
        count: told["count"].as_u64().unwrap_or(1) as u32,
    })
}

/// The command that goes to the next keyboard layout, or the one before.
pub fn switch_keyboard_layout(next: bool) -> String {
    serde_json::json!({"command": "keyboard_layout", "target": {"kind": if next { "next" } else { "previous" }}})
        .to_string()
}

/// The windows of one workspace of the state, as the taskbar's buttons.
pub(super) fn tasks_of(workspace: &Value, shown: bool) -> Vec<Task> {
    workspace["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|window| !window["is_border_window"].as_bool().unwrap_or(false))
        .filter_map(|window| {
            let said = |key: &str| window[key].as_str().unwrap_or_default();
            Some(Task {
                id: window["window_id"].as_u64()?,
                title: window["title"].as_str().unwrap_or_default().to_string(),
                class: window["class"].as_str().unwrap_or_default().to_string(),
                icon: task_icon(said("icon"), said("app_id"), said("class"), said("exe")),
                focused: window["is_focused"].as_bool().unwrap_or(false),
                shown,
                minimized: window["is_minimized"].as_bool().unwrap_or(false),
                floating: window["is_floating"].as_bool().unwrap_or(false),
                on_top: window["is_always_on_top"].as_bool().unwrap_or(false),
                urgent: window["is_urgent"].as_bool().unwrap_or(false),
                facts: gevrek_system::pins::Facts::of_window(window),
                app: String::new(),
            })
        })
        .collect()
}

/// What the panel of this display of the state shows.
pub fn view_of(monitor: &Value) -> View {
    view_at(monitor, None)
}

/// A display of the state, as a configuration can name it: by the names
/// the window manager knows it by, its place among the displays, and
/// whether it is the primary one.
pub fn place_of(monitor: &Value, index: Option<usize>) -> gevrek_model::settings::DisplayRef {
    gevrek_model::settings::DisplayRef::of_state(monitor, index)
}

/// What the panel of this display of the state shows; `index` is the
/// display's place among the state's displays.
pub fn view_at(monitor: &Value, index: Option<usize>) -> View {
    let shown_id = &monitor["workspace"]["id"];
    let mut found = View {
        focused: monitor["is_focused"].as_bool().unwrap_or(false),
        place: place_of(monitor, index),
        ..Default::default()
    };
    let workspaces = monitor["workspaces"].as_array().into_iter().flatten();
    for (index, workspace) in workspaces.enumerate() {
        let shown = &workspace["id"] == shown_id;
        let listed = workspace["detailed_windows"].as_array().map_or(0, Vec::len);
        // Where only the number is told (a workspace that is not shown).
        let counted = workspace["total_windows"].as_u64().unwrap_or(0) as usize;
        let name = workspace["name"].as_str().unwrap_or("?").to_string();
        // (What is shown of it: its title. A window manager that tells
        // none tells the name.)
        let title = workspace["title"]
            .as_str()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or(&name);
        let tasks = tasks_of(workspace, shown);
        found.tabs.push(Tab {
            label: tab_label(title, index),
            configured: workspace["configured"].as_bool().unwrap_or(false),
            name,
            shown,
            windows: listed.max(counted),
            urgent: tasks.iter().any(|task| task.urgent),
        });
        found.all_tasks.extend(tasks);
        if shown {
            found.layout = workspace["layout_type"].as_str().unwrap_or("").to_string();
            found.floating = workspace["tiling_enabled"].as_bool() == Some(false);
            let focused_of = |list: &Value| {
                list.as_array()
                    .into_iter()
                    .flatten()
                    .find(|window| window["is_focused"].as_bool().unwrap_or(false))
                    .and_then(|window| window["title"].as_str())
                    .map(str::to_string)
            };
            found.map = crate::canvas_map::of(workspace);
            found.tasks = tasks_of(workspace, true);
            found.title = focused_of(&workspace["detailed_windows"])
                .or_else(|| focused_of(&workspace["windows"]))
                .unwrap_or_default();
        }
    }
    found
}

/// What the window manager has to tell, from its state.
pub fn notices(state: &Value) -> Vec<Notice> {
    state["notices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|notice| Notice {
            id: notice["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .or(notice["title"].as_str())
                .unwrap_or("")
                .to_string(),
            title: notice["title"].as_str().unwrap_or("").to_string(),
            text: notice["text"].as_str().unwrap_or("").to_string(),
        })
        .collect()
}

/// The accent the desktop has now where it is not the configuration's
/// own (the wallpaper's colour), by the window manager's state.
pub fn accent(state: &Value) -> Option<(u8, u8, u8)> {
    let colour = u32::try_from(state["accent_rgb"].as_u64()?).ok()?;
    Some(((colour >> 16) as u8, (colour >> 8) as u8, colour as u8))
}

/// The notices that were not there the last time: each is told once when
/// it arises, however often the state is asked for while it holds. One
/// that went and comes back has arisen again. `told` is what was there
/// the last time, and is brought up to now.
pub fn arisen(notices: &[Notice], told: &mut std::collections::HashSet<String>) -> Vec<Notice> {
    let new = notices
        .iter()
        .filter(|notice| !told.contains(&notice.id))
        .cloned()
        .collect();
    *told = notices.iter().map(|notice| notice.id.clone()).collect();
    new
}

/// The set of keys that is in use, when it is not the usual one.
pub fn mode(state: &Value) -> &str {
    match state["active_binding_submap"].as_str() {
        Some(mode) if !mode.is_empty() && mode != "default" => mode,
        _ => "",
    }
}

/// The windows the window manager's state lists, by the ids it gave them.
pub fn windows(state: &Value) -> std::collections::HashSet<u64> {
    let mut found = std::collections::HashSet::new();
    for monitor in state["monitors"].as_array().into_iter().flatten() {
        for workspace in monitor["workspaces"].as_array().into_iter().flatten() {
            for list in [&workspace["windows"], &workspace["detailed_windows"]] {
                for window in list.as_array().into_iter().flatten() {
                    if let Some(id) = window["window_id"].as_u64() {
                        found.insert(id);
                    }
                }
            }
        }
    }
    found
}

/// Whether an event is a reason to ask for the state: it is of a kind
/// that can change what a panel shows ([`follows`]), and where it tells
/// that a window went or changed, the window is one the state had.
///
/// On Windows the window manager tells of every window of the desktop
/// that closes, the ones it never had among them (a tooltip, a menu):
/// several a second on a desktop nobody touches. A panel has nothing of
/// those to forget.
pub fn concerns(kind: &str, window: Option<u64>, known: &std::collections::HashSet<u64>) -> bool {
    follows(kind)
        && match kind {
            "window.destroyed"
            | "window.minimized"
            | "window.unmapped"
            | "window.metadata_changed" => window.is_none_or(|id| known.contains(&id)),
            _ => true,
        }
}

/// Whether this system's shell can do what a module is for. One that
/// cannot is not drawn: a button that does nothing would be a lie.
///
/// Every module this version knows has what it opens on both systems
/// (on Windows the bell is for gevrek's own notifications: the system
/// keeps its own in its own centre); one it does not know is left out.
pub fn works_here(module: &PanelModule) -> bool {
    // (A copy works where what it is a copy of does.)
    let kind = module.kind();
    // The keyboard's layout is the window manager's to tell and to change
    // on Linux alone: on Windows the system has its own sign for it. (It
    // counted as working there, drew nothing, and was not among what the
    // shell says it leaves out.)
    if cfg!(windows) && matches!(kind, PanelModule::Keyboard) {
        return false;
    }
    // (Neither the remote desktop nor its windows are on macOS.)
    if cfg!(target_os = "macos") && matches!(kind, PanelModule::RemoteWindows) {
        return false;
    }
    !matches!(kind, PanelModule::Other(_))
}

/// The modules of a panel that are left out on this system, each once,
/// in the order they stand: to say so where the user can read it.
pub fn left_out(bars: &[PanelProfile]) -> Vec<PanelModule> {
    let mut found: Vec<PanelModule> = Vec::new();
    for bar in bars.iter().filter(|bar| bar.enabled) {
        for module in bar.left.iter().chain(&bar.centre).chain(&bar.right) {
            if !works_here(module) && !found.contains(module) {
                found.push(module.clone());
            }
        }
    }
    found
}

/// How far a wheel's event turns it, in notches: away from the user is
/// more than nothing. A touchpad sends points, forty to a notch.
pub fn notches(unit: egui::MouseWheelUnit, turned: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Point => turned / 40.0,
        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => turned,
    }
}

/// Take the whole notches out of what a wheel has turned so far (parts of
/// one are kept for the next time): the workspaces to go on by, where
/// turning towards the user goes to the next one.
pub fn steps(turned: &mut f32) -> i32 {
    let whole = turned.trunc();
    *turned -= whole;
    -(whole as i32)
}

/// The workspace that is `steps` after the one shown (before it, when
/// negative), by its place among the tabs; round the end, as the window
/// manager's own next and previous go. `None` when that is the one shown.
pub fn wheel_to(view: &View, steps: i32) -> Option<usize> {
    let count = view.tabs.len() as i32;
    let now = view.tabs.iter().position(|tab| tab.shown)? as i32;
    let then = (now + steps).rem_euclid(count);
    (then != now).then_some(then as usize)
}

/// How long the wheel counts on from the workspace it last asked for
/// while the window manager has not yet told that it is shown.
pub(super) const HEADING_HOLDS: std::time::Duration = std::time::Duration::from_millis(600);

/// What the wheel has done over one panel.
#[derive(Debug, Default)]
pub struct Wheel {
    /// Turned and not yet counted: the part of a notch.
    pub(super) turned: f32,
    /// The workspace last asked for, by its place, and when. The panel
    /// hears of the switch a moment later; a wheel turned fast counts on
    /// from here, not from the workspace the panel was last told of.
    pub(super) heading: Option<(usize, std::time::Instant)>,
}

impl Wheel {
    /// The wheel was turned by `turned` notches: the whole notches it came
    /// to (towards the user: more), the rest kept for the next turn.
    pub fn steps(&mut self, turned: f32) -> i32 {
        self.turned += turned;
        steps(&mut self.turned)
    }

    /// The wheel was turned by `turned` notches at `now`: the workspace to
    /// ask for, by its place among the tabs, if any.
    pub fn turn(&mut self, view: &View, turned: f32, now: std::time::Instant) -> Option<usize> {
        self.turned += turned;
        let steps = steps(&mut self.turned);
        let count = view.tabs.len() as i32;
        let shown = view.tabs.iter().position(|tab| tab.shown)?;
        let from = match self.heading {
            Some((index, since))
                if index < view.tabs.len()
                    && now.saturating_duration_since(since) < HEADING_HOLDS =>
            {
                index
            }
            _ => shown,
        };
        if steps == 0 {
            return None;
        }
        let then = (from as i32 + steps).rem_euclid(count) as usize;
        if then == from {
            return None;
        }
        self.heading = Some((then, now));
        Some(then)
    }
}
