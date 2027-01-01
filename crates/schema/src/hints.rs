//! What the types do not say about a number: the range worth offering, the
//! step, the unit. By the name of the setting, which is how they are
//! consistent in the model (`*_ms` is always milliseconds).
//!
//! A range here is what a slider offers, not a limit: the model's own
//! validation decides what is accepted, and a value outside the range is
//! shown as it is. A range lies within the model's limits, though: a
//! slider does not offer what is then refused (the test below holds the
//! ones that have a limit against it).

/// How to offer a number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hint {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: &'static str,
}

const fn of(min: f64, max: f64, step: f64, unit: &'static str) -> Hint {
    Hint {
        min,
        max,
        step,
        unit,
    }
}

/// By the whole pointer, for the names that mean different things in
/// different places.
const PLACES: &[(&str, Hint)] = &[
    // The layout settings of every workspace (`desktop.layouts`).
    ("/desktop/layouts/gaps_in", of(0.0, 100.0, 1.0, "px")),
    ("/desktop/layouts/gaps_out", of(0.0, 100.0, 1.0, "px")),
    ("/desktop/layouts/space/snap", of(0.0, 100.0, 1.0, "px")),
    ("/desktop/layouts/master/ratio", of(0.1, 0.9, 0.01, "")),
    ("/desktop/layouts/centered/ratio", of(0.1, 0.9, 0.01, "")),
    ("/desktop/layouts/ultrawide/ratio", of(0.1, 0.9, 0.01, "")),
    ("/desktop/layouts/dwindle/ratio", of(0.1, 0.9, 0.01, "")),
    ("/desktop/layouts/master/count", of(1.0, 8.0, 1.0, "")),
    ("/desktop/layouts/centered/count", of(1.0, 8.0, 1.0, "")),
    ("/desktop/layouts/bsp/split", of(0.1, 0.9, 0.01, "")),
    ("/desktop/layouts/spiral/split", of(0.1, 0.9, 0.01, "")),
    (
        "/desktop/layouts/scrolling/column_width",
        of(0.1, 1.0, 0.05, ""),
    ),
    (
        "/desktop/animations/session/duration_ms",
        of(100.0, 3000.0, 20.0, "ms"),
    ),
    // The panels, by the first of them (the place of a list's entries).
    // (These named `/desktop/shell/panel/...`, where the one panel was
    // before there were several: no panel's number was offered by them,
    // and the height had the range of any height, from nothing.)
    ("/desktop/shell/panels/0/height", of(20.0, 64.0, 1.0, "px")),
    ("/desktop/shell/launcher/copies", of(1.0, 1000.0, 10.0, "")),
    ("/desktop/shell/shadow/strength", of(0.0, 255.0, 5.0, "")),
    ("/desktop/shell/screen_corners", of(0.0, 64.0, 1.0, "px")),
    ("/desktop/shell/panels/0/margin", of(0.0, 32.0, 1.0, "px")),
    ("/desktop/shell/panels/0/width", of(0.0, 3840.0, 10.0, "px")),
    ("/desktop/shell/panels/0/padding", of(0.0, 40.0, 1.0, "px")),
    ("/desktop/shell/glass/tint", of(0.0, 255.0, 5.0, "")),
    (
        "/desktop/shell/panels/0/title_width",
        of(0.0, 800.0, 10.0, "px"),
    ),
    (
        "/desktop/shell/panels/0/task_width",
        of(0.0, 400.0, 10.0, "px"),
    ),
    (
        "/desktop/shell/panels/0/text_size",
        of(50.0, 200.0, 5.0, "%"),
    ),
    ("/desktop/shell/panels/0/spacing", of(0.0, 32.0, 1.0, "px")),
    (
        "/desktop/shell/panels/0/corner_radius",
        of(0.0, 32.0, 1.0, "px"),
    ),
    // (Percent, not the parts of one a pointer's speed is given in.)
    ("/desktop/animations/speed", of(25.0, 400.0, 5.0, "%")),
    ("/desktop/cursor/size", of(16.0, 96.0, 1.0, "px")),
    (
        "/desktop/platform/wayland/cursor_size",
        of(0.0, 96.0, 1.0, "px"),
    ),
    (
        "/desktop/platform/wayland/output_scale",
        of(0.5, 4.0, 0.05, "×"),
    ),
    ("/desktop/animations/fps", of(30.0, 240.0, 1.0, "fps")),
    ("/desktop/remote/port", of(1024.0, 65519.0, 1.0, "")),
    ("/desktop/remote/max_fps", of(1.0, 240.0, 1.0, "fps")),
    // (A window nobody sees cannot be found again: not below 20.)
    (
        "/desktop/appearance/window_opacity",
        of(20.0, 255.0, 1.0, ""),
    ),
    (
        "/desktop/appearance/inactive_window_opacity",
        of(20.0, 255.0, 1.0, ""),
    ),
    (
        "/desktop/appearance/stackbar/height",
        of(10.0, 96.0, 1.0, "px"),
    ),
    (
        "/desktop/appearance/invisible_borders/size",
        of(1.0, 96.0, 1.0, "px"),
    ),
    // (Parts of one, not of 255, and no pixels.)
    ("/desktop/tile_swap/preview_opacity", of(0.0, 1.0, 0.01, "")),
    // The zones of the desktop, in logical units; opacity in hundredths.
    ("/desktop/zones/loose_icon_size", of(16.0, 256.0, 4.0, "px")),
    (
        "/desktop/zones/zones/0/icon_size",
        of(16.0, 256.0, 4.0, "px"),
    ),
    ("/desktop/zones/look/opacity", of(0.0, 100.0, 1.0, "%")),
    (
        "/desktop/zones/zones/0/look/opacity",
        of(0.0, 100.0, 1.0, "%"),
    ),
    (
        "/desktop/zones/look/corner_radius",
        of(0.0, 32.0, 1.0, "px"),
    ),
    (
        "/desktop/zones/zones/0/look/corner_radius",
        of(0.0, 32.0, 1.0, "px"),
    ),
    (
        "/desktop/zones/look/icon_saturation",
        of(0.0, 100.0, 1.0, "%"),
    ),
    (
        "/desktop/zones/zones/0/look/icon_saturation",
        of(0.0, 100.0, 1.0, "%"),
    ),
    (
        "/desktop/zones/roll_up/expand_delay_ms",
        of(0.0, 2000.0, 10.0, "ms"),
    ),
    (
        "/desktop/zones/roll_up/collapse_delay_ms",
        of(0.0, 5000.0, 10.0, "ms"),
    ),
    // (Up to a day in the slider; the model takes a week.)
    (
        "/desktop/zones/timed_rules/every_minutes",
        of(0.0, 1440.0, 5.0, "min"),
    ),
    ("/desktop/zones/zones/0/limit", of(0.0, 200.0, 1.0, "")),
    ("/desktop/zones/snap/distance", of(0.0, 64.0, 1.0, "px")),
    ("/desktop/zones/snap/gap", of(0.0, 64.0, 1.0, "px")),
    ("/desktop/zones/snap/grid", of(0.0, 200.0, 1.0, "px")),
    // (How many items of a type make a zone worth making; the model
    // takes up to a thousand.)
    ("/desktop/zones/auto/min_items", of(1.0, 20.0, 1.0, "")),
    ("/desktop/hot_corners/size", of(1.0, 64.0, 1.0, "px")),
    ("/desktop/hot_corners/delay_ms", of(0.0, 2000.0, 10.0, "ms")),
    ("/desktop/focus/history_size", of(1.0, 256.0, 1.0, "")),
    ("/desktop/schema_version", of(0.0, 1000.0, 1.0, "")),
    ("/version", of(0.0, 1000.0, 1.0, "")),
];

