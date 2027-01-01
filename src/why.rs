//! `gevrek why`: why a window is not to be seen, out of what the window
//! manager publishes.

use serde_json::Value;

/// A window, and what there is to say of it: each a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Why {
    pub window: String,
    pub lines: Vec<String>,
}

fn text<'a>(of: &'a Value, key: &str) -> &'a str {
    of[key].as_str().unwrap_or_default()
}

fn all<'a>(of: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    of[key].as_array().into_iter().flatten()
}

/// Left, top, right, bottom.
fn place(at: &Value, size: &Value) -> Option<(i64, i64, i64, i64)> {
    // (A place is published with a fraction, a size without.)
    let whole = |of: &Value| of.as_f64().map(|number| number.round() as i64);
    let (x, y) = (whole(&at["x"])?, whole(&at["y"])?);
    Some((
        x,
        y,
        x + whole(&size["width"])?,
        y + whole(&size["height"])?,
    ))
}

fn place_of(window: &Value) -> Option<(i64, i64, i64, i64)> {
    place(&window["position"], &window["size"])
}

/// What a workspace is called, and what commands know it by.
fn called(workspace: &Value) -> String {
    match (text(workspace, "title"), text(workspace, "name")) {
        ("", name) => name.to_string(),
        (title, name) if title == name => name.to_string(),
        (title, name) => format!("{title} ({name})"),
    }
}

/// Of every window with `asked` in its title, its class or its program's
/// name, or with that number: why it is not to be seen, or where it is.
pub fn of(state: &Value, asked: &str) -> Vec<Why> {
    let words = asked.trim().to_lowercase();
    let mut found = Vec::new();
    for display in all(state, "monitors") {
        for workspace in all(display, "workspaces") {
            for window in all(workspace, "detailed_windows") {
                if window["is_border_window"] == true || !is_meant(window, &words) {
                    continue;
                }
                found.push(Why {
                    window: format!(
                        "{} [{}]",
                        text(window, "title"),
                        window["window_id"].as_u64().unwrap_or(0)
                    ),
                    lines: lines(state, display, workspace, window),
                });
            }
        }
    }
    // A scratchpad out of sight is on no workspace.
    for pad in all(state, "scratchpads") {
        let id = text(pad, "id");
        let number = pad["window_id"].as_u64();
        let is_meant = !id.is_empty() && id.to_lowercase().contains(&words)
            || number.is_some_and(|number| number.to_string() == words);
        if pad["visible"] == true || !is_meant {
            continue;
        }
        let why = match (pad["enabled"] == true, number) {
            (false, _) => "It is switched off in the configuration".to_string(),
            (true, None) if pad["pending_spawn"] == true => {
                "Its program was started, and has no window yet".to_string()
            }
            (true, None) => "Its program does not run; calling it starts it".to_string(),
            (true, Some(_)) => "It is put away; its key calls it".to_string(),
        };
        found.push(Why {
            window: format!("The scratchpad {id}"),
            lines: vec![why],
        });
    }
    found
}

fn is_meant(window: &Value, words: &str) -> bool {
    let number = window["window_id"].as_u64();
    number.is_some_and(|number| number.to_string() == words)
        || ["title", "class", "exe", "app_id"]
            .iter()
            .any(|key| text(window, key).to_lowercase().contains(words))
}

