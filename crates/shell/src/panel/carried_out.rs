//! What is asked of the panel, as commands.

use super::*;

/// Ask the player what is asked of it, on a thread of its own (it may take
/// its time).
pub fn tell_player(ask: MediaAsk) {
    let what = match ask {
        MediaAsk::PlayPause => crate::media::Ask::PlayPause,
        MediaAsk::Next => crate::media::Ask::Next,
        MediaAsk::Previous => crate::media::Ask::Previous,
    };
    let _ = std::thread::Builder::new()
        .name("gevrek-panel-media".to_string())
        .spawn(move || {
            crate::media::tell(what);
        });
}

/// What a program plays, muted or heard again (each of the sound server's
/// numbers in turn), on a thread of its own.
pub fn toggle_mute(sounds: Vec<u32>) {
    let _ = std::thread::Builder::new()
        .name("gevrek-panel-mute".to_string())
        .spawn(move || {
            for sound in sounds {
                if !gevrek_system::sound::toggle_stream_mute(sound) {
                    log::debug!("the sound server did not mute {sound}");
                }
            }
        });
}

/// Do what a line of a button's menu does in the shell: `dispatch` sends
/// the window manager a command, `start` starts a program or opens a file
/// as a pin is.
pub fn carry_out_doing(
    doing: Doing,
    mut dispatch: impl FnMut(String),
    start: impl FnOnce(crate::pins::Start),
) {
    match doing {
        Doing::Start(what) => start(what),
        Doing::Media(ask) => tell_player(ask),
        Doing::Mute(sounds) => toggle_mute(sounds),
        Doing::Close(windows) => {
            for window in windows {
                dispatch(close_window(window));
            }
        }
    }
}

/// The order of the taskbar's buttons after one of them was put down on
/// another's place: those of the panel it happened on (`shown`), in
/// their new order, and after them what the order had of other panels.
pub fn order_after(order: &[u64], shown: &[u64], moved: u64, onto: u64) -> Vec<u64> {
    let mut after = reordered(shown, moved, onto);
    after.extend(
        order
            .iter()
            .copied()
            .filter(|window| !shown.contains(window)),
    );
    after
}

/// What is wanted of the thread that looks at the panels' later modules,
/// where it is another than what the thread that runs was started for
/// (`None`: it is the same, and the thread goes on).
pub fn extras_to_watch(
    bars: &[PanelProfile],
    running: Option<&crate::extras::Watch>,
) -> Option<crate::extras::Wanted> {
    let wanted = crate::extras::Wanted::of(bars);
    let same = match running {
        Some(running) => running.wanted() == &wanted,
        None => wanted.is_nothing(),
    };
    (!same).then_some(wanted)
}

/// The command that shows a workspace.
pub fn show_workspace(name: &str) -> String {
    serde_json::json!({"command": "switch_workspace_selector", "selector": {"kind": "name", "value": name}}).to_string()
}

/// The command that shows the workspace of a tab on the tab's display:
/// by the display's name and the workspace's, whichever display has the
/// keyboard and whatever its place among the workspaces has become since
/// the panel was drawn. None for a tab that is not there.
/// The command that brings a window to the middle of this panel's
/// display, floating, or puts it back as it was.
pub fn centre_window(view: &View, window: u64) -> Option<String> {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WindowSelector};
    let display = view.place.name();
    let command = DispatchCommand::ToggleWindowCentered {
        window: WindowSelector::Handle(window as i64),
        target: if display.is_empty() {
            MonitorTarget::Primary
        } else {
            MonitorTarget::Name(display.to_string())
        },
    };
    serde_json::to_string(&command).ok()
}

pub fn show_tab(view: &View, index: usize) -> Option<String> {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let tab = view.tabs.get(index)?;
    let display = view.place.name();
    let command = if display.is_empty() {
        DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Name(tab.name.clone()),
        }
    } else {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Name(tab.name.clone()),
        }
    };
    serde_json::to_string(&command).ok()
}

/// The panel of this id as the configuration has it, where it is on
/// this display (`PanelProfile::is_on`); with no id, the first panel
/// that is on it. `None` where that panel is not on that display. The
/// display is known by several names (what the window manager calls it,
/// its connector): a panel that names it by any of them is on it.
pub fn bar_on<'a>(
    bars: &'a [PanelProfile],
    panel: &str,
    display: &str,
    place: &gevrek_model::settings::DisplayRef,
) -> Option<&'a PanelProfile> {
    let mut place = place.clone();
    if !place.is_called(display) && !display.trim().is_empty() {
        place.names.push(display.trim().to_string());
    }
    bars.iter()
        .filter(|bar| panel.is_empty() || bar.is(panel))
        .find(|bar| bar.is_on(&place))
}

/// The command that shows a workspace of a display by its place among
/// the display's workspaces. On the display with the keyboard that is a
/// switch; on another the display is named, or the workspace of that
/// place on the display with the keyboard would be shown.
///
/// A workspace that has a name is shown by it, on its display: its place
/// among the display's may be another by the time the command is carried
/// out (a workspace before it closed, the configuration put them in
/// another order), its name is not. One without a name by its place.
pub fn show_workspace_at(display: &str, focused: bool, index: usize, name: &str) -> String {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let command = if !name.trim().is_empty() && !display.is_empty() {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Name(name.to_string()),
        }
    } else if focused {
        DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Index(index),
        }
    } else {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Index(index),
        }
    };
    serde_json::to_string(&command).unwrap_or_default()
}

/// The command that gives the workspace with the keyboard a layout.
pub fn set_layout(layout: gevrek_model::layout::LayoutType) -> String {
    serde_json::to_string(&gevrek_model::command::DispatchCommand::SetLayout { layout })
        .unwrap_or_default()
}

/// A layout as the window manager's state names it.
pub fn layout_name(layout: gevrek_model::layout::LayoutType) -> String {
    serde_json::to_value(layout)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// A layout's name as it is read: `MasterStack` is "Master stack".
pub fn layout_label(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut label = String::new();
    for (index, letter) in letters.iter().enumerate() {
        // A word begins at a capital that follows a small letter.
        if index > 0 && letter.is_uppercase() && letters[index - 1].is_lowercase() {
            label.push(' ');
            label.extend(letter.to_lowercase());
        } else {
            label.push(*letter);
        }
    }
    label
}

/// The mark for what the window manager has to tell: `1 notice`.
pub fn notices_label(count: usize) -> String {
    format!("{count} notice{}", if count == 1 { "" } else { "s" })
}

/// The command that gives a window the keyboard. One the person minimized
/// is brought back by it first, to its own workspace, on its display (the
/// window manager does that for a window it is asked to focus).
pub fn go_to_window(id: u64) -> String {
    serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": id}})
        .to_string()
}

/// The same, by the process a window is of.
pub fn go_to_window_of(process: u32) -> String {
    serde_json::json!({"command": "focus_window",
        "selector": {"kind": "process_id", "value": process}})
    .to_string()
}

/// The command that closes a window (the middle button on its button of
/// the taskbar).
pub fn close_window(id: u64) -> String {
    serde_json::json!({"command": "close_window", "selector": {"kind": "handle", "value": id}})
        .to_string()
}
