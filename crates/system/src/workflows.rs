//! Saving a workflow: what the windows of the workspace in use were
//! started as, and where they stand (`gevrek_model::workflow`).

use crate::{beacon, processes};
use gevrek_model::geometry::Rect;
use gevrek_model::settings::LaunchProfile;
use gevrek_model::workflow::{is_name, Workflow, WorkflowWindow};
use serde_json::Value;

/// The workspace in use as a workflow, out of the window manager's state.
/// Beside it what could not be noted, in words.
pub fn noted(state: &Value, name: &str) -> Result<(Workflow, Vec<String>), String> {
    if !is_name(name) {
        return Err(format!("{name:?} cannot be a workflow's name"));
    }
    let terminal = state["monitors"].as_array().is_some_and(|monitors| {
        let of_beacon = |window: &Value| is_beacon(window["app_id"].as_str().unwrap_or(""));
        monitors.iter().any(|monitor| {
            let windows = monitor["workspace"]["detailed_windows"].as_array();
            windows.is_some_and(|windows| windows.iter().any(of_beacon))
        })
    });
    let sessions = terminal
        .then(beacon::state_now)
        .flatten()
        .unwrap_or_default();
    let (workflow, left) = noted_with(state, name, processes::started_as, &sessions)?;
    if workflow.windows.is_empty() {
        return Err(match left.is_empty() {
            true => "There is no window on this workspace".to_string(),
            false => left.join("; "),
        });
    }
    Ok((workflow, left))
}

fn is_beacon(app: &str) -> bool {
    app.eq_ignore_ascii_case("beacon")
}

fn noted_with(
    state: &Value,
    name: &str,
    started_as: impl Fn(u32) -> Option<LaunchProfile>,
    sessions: &beacon::State,
) -> Result<(Workflow, Vec<String>), String> {
    let monitor = state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|monitor| monitor["is_focused"] == true)
        .ok_or("The window manager does not say which display is in use")?;
    let workspace = &monitor["workspace"];
    let layout = workspace["layout_type"]
        .as_str()
        .and_then(|layout| serde_json::from_value(Value::from(layout)).ok());
    let number = |value: &Value| value.as_f64().unwrap_or(0.0) as i32;
    let corner = &monitor["work_position"];
    let (left_edge, top_edge) = (number(&corner["x"]), number(&corner["y"]));
    let on_canvas = |id: u64| {
        let windows = workspace["canvas"]["windows"].as_array()?;
        let place = windows.iter().find(|one| one["window_id"] == id)?;
        Some(Rect::new(
            number(&place["x"]),
            number(&place["y"]),
            number(&place["width"]),
            number(&place["height"]),
        ))
    };
    let (mut windows, mut left) = (Vec::new(), Vec::new());
    for window in workspace["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if window["is_border_window"] == true {
            continue;
        }
        let text = |name: &str| window[name].as_str().unwrap_or("").to_string();
        let app = text("app_id");
        let shown = match text("title") {
            title if title.is_empty() => app.clone(),
            title => title,
        };
        let process = window["pid"].as_u64().filter(|pid| *pid != 0);
        // (These two have the windows of others, or folders that no
        // command line names.)
        let of_the_system = ["explorer", "applicationframehost"]
            .iter()
            .any(|one| cfg!(windows) && app.eq_ignore_ascii_case(one));
        let launch = process
            .filter(|_| !of_the_system)
            .and_then(|pid| started_as(pid as u32));
        let Some(launch) = launch else {
            left.push(format!("It is not known how {shown} was started"));
            continue;
        };
        let session = process.filter(|_| is_beacon(&app)).and_then(|pid| {
            let shows = |session: &&beacon::Session| session.pids.contains(&(pid as u32));
            sessions.sessions.iter().find(shows)
        });
        let floating = window["is_floating"] == true;
        let place = if floating {
            let (position, size) = (&window["position"], &window["size"]);
            Some(Rect::new(
                number(&position["x"]) - left_edge,
                number(&position["y"]) - top_edge,
                number(&size["width"]),
                number(&size["height"]),
            ))
        } else {
            window["window_id"].as_u64().and_then(on_canvas)
        };
        let group = window["group"].as_u64().filter(|group| *group != 0);
        windows.push(WorkflowWindow {
            group: group.map(|group| group as u32),
            in_front: group.is_some() && window["group_front"] == true,
            app,
            launch,
            session: session.map(|session| session.name.clone()),
            floating,
            place,
            ..Default::default()
        });
    }
    let workflow = Workflow {
        name: name.to_string(),
        layout,
        windows,
        extra: Default::default(),
    };
    Ok((workflow, left))
}