/// By the last part of the name.
const NAMES: &[(&str, Hint)] = &[
    ("duration_ms", of(16.0, 2000.0, 10.0, "ms")),
    ("long_press_ms", of(100.0, 5000.0, 10.0, "ms")),
    ("focus_delay_ms", of(0.0, 1000.0, 10.0, "ms")),
    ("idle_timeout_ms", of(50.0, 2000.0, 10.0, "ms")),
    ("repeat_delay_ms", of(100.0, 2000.0, 10.0, "ms")),
    ("repeat_rate", of(1.0, 100.0, 1.0, "/s")),
    ("spin_seconds", of(0.0, 60.0, 0.5, "s")),
    ("lock_after_minutes", of(0.0, 120.0, 1.0, "min")),
    ("displays_off_after_minutes", of(0.0, 120.0, 1.0, "min")),
    ("sleep_after_minutes_on_battery", of(0.0, 120.0, 1.0, "min")),
    ("every_minutes", of(1.0, 1440.0, 1.0, "min")),
    ("angle", of(0.0, 360.0, 1.0, "°")),
    ("border_width", of(1.0, 32.0, 1.0, "px")),
    ("border_offset", of(-16.0, 16.0, 1.0, "px")),
    ("corner_radius", of(0.0, 48.0, 1.0, "px")),
    ("radius", of(0.0, 96.0, 1.0, "px")),
    ("glow_radius", of(0.0, 96.0, 1.0, "px")),
    ("shown", of(1.0, 10.0, 1.0, "")),
    ("temperature", of(1000.0, 6500.0, 100.0, "K")),
    ("stay_seconds", of(1.0, 60.0, 1.0, "s")),
    ("dim_before_lock_seconds", of(0.0, 120.0, 1.0, "s")),
    ("size", of(0.0, 96.0, 1.0, "px")),
    ("offset_x", of(-64.0, 64.0, 1.0, "px")),
    ("offset_y", of(-64.0, 64.0, 1.0, "px")),
    ("height", of(0.0, 96.0, 1.0, "px")),
    ("margin", of(0.0, 64.0, 1.0, "px")),
    ("left", of(0.0, 400.0, 1.0, "px")),
    ("top", of(0.0, 400.0, 1.0, "px")),
    ("right", of(0.0, 400.0, 1.0, "px")),
    ("bottom", of(0.0, 400.0, 1.0, "px")),
    ("gap", of(0.0, 64.0, 1.0, "px")),
    ("padding", of(0.0, 64.0, 1.0, "px")),
    ("axis_lock_ratio", of(1.0, 3.0, 0.05, "")),
    ("distance_percent", of(2.0, 100.0, 1.0, "%")),
    // (The battery that starts a node of the graph.)
    ("below", of(1.0, 100.0, 1.0, "%")),
    ("speed", of(-1.0, 1.0, 0.05, "")),
    ("scale", of(0.5, 4.0, 0.05, "×")),
    ("ratio", of(0.05, 0.95, 0.01, "")),
    ("fingers", of(2.0, 5.0, 1.0, "")),
    ("scroll_fingers", of(0.0, 5.0, 1.0, "")),
];