fn lines(state: &Value, display: &Value, workspace: &Value, window: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    let shown = &display["workspace"];
    let is_shown = shown["id"] == workspace["id"];
    if !is_shown {
        lines.push(format!(
            "Its workspace {} is not the one in view on {}, which shows {}",
            called(workspace),
            text(display, "name"),
            called(shown)
        ));
    }
    if window["is_minimized"] == true {
        lines.push("It is minimized".to_string());
    }
    if window["effective_opacity"] == 0 {
        lines.push("It is drawn with an opacity of 0: nothing of it is seen".to_string());
    }
    let own = place_of(window);
    if let Some(own) = own {
        let on_a_display = all(state, "monitors")
            .filter_map(|display| place(&display["work_position"], &display["work_size"]))
            .any(|(left, top, right, bottom)| {
                own.0 < right && left < own.2 && own.1 < bottom && top < own.3
            });
        if !on_a_display {
            // (In a space, or in a strip of columns: beside the view.)
            let (x, y) = (own.0, own.1);
            lines.push(format!("It lies beside every display, at {x}, {y}"));
        }
        let over = all(workspace, "detailed_windows").find(|other| {
            other["window_id"] != window["window_id"]
                && other["is_border_window"] != true
                && other["is_minimized"] != true
                && (other["is_focused"] == true || other["is_always_on_top"] == true)
                && place_of(other).is_some_and(|(left, top, right, bottom)| {
                    left <= own.0 && top <= own.1 && own.2 <= right && own.3 <= bottom
                })
        });
        if let Some(over) = over.filter(|_| is_shown && window["is_focused"] != true) {
            lines.push(format!("It lies under {}", text(over, "title")));
        }
    }
    let is_hidden = !lines.is_empty();
    if !is_hidden {
        let (x, y, ..) = own.unwrap_or_default();
        lines.push(format!(
            "It is to be seen: on {}, on the workspace {}, at {x}, {y}",
            text(display, "name"),
            called(workspace)
        ));
    }
    // What put it there, where a rule did.
    let rules: Vec<&str> = all(window, "matched_rules")
        .filter_map(Value::as_str)
        .collect();
    if !rules.is_empty() {
        let effects: Vec<&str> = all(window, "effective_rule_effects")
            .filter_map(Value::as_str)
            .collect();
        lines.push(match effects.is_empty() {
            true => format!("Rules for it: {}", rules.join(", ")),
            false => format!(
                "Rules for it: {} ({})",
                rules.join(", "),
                effects.join(", ")
            ),
        });
    }
    if window["is_managed"] == false {
        lines.push("A rule says that gevrek leaves it alone".to_string());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use gevrek_protocol::proto;

    // (Of what is really published: written out by hand, this had places
    // of another kind than the window manager's.)
    fn window(id: u64, title: &str, at: (f32, f32)) -> proto::DetailedWindowInfo {
        proto::DetailedWindowInfo {
            window_id: id,
            title: title.to_string(),
            class: "c".to_string(),
            exe: "e.exe".to_string(),
            position: Some(proto::Position { x: at.0, y: at.1 }),
            size: Some(proto::Size {
                width: 400,
                height: 300,
            }),
            is_managed: true,
            effective_opacity: 255,
            ..Default::default()
        }
    }

    fn workspace(
        id: u32,
        title: &str,
        windows: Vec<proto::DetailedWindowInfo>,
    ) -> proto::WorkspaceOverlayData {
        proto::WorkspaceOverlayData {
            id,
            name: id.to_string(),
            title: title.to_string(),
            detailed_windows: windows,
            ..Default::default()
        }
    }

    fn state() -> Value {
        let mut editor = window(10, "Editor", (0.0, 0.0));
        editor.is_focused = true;
        let mut away = window(12, "Away", (5000.0, 0.0));
        away.matched_rules = vec!["Left alone".to_string()];
        away.is_managed = false;
        let mut small = window(13, "Small", (0.0, 0.0));
        small.is_minimized = true;
        let one = workspace(
            1,
            "Work",
            vec![editor, window(11, "Under it", (0.0, 0.0)), away, small],
        );
        let two = workspace(2, "2", vec![window(20, "Mail", (500.0, 0.0))]);
        serde_json::to_value(proto::OverlayDataResponse {
            monitors: vec![proto::MonitorOverlayData {
                name: "DP-1".to_string(),
                work_position: Some(proto::Position { x: 0.0, y: 0.0 }),
                work_size: Some(proto::Size {
                    width: 1920,
                    height: 1080,
                }),
                workspace: Some(one.clone()),
                workspaces: vec![one, two],
                ..Default::default()
            }],
            scratchpads: vec![proto::ScratchpadState {
                id: "music".to_string(),
                enabled: true,
                window_id: Some(30),
                ..Default::default()
            }],
            ..Default::default()
        })
        .expect("the state")
    }

    fn said(asked: &str) -> Vec<String> {
        of(&state(), asked)
            .into_iter()
            .flat_map(|why| why.lines)
            .collect()
    }

    #[test]
    fn a_window_says_why_it_is_not_to_be_seen() {
        assert_eq!(
            said("mail"),
            ["Its workspace 2 is not the one in view on DP-1, which shows Work (1)"]
        );
        assert_eq!(said("under"), ["It lies under Editor"]);
        assert_eq!(said("13"), ["It is minimized", "It lies under Editor"]);
        assert_eq!(
            said("away"),
            [
                "It lies beside every display, at 5000, 0",
                "Rules for it: Left alone",
                "A rule says that gevrek leaves it alone"
            ]
        );
        assert_eq!(
            said("editor"),
            ["It is to be seen: on DP-1, on the workspace Work (1), at 0, 0"]
        );
        assert_eq!(said("music"), ["It is put away; its key calls it"]);
        assert!(said("nothing like it").is_empty());
        assert_eq!(of(&state(), "e.exe").len(), 5);
    }
}
