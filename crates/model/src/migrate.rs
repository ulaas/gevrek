//! Bringing a configuration written by an older version to the current
//! layout, on the JSON before it is read into the model. Each step moves
//! from one schema version to the next; a file is never rewritten by
//! loading it, only when the user saves or applies.

use serde_json::Value;

/// Bring `config` (a whole configuration document) to the current schema
/// version. A document that is already current, or that is not shaped like
/// a configuration, is left as it is.
pub fn migrate(config: &mut Value) {
    if config.get("desktop").and_then(Value::as_object).is_none() {
        return;
    }
    let version = config["desktop"]
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some((last, _)) = STEPS.last() {
        if version < u64::from(*last) {
            log::debug!("a configuration of schema {version} is brought to schema {last}");
        }
    }
    // A file that says no version is taken for the oldest. One written
    // by hand today may say none and have the zones of the desktop
    // under `zones`: what has nothing only snap zones have is not
    // theirs, and stays where it is. (It was moved to `snap_zones`, and
    // the desktop's zones were as nobody had set them.)
    let unversioned = config["desktop"].get("schema_version").is_none();
    let own_zones = (unversioned
        && config["desktop"]
            .get("zones")
            .and_then(Value::as_object)
            .is_some_and(|zones| !SNAP_ZONE_KEYS.iter().any(|key| zones.contains_key(*key))))
    .then(|| {
        config["desktop"]
            .as_object_mut()
            .and_then(|desktop| desktop.remove("zones"))
    })
    .flatten();
    // Nor is its `fps` the default gevrek wrote (gevrek writes the version
    // too): somebody chose it, 60 as well.
    let own_fps = unversioned
        .then(|| config.pointer("/desktop/animations/fps").cloned())
        .flatten();
    run_steps(config, version);
    if let (Some(fps), Some(animations)) = (
        own_fps,
        config
            .pointer_mut("/desktop/animations")
            .and_then(Value::as_object_mut),
    ) {
        animations.insert("fps".to_string(), fps);
    }
    if let (Some(zones), Some(desktop)) = (
        own_zones,
        config.get_mut("desktop").and_then(Value::as_object_mut),
    ) {
        desktop.insert("zones".to_string(), zones);
    }
}

fn run_steps(config: &mut Value, version: u64) {
    for (to, step) in STEPS {
        if version < u64::from(*to) {
            step(config);
            if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
                desktop.insert("schema_version".to_string(), Value::from(*to));
            }
        }
    }
}

/// A step takes the whole document (it may move things between `desktop`,
/// `node_graph` and the top level) from the version before to its own.
type Step = fn(&mut Value);

/// Every step, in order, with the schema version it brings a document to.
/// A new schema version adds one line here and its function below; the last
/// one is `DESKTOP_CONFIG_SCHEMA_VERSION` (a test holds them together).
/// Versions before 21 only ever added fields, which read with their
/// defaults, so they need no step.
const STEPS: &[(u32, Step)] = &[
    (21, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_21(desktop);
        }
    }),
    // 22: `desktop.input` is new; a file without it reads with its defaults.
    (22, |_| {}),
    (23, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_23(desktop);
        }
    }),
    // 24: floating windows have a border and glow of their own
    // (`appearance.floating`). A file from before gets the look that goes
    // with its own tiled look, not the one that goes with the defaults.
    (24, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_24(desktop);
        }
    }),
    // 25: a workspace has a name (what names it) and a title (what is
    // shown of it). A display's own entry "in the place of" a workspace
    // that every display has (`also_called`) is an entry for that
    // workspace, by its name, with what it was called as its title.
    (25, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_25(desktop);
        }
    }),
    // 26: the places windows snap to are `desktop.snap_zones`. They were
    // `desktop.zones`, a name that is something else from here on.
    (26, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_26(desktop);
        }
    }),
    // 27: there are panels, `desktop.shell.panels`, each with the
    // displays it is on. There was one, `desktop.shell.panel`, with what
    // was otherwise on single displays written beside it.
    (27, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_27(desktop);
        }
    }),
    // 28: the layout settings of every workspace are `desktop.layouts`;
    // what a workspace says of them itself overrides those. Each
    // workspace said all of them before.
    (28, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_28(desktop);
        }
    }),
    // 29: there are no snap zones. A tiled window dragged onto another
    // tile trades places with the window there (`desktop.tile_swap`); what
    // that uses of the snap zones' settings is kept.
    (29, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_29(desktop);
        }
    }),
    // 30: a panel's groups that folded (`folds`) are groups of modules
    // (`groups`), which stand together on one pill and may fold.
    (30, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_30(desktop);
        }
    }),
    // 31: what moves follows the display unless `animations.fps` is
    // given. It was always written, as 60 where nobody had set it.
    (31, |config| {
        if let Some(desktop) = config.get_mut("desktop").and_then(Value::as_object_mut) {
            to_31(desktop);
        }
    }),
];

/// 30 -> 31: `animations.fps` of 60 goes, and with it the display's own
/// rate is followed. It was the default and written into every file, so it
/// says nothing of what anybody wanted; any other number was chosen, and
/// stays.
fn to_31(desktop: &mut serde_json::Map<String, Value>) {
    if let Some(animations) = desktop.get_mut("animations").and_then(Value::as_object_mut) {
        if animations.get("fps").and_then(Value::as_u64) == Some(60) {
            animations.remove("fps");
        }
    }
}