/// A workflow as it can be opened now: a session of beacon's that a window
/// shows already is left where it is. Beside it those sessions.
pub fn ready(mut workflow: Workflow) -> (Workflow, Vec<String>) {
    if workflow.windows.iter().all(|one| one.session.is_none()) {
        return (workflow, Vec::new());
    }
    let shown: Vec<String> = beacon::state_now()
        .unwrap_or_default()
        .sessions
        .into_iter()
        .filter(|session| !session.pids.is_empty())
        .map(|session| session.name)
        .collect();
    let left = without_shown(&mut workflow, &shown);
    (workflow, left)
}

fn without_shown(workflow: &mut Workflow, shown: &[String]) -> Vec<String> {
    let mut left = Vec::new();
    workflow.windows.retain(|window| match &window.session {
        Some(session) if shown.contains(session) => {
            left.push(session.clone());
            false
        }
        _ => true,
    });
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_workspace_is_noted_with_its_programs_places_and_sessions() {
        let window = |id: u64, app: &str, pid: u32, floating: bool| {
            json!({"window_id": id, "app_id": app, "title": format!("{app} {id}"), "pid": pid,
                "is_floating": floating, "position": {"x": 150.0, "y": 90.0},
                "size": {"width": 400, "height": 300}})
        };
        let grouped = |mut window: Value, front: bool| {
            window["group"] = json!(1);
            window["group_front"] = json!(front);
            window
        };
        let state = json!({"monitors": [
            {"is_focused": false, "workspace": {"detailed_windows": [window(9, "other", 9, false)]}},
            {"is_focused": true, "work_position": {"x": 100.0, "y": 40.0},
             "workspace": {"layout_type": "Space",
                "canvas": {"windows": [
                    {"window_id": 2, "x": 900, "y": -20, "width": 700, "height": 500}]},
                "detailed_windows": [
                    window(1, "beacon", 11, true),
                    grouped(window(2, "kitty", 12, false), true),
                    grouped(window(3, "beacon", 13, false), false),
                    window(4, "secret", 14, false),
                    window(5, "nobody", 0, false),
                    {"window_id": 6, "is_border_window": true}]}}]});
        let started_as = |pid: u32| {
            (pid != 14).then(|| LaunchProfile {
                program: format!("/bin/{pid}"),
                args: vec!["-x".to_string()],
                working_directory: Some("/src".to_string()),
                ..Default::default()
            })
        };
        let sessions = beacon::State {
            sessions: vec![beacon::Session {
                name: "work".to_string(),
                pids: vec![11, 12],
            }],
            ..Default::default()
        };
        let (found, left) = noted_with(&state, "site", started_as, &sessions).unwrap();
        assert_eq!(found.layout, Some(gevrek_model::layout::LayoutType::Space));
        let seen: Vec<_> = found
            .windows
            .iter()
            .map(|one| (one.app.as_str(), one.session.as_deref(), one.floating))
            .collect();
        assert_eq!(
            seen,
            [
                ("beacon", Some("work"), true),
                ("kitty", None, false),
                ("beacon", None, false)
            ]
        );
        let tabs: Vec<_> = found
            .windows
            .iter()
            .map(|one| (one.group, one.in_front))
            .collect();
        assert_eq!(tabs, [(None, false), (Some(1), true), (Some(1), false)]);
        assert_eq!(found.windows[0].place, Some(Rect::new(50, 50, 400, 300)));
        assert_eq!(found.windows[1].place, Some(Rect::new(900, -20, 700, 500)));
        assert_eq!(found.windows[2].place, None);
        assert_eq!(found.windows[0].started().args, ["--session", "work"]);
        assert_eq!(found.windows[1].started().args, ["-x"]);
        assert_eq!(left.len(), 2, "{left:?}");

        let mut opened = found.clone();
        assert!(without_shown(&mut opened, &["else".to_string()]).is_empty());
        assert_eq!(without_shown(&mut opened, &["work".to_string()]), ["work"]);
        assert_eq!(opened.windows.len(), 2);
        assert!(noted(&state, "../x").is_err());
        assert!(noted_with(&json!({}), "x", started_as, &sessions).is_err());
    }
}