/// Names that end like this are a part of 255 (how see-through, how strong).
const BYTE_ENDINGS: &[&str] = &["opacity", "alpha"];

/// The settings whose change cannot take effect while the session runs
/// (the plan's principle 7: every other one does, at once): when it
/// holds, in a word or two for beside the setting's name, and why.
const WAITS: &[(&str, &str, &str)] = &[
    (
        "/desktop/platform/wayland/xwayland",
        "next session",
        "Holds from the next start of the session: X11 programs run on Xwayland, and \
         ending it would end every one of them.",
    ),
    (
        "/desktop/session/environment",
        "new programs",
        "For programs started from now on: one that runs already keeps the variables it \
         was started with.",
    ),
    (
        "/desktop/manage_existing_on_startup",
        "at the start",
        "Looked at once, when gevrek starts: the windows that are there then.",
    ),
    (
        "/desktop/restore_session_on_startup",
        "at the start",
        "Looked at once, when gevrek starts.",
    ),
];

/// A system gevrek runs on, where a setting holds on that one alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    Windows,
}

impl System {
    pub fn name(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }
}

/// The settings that hold on one system alone: which, and why (or what
/// the other has in its place). A form says so beside the setting's name:
/// a setting that does nothing where it is set, and does not say so, looks
/// like one that is broken. A whole part of the configuration is named by
/// its own place, not by each setting in it.
const ONLY: &[(&str, System, &str)] = &[
    (
        "/desktop/shell/glass",
        System::Linux,
        "On Linux alone: the compositor gives the shell what is behind its surfaces to blur.          On Windows they are plain.",
    ),
    (
        "/desktop/shell/screenshots",
        System::Linux,
        "On Linux alone, where gevrek takes the pictures itself. On Windows the system's own          tool takes them, and keeps them where it is set to.",
    ),
    (
        "/desktop/session/environment",
        System::Linux,
        "On Linux alone, where gevrek is the session and starts its programs. On Windows          programs get the variables of the user's account.",
    ),
    (
        "/desktop/session/dim_before_lock_seconds",
        System::Linux,
        "On Linux alone, where gevrek locks the session itself. On Windows the system locks          it, by its own settings.",
    ),
    (
        "/desktop/session/awake_while_fullscreen",
        System::Linux,
        "On Linux alone, where gevrek keeps the time until the session locks. On Windows a          program asks the system itself to stay awake.",
    ),
    (
        "/desktop/session/lock_shows_wallpaper",
        System::Linux,
        "On Linux alone, where the lock screen is gevrek's own.",
    ),
    (
        "/desktop/gestures/scroll_fingers",
        System::Linux,
        "On Linux alone, where gevrek reads the touchpad before any program does. On Windows          the touchpad's driver decides what scrolls.",
    ),
    (
        "/desktop/focus/prevent_focus_steal",
        System::Linux,
        "On Linux alone, where a program asks gevrek for the keyboard and gevrek can say no. \
         On Windows the system gives the keyboard out itself, and keeps programs from taking \
         it by its own rule.",
    ),
    (
        "/desktop/focus/focus_steal_whitelist",
        System::Linux,
        "On Linux alone, with the setting it belongs to.",
    ),
    (
        "/desktop/focus/focus_delay_ms",
        System::Windows,
        "On Windows alone. On Linux the window under the pointer has the keyboard at once.",
    ),
    (
        "/desktop/focus/focus_next_on_close",
        System::Windows,
        "On Windows alone. On Linux the window that had the keyboard before always gets it          back.",
    ),
    (
        "/desktop/animations/fps",
        System::Windows,
        "On Windows alone, where gevrek moves the windows step by step. On Linux every frame          of the display is drawn, at the display's own rate.",
    ),
    (
        "/desktop/float_omarchy_windows",
        System::Linux,
        "On Linux alone, where Omarchy is.",
    ),
    (
        "/desktop/manage_existing_on_startup",
        System::Windows,
        "On Windows alone: on Linux gevrek is the session, and no window is there before it.",
    ),
    (
        "/desktop/shell/launcher/double_tap",
        System::Windows,
        "On Windows alone, where gevrek can hear a key before any program does.",
    ),
    (
        "/desktop/shell/launcher/hyper",
        System::Windows,
        "On Windows alone. On Linux `caps:hyper` among the keyboard's options does it.",
    ),
    (
        "/desktop/shell/launcher/hyper_key",
        System::Windows,
        "On Windows alone, with the setting it belongs to.",
    ),
    (
        "/desktop/shell/launcher/hyper_alone",
        System::Windows,
        "On Windows alone, with the setting it belongs to.",
    ),
    (
        "/desktop/shell/launcher/hyper_shift",
        System::Windows,
        "On Windows alone, with the setting it belongs to.",
    ),
    (
        "/desktop/restore_session_on_startup",
        System::Windows,
        "On Windows alone: on Linux the windows of a session end with it.",
    ),
];