/// 29 -> 30: a panel's `folds`, lists of the modules that folded into the
/// first of them, become its `groups`: each the same modules, folding
/// (`fold`). They stand on one pill now, where the panel has them. A panel
/// that has `groups` already keeps them, and its `folds` go.
fn to_30(desktop: &mut serde_json::Map<String, Value>) {
    let Some(panels) = desktop
        .get_mut("shell")
        .and_then(|shell| shell.get_mut("panels"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for panel in panels.iter_mut().filter_map(Value::as_object_mut) {
        let Some(folds) = panel.remove("folds") else {
            continue;
        };
        if panel.contains_key("groups") {
            continue;
        }
        let groups: Vec<Value> = folds
            .as_array()
            .into_iter()
            .flatten()
            .filter(|fold| fold.as_array().is_some_and(|names| names.len() >= 2))
            .map(|fold| serde_json::json!({ "modules": fold, "fold": true }))
            .collect();
        if !groups.is_empty() {
            panel.insert("groups".to_string(), Value::Array(groups));
        }
    }
}

/// The commands there were for the snap zones.
const SNAP_ZONE_COMMANDS: [&str; 3] = [
    "snap_active_to_zone",
    "cycle_active_zone_next",
    "cycle_active_zone_previous",
];

/// 28 -> 29: the snap zones are gone: their own rectangles, the same
/// whatever the layout, into which a dropped tiled window was taken out of
/// the layout and floated. What remains is a tiled window trading places
/// with the one whose tile it is dropped on: it is shown as the snap zones'
/// were (`show_preview`, the outlines that were `highlight_zones`, the
/// colour and how solid), on the key they waited for (`activation_modifier`,
/// now `key`), and on or off as they were. Their layouts and the overlap a
/// drop needed are not kept, nor anything that ran their commands (a key,
/// a gesture, a corner: it did nothing any more).
fn to_29(desktop: &mut serde_json::Map<String, Value>) {
    if let Some(snap_zones) = desktop.remove("snap_zones") {
        let behavior = snap_zones
            .get("behavior")
            .and_then(Value::as_object)
            .cloned();
        // (Written by hand already: left as it is.)
        if let (Some(mut behavior), false) = (behavior, desktop.contains_key("tile_swap")) {
            behavior.remove("snap_threshold");
            for (old, new) in [
                ("highlight_zones", "outline_tiles"),
                ("activation_modifier", "key"),
            ] {
                if let Some(value) = behavior.remove(old) {
                    behavior.insert(new.to_string(), value);
                }
            }
            if !behavior.is_empty() {
                desktop.insert("tile_swap".to_string(), Value::Object(behavior));
            }
        }
    }
    for value in desktop.values_mut() {
        drop_snap_zone_commands(value);
    }
}

/// Take every entry of a list that runs a command of the snap zones out
/// of it, anywhere under `value`.
fn drop_snap_zone_commands(value: &mut Value) {
    let runs_one = |entry: &Value| {
        let command = entry.get("command");
        let name = command
            .and_then(|command| command.get("command"))
            .or(command)
            .and_then(Value::as_str);
        name.is_some_and(|name| SNAP_ZONE_COMMANDS.contains(&name))
    };
    match value {
        Value::Array(entries) => {
            entries.retain(|entry| !runs_one(entry));
            entries.iter_mut().for_each(drop_snap_zone_commands);
        }
        Value::Object(fields) => fields.values_mut().for_each(drop_snap_zone_commands),
        _ => {}
    }
}

/// 27 -> 28: every workspace wrote its layout, its gaps and every layout
/// setting, most of them as they were by default. Now what a workspace
/// writes is its own, over `desktop.layouts`. So what every workspace had
/// the same of (the layout, the gaps, how new windows are held) is
/// `desktop.layouts`' and no workspace's; and what one had as it was by
/// default is not written, so that it follows `desktop.layouts`. Each
/// workspace is laid out as before: what `desktop.layouts` does not say
/// is what was the default.
fn to_28(desktop: &mut serde_json::Map<String, Value>) {
    // (Written by hand already: left as it is.)
    if desktop.contains_key("layouts") {
        return;
    }
    let Some(workspaces) = desktop.get_mut("workspaces").and_then(Value::as_array_mut) else {
        return;
    };
    let mut entries: Vec<&mut serde_json::Map<String, Value>> = workspaces
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .collect();
    let mut layouts = serde_json::Map::new();
    for key in [
        "layout",
        "gaps_in",
        "gaps_out",
        "window_container_behaviour",
    ] {
        let first = entries.first().and_then(|entry| entry.get(key)).cloned();
        let Some(first) = first else {
            continue;
        };
        if entries.iter().all(|entry| entry.get(key) == Some(&first)) {
            for entry in &mut entries {
                entry.remove(key);
            }
            layouts.insert(key.to_string(), first);
        }
    }
    let was_default = |key: &str, value: &Value| -> bool {
        match key {
            "layout" => value == "BSP",
            "gaps_in" => value.as_f64() == Some(5.0),
            "gaps_out" => value.as_f64() == Some(10.0),
            "master_ratio" => value.as_f64() == Some(0.5),
            "master_count" => value.as_f64() == Some(1.0),
            "master_position" => value == "Left",
            "new_window_placement" => value == "StackEnd",
            "window_container_behaviour" => value == "column",
            "dwindle_direction" => value == "Alternate",
            "dwindle_preserve_split" => value == false,
            _ => false,
        }
    };
    for entry in &mut entries {
        entry.retain(|key, value| !was_default(key, value));
        // (A scrolling column's width as it was by default, and sizes
        // with nothing else in them.)
        let empty = entry
            .get_mut("sizes")
            .and_then(Value::as_object_mut)
            .map(|sizes| {
                if sizes.get("column_width").and_then(Value::as_f64) == Some(0.5) {
                    sizes.remove("column_width");
                }
                if sizes
                    .get("by_place")
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
                {
                    sizes.remove("by_place");
                }
                sizes.retain(|_, value| !value.is_null());
                sizes.is_empty()
            });
        if empty == Some(true) {
            entry.remove("sizes");
        }
    }
    if !layouts.is_empty() {
        desktop.insert("layouts".to_string(), Value::Object(layouts));
    }
}

/// 26 -> 27: `desktop.shell.panel` became the first of
/// `desktop.shell.panels`. What it had for single displays (`displays`)
/// is said by the panels themselves now: a display that had none is one
/// the panel is not on, and a display with other things on its panel has
/// a panel of its own, the same but for those.
fn to_27(desktop: &mut serde_json::Map<String, Value>) {
    let Some(shell) = desktop.get_mut("shell").and_then(Value::as_object_mut) else {
        return;
    };
    let Some(Value::Object(mut panel)) = shell.remove("panel") else {
        return;
    };
    // Panels already written in the new place win.
    if shell.contains_key("panels") {
        return;
    }
    let own = match panel.remove("displays") {
        Some(Value::Array(own)) => own,
        _ => Vec::new(),
    };
    panel.entry("id").or_insert_with(|| Value::from("main"));
    let mut panels: Vec<Value> = Vec::new();
    let mut not_on: Vec<Value> = Vec::new();
    for entry in own {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let enabled = entry
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let sides: Vec<(&str, &Value)> = ["left", "centre", "right"]
            .into_iter()
            .filter_map(|side| Some((side, entry.get(side).filter(|given| given.is_array())?)))
            .collect();
        // (Named, and nothing other there: the panel as on the others.)
        if enabled && sides.is_empty() {
            continue;
        }
        not_on.push(Value::from(name));
        if !enabled {
            continue;
        }
        let mut theirs = panel.clone();
        let wanted = format!("main-{}", crate::settings::panel_id_of(name));
        let taken = |id: &str| {
            panels
                .iter()
                .any(|other: &Value| other["id"].as_str() == Some(id))
        };
        let id = if taken(&wanted) {
            (2..)
                .map(|number| format!("{wanted}-{number}"))
                .find(|id| !taken(id))
                .unwrap_or(wanted)
        } else {
            wanted
        };
        theirs.insert("id".to_string(), Value::from(id));
        theirs.insert("on".to_string(), Value::from("only"));
        theirs.insert("only_on".to_string(), Value::Array(vec![Value::from(name)]));
        for (side, modules) in sides {
            theirs.insert(side.to_string(), modules.clone());
        }
        panels.push(Value::Object(theirs));
    }
    if !not_on.is_empty() {
        panel.insert("not_on".to_string(), Value::Array(not_on));
    }
    panels.insert(0, Value::Object(panel));
    shell.insert("panels".to_string(), Value::Array(panels));
}

/// 25 -> 26: `desktop.zones` became `desktop.snap_zones`. Whatever a file
/// from before has under `zones` is of the snap zones, so all of it moves.
fn to_26(desktop: &mut serde_json::Map<String, Value>) {
    let Some(zones) = desktop.remove("zones") else {
        return;
    };
    // Snap zones already written in the new place win.
    desktop.entry("snap_zones").or_insert(zones);
}

/// What only snap zones have. A file of schema 26 or later that has one of
/// these under `desktop.zones` was written by hand in the old layout, and
/// is refused (see `Config::from_json`) rather than read as something else.
const SNAP_ZONE_KEYS: [&str; 3] = ["behavior", "default_layout", "monitor_layouts"];

/// Whether `config`, already brought to the current schema version, still
/// has snap zones under `desktop.zones`.
pub fn has_snap_zones_under_zones(config: &Value) -> bool {
    config
        .pointer("/desktop/zones")
        .and_then(Value::as_object)
        .is_some_and(|zones| SNAP_ZONE_KEYS.iter().any(|key| zones.contains_key(*key)))
}

/// 24 -> 25: `also_called` is gone. An entry that had it took the place,
/// on its display, of the workspace it named there: it is that
/// workspace's entry for the display now (the same `name`), and the name
/// it had is its `title`.
fn to_25(desktop: &mut serde_json::Map<String, Value>) {
    let Some(workspaces) = desktop.get_mut("workspaces").and_then(Value::as_array_mut) else {
        return;
    };
    for workspace in workspaces.iter_mut().filter_map(Value::as_object_mut) {
        let Some(also) = workspace.remove("also_called") else {
            continue;
        };
        let stands_for = also
            .as_array()
            .and_then(|names| names.iter().filter_map(Value::as_str).next())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let Some(stands_for) = stands_for else {
            continue;
        };
        let shown = workspace
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        workspace.insert("name".to_string(), Value::from(stands_for.clone()));
        if !shown.is_empty() && shown != stands_for && !workspace.contains_key("title") {
            workspace.insert("title".to_string(), Value::from(shown));
        }
    }
}

fn to_24(desktop: &mut serde_json::Map<String, Value>) {
    let Some(appearance) = desktop.get_mut("appearance") else {
        return;
    };
    if appearance.get("floating").is_some() {
        return;
    }
    // Read as the model reads it (what is missing has its default), so
    // that the look is derived from what the file means.
    let Ok(tiled) =
        serde_json::from_value::<crate::settings::AppearanceProfile>(appearance.clone())
    else {
        return;
    };
    let floating = crate::settings::FloatingAppearance::softer_than_tiled(&tiled);
    if let (Some(appearance), Ok(floating)) =
        (appearance.as_object_mut(), serde_json::to_value(floating))
    {
        appearance.insert("floating".to_string(), floating);
    }
}

/// 22 -> 23: `desktop.bar` became `desktop.shell.panel`, and what it
/// shows is a list for each of its sides instead of a switch for each
/// thing.
fn to_23(desktop: &mut serde_json::Map<String, Value>) {
    let Some(Value::Object(mut bar)) = desktop.remove("bar") else {
        return;
    };
    // A switch that was not written was on, but for the numbers.
    let mut shown = |key: &str, otherwise: bool| {
        bar.remove(key)
            .and_then(|value| value.as_bool())
            .unwrap_or(otherwise)
    };
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (key, module) in [
        ("show_workspaces", "workspaces"),
        ("show_layout", "layout"),
        ("show_title", "title"),
    ] {
        if shown(key, true) {
            left.push(Value::from(module));
        }
    }
    if shown("show_stats", false) {
        right.push(Value::from("stats"));
    }
    if shown("show_clock", true) {
        right.push(Value::from("clock"));
    }
    bar.insert("left".to_string(), Value::Array(left));
    bar.insert("centre".to_string(), Value::Array(Vec::new()));
    bar.insert("right".to_string(), Value::Array(right));
    if let Some(edge) = bar.get_mut("edge") {
        if let Some(word) = edge.as_str().map(str::to_lowercase) {
            *edge = Value::from(word);
        }
    }
    let shell = desktop
        .entry("shell")
        .or_insert_with(|| Value::Object(Default::default()));
    if let Some(shell) = shell.as_object_mut() {
        // A panel already written in the new place wins.
        shell.entry("panel").or_insert(Value::Object(bar));
    }
}

/// 20 -> 21: what only the Windows compositor applies moved from
/// `desktop.appearance` to `desktop.platform.windows`.
fn to_21(desktop: &mut serde_json::Map<String, Value>) {
    let mut moved = serde_json::Map::new();
    if let Some(appearance) = desktop.get_mut("appearance").and_then(Value::as_object_mut) {
        for key in ["backdrop", "corners", "shadow"] {
            if let Some(value) = appearance.remove(key) {
                moved.insert(key.to_string(), value);
            }
        }
    }
    if moved.is_empty() {
        return;
    }
    let platform = desktop
        .entry("platform")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(platform) = platform.as_object_mut() else {
        return;
    };
    let windows = platform
        .entry("windows")
        .or_insert_with(|| Value::Object(Default::default()));
    if let Some(windows) = windows.as_object_mut() {
        for (key, value) in moved {
            // A value already written in the new place wins.
            windows.entry(key).or_insert(value);
        }
    }
}

#[cfg(test)]
mod chain_tests {
    use super::*;

    #[test]
    fn the_bar_becomes_the_panel_with_what_it_showed_as_its_modules() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 22, "bar": {
            "enabled": true, "edge": "Bottom", "height": 30, "show_layout": false, "show_stats": true,
            "clock_format": "%H:%M", "from_later": 1 } } });
        migrate(&mut document);
        let desktop = &document["desktop"];
        assert!(desktop.get("bar").is_none(), "the old place is empty");
        assert!(
            desktop["shell"].get("panel").is_none(),
            "nor the one after it"
        );
        let panel = &desktop["shell"]["panels"][0];
        assert_eq!(panel["left"], serde_json::json!(["workspaces", "title"]));
        assert_eq!(panel["right"], serde_json::json!(["stats", "clock"]));
        assert_eq!(panel["edge"], "bottom");
        assert_eq!(panel["height"], 30);
        assert_eq!(panel["from_later"], 1, "a key that is not known is kept");
        assert!(panel.get("show_layout").is_none());
        let read: crate::settings::DesktopConfig = serde_json::from_value(desktop.clone()).unwrap();
        assert_eq!(read.shell.panels.len(), 1);
        assert_eq!(read.shell.panels[0].id, "main");
        assert_eq!(
            read.shell.panels[0].edge,
            crate::settings::PanelEdge::Bottom
        );
        assert!(read.shell.panels[0].shows(crate::settings::PanelModule::Stats));
        assert!(!read.shell.panels[0].shows(crate::settings::PanelModule::Layout));
        assert!(read.shell.extra.0.is_empty(), "nothing is left beside them");
        // A file without a bar reads with the panel as it is by default.
        let mut bare = serde_json::json!({ "desktop": { "schema_version": 22 } });
        migrate(&mut bare);
        assert!(bare["desktop"].get("shell").is_none());
    }

    #[test]
    fn the_one_panel_becomes_the_first_of_the_panels_with_its_displays() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 26, "shell": {
            "panel": {
                "edge": "left", "height": 44, "right": ["clock"], "from_later": 1,
                "displays": [
                    { "name": "DP-3", "right": ["sound", "clock"] },
                    { "name": "HDMI-A-1", "enabled": false },
                    { "name": "DP-4" },
                    { "name": "" }
                ]
            },
            "osd": { "volume": false }
        } } });
        migrate(&mut document);
        let shell = &document["desktop"]["shell"];
        assert!(shell.get("panel").is_none());
        assert_eq!(
            shell["osd"]["volume"], false,
            "the rest of the shell is as it was"
        );
        let panels = shell["panels"].as_array().expect("panels");
        assert_eq!(panels.len(), 2);
        // The panel itself: on every display but the two that had
        // something of their own.
        assert_eq!(panels[0]["id"], "main");
        assert_eq!(panels[0]["not_on"], serde_json::json!(["DP-3", "HDMI-A-1"]));
        assert!(panels[0].get("displays").is_none());
        assert_eq!(
            panels[0]["from_later"], 1,
            "a key that is not known is kept"
        );
        // The display with other things on its panel: a panel of its own.
        assert_eq!(panels[1]["id"], "main-dp-3");
        assert_eq!(panels[1]["on"], "only");
        assert_eq!(panels[1]["only_on"], serde_json::json!(["DP-3"]));
        assert_eq!(panels[1]["right"], serde_json::json!(["sound", "clock"]));
        assert_eq!(panels[1]["edge"], "left", "the same but for that");
        let read: crate::settings::DesktopConfig =
            serde_json::from_value(document["desktop"].clone()).unwrap();
        assert!(read.validate().is_empty(), "{:?}", read.validate());
        let display = |name: &str| crate::settings::DisplayRef::named(name);
        let on = |name: &str| -> Vec<String> {
            read.shell
                .panels_on(&display(name))
                .map(|panel| panel.id.clone())
                .collect()
        };
        assert_eq!(on("DP-2"), ["main"]);
        assert_eq!(on("DP-4"), ["main"]);
        assert_eq!(on("dp-3"), ["main-dp-3"]);
        assert!(on("HDMI-A-1").is_empty());
        // A file without a panel reads with the one there is by default.
        let mut bare = serde_json::json!({ "desktop": { "schema_version": 26, "shell": {} } });
        migrate(&mut bare);
        let read: crate::settings::DesktopConfig =
            serde_json::from_value(bare["desktop"].clone()).unwrap();
        assert_eq!(read.shell.panels.len(), 1);
    }

    #[test]
    fn a_module_from_a_later_version_does_not_stop_the_file_from_being_read() {
        let panel: crate::settings::PanelProfile =
            serde_json::from_value(serde_json::json!({ "right": ["moon_phase", "clock"] }))
                .unwrap();
        assert_eq!(
            panel.right,
            vec![
                crate::settings::PanelModule::Other("moon_phase".to_string()),
                crate::settings::PanelModule::Clock
            ]
        );
        // And is written back as it was.
        assert_eq!(
            serde_json::to_value(&panel).unwrap()["right"],
            serde_json::json!(["moon_phase", "clock"])
        );
    }

    #[test]
    fn a_file_that_says_no_version_keeps_the_desktops_zones_where_they_are() {
        // Written by hand today: no version, the zones of the desktop.
        let mut written = serde_json::json!({ "desktop": { "zones": { "enabled": false } } });
        migrate(&mut written);
        assert_eq!(written["desktop"]["zones"]["enabled"], false);
        assert!(written["desktop"].get("snap_zones").is_none());
        // From before, with no version: what only snap zones have says
        // whose it is, and it moves.
        let mut old =
            serde_json::json!({ "desktop": { "zones": { "behavior": { "enabled": false } } } });
        migrate(&mut old);
        assert!(old["desktop"].get("zones").is_none());
        // (Snap zones are tile swapping from schema 29.)
        assert_eq!(old["desktop"]["tile_swap"]["enabled"], false);
    }

    #[test]
    fn what_every_workspace_had_the_same_of_is_every_workspaces_and_defaults_are_not_written() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 27, "workspaces": [
            { "name": "1", "layout": "Dwindle", "gaps_in": 20, "gaps_out": 16,
              "master_ratio": 0.5, "master_count": 1, "master_position": "Left",
              "new_window_placement": "StackEnd", "window_container_behaviour": "column",
              "dwindle_direction": "Alternate", "dwindle_preserve_split": false },
            { "name": "1", "monitor": { "Name": "DP-3" }, "layout": "Floating", "gaps_in": 5,
              "gaps_out": 16, "master_ratio": 0.62, "master_position": "Right",
              "window_container_behaviour": "column", "sizes": { "column_width": 0.5, "split": 0.7 } },
            { "name": "2", "layout": "BSP", "gaps_in": 10, "gaps_out": 16,
              "window_container_behaviour": "column", "sizes": { "column_width": 0.5 } }
        ] } });
        migrate(&mut document);
        let desktop = &document["desktop"];
        assert_eq!(
            desktop["layouts"],
            serde_json::json!({ "gaps_out": 16, "window_container_behaviour": "column" })
        );
        assert_eq!(
            desktop["workspaces"],
            serde_json::json!([
                { "name": "1", "layout": "Dwindle", "gaps_in": 20 },
                { "name": "1", "monitor": { "Name": "DP-3" }, "layout": "Floating",
                  "master_ratio": 0.62, "master_position": "Right", "sizes": { "split": 0.7 } },
                { "name": "2", "gaps_in": 10 }
            ])
        );
        // Read into the model, each workspace has what it had.
        let config: crate::Config = serde_json::from_value(document).unwrap();
        let layouts = &config.desktop.layouts;
        let values = |index: usize| {
            let workspace = &config.desktop.workspaces[index];
            layouts.values(workspace.layout_in(layouts), &workspace.overrides)
        };
        assert_eq!((values(0).gaps_in, values(0).gaps_out), (20, 16));
        assert_eq!((values(1).gaps_in, values(1).master_ratio), (5, 0.62));
        assert_eq!(values(1).sizes.split, Some(0.7));
        assert_eq!(
            config.desktop.workspaces[2].layout_in(layouts),
            crate::layout::LayoutType::BSP
        );
        assert_eq!(values(2).sizes.column_width, 0.5);

        // Layouts written already are left as they are.
        let mut written = serde_json::json!({ "desktop": { "schema_version": 27,
            "layouts": { "gaps_in": 3 },
            "workspaces": [ { "name": "1", "gaps_in": 5 } ] } });
        migrate(&mut written);
        assert_eq!(written["desktop"]["workspaces"][0]["gaps_in"], 5);
        assert_eq!(
            written["desktop"]["layouts"],
            serde_json::json!({ "gaps_in": 3 })
        );
    }

    #[test]
    fn a_panels_folds_become_groups_that_fold() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 29,
            "shell": { "panels": [
                { "id": "top", "folds": [["layout", "clock"], ["sound"]] },
                { "id": "side", "folds": [["battery", "network"]],
                    "groups": [{ "modules": ["clock", "sound"] }] },
                { "id": "bare" }
            ] } } });
        migrate(&mut document);
        let panels = &document["desktop"]["shell"]["panels"];
        assert_eq!(
            panels[0]["groups"],
            serde_json::json!([{ "modules": ["layout", "clock"], "fold": true }])
        );
        assert!(panels[0].get("folds").is_none());
        assert_eq!(
            panels[1]["groups"],
            serde_json::json!([{ "modules": ["clock", "sound"] }])
        );
        assert!(panels[1].get("folds").is_none());
        assert!(panels[2].get("groups").is_none());
        let config = crate::Config::from_json(&document.to_string()).expect("loads");
        let top = &config.desktop.shell.panels[0];
        assert!(top.groups[0].fold && top.groups[0].capsule.is_none());
    }

    #[test]
    fn the_snap_zones_become_tile_swapping_and_their_commands_go() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 28,
            "snap_zones": {
                "behavior": { "enabled": false, "show_preview": true, "highlight_zones": false,
                    "snap_threshold": 0.2, "activation_modifier": "Alt",
                    "preview_opacity": 0.5, "preview_color": [1, 2, 3], "from_later": 1 },
                "default_layout": { "id": "mine", "zones": [] },
                "monitor_layouts": [] },
            "bindings": [
                { "key": "1", "command": { "command": "snap_active_to_zone", "index": 0 } },
                { "key": "F", "command": { "command": "toggle_floating" } },
                { "key": "N", "command": { "command": "cycle_active_zone_next" } } ],
            "gestures": [ { "fingers": 3, "command": { "command": "cycle_active_zone_previous" } } ]
        } });
        migrate(&mut document);
        let desktop = &document["desktop"];
        assert!(desktop.get("snap_zones").is_none());
        assert_eq!(
            desktop["tile_swap"],
            serde_json::json!({ "enabled": false, "show_preview": true, "outline_tiles": false,
                "key": "Alt", "preview_opacity": 0.5, "preview_color": [1, 2, 3], "from_later": 1 })
        );
        assert_eq!(
            desktop["bindings"],
            serde_json::json!([{ "key": "F", "command": { "command": "toggle_floating" } }])
        );
        assert_eq!(desktop["gestures"], serde_json::json!([]));
        // (The list of gestures was made up for this: it is not read.)
        document["desktop"]
            .as_object_mut()
            .unwrap()
            .remove("gestures");
        let config = crate::Config::from_json(&document.to_string()).expect("loads");
        let swap = &config.desktop.tile_swap;
        assert!(!swap.enabled && swap.show_preview && !swap.outline_tiles);
        assert_eq!(swap.key, Some(crate::tile_swap::DragKey::Alt));
        assert_eq!((swap.preview_opacity, swap.preview_color), (0.5, (1, 2, 3)));

        // No key: every drag swaps, as every drop snapped.
        let mut none = serde_json::json!({ "desktop": { "schema_version": 28,
            "snap_zones": { "behavior": { "activation_modifier": null } } } });
        migrate(&mut none);
        let config = crate::Config::from_json(&none.to_string()).expect("loads");
        assert_eq!(config.desktop.tile_swap.key, None);

        // Without snap zones, or with tile swapping written already.
        let mut bare = serde_json::json!({ "desktop": { "schema_version": 28 } });
        migrate(&mut bare);
        assert!(bare["desktop"].get("tile_swap").is_none());
        let mut both = serde_json::json!({ "desktop": { "schema_version": 28,
            "snap_zones": { "behavior": { "enabled": false } },
            "tile_swap": { "enabled": true } } });
        migrate(&mut both);
        assert_eq!(
            both["desktop"]["tile_swap"],
            serde_json::json!({ "enabled": true })
        );
        assert!(both["desktop"].get("snap_zones").is_none());
    }

    #[test]
    fn an_fps_of_60_that_was_only_the_default_goes_and_a_chosen_one_stays() {
        let fps_of = |desktop: Value| {
            let document = serde_json::json!({ "desktop": desktop });
            let config = crate::Config::from_json(&document.to_string()).expect("loads");
            config.desktop.animations.fps
        };
        let with = |version: u32, fps: u32| {
            fps_of(serde_json::json!({ "schema_version": version, "animations": { "fps": fps } }))
        };
        assert_eq!(with(30, 60), None);
        assert_eq!(with(30, 144), Some(144));
        // Set since: it is what somebody wants.
        assert_eq!(with(31, 60), Some(60));
        // Written by hand, without a version: the same.
        assert_eq!(
            fps_of(serde_json::json!({ "animations": { "fps": 60 } })),
            Some(60)
        );
    }

    #[test]
    fn the_last_step_is_the_current_schema_version_and_steps_are_in_order() {
        let versions: Vec<u32> = STEPS.iter().map(|(to, _)| *to).collect();
        assert_eq!(
            versions.last().copied(),
            Some(crate::settings::DESKTOP_CONFIG_SCHEMA_VERSION),
            "a new schema version needs a step in STEPS (even an empty one)"
        );
        assert!(versions.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_document_from_any_older_version_ends_at_the_current_one() {
        for old in [0u64, 7, 12, 20, 25] {
            let mut document = serde_json::json!({ "desktop": { "schema_version": old } });
            migrate(&mut document);
            assert_eq!(
                document["desktop"]["schema_version"],
                serde_json::json!(crate::settings::DESKTOP_CONFIG_SCHEMA_VERSION)
            );
        }
        // Not a configuration: untouched.
        let mut other = serde_json::json!({ "nodes": [] });
        migrate(&mut other);
        assert_eq!(other, serde_json::json!({ "nodes": [] }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::platform::windows::{SystemBackdrop, WindowCorner};
    use crate::settings::{ShadowPolicy, DESKTOP_CONFIG_SCHEMA_VERSION};

    fn old_document() -> Value {
        let mut value = serde_json::to_value(Config::new()).unwrap();
        let desktop = value["desktop"].as_object_mut().unwrap();
        desktop.insert("schema_version".to_string(), Value::from(20));
        desktop.remove("platform");
        let appearance = desktop["appearance"].as_object_mut().unwrap();
        appearance.insert("backdrop".to_string(), Value::from("Mica"));
        appearance.insert("corners".to_string(), Value::from("DoNotRound"));
        appearance.insert("shadow".to_string(), Value::from("enabled"));
        value
    }

    #[test]
    fn a_version_20_file_keeps_its_windows_settings_in_their_new_place() {
        let config = Config::from_json(&old_document().to_string()).expect("loads");
        assert_eq!(config.desktop.schema_version, DESKTOP_CONFIG_SCHEMA_VERSION);
        assert_eq!(
            config.desktop.platform.windows.backdrop,
            SystemBackdrop::Mica
        );
        assert_eq!(
            config.desktop.platform.windows.corners,
            WindowCorner::DoNotRound
        );
        assert_eq!(
            config.desktop.platform.windows.shadow,
            ShadowPolicy::Enabled
        );
        // The rest of the appearance is untouched.
        assert_eq!(
            serde_json::to_value(&config.desktop.appearance).unwrap(),
            serde_json::to_value(Config::new().desktop.appearance).unwrap()
        );
    }

    #[test]
    fn what_is_saved_now_has_the_new_layout_and_loads_unchanged() {
        let mut config = Config::new();
        config.desktop.platform.windows.backdrop = SystemBackdrop::Acrylic;
        config.desktop.platform.wayland.xwayland = false;
        let saved = serde_json::to_value(&config).unwrap();
        assert!(saved["desktop"]["appearance"].get("backdrop").is_none());
        assert_eq!(
            saved["desktop"]["platform"]["windows"]["backdrop"],
            "Acrylic"
        );
        assert_eq!(saved["desktop"]["platform"]["wayland"]["xwayland"], false);
        let again = Config::from_json(&saved.to_string()).unwrap();
        assert_eq!(again.desktop.platform, config.desktop.platform);
    }

    #[test]
    fn a_current_document_and_a_foreign_one_are_left_alone() {
        let current = serde_json::to_value(Config::new()).unwrap();
        let mut copy = current.clone();
        migrate(&mut copy);
        assert_eq!(copy, current);
        let mut other = serde_json::json!({"hello": [1, 2, 3]});
        migrate(&mut other);
        assert_eq!(other, serde_json::json!({"hello": [1, 2, 3]}));
    }

    #[test]
    fn a_file_from_before_24_gets_the_floating_look_that_goes_with_its_own() {
        let mut document = serde_json::json!({
            "desktop": {
                "schema_version": 23,
                "appearance": {
                    "border_width": 6,
                    "border_offset": 2,
                    "effects": {"glow": {"enabled": true, "radius": 30, "opacity": 210, "inactive_opacity": 60}}
                }
            }
        });
        migrate(&mut document);
        let floating = &document["desktop"]["appearance"]["floating"];
        assert_eq!(floating["separate"], true);
        assert_eq!(floating["border_width"], 5, "one thinner than its own six");
        assert_eq!(floating["border_offset"], 2);
        assert_eq!(floating["glow_radius"], 20);
        assert_eq!(floating["glow_opacity"], 140);
        assert_eq!(floating["glow_inactive_opacity"], 40);
        assert!(
            floating["active_border_color"].is_null(),
            "the colours stay the tiled ones"
        );

        // What a file says of floating windows itself is left alone.
        let mut own = serde_json::json!({
            "desktop": {"schema_version": 23, "appearance": {"border_width": 6, "floating": {"border_width": 1}}}
        });
        migrate(&mut own);
        assert_eq!(
            own["desktop"]["appearance"]["floating"],
            serde_json::json!({"border_width": 1})
        );
    }

    #[test]
    fn the_zones_of_a_file_from_before_26_are_its_snap_zones() {
        let mut document = serde_json::json!({ "desktop": { "schema_version": 25, "zones": {
            "behavior": { "enabled": false, "snap_threshold": 0.2, "activation_modifier": "Alt" },
            "default_layout": { "id": "mine", "name": "Mine", "description": "", "zones": [
                { "id": 0, "name": "All", "x_percent": 0.0, "y_percent": 0.0,
                  "width_percent": 1.0, "height_percent": 1.0, "gap": 4, "priority": 0 } ] },
            "from_later": 1 } } });
        migrate(&mut document);
        let desktop = &document["desktop"];
        assert!(desktop.get("zones").is_none(), "the old place is empty");
        // Snap zones from 26, tile swapping from 29: what that uses of
        // them is kept.
        assert!(desktop.get("snap_zones").is_none());
        assert_eq!(
            desktop["tile_swap"],
            serde_json::json!({ "enabled": false, "key": "Alt" })
        );
        let config = Config::from_json(&document.to_string()).expect("loads");
        assert!(!config.desktop.tile_swap.enabled);
        assert_eq!(
            config.desktop.tile_swap.key,
            Some(crate::tile_swap::DragKey::Alt)
        );
        // What is under `zones` now is the zones of the desktop, as they
        // are by default.
        let saved = serde_json::to_value(&config).unwrap();
        assert_eq!(
            saved["desktop"]["zones"],
            serde_json::to_value(crate::zones::ZonesConfig::default()).unwrap()
        );
        assert!(!has_snap_zones_under_zones(&saved));

        // Snap zones already written in the new place win, and the old
        // place is empty all the same.
        let mut both = serde_json::json!({ "desktop": { "schema_version": 25,
            "zones": { "behavior": { "enabled": false } },
            "snap_zones": { "behavior": { "enabled": true } } } });
        migrate(&mut both);
        assert!(both["desktop"].get("zones").is_none());
        assert_eq!(both["desktop"]["tile_swap"]["enabled"], true);

        // A file without zones reads with tile swapping as it is by default.
        let mut bare = serde_json::json!({ "desktop": { "schema_version": 25 } });
        migrate(&mut bare);
        assert!(bare["desktop"].get("tile_swap").is_none());
    }

    #[test]
    fn snap_zones_under_the_old_name_in_a_file_of_26_are_refused() {
        // Written by hand in the old layout, under the new version: it is
        // not moved (the name is something else now) and not read wrongly.
        for zones in [
            serde_json::json!({ "behavior": { "enabled": false } }),
            serde_json::json!({ "default_layout": { "id": "mine" } }),
            serde_json::json!({ "monitor_layouts": [] }),
        ] {
            let document =
                serde_json::json!({ "desktop": { "schema_version": 26, "zones": zones } });
            let mut migrated = document.clone();
            migrate(&mut migrated);
            // (A later version's step may write its number: nothing else.)
            assert_eq!(
                migrated["desktop"]["zones"], document["desktop"]["zones"],
                "its zones are left as they are"
            );
            assert!(migrated["desktop"].get("snap_zones").is_none());
            let error = Config::from_json(&document.to_string()).expect_err("refused");
            assert!(error.to_string().contains("desktop.snap_zones"), "{error}");
        }
        // What is under `zones` and is not of the snap zones stops nothing.
        for zones in [
            serde_json::json!({}),
            serde_json::json!({ "enabled": false }),
        ] {
            let document =
                serde_json::json!({ "desktop": { "schema_version": 26, "zones": zones } });
            let config = Config::from_json(&document.to_string()).expect("loads");
            assert_eq!(
                serde_json::to_value(&config.desktop.tile_swap).unwrap(),
                serde_json::to_value(Config::new().desktop.tile_swap).unwrap()
            );
        }
    }

    #[test]
    fn the_zones_of_the_desktop_are_read_and_written_under_zones() {
        use crate::zones::{
            Matcher, Rule, RuleAction, ZoneDefinition, ZoneId, ZoneKind, ZonesConfig,
        };
        // Nothing the zones of the desktop are written with is a key that
        // only snap zones have: a file gevrek wrote is never refused.
        let mut filled = ZonesConfig {
            enabled: true,
            zones: vec![
                ZoneDefinition::manual("papers", "Papers"),
                ZoneDefinition {
                    kind: ZoneKind::Portal {
                        directory: "/home/ada/Downloads".to_string(),
                    },
                    tab_group: Some("side".to_string()),
                    ..ZoneDefinition::manual("downloads", "Downloads")
                },
                ZoneDefinition {
                    kind: ZoneKind::Smart {
                        query: vec![Matcher::Untouched { days: 30 }],
                    },
                    ..ZoneDefinition::manual("stale", "Stale")
                },
            ],
            rules: vec![Rule {
                name: "papers".to_string(),
                matchers: vec![
                    Matcher::Extension {
                        any_of: vec!["pdf".to_string()],
                    },
                    Matcher::Size {
                        at_least: Some(1),
                        at_most: None,
                    },
                ],
                action: RuleAction::AssignToZone {
                    zone: ZoneId::new("papers"),
                },
                ..Rule::default()
            }],
            catch_all: Some(RuleAction::MoveToFolder {
                folder: "/home/ada/Sorted".to_string(),
            }),
            ..ZonesConfig::default()
        };
        filled.look.opacity = Some(70);
        filled.snap.grid = 16;
        for zones in [ZonesConfig::default(), filled] {
            let mut config = Config::new();
            config.desktop.zones = zones.clone();
            let text = serde_json::to_string_pretty(&config).unwrap();
            let written: Value = serde_json::from_str(&text).unwrap();
            for key in SNAP_ZONE_KEYS {
                assert!(written["desktop"]["zones"].get(key).is_none(), "{key}");
            }
            assert!(!has_snap_zones_under_zones(&written));
            let read = Config::from_json(&text).expect("what gevrek wrote is read");
            assert_eq!(read.desktop.zones, zones);
            assert_eq!(
                serde_json::to_string_pretty(&read).unwrap(),
                text,
                "and written as it was"
            );
            let errors: Vec<_> = read
                .desktop
                .validate()
                .into_iter()
                .filter(|issue| issue.path.starts_with("desktop.zones"))
                .collect();
            assert!(errors.is_empty(), "{errors:?}");
        }
        // On, unless a file says otherwise; and a file that says they are
        // off keeps them off, whatever else it leaves unsaid.
        assert!(Config::new().desktop.zones.enabled);
        let unsaid = serde_json::json!({ "desktop": { "schema_version": 26 } });
        assert!(
            Config::from_json(&unsaid.to_string())
                .expect("read")
                .desktop
                .zones
                .enabled
        );
        // (Also a file from before there were zones: it never said.)
        let old = serde_json::json!({ "desktop": { "schema_version": 25 } });
        assert!(
            Config::from_json(&old.to_string())
                .expect("read")
                .desktop
                .zones
                .enabled
        );
        let off = serde_json::json!({ "desktop": { "schema_version": 26, "zones": { "enabled": false } } });
        let read = Config::from_json(&off.to_string()).expect("read");
        assert!(!read.desktop.zones.enabled);
        let written: Value = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(
            written["desktop"]["zones"]["enabled"], false,
            "and it is written back as off"
        );
        // The old shape under the new version is refused all the same, also
        // beside keys that are of the new zones.
        let mixed = serde_json::json!({ "desktop": { "schema_version": 26, "zones": {
            "enabled": true, "zones": [], "behavior": { "enabled": true } } } });
        let error = Config::from_json(&mixed.to_string()).expect_err("refused");
        assert!(error.to_string().contains("desktop.snap_zones"), "{error}");
        // And a file from before 26 that has both: its `zones` were snap
        // zones and become tile swapping; the new section starts as it is
        // by default.
        let old = serde_json::json!({ "desktop": { "schema_version": 25, "zones": {
            "behavior": { "enabled": false } } } });
        let config = Config::from_json(&old.to_string()).expect("migrated");
        assert!(!config.desktop.tile_swap.enabled);
        assert_eq!(config.desktop.zones, ZonesConfig::default());
    }

    #[test]
    fn the_floating_look_is_a_little_less_than_the_tiled_one() {
        use crate::settings::{AppearanceProfile, FloatingAppearance, GlowEffect};
        let tiled = AppearanceProfile::default();
        let floating = &tiled.floating;
        assert!(floating.separate && floating.border_enabled);
        assert_eq!(floating.border_width, tiled.border_width - 1);
        assert!(floating.glow_radius < tiled.effects.glow.radius);
        assert!(floating.glow_opacity < tiled.effects.glow.opacity);
        // A border of one pixel stays: thinner would be none.
        assert_eq!(
            FloatingAppearance::softer_than(1, 0, &GlowEffect::default()).border_width,
            1
        );
    }
}