/// Whether the setting at `pointer` holds on one system alone: which, and
/// why. (An entry of a list is known by the first one's place.)
pub fn only_on(pointer: &str) -> Option<(System, &'static str)> {
    ONLY.iter()
        .find(|(place, _, _)| *place == pointer)
        .map(|(_, system, why)| (*system, *why))
}

/// When a change of the setting at `pointer` holds, if not at once: a
/// word or two, and the reason. `None`: it takes effect while the
/// session runs, as every setting does that can.
pub fn waits(pointer: &str) -> Option<(&'static str, &'static str)> {
    WAITS
        .iter()
        .find(|(place, _, _)| *place == pointer)
        .map(|(_, when, why)| (*when, *why))
}

/// How to offer the number at `pointer`, when its name says.
pub fn hint(pointer: &str) -> Option<Hint> {
    if let Some((_, hint)) = PLACES.iter().find(|(place, _)| *place == pointer) {
        return Some(*hint);
    }
    let name = pointer.rsplit('/').next().unwrap_or(pointer);
    // How large a module of a panel is drawn, whatever the module: percent
    // (50 to 200), not the pixels any other size is in.
    if name == "size" && pointer.starts_with("/desktop/shell/panels/0/looks/") {
        return Some(of(50.0, 200.0, 5.0, "%"));
    }
    if let Some((_, hint)) = NAMES.iter().find(|(known, _)| *known == name) {
        return Some(*hint);
    }
    if BYTE_ENDINGS.iter().any(|ending| name.ends_with(ending)) {
        return Some(of(0.0, 255.0, 1.0, ""));
    }
    if name.ends_with("_ms") {
        return Some(of(0.0, 5000.0, 10.0, "ms"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_that_wait_are_settings_and_say_why() {
        for (place, when, why) in WAITS {
            assert!(
                crate::schema().at(place).is_some(),
                "{place} is no setting of the schema"
            );
            assert!(!when.is_empty() && why.len() > 20, "{place}");
            assert_eq!(waits(place), Some((*when, *why)));
        }
        assert_eq!(waits("/desktop/animations/enabled"), None);
    }

    #[test]
    fn the_settings_of_one_system_are_settings_and_say_why() {
        for (place, system, why) in ONLY {
            assert!(
                crate::schema().at(place).is_some(),
                "{place} is no setting of the schema"
            );
            assert!(why.len() > 20, "{place}");
            assert_eq!(only_on(place), Some((*system, *why)));
        }
        assert_eq!(only_on("/desktop/animations/enabled"), None);
        assert_eq!(
            only_on("/desktop/shell/glass/tint"),
            None,
            "the part says it"
        );
    }

    /// What no border is drawn as is refused in a file with its name, and
    /// is not among what a form offers.
    #[test]
    fn a_border_is_offered_only_in_the_styles_that_are_drawn() {
        let node = crate::schema()
            .at("/desktop/appearance/border_style")
            .expect("the setting");
        let crate::Kind::Choice(words) = node.kind() else {
            panic!("a choice of words");
        };
        let mut offered: Vec<String> = words.iter().map(|word| word.value.to_string()).collect();
        offered.sort();
        assert_eq!(offered, ["Dashed", "Double", "Rounded", "Square"]);
    }

    #[test]
    fn a_range_by_its_whole_place_is_the_place_of_a_setting() {
        for (place, _) in PLACES {
            assert!(
                crate::schema().at(place).is_some(),
                "{place} is no setting of the schema: its range is offered nowhere"
            );
        }
    }

    #[test]
    fn a_slider_offers_nothing_the_model_refuses() {
        // The settings the model limits (`DesktopConfig::validate` and
        // the parts' own), each with what it accepts.
        let limits: &[(&str, f64, f64)] = &[
            ("/desktop/appearance/border_width", 1.0, 32.0),
            ("/desktop/layouts/gaps_in", 0.0, 500.0),
            ("/desktop/layouts/gaps_out", 0.0, 500.0),
            ("/desktop/layouts/space/snap", 0.0, 200.0),
            ("/desktop/layouts/master/ratio", 0.1, 0.9),
            ("/desktop/layouts/centered/ratio", 0.1, 0.9),
            ("/desktop/layouts/ultrawide/ratio", 0.1, 0.9),
            ("/desktop/layouts/dwindle/ratio", 0.1, 0.9),
            ("/desktop/layouts/master/count", 1.0, 8.0),
            ("/desktop/layouts/centered/count", 1.0, 8.0),
            ("/desktop/layouts/bsp/split", 0.1, 0.9),
            ("/desktop/layouts/spiral/split", 0.1, 0.9),
            ("/desktop/layouts/scrolling/column_width", 0.1, 1.0),
            ("/desktop/workspaces/0/border_width", 1.0, 32.0),
            ("/desktop/appearance/window_opacity", 20.0, 255.0),
            ("/desktop/appearance/inactive_window_opacity", 20.0, 255.0),
            ("/desktop/appearance/stackbar/height", 10.0, 200.0),
            ("/desktop/appearance/invisible_borders/size", 1.0, 200.0),
            ("/desktop/appearance/shadow/radius", 0.0, 200.0),
            ("/desktop/appearance/shadow/offset_x", -200.0, 200.0),
            ("/desktop/appearance/glow/radius", 0.0, 200.0),
            ("/desktop/animations/fps", 30.0, 240.0),
            ("/desktop/animations/workspace/duration_ms", 16.0, 5000.0),
            ("/desktop/animations/session/duration_ms", 0.0, 5000.0),
            ("/desktop/tile_swap/preview_opacity", 0.0, 1.0),
            ("/desktop/zones/loose_icon_size", 16.0, 256.0),
            ("/desktop/zones/zones/0/icon_size", 16.0, 256.0),
            ("/desktop/zones/look/opacity", 0.0, 100.0),
            ("/desktop/zones/zones/0/look/opacity", 0.0, 100.0),
            ("/desktop/zones/look/corner_radius", 0.0, 64.0),
            ("/desktop/zones/zones/0/look/corner_radius", 0.0, 64.0),
            ("/desktop/zones/look/icon_saturation", 0.0, 100.0),
            ("/desktop/zones/zones/0/look/icon_saturation", 0.0, 100.0),
            ("/desktop/zones/roll_up/expand_delay_ms", 0.0, 10000.0),
            ("/desktop/zones/roll_up/collapse_delay_ms", 0.0, 10000.0),
            ("/desktop/zones/timed_rules/every_minutes", 0.0, 10080.0),
            ("/desktop/zones/snap/distance", 0.0, 200.0),
            ("/desktop/zones/snap/gap", 0.0, 200.0),
            ("/desktop/zones/snap/grid", 0.0, 1000.0),
            ("/desktop/zones/auto/min_items", 1.0, 1000.0),
            ("/desktop/bindings/0/long_press_ms", 100.0, 10000.0),
            ("/desktop/gestures/idle_timeout_ms", 50.0, 5000.0),
            ("/desktop/gestures/axis_lock_ratio", 1.0, 3.0),
            ("/desktop/gestures/profiles/0/fingers", 2.0, 5.0),
            ("/desktop/gestures/profiles/0/distance_percent", 2.0, 100.0),
            ("/desktop/hot_corners/size", 1.0, 64.0),
            ("/desktop/hot_corners/delay_ms", 0.0, 5000.0),
            ("/desktop/input/keyboard/repeat_delay_ms", 100.0, 2000.0),
            ("/desktop/input/touchpad/speed", -1.0, 1.0),
            ("/desktop/outputs/0/scale", 0.5, 4.0),
            ("/desktop/focus/history_size", 1.0, 256.0),
            ("/desktop/shell/notifications/shown", 1.0, 10.0),
            ("/desktop/shell/notifications/stay_seconds", 1.0, 60.0),
            ("/desktop/animations/speed", 25.0, 400.0),
            ("/desktop/shell/panels/0/looks/clock/size", 50.0, 200.0),
            ("/desktop/shell/panels/0/height", 16.0, 200.0),
            ("/desktop/shell/panels/0/margin", 0.0, 100.0),
        ];
        for (place, least, most) in limits {
            let offered = hint(place).unwrap_or_else(|| panic!("{place} has no range"));
            assert!(
                offered.min >= *least && offered.max <= *most,
                "{place} is offered from {} to {}; the model takes {least} to {most}",
                offered.min,
                offered.max
            );
        }
    }
}
