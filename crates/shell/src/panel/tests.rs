use super::*;

/// A hint that could not be shown yet opens at the next step that
/// still wants it, at once; another thing's hint waits as ever.
#[test]
fn a_hint_not_shown_yet_opens_when_asked_again() {
    let now = std::time::Instant::now();
    let mut hints: Hints<u32> = Hints::default();
    assert!(matches!(hints.step(Some("Mail"), now), HintStep::Wait(_)));
    let later = now + HINT_AFTER;
    assert_eq!(hints.step(Some("Mail"), later), HintStep::Open(None));
    hints.not_yet("Mail", later);
    assert_eq!(hints.step(Some("Mail"), later), HintStep::Open(None));
    hints.not_yet("Mail", later);
    assert!(matches!(
        hints.step(Some("Notes"), later),
        HintStep::Wait(_)
    ));
}

/// Two displays side by side, each with a panel at the top; the right
/// one has the keyboard.
fn two_rooms() -> Vec<Room> {
    vec![
        Room {
            work: (0, 32, 1920, 1048),
            bars: vec![(0, 0, 1920, 32)],
            scale: 1.0,
            focused: false,
            name: String::new(),
        },
        Room {
            work: (1920, 40, 2560, 1400),
            bars: vec![(1920, 0, 2560, 40)],
            scale: 1.25,
            focused: true,
            name: String::new(),
        },
    ]
}

/// What is pressed on a panel opens on that panel's display, not on
/// the one whose workspace has the keyboard.
#[test]
fn what_a_panel_asks_for_opens_on_its_own_display() {
    let rooms = two_rooms();
    let left = room_on(&rooms, On::Panel((0, 0, 1920, 32))).expect("a room");
    assert_eq!(left.work, (0, 32, 1920, 1048));
    let right = room_on(&rooms, On::Panel((1920, 0, 2560, 40))).expect("a room");
    assert_eq!(right.work, (1920, 40, 2560, 1400));
    // A key: the display with the keyboard.
    let keys = room_on(&rooms, On::Keyboard).expect("a room");
    assert!(keys.focused);
}

/// A panel whose rectangle the state no longer gives as it was (it
/// floats off the edge, or was moved since) is still on the display
/// its middle is on, or the nearest.
#[test]
fn a_panel_not_among_the_rooms_is_on_the_display_it_is_over() {
    let rooms = two_rooms();
    let floating = room_on(&rooms, On::Panel((100, 4, 800, 28))).expect("a room");
    assert_eq!(floating.work.0, 0);
    let above_right = room_on(&rooms, On::Panel((3000, -50, 400, 30))).expect("a room");
    assert_eq!(above_right.work.0, 1920);
    assert!(room_on(&[], On::Panel((0, 0, 10, 10))).is_none());
    assert!(room_on(&[], On::Keyboard).is_none());
}

/// What a person wrote as the clock's format reads as it did.
#[test]
fn the_clock_writes_the_time_as_its_format_says() {
    let now = jiff::civil::date(2026, 11, 18)
        .at(9, 5, 7, 0)
        .in_tz("UTC")
        .expect("a time");
    for (format, said) in [
        ("%a %d %b  %H:%M", "Wed 18 Nov  09:05"),
        ("%H:%M", "09:05"),
        ("%H:%M:%S", "09:05:07"),
        ("%T", "09:05:07"),
        ("%R", "09:05"),
        ("%I:%M %p", "09:05 AM"),
        ("%l:%M %P", " 9:05 am"),
        ("%-H.%M", "9.05"),
        ("%A, %-d %B %Y", "Wednesday, 18 November 2026"),
        ("%e %h %y", "18 Nov 26"),
        ("%F", "2026-11-18"),
        ("%D", "11/18/26"),
        ("%d.%m.%Y", "18.11.2026"),
        ("%j", "322"),
        ("%u %w", "3 3"),
        ("%c", "Wed Nov 18 09:05:07 2026"),
        ("%x", "11/18/26"),
        ("%X", "09:05:07"),
        ("%s", "1794992707"),
        ("%v", "18-Nov-2026"),
        ("%+", "2026-11-18T09:05:07+00:00"),
        ("%Z", "+00:00"),
        ("%H:%M:%S%.3f", "09:05:07.000"),
        ("%U %W %V %G %C", "46 46 47 2026 20"),
        ("%%c", "%c"),
        ("%z", "+0000"),
        ("%:z", "+00:00"),
        ("100%%", "100%"),
        ("now", "now"),
        // What is no format shows as it is written.
        ("%!", "%!"),
    ] {
        assert_eq!(clock_text(format, &now), said, "{format}");
    }
}

#[test]
fn the_taskbar_has_the_windows_of_the_shown_workspace() {
    let window = |id: u64, title: &str, focused: bool| serde_json::json!({"window_id": id, "title": title, "class": "app", "is_focused": focused});
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 2}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [window(9, "elsewhere", true)]},
            {"id": 2, "name": "2", "detailed_windows": [
                window(1, "editor", false),
                window(2, "", true),
                {"window_id": 3, "title": "border", "is_border_window": true},
            ]},
        ]
    });
    let view = view_of(&monitor);
    let ids: Vec<u64> = view.tasks.iter().map(|task| task.id).collect();
    assert_eq!(ids, [1, 2]);
    assert!(view.tasks[1].focused && !view.tasks[0].focused);
    // A window without a title is known by its program.
    assert_eq!(task_label(&view.tasks[1]), "app");
    let long = Task {
        id: 4,
        title: "A very long title of a window that goes on".to_string(),
        class: String::new(),
        icon: String::new(),
        focused: false,
        shown: true,
        minimized: false,
        floating: false,
        on_top: false,
        urgent: false,
        facts: Default::default(),
        app: String::new(),
    };
    let label = task_label(&long);
    // (Cut at 24 letters; a space the cut ends on is left out.)
    assert_eq!(label, "A very long title of a…");
    assert!(label.ends_with('…') && label.starts_with("A very long title"));
}

#[test]
fn the_wallpapers_accent_is_read_from_the_state() {
    assert_eq!(
        accent(&serde_json::json!({"accent_rgb": 0xE63939})),
        Some((230, 57, 57))
    );
    // The configuration's own accent holds: nothing is named.
    assert_eq!(accent(&serde_json::json!({"accent_rgb": null})), None);
    assert_eq!(accent(&serde_json::json!({})), None);
}
use serde_json::json;

fn state() -> Value {
    json!({"monitors": [
        {"name": "gevrek-1", "connector": "DP-1", "is_focused": true, "workspace": {"id": 2},
         "workspaces": [
            {"id": 1, "name": "1", "layout_type": "Dwindle", "detailed_windows": [{"title": "mail", "is_focused": false}]},
            {"id": 2, "name": "2", "layout_type": "MasterStack", "detailed_windows": [
                {"title": "editor", "is_focused": false}, {"title": "terminal", "is_focused": true}]},
            {"id": 3, "name": "3", "layout_type": "Grid", "detailed_windows": []}]},
        {"name": "HEADLESS-2", "connector": "", "is_focused": false, "workspace": {"id": 9},
         "workspaces": [{"id": 9, "name": "9", "layout_type": "Columns", "detailed_windows": []}]},
    ]})
}

/// The state as the window manager gives it on Windows: displays by
/// the name of their model, the panel's rectangle with each.
fn windows_state() -> Value {
    json!({
        "active_binding_submap": "default",
        "notices": [{"id": "a", "title": "Shift and drag", "text": "FancyZones has it too."}],
        "monitors": [
            {"name": "Monitor ACM2702 (1)", "connector": "", "is_focused": true,
             "position": {"x": 0.0, "y": 0.0}, "size": {"width": 2560, "height": 1440},
             "bar_position": {"x": 6.0, "y": 6.0}, "bar_size": {"width": 2548, "height": 36},
             "workspace": {"id": 1},
             "workspaces": [
                {"id": 1, "name": "Workspace 1", "layout_type": "BSP", "tiling_enabled": true,
                 "total_windows": 2, "detailed_windows": [],
                 "windows": [{"title": "notes", "is_focused": true}]},
                {"id": 2, "name": "mail", "layout_type": "BSP", "tiling_enabled": true,
                 "total_windows": 3, "detailed_windows": []}]},
            {"name": "Monitor ACM2702 (2)", "connector": "", "is_focused": false,
             "position": {"x": 2560.0, "y": 0.0}, "size": {"width": 2560, "height": 1440},
             "bar_position": {"x": 2566.0, "y": 6.0}, "bar_size": {"width": 2548, "height": 36},
             "workspace": {"id": 7},
             "workspaces": [{"id": 7, "name": "", "layout_type": "Grid", "tiling_enabled": false,
                             "total_windows": 0, "detailed_windows": []}]},
        ]
    })
}

#[test]
fn a_displays_part_of_the_state_is_what_its_panel_shows() {
    let first = view(&state(), "DP-1").expect("the first display");
    let names: Vec<(&str, bool, usize)> = first
        .tabs
        .iter()
        .map(|tab| (tab.name.as_str(), tab.shown, tab.windows))
        .collect();
    assert_eq!(names, [("1", false, 1), ("2", true, 2), ("3", false, 0)]);
    assert_eq!(first.layout, "MasterStack");
    assert_eq!(first.title, "terminal");
    assert!(first.focused);
    assert!(!first.floating);
    // A display known by its name only (one without a connector).
    let second = view(&state(), "HEADLESS-2").expect("the second display");
    assert_eq!(second.tabs.len(), 1);
    assert_eq!(second.title, "");
    assert!(!second.focused);
    assert!(view(&state(), "HDMI-A-1").is_none());
}

#[test]
fn a_workspace_is_shown_by_its_name_or_by_its_number() {
    assert_eq!(tab_label("Workspace", 0), "1");
    assert_eq!(tab_label("", 2), "3");
    assert_eq!(tab_label("Workspace 4", 3), "4");
    assert_eq!(tab_label("code", 1), "code");
    assert_eq!(tab_label("Workspace four", 3), "Workspace four");
    assert_eq!(tab_label("2", 1), "2");
}

#[test]
fn a_notice_is_told_once_when_it_arises_and_again_when_it_comes_back() {
    let notice = |id: &str| Notice {
        id: id.to_string(),
        title: format!("about {id}"),
        text: String::new(),
    };
    let mut told = std::collections::HashSet::new();
    let first = arisen(&[notice("keys")], &mut told);
    assert_eq!(first, [notice("keys")]);
    // The state is asked for again and says the same: nothing new.
    assert!(arisen(&[notice("keys")], &mut told).is_empty());
    // Another arises beside it.
    assert_eq!(
        arisen(&[notice("keys"), notice("zones")], &mut told),
        [notice("zones")]
    );
    // The first went; later it is there again.
    assert!(arisen(&[notice("zones")], &mut told).is_empty());
    assert_eq!(
        arisen(&[notice("zones"), notice("keys")], &mut told),
        [notice("keys")]
    );
    assert!(arisen(&[], &mut told).is_empty() && told.is_empty());
}

#[test]
fn the_state_on_windows_is_read_as_the_bar_before_read_it() {
    let state = windows_state();
    let first = view(&state, "Monitor ACM2702 (1)").expect("the first display");
    let tabs: Vec<(&str, usize)> = first
        .tabs
        .iter()
        .map(|tab| (tab.label.as_str(), tab.windows))
        .collect();
    // Windows are counted where they are not listed one by one.
    assert_eq!(tabs, [("1", 2), ("mail", 3)]);
    // The title, where only the short list of windows has it.
    assert_eq!(first.title, "notes");
    let second = view(&state, "Monitor ACM2702 (2)").expect("the second display");
    assert_eq!(second.tabs[0].label, "1");
    assert!(second.floating);
    assert_eq!(notices(&state).len(), 1);
    assert_eq!(notices(&state)[0].title, "Shift and drag");
    assert_eq!(notices(&state)[0].id, "a");
    assert_eq!(mode(&state), "");
    assert_eq!(mode(&json!({"active_binding_submap": "resize"})), "resize");
    assert_eq!(notices_label(1), "1 notice");
    assert_eq!(notices_label(3), "3 notices");
}

#[test]
fn a_panel_is_where_the_window_manager_keeps_room_for_it_on_each_display() {
    let found = places(&windows_state());
    assert_eq!(
        found,
        [
            ("Monitor ACM2702 (1)".to_string(), (6, 6, 2548, 36)),
            ("Monitor ACM2702 (2)".to_string(), (2566, 6, 2548, 36)),
        ]
    );
    // No panel in the configuration: the state has no rectangle, and
    // no panel is wanted. (The first state has none.)
    assert!(places(&state()).is_empty());
    // Two displays that came with one name are still two panels, and
    // one without a name has one too.
    let twins = json!({"monitors": [
        {"name": "Monitor X", "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
        {"name": "Monitor X", "bar_position": {"x": 800.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
        {"name": "", "bar_position": {"x": 1600.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
        {"name": "Monitor Y", "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 0, "height": 30}},
    ]});
    let names: Vec<String> = places(&twins).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Monitor X", "Monitor X #1", "#2"]);
}

#[test]
fn the_panels_that_are_open_are_brought_in_line_with_the_ones_wanted() {
    let at = |name: &str, x: i32| (name.to_string(), (x, 6, 800, 36));
    // Nothing open, two wanted.
    let first = plan(&[], &[at("one", 0), at("two", 800)]);
    assert_eq!(first.open, [at("one", 0), at("two", 800)]);
    assert!(first.close.is_empty() && first.put.is_empty());
    // Nothing changed: nothing to do.
    assert_eq!(
        plan(
            &[at("one", 0), at("two", 800)],
            &[at("one", 0), at("two", 800)]
        ),
        Plan::default()
    );
    // A display went, another moved, a third came.
    let later = plan(
        &[at("one", 0), at("two", 800)],
        &[at("two", 0), at("three", 800)],
    );
    assert_eq!(later.close, ["one"]);
    assert_eq!(later.put, [at("two", 0)]);
    assert_eq!(later.open, [at("three", 800)]);
    // Switched off: all go.
    assert_eq!(plan(&[at("one", 0)], &[]).close, ["one"]);
}

#[test]
fn the_panel_asks_for_the_state_after_what_changes_it_and_not_after_the_rest() {
    for kind in [
        "workspace.switched",
        "workspace.renamed",
        "layout.changed",
        "layout.canvas_changed",
        "output.added",
        "window.created",
        "window.destroyed",
        "window.focused",
        "window.metadata_changed",
        "window.drag_ended",
        "window.workspace_changed",
        "dispatch.succeeded",
        "configuration.reloaded",
    ] {
        assert!(follows(kind), "{kind}");
    }
    // These come many times a second while a window is dragged or a
    // gesture is made, and change nothing a panel shows.
    for kind in [
        "window.moved",
        "window.resized",
        "window.drag_started",
        "gesture.updated",
        "binding.triggered",
        "shell.command",
        "dispatch.failed",
        "runtime.stopping",
    ] {
        assert!(!follows(kind), "{kind}");
    }
}

#[test]
fn a_window_the_state_never_had_is_no_reason_to_ask_when_it_goes() {
    let state = json!({"monitors": [{"workspaces": [
        {"windows": [{"window_id": 7}], "detailed_windows": [{"window_id": 8}]},
        {"windows": [], "detailed_windows": [{"window_id": 9}]},
    ]}]});
    let known = windows(&state);
    assert_eq!(known.len(), 3);
    // A tooltip of some program closed: not among the windows.
    assert!(!concerns("window.destroyed", Some(1234), &known));
    assert!(!concerns("window.metadata_changed", Some(1234), &known));
    assert!(!concerns("window.unmapped", Some(1234), &known));
    // One of the windows closed, or has another title.
    assert!(concerns("window.destroyed", Some(8), &known));
    assert!(concerns("window.metadata_changed", Some(7), &known));
    // Not said which window: asked, to be sure.
    assert!(concerns("window.destroyed", None, &known));
    // A window that is new cannot be known yet, and the focus may have
    // left the windows the state has.
    assert!(concerns("window.created", Some(1234), &known));
    assert!(concerns("window.focused", Some(1234), &known));
    assert!(concerns("workspace.switched", None, &known));
    // What changes nothing on a panel stays so.
    assert!(!concerns("window.moved", Some(8), &known));
    // A window let go of, or told to be on another workspace or
    // display: asked, whichever window it is.
    assert!(concerns("window.drag_ended", Some(8), &known));
    assert!(concerns("window.workspace_changed", None, &known));
}

/// Two displays side by side as the window manager tells of them,
/// each with two workspaces. The rectangles are what they are on a
/// desktop in use, and say nothing of whose a window is: `2` floats
/// across the edge with most of it on the second display, `3` is on a
/// workspace that is put away (below its display), `4` is minimized,
/// and `6` is on its way in from beside its display, over the first.
fn two_displays() -> Value {
    let window = |id: u64, title: &str, x: i32, y: i32, focused: bool| {
        json!({"window_id": id, "title": title, "class": "app", "is_focused": focused,
                   "position": {"x": x, "y": y}, "size": {"width": 1600, "height": 900}})
    };
    json!({"monitors": [
        {"name": "Monitor GSM5B7F", "connector": "", "is_primary": true, "is_focused": true,
         "position": {"x": 0, "y": 0}, "size": {"width": 2560, "height": 1440},
         "workspace": {"id": 0, "name": "Saturn"},
         "workspaces": [
            {"id": 0, "name": "Saturn", "layout_type": "Dwindle", "total_windows": 2,
             "detailed_windows": [window(1, "editor", 0, 40, true),
                                  window(2, "notes", 1700, 200, false)]},
            {"id": 1, "name": "Web", "layout_type": "Floating", "total_windows": 2,
             "detailed_windows": [window(3, "browser", 300, 1500, true),
                                  window(4, "mail", -32000, -32000, false)]}]},
        {"name": "Monitor GSM5C4D", "connector": "", "is_primary": false, "is_focused": false,
         "position": {"x": 2560, "y": 0}, "size": {"width": 2560, "height": 1440},
         "workspace": {"id": 1, "name": "Web"},
         "workspaces": [
            {"id": 0, "name": "Saturn", "layout_type": "Dwindle", "total_windows": 1,
             "detailed_windows": [window(5, "terminal", 2600, 1500, true)]},
            {"id": 1, "name": "Web", "layout_type": "Floating", "total_windows": 1,
             "detailed_windows": [window(6, "video", 400, 40, true)]}]},
    ]})
}

/// What was reported: a window of one display in the taskbar of the
/// other's panel. A panel has the windows of its own display's
/// workspaces, as the window manager lists them, and of no other,
/// wherever on the desktop their rectangles are.
#[test]
fn a_panel_has_its_own_displays_windows_and_no_others() {
    let state = two_displays();
    let ids = |tasks: &[Task]| tasks.iter().map(|task| task.id).collect::<Vec<u64>>();
    let views: Vec<(String, View)> = displays(&state)
        .into_iter()
        .enumerate()
        .map(|(index, (name, monitor))| (name, view_at(monitor, Some(index))))
        .collect();
    let (first, second) = (&views[0].1, &views[1].1);
    assert_eq!(ids(&first.tasks), [1, 2], "the shown workspace's");
    assert_eq!(ids(&first.all_tasks), [1, 2, 3, 4], "every workspace's");
    assert_eq!(ids(&second.tasks), [6]);
    assert_eq!(ids(&second.all_tasks), [5, 6]);
    // No window is on two panels, and none of the state's is on none.
    let mut all: Vec<u64> = ids(&first.all_tasks);
    all.extend(ids(&second.all_tasks));
    all.sort_unstable();
    assert_eq!(all, [1, 2, 3, 4, 5, 6]);
    // The same of the tabs, their counts and the title a panel shows.
    let tabs = |view: &View| {
        view.tabs
            .iter()
            .map(|tab| (tab.name.clone(), tab.shown, tab.windows))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        tabs(first),
        [
            ("Saturn".to_string(), true, 2),
            ("Web".to_string(), false, 2)
        ]
    );
    assert_eq!(
        tabs(second),
        [
            ("Saturn".to_string(), false, 1),
            ("Web".to_string(), true, 1)
        ]
    );
    assert_eq!(
        (first.title.as_str(), second.title.as_str()),
        ("editor", "video")
    );
    assert!(first.focused && !second.focused);
}

/// The menu of a window of the taskbar: the window floats and is kept
/// on top as the state says, a tiled one cannot be kept on top, and
/// the line asks for the other of what it is.
#[test]
fn the_menu_of_a_window_keeps_a_floating_one_on_top_or_lets_it_go() {
    use gevrek_model::command::{DispatchCommand, WindowSelector};
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "tiled", "is_floating": false},
                {"window_id": 2, "title": "floating", "is_floating": true},
                {"window_id": 3, "title": "pinned", "is_floating": true, "is_always_on_top": true},
            ]},
        ]
    });
    let view = view_of(&monitor);
    let [tiled, floating, pinned] = [&view.tasks[0], &view.tasks[1], &view.tasks[2]];
    assert!(!tiled.floating && floating.floating && pinned.on_top && !floating.on_top);
    assert!(TaskAction::Centre.live(tiled));
    assert!(!TaskAction::OnTop.live(tiled));
    assert!(TaskAction::OnTop.live(floating) && TaskAction::OnTop.live(pinned));
    let asked = |task: &Task| -> DispatchCommand {
        serde_json::from_str(&TaskAction::OnTop.command(&view, task).unwrap()).unwrap()
    };
    assert_eq!(
        asked(floating),
        DispatchCommand::SetWindowPinned {
            selector: WindowSelector::Handle(2),
            enabled: true
        }
    );
    assert_eq!(
        asked(pinned),
        DispatchCommand::SetWindowPinned {
            selector: WindowSelector::Handle(3),
            enabled: false
        }
    );
    let centred: DispatchCommand =
        serde_json::from_str(&TaskAction::Centre.command(&view, tiled).unwrap()).unwrap();
    assert!(matches!(
        centred,
        DispatchCommand::ToggleWindowCentered { .. }
    ));
}

/// A press on a panel is for that panel's display: its workspace of
/// that name (both displays have a `Web`), and a window brought to
/// the middle comes to the middle of that display.
#[test]
fn a_press_on_a_panel_is_for_its_own_display() {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let state = two_displays();
    for (name, monitor) in displays(&state) {
        let view = view_of(monitor);
        let web = view.tabs.iter().position(|tab| tab.name == "Web").unwrap();
        let shown: DispatchCommand = serde_json::from_str(&show_tab(&view, web).unwrap()).unwrap();
        assert_eq!(
            shown,
            DispatchCommand::FocusMonitorWorkspace {
                target: MonitorTarget::Name(name.clone()),
                workspace: WorkspaceSelector::Name("Web".to_string()),
            }
        );
        let centred: DispatchCommand =
            serde_json::from_str(&centre_window(&view, 3).unwrap()).unwrap();
        assert!(
            matches!(&centred, DispatchCommand::ToggleWindowCentered {
                    target: MonitorTarget::Name(display), ..
                } if *display == name),
            "{centred:?}"
        );
        // The wheel goes round this display's workspaces.
        let next = wheel_to(&view, 1).unwrap();
        assert!(next < view.tabs.len() && !view.tabs[next].shown);
    }
}

/// The state after a window was dragged to the other display: it is
/// that display's, and gone from the one it left.
#[test]
fn a_window_that_went_to_the_other_display_is_on_that_panel_alone() {
    let mut state = two_displays();
    let moved = state["monitors"][0]["workspaces"][0]["detailed_windows"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    state["monitors"][1]["workspaces"][1]["detailed_windows"]
        .as_array_mut()
        .unwrap()
        .push(moved);
    let ids = |index: usize| {
        view_of(&state["monitors"][index])
            .all_tasks
            .iter()
            .map(|task| task.id)
            .collect::<Vec<u64>>()
    };
    assert_eq!(ids(0), [1, 3, 4]);
    assert_eq!(ids(1), [5, 6, 2]);
}

/// On Linux a panel asks for its display by the connector's name. A
/// display whose name is what another's connector is called is not
/// that other one.
#[test]
fn a_display_is_found_by_its_connector_before_any_name() {
    let state = json!({"monitors": [
        {"name": "DP-2", "connector": "DP-1", "workspace": {"id": 1},
         "workspaces": [{"id": 1, "name": "one", "detailed_windows": [{"window_id": 1}]}]},
        {"name": "Second", "connector": "DP-2", "workspace": {"id": 2},
         "workspaces": [{"id": 2, "name": "two", "detailed_windows": [{"window_id": 2}]}]},
    ]});
    let ids = |output: &str| {
        view(&state, output).map(|view| view.tasks.iter().map(|task| task.id).collect::<Vec<u64>>())
    };
    assert_eq!(ids("DP-1"), Some(vec![1]));
    assert_eq!(
        ids("DP-2"),
        Some(vec![2]),
        "the display on DP-2, not the one called so"
    );
    assert_eq!(ids("Second"), Some(vec![2]));
    assert_eq!(ids("HDMI-1"), None);
}

#[test]
fn a_panel_is_drawn_again_only_when_what_it_shows_changed() {
    // What a panel shows is compared as a whole: a state that says the
    // same again (after a window was only moved) is no reason to draw.
    let before = view(&windows_state(), "Monitor ACM2702 (1)");
    let mut state = windows_state();
    state["monitors"][0]["workspaces"][0]["windows"][0]["position"] = json!({"x": 5.0});
    assert_eq!(view(&state, "Monitor ACM2702 (1)"), before);
    state["monitors"][0]["workspaces"][0]["windows"][0]["title"] = json!("other");
    assert_ne!(view(&state, "Monitor ACM2702 (1)"), before);
}

#[test]
fn a_wheel_turned_fast_counts_on_from_where_it_was_heading() {
    // Three workspaces, the second shown; the panel is not told of
    // anything while the wheel turns.
    let view = view(&state(), "DP-1").expect("the first output");
    assert_eq!(view.tabs.iter().position(|tab| tab.shown), Some(1));
    let start = std::time::Instant::now();
    let after = |ms| start + std::time::Duration::from_millis(ms);
    let mut wheel = Wheel::default();
    assert_eq!(wheel.turn(&view, -1.0, after(0)), Some(2));
    assert_eq!(wheel.turn(&view, -1.0, after(30)), Some(0), "not 2 again");
    // Back to the one that is still shown here: asked for, since the
    // window manager is on its way elsewhere.
    assert_eq!(wheel.turn(&view, -1.0, after(60)), Some(1));
    // Half a notch is nothing yet.
    assert_eq!(wheel.turn(&view, -0.5, after(90)), None);
    // Long after, with the panel still showing the second (the switch
    // did not happen): counted from what is shown.
    assert_eq!(wheel.turn(&view, 1.5, after(5000)), Some(0));
    // One workspace: nowhere to go.
    let lone = super::view(&state(), "HEADLESS-2").expect("the second display");
    assert_eq!(Wheel::default().turn(&lone, 1.0, after(0)), None);
}

#[test]
fn the_wheel_goes_through_the_workspaces_a_notch_at_a_time() {
    let first = view(&state(), "DP-1").expect("the first display");
    // The second of three is shown.
    assert_eq!(wheel_to(&first, 1), Some(2));
    assert_eq!(wheel_to(&first, -1), Some(0));
    // Round the end, as the window manager's own next goes.
    assert_eq!(wheel_to(&first, 2), Some(0));
    assert_eq!(wheel_to(&first, -2), Some(2));
    assert_eq!(wheel_to(&first, 3), None, "once round is where it was");
    assert_eq!(wheel_to(&first, 0), None);
    let lone = view(&state(), "HEADLESS-2").expect("the second display");
    assert_eq!(wheel_to(&lone, 1), None);
    assert_eq!(wheel_to(&View::default(), 1), None);

    // A notch towards the user is the next workspace.
    let mut turned = -1.0;
    assert_eq!(steps(&mut turned), 1);
    assert_eq!(turned, 0.0);
    // Parts of a notch (a touchpad) add up.
    let mut turned = 0.0;
    let mut went = 0;
    for _ in 0..5 {
        turned += notches(egui::MouseWheelUnit::Point, 10.0);
        went += steps(&mut turned);
    }
    assert_eq!(went, -1);
    assert_eq!(notches(egui::MouseWheelUnit::Line, 2.0), 2.0);
}

#[test]
fn a_module_this_system_cannot_do_is_left_out_and_named() {
    assert!(works_here(&PanelModule::Workspaces));
    assert!(works_here(&PanelModule::Layout));
    assert!(works_here(&PanelModule::Title));
    assert!(works_here(&PanelModule::Clock));
    assert!(works_here(&PanelModule::Stats));
    assert!(works_here(&PanelModule::Spacer));
    assert!(!works_here(&PanelModule::Other("weather".to_string())));
    let mut bar = PanelProfile::default();
    bar.left.insert(0, PanelModule::Launcher);
    bar.right.push(PanelModule::Power);
    bar.right.push(PanelModule::Power);
    bar.centre.push(PanelModule::Other("weather".to_string()));
    let out = left_out(std::slice::from_ref(&bar));
    assert!(out.contains(&PanelModule::Other("weather".to_string())));
    // The launcher is there on every system.
    assert!(works_here(&PanelModule::Launcher));
    assert!(!out.contains(&PanelModule::Launcher));
    // The notifications and the power menu are the shell's own
    // surfaces, on every system.
    assert!(works_here(&PanelModule::Notifications));
    assert!(works_here(&PanelModule::Power));
    assert_eq!(out.len(), 1);
    // One that is not known is named once, however often it stands.
    bar.left.push(PanelModule::Other("weather".to_string()));
    assert_eq!(left_out(std::slice::from_ref(&bar)).len(), 1);
}

#[test]
fn a_surface_in_the_corner_keeps_clear_of_a_panel_at_the_top() {
    let found = rooms(&windows_state());
    assert_eq!(found.len(), 2);
    // No room for windows is told there: all of the display counts.
    assert_eq!(found[0].work, (0, 0, 2560, 1440));
    assert_eq!(found[0].bars, [(6, 6, 2548, 36)]);
    assert_eq!(found[0].scale, 1.0);
    assert!(found[0].focused && !found[1].focused);
    // Under the panel, at the right.
    assert_eq!(corner(&found[0], (380, 100), 12), (2168, 54, 380, 100));
    assert_eq!(corner(&found[1], (380, 100), 12), (4728, 54, 380, 100));
    // The room for windows where the state tells it (a taskbar at the
    // bottom), a panel at the bottom, and a scale.
    let state = json!({"monitors": [{
        "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 1080},
        "work_position": {"x": 0.0, "y": 0.0}, "work_size": {"width": 1920, "height": 1032},
        "bar_position": {"x": 0.0, "y": 996.0}, "bar_size": {"width": 1920, "height": 36},
        "scale": 1.5,
    }]});
    let room = &rooms(&state)[0];
    assert_eq!(room.work, (0, 0, 1920, 1032));
    assert_eq!(room.scale, 1.5);
    assert_eq!(corner(room, (570, 150), 18), (1332, 18, 570, 150));
    // No panel: at the top of the room. Never more than there is.
    let bare = Room {
        work: (0, 0, 800, 600),
        bars: Vec::new(),
        scale: 1.0,
        focused: true,
        name: String::new(),
    };
    assert_eq!(corner(&bare, (380, 100), 12), (408, 12, 380, 100));
    // Any corner of the room.
    use gevrek_model::settings::NotificationCorner as Corner;
    assert_eq!(
        corner_at(&bare, (380, 100), 12, Corner::TopLeft),
        (12, 12, 380, 100)
    );
    assert_eq!(
        corner_at(&bare, (380, 100), 12, Corner::BottomRight),
        (408, 488, 380, 100)
    );
    assert_eq!(
        corner_at(&bare, (380, 100), 12, Corner::BottomLeft),
        (12, 488, 380, 100)
    );
    // Over a panel at the bottom, under one at the top.
    let low = Room {
        bars: vec![(6, 558, 788, 36)],
        ..bare.clone()
    };
    assert_eq!(
        corner_at(&low, (380, 100), 12, Corner::BottomRight),
        (408, 446, 380, 100)
    );
    assert_eq!(
        corner_at(&low, (380, 100), 12, Corner::TopRight),
        (408, 12, 380, 100)
    );
    assert_eq!(corner(&bare, (380, 5000), 12), (408, 12, 380, 576));
    assert_eq!(corner(&bare, (5000, 100), 12).2, 776);
    assert!(rooms(&json!({"monitors": [{"name": "x"}]})).is_empty());
}

#[test]
fn a_tab_names_its_workspace_and_its_display_whatever_it_is_shown_by() {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let state = json!({"monitors": [
        {"name": "Left", "connector": "DP-1", "is_primary": true, "workspace": {"id": 4}, "workspaces": [
            {"id": 4, "name": "1", "title": "Mail", "configured": true},
            {"id": 5, "name": "2", "title": "2", "configured": true},
            {"id": 9, "name": "10", "title": "10"}
        ]},
        {"name": "Right", "connector": "DP-2", "workspace": {"id": 6}, "workspaces": [
            {"id": 6, "name": "1", "title": "1", "configured": true},
            // (A window manager that tells no title: the name.)
            {"id": 7, "name": "Workspace 2"}
        ]}
    ]});
    let left = view(&state, "DP-1").expect("the left display");
    let right = view(&state, "DP-2").expect("the right display");
    let labels =
        |view: &View| -> Vec<String> { view.tabs.iter().map(|tab| tab.label.clone()).collect() };
    assert_eq!(labels(&left), ["Mail", "2", "10"]);
    assert_eq!(labels(&right), ["1", "2"]);
    assert_eq!(left.tabs[0].name, "1");
    assert!(left.tabs[0].configured && !left.tabs[2].configured);
    assert_eq!(
        (left.place.name(), left.place.index, left.place.primary),
        ("DP-1", Some(0), true)
    );
    assert!(right.place.is_called("right") && right.place.index == Some(1));

    // Shown by the display's name and the workspace's, not by a place
    // among the tabs that may be another by now.
    let shown: DispatchCommand =
        serde_json::from_str(&show_tab(&left, 0).expect("a tab")).expect("a command");
    assert_eq!(
        shown,
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name("DP-1".to_string()),
            workspace: WorkspaceSelector::Name("1".to_string()),
        }
    );
    // A tab that is not there asks for nothing (and makes nothing).
    assert!(show_tab(&left, 3).is_none());
}

#[test]
fn a_new_name_for_a_tab_is_a_title_on_its_display_alone() {
    use gevrek_model::settings::DisplayRef;
    let config = gevrek_model::examples::starting_configuration();
    let (left, right) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
    let label = |config: &gevrek_model::Config, display: &DisplayRef, name: &str| {
        config
            .desktop
            .workspace_on(display, name)
            .map(|profile| profile.label().to_string())
    };
    let Renaming::Apply(first) = renaming(Some(&config), &left, "1", " Mail ") else {
        panic!("a title is written down");
    };
    assert_eq!(label(&first, &left, "1").as_deref(), Some("Mail"));
    assert_eq!(label(&first, &right, "1").as_deref(), Some("1"));
    // As often as one likes, each on what the one before left.
    let Renaming::Apply(second) = renaming(Some(&first), &left, "1", "Post") else {
        panic!("a second title is written down");
    };
    assert_eq!(label(&second, &left, "1").as_deref(), Some("Post"));
    assert_eq!(
        second.desktop.workspaces.len(),
        first.desktop.workspaces.len()
    );
    assert!(second.desktop.validate().is_empty());
    // The keys are what they were.
    assert_eq!(
        serde_json::to_value(&second.desktop.bindings).unwrap(),
        serde_json::to_value(&config.desktop.bindings).unwrap()
    );

    assert!(matches!(
        renaming(Some(&second), &left, "1", "Post"),
        Renaming::Nothing
    ));
    // What another workspace of the display is called: said, not done.
    assert!(matches!(
        renaming(Some(&second), &left, "2", "post"),
        Renaming::Refused(_)
    ));
    assert!(matches!(
        renaming(Some(&second), &left, "2", "3"),
        Renaming::Refused(_)
    ));
    // On the other display the title is free.
    assert!(matches!(
        renaming(Some(&second), &right, "2", "Post"),
        Renaming::Apply(_)
    ));
    assert!(matches!(
        renaming(None, &left, "1", "x"),
        Renaming::Refused(_)
    ));

    // A workspace of the moment is written down for its display, so
    // that the name it was given lasts.
    let Renaming::Apply(kept) = renaming(Some(&second), &left, "12", "Music") else {
        panic!("a workspace of the moment is kept");
    };
    assert_eq!(label(&kept, &left, "12").as_deref(), Some("Music"));
    assert_eq!(label(&kept, &right, "12"), None);
    assert!(kept.desktop.validate().is_empty());
    assert!(matches!(
        renaming(Some(&second), &left, "12", "Post"),
        Renaming::Refused(_)
    ));
}

#[test]
fn a_display_has_the_panels_the_configuration_gives_it() {
    use gevrek_model::settings::{DisplayRef, PanelOn};
    let common = PanelProfile {
        not_on: vec!["DP-2".to_string()],
        ..PanelProfile::default()
    };
    let own = PanelProfile {
        id: "second".to_string(),
        on: PanelOn::Only,
        only_on: vec!["dp-2".to_string()],
        left: vec![PanelModule::Clock],
        ..PanelProfile::default()
    };
    let rail = PanelProfile {
        id: "rail".to_string(),
        edge: PanelEdge::Left,
        ..PanelProfile::default()
    };
    let bars = [common, own, rail];
    // A display the window manager calls one thing and whose
    // connector is another: the panel that names its connector is its.
    let second = DisplayRef {
        names: vec!["Monitor B".to_string(), "DP-2".to_string()],
        index: Some(1),
        primary: false,
    };
    let first = DisplayRef::named("Monitor A");
    let id = |found: Option<&PanelProfile>| found.map(|bar| bar.id.clone());
    assert_eq!(
        id(bar_on(&bars, "second", "Monitor B", &second)).as_deref(),
        Some("second")
    );
    assert_eq!(id(bar_on(&bars, "main", "Monitor B", &second)), None);
    assert_eq!(
        id(bar_on(&bars, "main", "Monitor A", &first)).as_deref(),
        Some("main")
    );
    assert_eq!(id(bar_on(&bars, "second", "Monitor A", &first)), None);
    // One that is on every display is on both.
    assert!(bar_on(&bars, "RAIL", "Monitor A", &first).is_some());
    assert!(bar_on(&bars, "rail", "Monitor B", &second).is_some());
    // Not told which: the first that is on the display.
    assert_eq!(
        id(bar_on(&bars, "", "Monitor B", &second)).as_deref(),
        Some("second")
    );
    assert_eq!(
        id(bar_on(&bars, "", "Monitor A", &first)).as_deref(),
        Some("main")
    );
    // A display known by its name alone, which is the one asked by.
    assert!(bar_on(&bars, "second", "DP-2", &DisplayRef::default()).is_some());
}

#[test]
fn each_panel_of_a_display_has_a_key_and_a_place_of_its_own() {
    let state = json!({"monitors": [
        {"name": "Monitor A",
         "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 1080},
         "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 1920, "height": 30},
         "panels": [
            {"id": "main", "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 30}},
            {"id": "rail", "position": {"x": 0.0, "y": 30.0}, "size": {"width": 40, "height": 1050}},
            {"id": "gone", "position": {"x": 0.0, "y": 0.0}, "size": {"width": 0, "height": 30}},
         ]},
        // A window manager that tells of one panel and not which.
        {"name": "Monitor B",
         "bar_position": {"x": 1920.0, "y": 0.0}, "bar_size": {"width": 1920, "height": 30}},
    ]});
    let found = places(&state);
    assert_eq!(found.len(), 3);
    assert_eq!(
        (key_display(&found[0].0), key_panel(&found[0].0), found[0].1),
        ("Monitor A", "main", (0, 0, 1920, 30))
    );
    assert_eq!(
        (key_display(&found[1].0), key_panel(&found[1].0), found[1].1),
        ("Monitor A", "rail", (0, 30, 40, 1050))
    );
    assert_eq!(found[2].0, "Monitor B");
    assert_eq!(
        (key_display(&found[2].0), key_panel(&found[2].0)),
        ("Monitor B", "")
    );
    assert_ne!(found[0].0, found[1].0);
    // A surface in a corner keeps clear of each: under the one at
    // the top, right of the one down the left side.
    let room = &rooms(&state)[0];
    assert_eq!(room.bars.len(), 2);
    use gevrek_model::settings::NotificationCorner as Corner;
    let (x, y, _, _) = corner_at(room, (300, 100), 10, Corner::TopLeft);
    assert_eq!((x, y), (50, 40));
}

#[test]
fn a_workspace_of_a_display_is_shown_by_a_command_the_model_reads() {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let here: DispatchCommand =
        serde_json::from_str(&show_workspace_at("Monitor X", true, 2, "")).expect("a command");
    assert_eq!(
        here,
        DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Index(2)
        }
    );
    // On a display without the keyboard, the display is named.
    let there: DispatchCommand =
        serde_json::from_str(&show_workspace_at("Monitor X", false, 2, " ")).expect("a command");
    assert_eq!(
        there,
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name("Monitor X".to_string()),
            workspace: WorkspaceSelector::Index(2)
        }
    );
    // One that has a name is shown by it, on its display, wherever
    // among the display's workspaces it is by then.
    for focused in [true, false] {
        let named: DispatchCommand =
            serde_json::from_str(&show_workspace_at("Monitor X", focused, 2, "mail"))
                .expect("a command");
        assert_eq!(
            named,
            DispatchCommand::FocusMonitorWorkspace {
                target: MonitorTarget::Name("Monitor X".to_string()),
                workspace: WorkspaceSelector::Name("mail".to_string())
            }
        );
    }
}

#[test]
fn a_layout_is_named_as_the_state_names_it_and_read_in_words() {
    use gevrek_model::layout::LayoutType;
    assert_eq!(layout_name(LayoutType::MasterStack), "MasterStack");
    assert_eq!(layout_label("MasterStack"), "Master stack");
    assert_eq!(
        layout_label("UltrawideVerticalStack"),
        "Ultrawide vertical stack"
    );
    assert_eq!(layout_label("BSP"), "BSP");
    let command: gevrek_model::command::DispatchCommand =
        serde_json::from_str(&set_layout(LayoutType::Grid)).unwrap();
    assert!(matches!(
        command,
        gevrek_model::command::DispatchCommand::SetLayout {
            layout: LayoutType::Grid
        }
    ));
}

#[test]
fn the_command_of_a_tab_is_one_the_model_reads() {
    let command: gevrek_model::command::DispatchCommand =
        serde_json::from_str(&show_workspace("mail")).expect("a command");
    assert!(!matches!(
        command,
        gevrek_model::command::DispatchCommand::Unknown(_)
    ));
}

#[test]
fn a_hint_comes_when_the_pointer_has_rested_and_goes_with_it() {
    let start = std::time::Instant::now();
    let at = |ms| start + std::time::Duration::from_millis(ms);
    let mut hints: Hints<u32> = Hints::default();
    assert_eq!(hints.step(None, start), HintStep::Nothing);
    assert_eq!(hints.step(Some("Power"), start), HintStep::Wait(HINT_AFTER));
    assert!(matches!(
        hints.step(Some("Power"), at(200)),
        HintStep::Wait(_)
    ));
    assert_eq!(hints.step(Some("Power"), at(460)), HintStep::Open(None));
    hints.shown = Some((7, "Power".to_string()));
    assert_eq!(hints.step(Some("Power"), at(900)), HintStep::Nothing);
    // On to the next thing: its hint at once, the old one away.
    assert_eq!(
        hints.step(Some("Launcher"), at(950)),
        HintStep::Open(Some(7))
    );
    hints.shown = Some((8, "Launcher".to_string()));
    // The pointer left: away, and the next one waits again.
    assert_eq!(hints.step(None, at(1000)), HintStep::Close(8));
    assert_eq!(hints.step(None, at(1010)), HintStep::Nothing);
    assert!(matches!(
        hints.step(Some("Launcher"), at(1020)),
        HintStep::Wait(_)
    ));
    // Moving on before it came starts the wait again.
    assert!(matches!(
        hints.step(Some("Power"), at(1400)),
        HintStep::Wait(_)
    ));
    assert!(matches!(
        hints.step(Some("Power"), at(1700)),
        HintStep::Wait(_)
    ));
    assert_eq!(hints.step(Some("Power"), at(1860)), HintStep::Open(None));
}

#[test]
fn a_panel_narrower_than_its_display_stands_where_it_is_told() {
    let whole = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 36.0));
    let strip = strip_of(whole, 400.0, PanelAlign::Start, false);
    assert_eq!((strip.left(), strip.right()), (0.0, 400.0));
    let strip = strip_of(whole, 400.0, PanelAlign::Centre, false);
    assert_eq!((strip.left(), strip.right()), (300.0, 700.0));
    let strip = strip_of(whole, 400.0, PanelAlign::End, false);
    assert_eq!((strip.left(), strip.right()), (600.0, 1000.0));
    // Never wider than the display.
    assert_eq!(strip_of(whole, 5000.0, PanelAlign::Centre, false), whole);
    // Down a side: from the top.
    let side = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(40.0, 1000.0));
    let strip = strip_of(side, 300.0, PanelAlign::End, true);
    assert_eq!(
        (strip.top(), strip.bottom(), strip.width()),
        (700.0, 1000.0, 40.0)
    );
}

#[test]
fn the_surface_follows_the_bars_edge_height_and_margin() {
    let mut bar = PanelProfile::default();
    let before = geometry(&bar, None);
    bar.right.clear();
    assert_eq!(
        geometry(&bar, None),
        before,
        "what it shows does not move the surface"
    );
    bar.height += 6;
    assert_ne!(geometry(&bar, None), before);
}

#[test]
fn a_panel_is_drawn_with_what_it_shows_and_asks_for_nothing_by_itself() {
    // Drawn without a screen: every module's code runs.
    let bar = PanelProfile {
        left: vec![
            PanelModule::Launcher,
            PanelModule::Workspaces,
            PanelModule::Layout,
            PanelModule::Spacer,
            PanelModule::Stats,
        ],
        centre: vec![PanelModule::Title],
        right: vec![
            PanelModule::Notifications,
            PanelModule::Clock,
            PanelModule::Power,
            PanelModule::Sound,
            PanelModule::Battery,
            PanelModule::Network,
            PanelModule::Other("weather".to_string()),
        ],
        ..Default::default()
    };
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let context = egui::Context::default();
    let mut wheel = Wheel::default();
    // (With the sound, a battery and a network to show: the modules
    // for them are drawn too when the panel has them.)
    let system = SystemView {
        volume: Some((40, false)),
        battery: Some(gevrek_system::status::Battery {
            percent: 12,
            charging: false,
        }),
        network: Some(gevrek_system::status::Network {
            connected: true,
            wireless: true,
            name: "Home".to_string(),
        }),
        brightness: Some(60),
        privacy: Default::default(),
    };
    let mut frame = |events: Vec<egui::Event>, notices: usize, mode: &str| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 36.0),
            )),
            events,
            ..Default::default()
        };
        let mut asked = Asked::default();
        let mut output = context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar: &bar,
                    shadow: None,
                    icon_tint: None,
                    view: &view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices,
                    mode,
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                Some(&mut wheel),
            );
        });
        // No screen takes the pictures egui made.
        output.textures_delta.clear();
        asked
    };
    // Twice: the middle is placed by how wide it was the first time.
    frame(Vec::new(), 2, "resize");
    // (It says which part of its surface it is: all of it, as a strip.)
    let mut quiet = frame(Vec::new(), 2, "resize");
    assert_eq!(quiet.reach.len(), 1);
    quiet.reach.clear();
    assert_eq!(quiet, Asked::default());

    // A notch of the wheel towards the user over it: the next workspace.
    let notch = egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Wheel,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    };
    let asked = frame(vec![notch], 0, "");
    assert_eq!(asked.show, Some(1));
}

#[test]
fn a_panels_corners_have_radii_of_their_own_and_curve_outward_at_its_edge() {
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        margin: 0,
        corner_radius: 8,
        ..Default::default()
    };
    // One radius for all, or each its own; square where a curve joins.
    assert_eq!(corners_of(&bar, [false; 4]), egui::CornerRadius::same(8));
    bar.corners = Some([0, 4, 12, 300]);
    let corners = corners_of(&bar, [false; 4]);
    assert_eq!(
        (corners.nw, corners.ne, corners.se, corners.sw),
        (0, 4, 12, 100)
    );
    let corners = corners_of(&bar, [false, false, true, true]);
    assert_eq!((corners.se, corners.sw), (0, 0));
    // The blur behind it follows the roundest of them.
    bar.blur = true;
    bar.opacity = 200;
    let reach = [egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(100.0, 36.0),
    )];
    assert_eq!(soft_parts(&bar, &reach, true)[0].radius, 100.0);

    // No curves asked: none.
    let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 36.0));
    let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 48.0));
    assert!(flares(&bar, whole, whole, room).0.is_empty());
    bar.flare = 12;
    // From side to side: towards the windows at both ends, below it,
    // in the room the surface has beyond it; its lower corners square.
    let (curves, squared) = flares(&bar, whole, whole, room);
    assert_eq!(squared, [false, false, true, true]);
    assert_eq!(curves.len(), 2);
    assert_eq!(
        curves[0].square(),
        egui::Rect::from_min_max(egui::pos2(0.0, 36.0), egui::pos2(12.0, 48.0))
    );
    assert_eq!(
        curves[1].square(),
        egui::Rect::from_min_max(egui::pos2(1188.0, 36.0), egui::pos2(1200.0, 48.0))
    );
    // (And the surface is deeper by that much for it.)
    assert_eq!(
        overhang(&bar, None),
        if cfg!(target_os = "macos") { 0 } else { 12 }
    );
    // Without that room: not drawn.
    assert!(flares(&bar, whole, whole, whole).0.is_empty());
    // Its curve goes from the strip's edge to the display's, a
    // quarter of a circle about its centre.
    let curve = curves[0].curve();
    let (first, last) = (curve[0], *curve.last().expect("a curve"));
    assert!(
        (first - egui::pos2(12.0, 36.0)).length() < 0.01,
        "{first:?}"
    );
    assert!((last - egui::pos2(0.0, 48.0)).length() < 0.01, "{last:?}");
    for point in &curve {
        assert!(((*point - curves[0].centre).length() - 12.0).abs() < 0.01);
    }

    // Narrower than the display, in its middle: into the display
    // beside it, at the edge; its upper corners square. No deeper
    // than it is, and no deeper surface.
    bar.fit = PanelFit::Content;
    bar.flare = 50;
    let strip = egui::Rect::from_min_max(egui::pos2(400.0, 0.0), egui::pos2(800.0, 36.0));
    let (curves, squared) = flares(&bar, strip, whole, whole);
    assert_eq!(squared, [true, true, false, false]);
    assert_eq!(
        curves[0].square(),
        egui::Rect::from_min_max(egui::pos2(364.0, 0.0), egui::pos2(400.0, 36.0))
    );
    assert_eq!(
        curves[1].square(),
        egui::Rect::from_min_max(egui::pos2(800.0, 0.0), egui::pos2(836.0, 36.0))
    );
    assert_eq!(overhang(&bar, None), 0);
    // At the start of the edge: only at its other end.
    let start = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 36.0));
    let (curves, squared) = flares(&bar, start, whole, whole);
    assert_eq!((curves.len(), squared), (1, [false, true, false, false]));
    // At the bottom, and down a side, the same turned.
    bar.edge = PanelEdge::Bottom;
    assert_eq!(
        flares(&bar, strip, whole, whole).1,
        [false, false, true, true]
    );
    bar.edge = PanelEdge::Left;
    let tall = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(36.0, 1000.0));
    let side = egui::Rect::from_min_max(egui::pos2(0.0, 300.0), egui::pos2(36.0, 700.0));
    let (curves, squared) = flares(&bar, side, tall, tall);
    assert_eq!(squared, [true, false, false, true]);
    assert_eq!(
        curves[0].square(),
        egui::Rect::from_min_max(egui::pos2(0.0, 264.0), egui::pos2(36.0, 300.0))
    );
    bar.edge = PanelEdge::Right;
    assert_eq!(flares(&bar, side, tall, tall).1, [false, true, true, false]);
    // Not with room between it and the edge, nor drawn as islands.
    bar.edge = PanelEdge::Top;
    bar.margin = 6;
    assert!(flares(&bar, strip, whole, whole).0.is_empty());
    bar.margin = 0;
    bar.style = PanelStyle::Islands;
    assert!(flares(&bar, strip, whole, whole).0.is_empty());
}

#[test]
fn a_panel_from_side_to_side_draws_its_curves_below_it() {
    let bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        margin: 0,
        flare: 14,
        outline: 1,
        ..Default::default()
    };
    let deeper = overhang(&bar, None);
    assert_eq!(deeper, if cfg!(target_os = "macos") { 0 } else { 14 });
    if deeper == 0 {
        return;
    }
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let system = SystemView::default();
    let context = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1200.0, 36.0 + deeper as f32),
        )),
        ..Default::default()
    };
    let mut asked = Asked::default();
    let mut output = context.run_ui(input, |ui| {
        asked = draw(
            ui,
            &Shown {
                bar: &bar,
                shadow: None,
                icon_tint: None,
                view: &view,
                accent: egui::Color32::from_rgb(64, 224, 208),
                quiet: false,
                notices: 0,
                mode: "",
                recording: false,
                sharing: false,
                privacy: None,
                output: "Monitor ACM2702 (1)",
                tray: &[],
                system: &system,
                keyboard: None,
                extras: &Extras::default(),
                slide: 0.0,
                editing: false,
                pins: &[],
                order: &[],
                pins_locked: false,
                drop_over: None,
                numbers: false,
                keys: false,
                lively: &Lively::default(),
            },
            None,
        );
    });
    output.textures_delta.clear();
    // The pointer reaches the panel, not its curves.
    assert_eq!(asked.reach[0].height(), 36.0);
    // Both curves drawn below it, at its two ends.
    let below: Vec<egui::Rect> = output
        .shapes
        .iter()
        .map(|clipped| clipped.shape.visual_bounding_rect())
        .filter(|bounds| bounds.is_positive() && bounds.bottom() > 40.0)
        .collect();
    assert!(below
        .iter()
        .any(|bounds| bounds.left() < 1.0 && bounds.right() <= 15.0));
    assert!(below
        .iter()
        .any(|bounds| bounds.right() > 1199.0 && bounds.left() >= 1185.0));
}

#[test]
fn a_pill_is_filled_from_the_panels_colours_and_what_is_on_it_reads() {
    use gevrek_model::settings::{CapsuleFill, PanelCapsule};
    let bar = PanelProfile {
        background: (10, 10, 10),
        ..Default::default()
    };
    let ink = Ink {
        text: egui::Color32::from_rgb(230, 230, 230),
        accent: egui::Color32::from_rgb(250, 220, 60),
        upright: false,
        side: Default::default(),
        room: 100.0,
        face: None,
        size: 1.0,
        icon: None,
        peek: None,
        tint: None,
    };
    // Raised: the words, faint; the words as they are.
    let (fill, on) = capsule_colours(&bar, &PanelCapsule::default(), &ink);
    assert!(fill.a() < 60);
    assert_eq!(on.text, ink.text);
    // The panel's own colour, solid.
    let panel = PanelCapsule {
        fill: CapsuleFill::Panel,
        ..Default::default()
    };
    assert_eq!(
        capsule_colours(&bar, &panel, &ink).0,
        egui::Color32::from_rgb(10, 10, 10)
    );
    // On the (light) accent, dark words; on a dark colour of its own,
    // light ones; faint, the words as they are.
    let accent = PanelCapsule {
        fill: CapsuleFill::Accent,
        ..Default::default()
    };
    let (fill, on) = capsule_colours(&bar, &accent, &ink);
    assert_eq!(fill, ink.accent);
    assert!(theme::luminance(on.text) < 0.2);
    let own = PanelCapsule {
        colour: Some((20, 40, 120)),
        ..Default::default()
    };
    assert_eq!(
        capsule_colours(&bar, &own, &ink).1.text,
        egui::Color32::WHITE
    );
    let faint = PanelCapsule {
        opacity: 60,
        ..accent
    };
    assert_eq!(capsule_colours(&bar, &faint, &ink).1.text, ink.text);
}

#[test]
fn each_module_that_shows_something_stands_on_a_pill() {
    use gevrek_model::settings::{CapsuleFill, PanelCapsule};
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let system = SystemView::default();
    let context = egui::Context::default();
    // A clock, a module that shows nothing here, a gap.
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        fit: PanelFit::Content,
        left: vec![
            PanelModule::Clock,
            PanelModule::Other("nothing-here".to_string()),
            PanelModule::Spacer,
        ],
        centre: Vec::new(),
        right: Vec::new(),
        ..Default::default()
    };
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let frame = |bar: &PanelProfile| {
        let mut asked = Asked::default();
        let mut shapes = Vec::new();
        // (Twice: a panel as wide as what it shows settles in one.)
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 36.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent,
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
            shapes = output.shapes;
        }
        // The rectangles filled with the accent, among all drawn.
        fn filled(shape: &egui::Shape, colour: egui::Color32, found: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        filled(shape, colour, found);
                    }
                }
                egui::Shape::Rect(rect) if rect.fill == colour => found.push(rect.rect),
                _ => {}
            }
        }
        let mut pills = Vec::new();
        for clipped in &shapes {
            filled(&clipped.shape, accent, &mut pills);
        }
        (asked.reach[0].width(), pills)
    };
    let (bare, none) = frame(&bar);
    assert!(none.is_empty());
    bar.capsule = Some(PanelCapsule {
        fill: CapsuleFill::Accent,
        padding: 10,
        inset: 5,
        ..Default::default()
    });
    let (wider, pills) = frame(&bar);
    // One pill: the clock's; across the panel less the inset.
    assert_eq!(pills.len(), 1, "{pills:?}");
    assert_eq!(pills[0].top(), 5.0);
    assert_eq!(pills[0].height(), 26.0);
    // The panel is longer by the pill's room at both ends.
    assert!((wider - bare - 20.0).abs() < 0.6, "{bare} {wider}");
}

#[test]
fn the_privacy_mark_says_who_uses_what_in_its_colours() {
    use gevrek_model::settings::PrivacyMark;
    use gevrek_system::privacy::InUse;
    let mark = PrivacyMark::default();
    let system = InUse {
        microphone: vec!["firefox".to_string()],
        camera: Vec::new(),
        screen: Vec::new(),
    };
    // Nothing in use: no signs, nothing to say.
    assert!(privacy_signs(&mark, &InUse::default()).is_empty());
    assert!(in_use_shown(&InUse::default(), false).is_empty());
    // gevrek's own sharing is the screen's, first.
    let shown = in_use_shown(&system, true);
    assert_eq!(shown.screen, [SHARED_BY_GEVREK]);
    let signs = privacy_signs(&mark, &shown);
    assert_eq!(
        signs.iter().map(|(_, _, what)| *what).collect::<Vec<_>>(),
        ["microphone", "screen"]
    );
    assert_eq!(signs[0].1, egui::Color32::from_rgb(245, 150, 40));
    assert_eq!(
        privacy_hint(&shown),
        "The microphone: firefox\nThe screen: shared through gevrek\nA press lists them."
    );
    // The menu has room for a heading, its lines and its button each.
    let alone = privacy_menu_size(&system);
    let more = privacy_menu_size(&shown);
    assert!(more.y > alone.y + 50.0, "{alone:?} {more:?}");
}

#[test]
fn a_groups_modules_stand_together_where_its_first_stands() {
    use gevrek_model::settings::PanelGroup;
    use PanelModule::{Clock, Layout, Separator, Sound, Title};
    let mut bar = PanelProfile::default();
    let group = |names: &[&str]| PanelGroup {
        modules: names.iter().map(|name| name.to_string()).collect(),
        ..Default::default()
    };
    bar.groups = vec![group(&["clock", "layout"]), group(&["sound", "battery"])];
    // In the group's order, where the first of them on the side is;
    // one alone on this side is no group here.
    let side = [Title, Layout, Separator, Clock, Sound];
    assert_eq!(
        units_of(&bar, &side),
        [
            Unit::One(0),
            Unit::Group(0, vec![3, 1]),
            Unit::One(2),
            Unit::One(4)
        ]
    );
    assert_eq!(units_of(&bar, &[Separator]), [Unit::One(0)]);
}

#[test]
fn a_group_stands_on_one_pill_its_own_or_the_panels() {
    use gevrek_model::settings::{CapsuleFill, PanelCapsule, PanelGroup};
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.layout = "dwindle".to_string();
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        fit: PanelFit::Content,
        left: vec![PanelModule::Layout, PanelModule::Clock],
        centre: Vec::new(),
        right: Vec::new(),
        capsule: Some(PanelCapsule {
            fill: CapsuleFill::Accent,
            padding: 10,
            inset: 5,
            ..Default::default()
        }),
        ..Default::default()
    };
    let filled = |shapes: &[egui::Shape], colour: egui::Color32| -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == colour => Some(rect.rect),
                _ => None,
            })
            .collect()
    };
    let (_, shapes) = drawn_with(&bar, &view, accent);
    let apart = filled(&shapes, accent);
    assert_eq!(apart.len(), 2, "a pill each: {apart:?}");
    bar.groups = vec![PanelGroup {
        modules: vec!["layout".to_string(), "clock".to_string()],
        ..Default::default()
    }];
    let (_, shapes) = drawn_with(&bar, &view, accent);
    let together = filled(&shapes, accent);
    assert_eq!(together.len(), 1, "one pill: {together:?}");
    // As long as the two and the room between them, less a pill's
    // room at the ends of one of them.
    let both = apart[0].width() + apart[1].width();
    assert!(
        together[0].width() > apart[0].width().max(apart[1].width()) + 10.0
            && together[0].width() < both,
        "{together:?} {apart:?}"
    );
    // Its own pill, in its own colour.
    let own = egui::Color32::from_rgb(10, 20, 30);
    bar.groups[0].capsule = Some(PanelCapsule {
        colour: Some((10, 20, 30)),
        ..Default::default()
    });
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert_eq!(filled(&shapes, own).len(), 1);
    assert!(filled(&shapes, accent).is_empty());
    // A panel without pills: its group has none either.
    bar.capsule = None;
    bar.groups[0].capsule = None;
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert!(filled(&shapes, accent).is_empty());
}

#[test]
fn where_presses_go_through_the_pointer_reaches_what_it_shows_alone() {
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        left: vec![PanelModule::Clock],
        centre: Vec::new(),
        right: vec![PanelModule::Clock],
        ..Default::default()
    };
    bar.right = vec![PanelModule::Layout];
    let (strip, _) = drawn_twice(&bar, accent);
    assert_eq!(strip.reach.len(), 1);
    bar.presses_through = true;
    let (through, _) = drawn_twice(&bar, accent);
    assert_eq!(through.reach.len(), 2, "{:?}", through.reach);
    assert!(through
        .reach
        .iter()
        .all(|part| part.width() < strip.reach[0].width() / 2.0));
}

/// A panel drawn twice (it settles), headless: what it asked and what
/// it drew, every shape flattened.
fn drawn_twice(bar: &PanelProfile, accent: egui::Color32) -> (Asked, Vec<egui::Shape>) {
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    drawn_with(bar, &view, accent)
}

/// As `drawn_twice`, with this view of the display.
fn drawn_with(bar: &PanelProfile, view: &View, accent: egui::Color32) -> (Asked, Vec<egui::Shape>) {
    let context = egui::Context::default();
    let mut drawn = (Asked::default(), Vec::new());
    for _ in 0..2 {
        drawn = frame_of(&context, bar, view, accent, Vec::new(), None);
    }
    drawn
}

/// One frame of a panel in `context`, with these events, at `time`
/// (seconds; none: egui's own), every shape drawn flattened.
fn frame_of(
    context: &egui::Context,
    bar: &PanelProfile,
    view: &View,
    accent: egui::Color32,
    events: Vec<egui::Event>,
    time: Option<f64>,
) -> (Asked, Vec<egui::Shape>) {
    let system = SystemView::default();
    let mut asked = Asked::default();
    let shapes: Vec<egui::Shape>;
    {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 36.0),
            )),
            events,
            time,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar,
                    shadow: None,
                    icon_tint: None,
                    view,
                    accent,
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            );
        });
        output.textures_delta.clear();
        shapes = output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect();
    }
    fn flat(shape: egui::Shape, into: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    flat(shape, into);
                }
            }
            shape => into.push(shape),
        }
    }
    let mut all = Vec::new();
    for shape in shapes {
        flat(shape, &mut all);
    }
    (asked, all)
}

#[test]
fn a_workspace_with_a_window_that_asks_for_attention_says_so() {
    let monitor = json!({"workspace": {"id": 1}, "workspaces": [
        {"id": 1, "name": "1", "detailed_windows": [{"window_id": 1, "title": "a"}]},
        {"id": 2, "name": "2", "detailed_windows": [{"window_id": 2, "title": "b", "is_urgent": true}]},
    ]});
    let found = view_at(&monitor, Some(0));
    assert_eq!(
        found.tabs.iter().map(|tab| tab.urgent).collect::<Vec<_>>(),
        vec![false, true]
    );
}

#[test]
fn the_workspaces_are_drawn_in_the_style_asked() {
    use gevrek_model::settings::WorkspaceStyle;
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let empty = egui::Color32::from_rgb(1, 2, 3);
    let urgent = egui::Color32::from_rgb(200, 10, 10);
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let tab = |name: &str, shown: bool, windows: usize, urgent: bool| Tab {
        name: name.to_string(),
        label: name.to_string(),
        configured: true,
        shown,
        windows,
        urgent,
    };
    view.tabs = vec![
        tab("Web", true, 2, false),
        tab("Terminal", false, 1, true),
        tab("Mail", false, 0, false),
    ];
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        left: vec![PanelModule::Workspaces],
        centre: Vec::new(),
        right: Vec::new(),
        ..Default::default()
    };
    bar.workspaces.empty_colour = Some((1, 2, 3));
    bar.workspaces.urgent_colour = Some((200, 10, 10));
    let rects = |shapes: &[egui::Shape], colour: egui::Color32| -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == colour => Some(rect.rect),
                _ => None,
            })
            .collect()
    };
    let words = |shapes: &[egui::Shape]| -> Vec<String> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    };
    // Tabs: the shown one on the accent, the names, no ground behind.
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert_eq!(rects(&shapes, accent).len(), 1);
    assert!(rects(&shapes, rgb_of(bar.text).gamma_multiply(0.06)).is_empty());
    for name in ["Web", "Terminal", "Mail"] {
        assert!(words(&shapes).contains(&name.to_string()), "{name}");
    }
    // (The one that asks for attention: its dot.)
    assert!(shapes.iter().any(|shape| matches!(shape,
            egui::Shape::Circle(circle) if circle.fill == urgent)));
    // Cut to three letters, words between them.
    bar.workspaces.label_length = 3;
    bar.workspaces.separator = Some("·".to_string());
    let (_, shapes) = drawn_with(&bar, &view, accent);
    let said = words(&shapes);
    assert!(said.contains(&"Ter".to_string()), "{said:?}");
    assert_eq!(said.iter().filter(|word| *word == "·").count(), 2);
    // Pills: no names; the shown one long, the others short; empty
    // and asking ones in their colours.
    bar.workspaces.style = WorkspaceStyle::Pills;
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert!(words(&shapes).is_empty());
    let long = rects(&shapes, accent);
    assert_eq!(long.len(), 1);
    assert_eq!((long[0].width(), long[0].height()), (26.0, 8.0));
    assert_eq!(rects(&shapes, empty)[0].width(), 10.0);
    assert_eq!(rects(&shapes, urgent).len(), 1);
    // Empty ones left out.
    bar.workspaces.hide_empty = true;
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert!(rects(&shapes, empty).is_empty());
    // Names alone: no ground, no fill; a line under the shown one.
    bar.workspaces.hide_empty = false;
    bar.workspaces.style = WorkspaceStyle::Minimal;
    let (_, shapes) = drawn_with(&bar, &view, accent);
    let line = rects(&shapes, accent);
    assert_eq!(line.len(), 1);
    assert_eq!(line[0].height(), 2.0);
    // Dots: the shown one a pill, the others dots.
    bar.workspaces.style = WorkspaceStyle::Focus;
    let (_, shapes) = drawn_with(&bar, &view, accent);
    assert_eq!(rects(&shapes, accent)[0].height(), 7.0);
    assert_eq!(rects(&shapes, empty)[0].width(), 7.0);
}

#[test]
fn a_group_folds_into_its_first_and_opens_under_the_pointer() {
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.layout = "dwindle".to_string();
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        fit: PanelFit::Content,
        left: vec![PanelModule::Layout, PanelModule::Clock],
        centre: Vec::new(),
        right: Vec::new(),
        layout_text: true,
        ..Default::default()
    };
    let (both, _) = drawn_with(&bar, &view, accent);
    let both = both.reach[0].width();
    bar.left = vec![PanelModule::Layout];
    let (alone, _) = drawn_with(&bar, &view, accent);
    let alone = alone.reach[0].width();
    bar.left = vec![PanelModule::Layout, PanelModule::Clock];
    bar.groups = vec![gevrek_model::settings::PanelGroup {
        modules: vec!["layout".to_string(), "clock".to_string()],
        fold: true,
        ..Default::default()
    }];
    // Folded: as long as its first alone.
    let context = egui::Context::default();
    let mut width = 0.0;
    for step in 0..3 {
        let (asked, _) = frame_of(
            &context,
            &bar,
            &view,
            accent,
            Vec::new(),
            Some(step as f64 * 0.1),
        );
        width = asked.reach[0].width();
    }
    assert!((width - alone).abs() < 0.6, "{width} {alone}");
    // The pointer on its first: it opens, all of it in a while.
    let left = alone_left(&context, &bar, &view, accent);
    let on = egui::Event::PointerMoved(egui::pos2(left + 12.0, 18.0));
    for step in 3..20 {
        let (asked, _) = frame_of(
            &context,
            &bar,
            &view,
            accent,
            vec![on.clone()],
            Some(step as f64 * 0.1),
        );
        width = asked.reach[0].width();
    }
    assert!((width - both).abs() < 0.6, "{width} {both}");
    // Gone from it: folded again.
    for step in 20..40 {
        let (asked, _) = frame_of(
            &context,
            &bar,
            &view,
            accent,
            vec![egui::Event::PointerGone],
            Some(step as f64 * 0.1),
        );
        width = asked.reach[0].width();
    }
    assert!((width - alone).abs() < 0.6, "{width} {alone}");

    // Peeking: its sign alone, its words out under the pointer.
    bar.groups.clear();
    bar.left = vec![PanelModule::Layout];
    bar.looks.insert(
        "layout".to_string(),
        gevrek_model::settings::ModuleLook {
            peek: true,
            ..Default::default()
        },
    );
    let context = egui::Context::default();
    let mut narrow = 0.0;
    for step in 0..3 {
        let (asked, _) = frame_of(
            &context,
            &bar,
            &view,
            accent,
            Vec::new(),
            Some(step as f64 * 0.1),
        );
        narrow = asked.reach[0].width();
    }
    assert!(narrow < alone - 20.0, "{narrow} {alone}");
    let left = alone_left(&context, &bar, &view, accent);
    let on = egui::Event::PointerMoved(egui::pos2(left + 12.0, 18.0));
    let mut wide = 0.0;
    for step in 3..20 {
        let (asked, _) = frame_of(
            &context,
            &bar,
            &view,
            accent,
            vec![on.clone()],
            Some(step as f64 * 0.1),
        );
        wide = asked.reach[0].width();
    }
    assert!((wide - alone).abs() < 0.6, "{wide} {alone}");
}

/// Where the panel's first module begins (the strip's start and the
/// panel's room at its end).
fn alone_left(
    context: &egui::Context,
    bar: &PanelProfile,
    view: &View,
    accent: egui::Color32,
) -> f32 {
    let (asked, _) = frame_of(context, bar, view, accent, Vec::new(), None);
    asked.reach[0].left() + bar.padding.min(60) as f32
}

#[test]
fn presses_and_the_wheel_do_what_the_configuration_says() {
    use gevrek_model::command::DispatchCommand;
    use gevrek_model::settings::{PressAction, Presses};
    let accent = egui::Color32::from_rgb(200, 100, 50);
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let start = |program: &str| {
        PressAction::Run(DispatchCommand::Exec {
            program: program.to_string(),
            args: Vec::new(),
        })
    };
    let json = |program: &str| {
        serde_json::to_string(start(program).command().expect("a command")).expect("JSON")
    };
    let mut bar = PanelProfile {
        left: vec![PanelModule::Layout],
        centre: Vec::new(),
        right: Vec::new(),
        ..PanelProfile::default()
    };
    bar.looks.insert(
        "layout".to_string(),
        gevrek_model::settings::ModuleLook {
            presses: Presses {
                left: Some(start("left")),
                wheel_up: Some(start("up")),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    bar.presses = Presses {
        right: Some(PressAction::Nothing),
        wheel_down: Some(start("down")),
        ..Default::default()
    };
    let context = egui::Context::default();
    let left = alone_left(&context, &bar, &view, accent);
    let on = egui::pos2(left + 12.0, 18.0);
    let ground = egui::pos2(left + 600.0, 18.0);
    let button = |at, button, pressed| egui::Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Default::default(),
    };
    let wheel = |up: bool| egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Wheel,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, if up { 1.0 } else { -1.0 }),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    };
    // What a press asks, three frames: over it, down, up.
    let press = |bar: &PanelProfile, at, which| {
        let mut last = Asked::default();
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![button(at, which, true)],
            vec![button(at, which, false)],
        ] {
            last = frame_of(&context, bar, &view, accent, events, None).0;
        }
        last
    };
    // The layout's press: the command, not its menu.
    let asked = press(&bar, on, egui::PointerButton::Primary);
    assert_eq!(asked.run, vec![json("left")]);
    assert_eq!(asked.layout_menu, None);
    // The wheel over it: away, the command; towards, nothing it says
    // (the panel's own is not for what stands on it).
    frame_of(
        &context,
        &bar,
        &view,
        accent,
        vec![egui::Event::PointerMoved(on)],
        None,
    );
    let up = frame_of(&context, &bar, &view, accent, vec![wheel(true)], None).0;
    assert_eq!(up.run, vec![json("up")]);
    let down = frame_of(&context, &bar, &view, accent, vec![wheel(false)], None).0;
    assert!(down.run.is_empty(), "{:?}", down.run);
    assert_eq!(down.show, None);
    // Where nothing stands: its other button does nothing, not the
    // menu; the wheel towards the user, the command.
    let asked = press(&bar, ground, egui::PointerButton::Secondary);
    assert_eq!(asked.panel_menu, None);
    assert!(asked.run.is_empty());
    let down = frame_of(&context, &bar, &view, accent, vec![wheel(false)], None).0;
    assert_eq!(down.run, vec![json("down")]);
    // Said of nothing: as before.
    bar.presses = Presses::default();
    let asked = press(&bar, ground, egui::PointerButton::Secondary);
    assert!(asked.panel_menu.is_some());
}

#[test]
fn programs_icons_are_drawn_in_one_colour_where_asked() {
    // Grey, light where they were light, as see-through as they were.
    let grey = greyed(&[255, 0, 0, 200, 0, 0, 0, 255, 255, 255, 255, 10]);
    assert_eq!(&grey[0..3], &[grey[0]; 3]);
    assert_eq!(grey[3], 200);
    assert_eq!(&grey[4..8], &[85, 85, 85, 255]);
    assert_eq!(&grey[8..12], &[255, 255, 255, 10]);
    // Drawn with the colour, or as they are.
    let mut ink = Ink {
        text: egui::Color32::WHITE,
        accent: egui::Color32::RED,
        upright: false,
        side: Default::default(),
        room: 100.0,
        face: None,
        size: 1.0,
        icon: None,
        peek: None,
        tint: None,
    };
    assert_eq!(tinted(&ink, egui::Color32::WHITE), egui::Color32::WHITE);
    ink.tint = Some(egui::Color32::from_rgb(200, 100, 50));
    assert_eq!(
        tinted(&ink, egui::Color32::WHITE),
        egui::Color32::from_rgb(200, 100, 50)
    );
}

#[test]
fn a_panel_slides_at_the_speed_asked() {
    let start = std::time::Instant::now();
    let mut hiding = Hiding {
        speed: Some(200),
        ..Hiding::default()
    };
    // (Asked to go: after the wait, it slides.)
    let gone = start + HIDE_AFTER;
    hiding.step(
        gevrek_model::settings::PanelHide::Always,
        false,
        false,
        false,
        start,
    );
    hiding.step(
        gevrek_model::settings::PanelHide::Always,
        false,
        false,
        false,
        gone,
    );
    // At twice the speed it is all the way out in half the time.
    let half = gone + SLIDE / 2;
    assert!(
        (hiding.slide(half) - 1.0).abs() < 0.01,
        "{}",
        hiding.slide(half)
    );
}

#[test]
fn a_module_has_a_look_of_its_own_over_the_panels() {
    use gevrek_model::settings::{CapsuleFill, ModuleLook, PanelCapsule};
    assert_eq!(PanelModule::Clock.key(), "clock");
    assert_eq!(PanelModule::ControlCentre.key(), "control_centre");
    assert_eq!(PanelModule::Other("weather".to_string()).key(), "weather");
    let ink = Ink {
        text: egui::Color32::WHITE,
        accent: egui::Color32::RED,
        upright: false,
        side: Default::default(),
        room: 100.0,
        face: None,
        size: 1.0,
        icon: None,
        peek: None,
        tint: None,
    };
    let look = ModuleLook {
        size: 150,
        colour: Some((1, 2, 3)),
        icon_colour: Some((4, 5, 6)),
        ..Default::default()
    };
    let context = egui::Context::default();
    let own = ink.with_look(&context, Some(&look));
    assert_eq!(own.size, 1.5);
    assert_eq!(own.text, egui::Color32::from_rgb(1, 2, 3));
    assert_eq!(own.icon, Some(egui::Color32::from_rgb(4, 5, 6)));
    assert_eq!(own.accent, egui::Color32::RED);
    assert_eq!(own.font(12.0).size, 18.0);
    assert_eq!(ink.with_look(&context, None).size, 1.0);
    // (Of the panel's, which may be another than the usual.)
    let small = Ink { size: 0.5, ..ink };
    assert_eq!(small.with_look(&context, Some(&look)).size, 0.75);

    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        fit: PanelFit::Content,
        left: vec![PanelModule::Clock],
        centre: Vec::new(),
        right: Vec::new(),
        ..Default::default()
    };
    let (plain, _) = drawn_twice(&bar, accent);
    // Larger: longer, and in its own colour.
    bar.looks.insert("clock".to_string(), look);
    let (larger, shapes) = drawn_twice(&bar, accent);
    assert!(larger.reach[0].width() > plain.reach[0].width() + 10.0);
    let coloured = shapes.iter().any(|shape| match shape {
        egui::Shape::Text(text) => {
            text.fallback_color == egui::Color32::from_rgb(1, 2, 3)
                || text
                    .galley
                    .job
                    .sections
                    .iter()
                    .any(|section| section.format.color == egui::Color32::from_rgb(1, 2, 3))
        }
        _ => false,
    });
    assert!(coloured, "the clock is in its own colour");

    // The panel's pills: the clock's own, or none.
    let pill = |shapes: &[egui::Shape], colour: egui::Color32| {
        shapes
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Rect(rect) if rect.fill == colour))
            .count()
    };
    bar.capsule = Some(PanelCapsule {
        fill: CapsuleFill::Text,
        ..Default::default()
    });
    bar.looks.insert(
        "clock".to_string(),
        ModuleLook {
            capsule: Some(PanelCapsule {
                fill: CapsuleFill::Accent,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let (_, shapes) = drawn_twice(&bar, accent);
    assert_eq!(pill(&shapes, accent), 1);
    bar.looks.insert(
        "clock".to_string(),
        ModuleLook {
            no_capsule: true,
            ..Default::default()
        },
    );
    let (_, shapes) = drawn_twice(&bar, accent);
    assert_eq!(pill(&shapes, accent), 0);
    assert_eq!(pill(&shapes, rgb_of(bar.text)), 0);
}

fn rgb_of((red, green, blue): (u8, u8, u8)) -> egui::Color32 {
    egui::Color32::from_rgb(red, green, blue)
}

#[test]
fn the_layout_is_its_sign_alone_unless_its_name_is_wanted() {
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.layout = "dwindle".to_string();
    let mut bar = PanelProfile {
        left: vec![PanelModule::Layout],
        centre: Vec::new(),
        right: Vec::new(),
        ..Default::default()
    };
    let words = |bar: &PanelProfile| {
        let (_, shapes) = drawn_with(bar, &view, accent);
        shapes
            .iter()
            .filter(|shape| matches!(shape, egui::Shape::Text(_)))
            .count()
    };
    assert_eq!(words(&bar), 0);
    bar.layout_text = true;
    assert_eq!(words(&bar), 1);
}

#[test]
fn a_module_is_written_in_the_font_and_the_size_it_is_given() {
    use gevrek_model::settings::ModuleLook;
    let Some(font) = gevrek_ui::fonts::families().first() else {
        eprintln!("the system has no fonts: nothing to write in");
        return;
    };
    let accent = egui::Color32::from_rgb(64, 224, 208);
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.tabs.truncate(1);
    view.tabs[0].label = "Web".to_string();
    let mut bar = PanelProfile {
        left: vec![PanelModule::Workspaces],
        centre: Vec::new(),
        right: vec![PanelModule::Clock],
        text_size: 120,
        ..Default::default()
    };
    let look = |font: &str| ModuleLook {
        font: font.to_string(),
        size: 150,
        ..Default::default()
    };
    let fonts = |bar: &PanelProfile| -> Vec<(bool, egui::FontId)> {
        let (_, shapes) = drawn_with(bar, &view, accent);
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text() == "Web",
                    text.galley.job.sections[0].format.font_id.clone(),
                )),
                _ => None,
            })
            .collect()
    };
    bar.looks
        .insert("workspaces".to_string(), look(&font.family));
    let drawn = fonts(&bar);
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    for (workspace, id) in drawn {
        if workspace {
            assert_eq!(id.family, font.egui_family());
            assert!((id.size - 12.5 * 1.2 * 1.5).abs() < 0.01, "{id:?}");
        } else {
            assert_eq!(id.family, egui::FontFamily::Proportional);
            assert!((id.size - 12.5 * 1.2).abs() < 0.01, "{id:?}");
        }
    }
    // A font the system does not have: the panel's.
    bar.looks
        .insert("workspaces".to_string(), look("No Such Font At All"));
    assert!(fonts(&bar)
        .iter()
        .all(|(_, id)| id.family == egui::FontFamily::Proportional));
}

#[test]
fn a_panels_shadow_lies_beyond_it_where_the_pointer_does_not_reach() {
    use gevrek_model::settings::{ShadowDirection, ShellShadow};
    let shadow = ShellShadow::default();
    let mut bar = PanelProfile {
        edge: PanelEdge::Top,
        height: 36,
        ..Default::default()
    };
    // No shadow asked: the surface is the panel.
    assert_eq!(overhang(&bar, Some(&shadow)), 0);
    bar.shadow = true;
    bar.outline = 2;
    let deeper = overhang(&bar, Some(&shadow));
    assert!(!cfg!(target_os = "macos") || deeper == 0);
    if cfg!(target_os = "macos") {
        return;
    }
    // Its size and how far it lies, as far as it can reach.
    assert_eq!(deeper, shadow.reach());
    assert!(deeper >= shadow.size);
    assert_eq!(overhang(&bar, None), 0);
    let none = ShellShadow {
        strength: 0,
        ..ShellShadow::default()
    };
    assert_eq!(overhang(&bar, Some(&none)), 0);
    let round = ShellShadow {
        direction: ShadowDirection::Centre,
        ..ShellShadow::default()
    };
    assert_eq!(round.offset(), (0.0, 0.0));
    // The surface is deeper than the panel; what is drawn and reached
    // is the panel's own 36 points at the top.
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let system = SystemView::default();
    let context = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1200.0, 36.0 + deeper as f32),
        )),
        ..Default::default()
    };
    let mut asked = Asked::default();
    let mut output = context.run_ui(input, |ui| {
        asked = draw(
            ui,
            &Shown {
                bar: &bar,
                shadow: Some(&shadow),
                icon_tint: None,
                view: &view,
                accent: egui::Color32::from_rgb(64, 224, 208),
                quiet: false,
                notices: 0,
                mode: "",
                recording: false,
                sharing: false,
                privacy: None,
                output: "Monitor ACM2702 (1)",
                tray: &[],
                system: &system,
                keyboard: None,
                extras: &Extras::default(),
                slide: 0.0,
                editing: false,
                pins: &[],
                order: &[],
                pins_locked: false,
                drop_over: None,
                numbers: false,
                keys: false,
                lively: &Lively::default(),
            },
            None,
        );
    });
    output.textures_delta.clear();
    assert_eq!(asked.reach.len(), 1);
    assert_eq!(asked.reach[0].top(), 0.0);
    assert_eq!(asked.reach[0].height(), 36.0);
    // Something is drawn below the panel: its shadow.
    let below = output.shapes.iter().any(|clipped| {
        let bounds = clipped.shape.visual_bounding_rect();
        bounds.is_positive() && bounds.bottom() > 36.5
    });
    assert!(below, "the shadow is drawn beyond the panel");
    // The geometry says so: the surface is made anew for it.
    assert_eq!(geometry(&bar, Some(&shadow)).4, deeper);
    // And the line around it.
    assert!(outline_of(&bar, egui::Color32::WHITE).is_some());
    bar.outline = 0;
    assert!(outline_of(&bar, egui::Color32::WHITE).is_none());
}

#[test]
fn the_signs_for_the_sound_and_the_battery_follow_their_state() {
    use gevrek_system::status::Battery;
    assert_eq!(sound_icon(80, true), icons::SPEAKER_X);
    assert_eq!(sound_icon(0, false), icons::SPEAKER_NONE);
    assert_eq!(sound_icon(30, false), icons::SPEAKER_LOW);
    assert_eq!(sound_icon(80, false), icons::SPEAKER_HIGH);
    let at = |percent, charging| battery_icon(Battery { percent, charging });
    assert_eq!(at(5, false), icons::BATTERY_EMPTY);
    assert_eq!(at(50, false), icons::BATTERY_MEDIUM);
    assert_eq!(at(95, false), icons::BATTERY_FULL);
    assert_eq!(at(5, true), icons::BATTERY_CHARGING);
}

#[test]
fn a_name_is_made_short_for_a_narrow_place() {
    for (name, short) in [
        ("1", "1"),
        ("12", "12"),
        ("1234", "123"),
        ("Web", "We"),
        ("mail", "Ma"),
        ("saturn w", "Sa"),
        ("x", "X"),
        (" 3 ", "3"),
        ("çay", "Ça"),
        ("", ""),
    ] {
        assert_eq!(short_name(name), short, "{name}");
    }
}

/// Down a side, what stands at the panel's start and what stands at
/// its end do not lie on each other, however many windows the
/// taskbar has (they did: the taskbar went on under the clock); and
/// what is at the end is in its order from the top.
#[test]
fn a_panel_goes_out_of_sight_a_while_after_nothing_holds_it() {
    use gevrek_model::settings::PanelHide;
    let start = std::time::Instant::now();
    let after = |millis: u64| start + std::time::Duration::from_millis(millis);
    // (Nothing moves here: it is there or not. Its slide is below.)
    let mut never = Hiding::default();
    assert_eq!(
        never.step(PanelHide::Never, true, false, true, start),
        (true, None)
    );
    // Always: in sight for a while, then gone, and back while the
    // pointer is on it or a menu of its is open.
    let mut hiding = Hiding::default();
    let (shown, again) = hiding.step(PanelHide::Always, false, false, true, start);
    assert!(shown);
    assert_eq!(again, Some(HIDE_AFTER));
    let (shown, again) = hiding.step(PanelHide::Always, false, false, true, after(300));
    assert!(shown && again == Some(HIDE_AFTER - std::time::Duration::from_millis(300)));
    assert_eq!(
        hiding.step(PanelHide::Always, false, false, true, after(700)),
        (false, None)
    );
    assert!(hiding.hidden);
    assert_eq!(hiding.slide(after(700)), 1.0);
    assert_eq!(
        hiding.step(PanelHide::Always, false, true, true, after(900)),
        (true, None)
    );
    assert!(!hiding.hidden);
    assert_eq!(hiding.slide(after(900)), 0.0);
    // (The while begins anew when it is let go.)
    let (shown, _) = hiding.step(PanelHide::Always, false, false, true, after(1000));
    assert!(shown);
    let (shown, _) = hiding.step(PanelHide::Always, false, false, true, after(1600));
    assert!(shown);
    assert_eq!(
        hiding.step(PanelHide::Always, false, false, true, after(1700)),
        (false, None)
    );
    // While covered only: in sight when nothing lies on it.
    let mut covered_only = Hiding::default();
    assert_eq!(
        covered_only.step(PanelHide::Covered, false, false, true, start),
        (true, None)
    );
    let (shown, again) = covered_only.step(PanelHide::Covered, true, false, true, after(10));
    assert!(shown && again.is_some());
    assert_eq!(
        covered_only.step(PanelHide::Covered, true, false, true, after(800)),
        (false, None)
    );
    assert_eq!(
        covered_only.step(PanelHide::Covered, false, false, true, after(900)),
        (true, None)
    );
}

#[test]
fn a_panel_slides_out_of_sight_and_back_from_where_it_is() {
    use gevrek_model::settings::PanelHide;
    let start = std::time::Instant::now();
    let after = |millis: u64| start + std::time::Duration::from_millis(millis);
    let mut hiding = Hiding::default();
    // In its place while it waits to go.
    assert!(hiding.step(PanelHide::Always, false, false, false, start).0);
    assert_eq!(hiding.slide(after(300)), 0.0);
    // The wait is over: it slides, in sight until it is out.
    // (Drawn at the display's own pace meanwhile.)
    let (shown, again) = hiding.step(PanelHide::Always, false, false, false, after(700));
    assert!(shown && again == Some(std::time::Duration::ZERO));
    assert_eq!(hiding.slide(after(700)), 0.0);
    let half = hiding.slide(after(780));
    assert!((half - 0.5).abs() < 0.01, "{half}");
    assert!(
        hiding
            .step(PanelHide::Always, false, false, false, after(780))
            .0
    );
    assert!(!hiding.hidden);
    assert_eq!(
        hiding.step(
            gevrek_model::settings::PanelHide::Always,
            false,
            false,
            false,
            after(860)
        ),
        (false, None)
    );
    assert!(hiding.hidden);
    assert_eq!(hiding.slide(after(900)), 1.0);
    // The pointer comes: it slides back, from all the way out.
    let (shown, again) = hiding.step(PanelHide::Always, false, true, false, after(1000));
    assert!(shown && again.is_some() && !hiding.hidden);
    assert_eq!(hiding.slide(after(1000)), 1.0);
    let half = hiding.slide(after(1080));
    assert!((half - 0.5).abs() < 0.01, "{half}");
    // Back in its place: nothing more to look at by the clock.
    assert_eq!(
        hiding.step(PanelHide::Always, false, true, false, after(1160)),
        (true, None)
    );
    assert_eq!(hiding.slide(after(1200)), 0.0);
    // Turned round half way out: back from there, not from the end.
    hiding.step(
        gevrek_model::settings::PanelHide::Always,
        false,
        false,
        false,
        after(2000),
    );
    hiding.step(
        gevrek_model::settings::PanelHide::Always,
        false,
        false,
        false,
        after(2700),
    );
    assert!(
        hiding
            .step(PanelHide::Always, false, false, false, after(2740))
            .0
    );
    let out = hiding.slide(after(2740));
    assert!((out - 0.25).abs() < 0.01, "{out}");
    hiding.step(PanelHide::Always, false, true, false, after(2740));
    let back = hiding.slide(after(2740));
    assert!((back - 0.25).abs() < 0.01, "{back}");
    assert!(hiding.slide(after(2760)) < back);
    // A slide is slow at its ends, and ends where it ends.
    assert_eq!(eased(0.0), 0.0);
    assert_eq!(eased(1.0), 1.0);
    assert!(eased(0.1) < 0.1 && eased(0.9) > 0.9);
}

#[test]
fn what_is_left_of_a_hidden_panel_is_a_strip_at_its_displays_edge() {
    let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 36.0));
    assert_eq!(
        hidden_reach(whole, PanelEdge::Top),
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 3.0))
    );
    assert_eq!(hidden_reach(whole, PanelEdge::Bottom).top(), 33.0);
    let side = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(40.0, 900.0));
    assert_eq!(hidden_reach(side, PanelEdge::Left).width(), 3.0);
    assert_eq!(hidden_reach(side, PanelEdge::Right).left(), 37.0);
    // A window's place, in the pixels of the screen.
    assert_eq!(
        hidden_place((100, 0, 800, 36), PanelEdge::Top, 3),
        (100, 0, 800, 3)
    );
    assert_eq!(
        hidden_place((100, 1044, 800, 36), PanelEdge::Bottom, 3),
        (100, 1077, 800, 3)
    );
    assert_eq!(
        hidden_place((0, 0, 40, 900), PanelEdge::Left, 3),
        (0, 0, 3, 900)
    );
    assert_eq!(
        hidden_place((1880, 0, 40, 900), PanelEdge::Right, 3),
        (1917, 0, 3, 900)
    );
    // A panel that hides stands at the display's edge and keeps no room.
    let mut bar = PanelProfile::default();
    assert_eq!(geometry(&bar, None), (PanelEdge::Top, 36, 6, false, 0));
    bar.hide = gevrek_model::settings::PanelHide::Always;
    assert_eq!(geometry(&bar, None), (PanelEdge::Top, 36, 0, true, 0));
}

#[test]
fn a_panel_is_covered_by_a_window_that_lies_where_it_stands() {
    let window = |x: f64, y: f64, minimized: bool, border: bool| {
        json!({
            "window_id": 1, "position": {"x": x, "y": y},
            "size": {"width": 600, "height": 400},
            "is_minimized": minimized, "is_border_window": border
        })
    };
    let state = |windows: Vec<Value>| json!({"monitors": [{"name": "Monitor A", "workspace": {"detailed_windows": windows}}]});
    let bar = (0, 0, 1920, 36);
    assert!(!covered(&state(vec![]), "Monitor A", bar));
    // One that hides for any window regards where it is as little as
    // one that never hides.
    let hides = |windows, hide| in_the_way(&state(windows), "Monitor A", bar, hide);
    use gevrek_model::settings::PanelHide;
    let away = || {
        vec![serde_json::json!({"position": {"x": 500, "y": 500},
                "size": {"width": 90, "height": 90}})]
    };
    assert!(!hides(vec![], PanelHide::Occupied));
    assert!(hides(away(), PanelHide::Occupied));
    assert!(!hides(away(), PanelHide::Covered));
    assert!(!hides(away(), PanelHide::Always));
    assert!(!covered(
        &state(vec![window(100.0, 40.0, false, false)]),
        "Monitor A",
        bar
    ));
    assert!(covered(
        &state(vec![window(100.0, 20.0, false, false)]),
        "Monitor A",
        bar
    ));
    // Not by one that is minimized, nor by a border, nor on another display.
    assert!(!covered(
        &state(vec![window(100.0, 20.0, true, false)]),
        "Monitor A",
        bar
    ));
    assert!(!covered(
        &state(vec![window(100.0, 20.0, false, true)]),
        "Monitor A",
        bar
    ));
    assert!(!covered(
        &state(vec![window(100.0, 20.0, false, false)]),
        "Monitor B",
        bar
    ));
}

#[test]
fn a_panel_stands_as_it_will_from_its_first_frame() {
    use gevrek_model::settings::{PanelEdge, PanelFit, PanelStyle};
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.title = "a window with a title of some length".to_string();
    view.tasks = many_tasks(9);
    // (Each group on a piece of its own, so that where each stands
    // is told.)
    let panel = |edge: PanelEdge, fit: PanelFit, tasks_in: usize| {
        let mut sides = [
            vec![PanelModule::Launcher, PanelModule::Workspaces],
            vec![PanelModule::Title],
            vec![PanelModule::Sound, PanelModule::Clock],
        ];
        if tasks_in < 3 {
            sides[tasks_in].push(PanelModule::Taskbar);
        }
        let [left, centre, right] = sides;
        PanelProfile {
            edge,
            fit,
            style: PanelStyle::Islands,
            height: 40,
            left,
            centre,
            right,
            ..Default::default()
        }
    };
    for edge in [PanelEdge::Top, PanelEdge::Left] {
        let size = if edge.is_upright() {
            egui::vec2(40.0, 1400.0)
        } else {
            egui::vec2(1800.0, 40.0)
        };
        for fit in [PanelFit::Full, PanelFit::Content] {
            // (A taskbar at the left, in the middle, at the right,
            // and none.)
            for tasks_in in 0..4 {
                let bar = panel(edge, fit, tasks_in);
                let first = panel_drawn(&bar, &view, size, 1, None).reach;
                let settled = panel_drawn(&bar, &view, size, 6, None).reach;
                assert!(!first.is_empty(), "{edge:?} {fit:?} {tasks_in}");
                assert_eq!(first.len(), settled.len(), "{edge:?} {fit:?} {tasks_in}");
                for (one, other) in first.iter().zip(&settled) {
                    assert!(
                            (one.min - other.min).length() < 0.6
                                && (one.max - other.max).length() < 0.6,
                            "{edge:?} {fit:?}, the taskbar in {tasks_in}: {first:?} in the first frame, {settled:?} in the sixth"
                        );
                }
            }
        }
    }
}

#[test]
fn what_both_systems_do_for_a_panel_is_decided_in_one_place() {
    // What is soft behind a panel: only where it says so, is not
    // solid, and it can be done.
    let reach = [egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(800.0, 36.0),
    )];
    let mut bar = PanelProfile::default();
    assert!(soft_parts(&bar, &reach, true).is_empty());
    bar.blur = true;
    assert_eq!(soft_parts(&bar, &reach, true).len(), 1);
    assert_eq!(soft_parts(&bar, &reach, true)[0].radius, 10.0);
    assert!(soft_parts(&bar, &reach, false).is_empty());
    bar.opacity = 255;
    assert!(soft_parts(&bar, &reach, true).is_empty());
    // The order after a button was put down: this panel's, then
    // what the order had of the others.
    assert_eq!(
        order_after(&[9, 1, 8, 2], &[1, 2, 3], 3, 1),
        [3, 1, 2, 9, 8]
    );
    // A window closed is a command; nothing asked is nothing done.
    let mut sent = Vec::new();
    carry_out(&Asked::default(), &bar, |command| sent.push(command));
    assert!(sent.is_empty());
    let asked = Asked {
        close_window: Some(7),
        ..Asked::default()
    };
    carry_out(&asked, &bar, |command| sent.push(command));
    assert_eq!(sent, [close_window(7)]);
    // The thread for the later modules: started for what the panels
    // show, left alone while they show the same.
    assert_eq!(extras_to_watch(std::slice::from_ref(&bar), None), None);
    bar.right.push(PanelModule::Load);
    let wanted = extras_to_watch(std::slice::from_ref(&bar), None).expect("to be started");
    assert!(wanted.load);
    let running = crate::extras::watch(wanted, |_| {}).expect("started");
    assert_eq!(
        extras_to_watch(std::slice::from_ref(&bar), Some(&running)),
        None
    );
    bar.right.clear();
    assert!(extras_to_watch(&[bar], Some(&running)).is_some_and(|wanted| wanted.is_nothing()));
}

#[test]
fn the_buttons_of_the_taskbar_stand_in_the_order_they_were_put_in() {
    let tasks = || many_tasks(5);
    let ids = |tasks: &[Task]| tasks.iter().map(|task| task.id).collect::<Vec<_>>();
    let came = ids(&tasks());
    // No order of the person's: as they came.
    assert_eq!(ids(&in_order(tasks(), &[])), came);
    // The fourth put down on the second: it stands there, and the
    // second and third move one place on.
    let order = reordered(&came, came[3], came[1]);
    assert_eq!(order, [came[0], came[3], came[1], came[2], came[4]]);
    assert_eq!(ids(&in_order(tasks(), &order)), order);
    // The first put down on the last: it stands last.
    let order = reordered(&came, came[0], came[4]);
    assert_eq!(order, [came[1], came[2], came[3], came[4], came[0]]);
    // A window that is not there moves nothing.
    assert_eq!(reordered(&came, 999, came[1]), came);
    assert_eq!(reordered(&came, came[1], 999), came);
    // A window that opened after the order was made stands after
    // those the order names; one that closed is no gap.
    let old = [came[2], 777, came[0]];
    assert_eq!(
        ids(&in_order(tasks(), &old)),
        [came[2], came[0], came[1], came[3], came[4]]
    );
}

#[test]
fn the_command_that_closes_a_window_is_one_the_model_reads() {
    use gevrek_model::command::{DispatchCommand, WindowSelector};
    let command: DispatchCommand = serde_json::from_str(&close_window(42)).expect("a command");
    assert_eq!(
        command,
        DispatchCommand::CloseWindow {
            selector: WindowSelector::Handle(42)
        }
    );
}

#[test]
fn what_is_playing_is_written_on_one_line_and_cut_where_it_is_long() {
    assert_eq!(media_words("A Song  ·  Somebody", 36), "A Song · Somebody");
    // A name with breaks in it is one line all the same.
    assert_eq!(
        media_words("Final release of the year!\r\n\nPatspac", 36),
        "Final release of the year! Patspac"
    );
    // A long one ends in "…", with no space before it.
    assert_eq!(media_words("one two three four", 9), "one two…");
    assert_eq!(media_words(&"ü".repeat(50), 36).chars().count(), 36);
}

#[test]
fn the_later_modules_show_what_is_known_and_nothing_where_nothing_is() {
    use gevrek_model::settings::{CustomModule, PanelStyle};
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let system = SystemView::default();
    // (Each module on a piece of its own: which of them are there.)
    let drawn = |bar: &PanelProfile, extras: &Extras| -> (usize, Asked) {
        let context = egui::Context::default();
        let mut asked = Asked::default();
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 36.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras,
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
        }
        (asked.reach.len(), asked)
    };
    let mut bar = PanelProfile {
        style: PanelStyle::Islands,
        left: vec![PanelModule::Load, PanelModule::Gpu],
        centre: vec![PanelModule::Media],
        right: vec![PanelModule::Custom],
        ..Default::default()
    };
    // Nothing known, and no words of its own: nothing stands there.
    assert_eq!(drawn(&bar, &Extras::default()).0, 0);
    // Its own words stand without anything being known.
    bar.custom = CustomModule {
        text: "hello".to_string(),
        ..CustomModule::default()
    };
    assert_eq!(drawn(&bar, &Extras::default()).0, 1);
    // All three, and what a program wrote in place of the words.
    let extras = Extras {
        load: Some(gevrek_system::status::Load {
            processor: 12,
            memory: 48,
        }),
        gpu: Some(gevrek_system::gpu::Gpu {
            busy: 37,
            memory: Some(31),
            temperature: Some(61),
        }),
        playing: Some(("A piece — by someone".to_string(), true)),
        custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
        remote: 0,
        programs: Vec::new(),
    };
    let (pieces, asked) = drawn(&bar, &extras);
    assert_eq!(pieces, 3);
    assert!(asked.media.is_none() && asked.custom_pressed.is_none());

    // A copy of it, alone at the right (each side a piece): with
    // nothing of its own to say, the panel's words; with words of its
    // own, those. One of a module this version does not know is not
    // drawn.
    bar.custom = CustomModule::default();
    bar.left.clear();
    bar.centre.clear();
    bar.right = vec![PanelModule::Other("nothing#2".to_string())];
    assert_eq!(drawn(&bar, &Extras::default()).0, 0);
    bar.right = vec![PanelModule::Custom.copy_named("weather")];
    assert_eq!(drawn(&bar, &Extras::default()).0, 0, "nothing to say");
    bar.copies.insert(
        "custom#weather".to_string(),
        gevrek_model::settings::ModuleCopy {
            custom: Some(CustomModule {
                text: "rain".to_string(),
                ..CustomModule::default()
            }),
            ..Default::default()
        },
    );
    assert_eq!(drawn(&bar, &Extras::default()).0, 1);
    // What its own program wrote, not the panel's `custom`'s.
    bar.copies.clear();
    let theirs = Extras {
        custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
        ..Extras::default()
    };
    assert_eq!(drawn(&bar, &theirs).0, 0);
    let its_own = Extras {
        custom: [("custom#weather".to_string(), "rain".to_string().into())].into(),
        ..Extras::default()
    };
    assert_eq!(drawn(&bar, &its_own).0, 1);
}

#[test]
fn what_a_copys_program_wrote_is_its_own() {
    let written: std::collections::HashMap<String, crate::live::Said> = [
        (custom_key("main", "custom"), "21 °C".to_string().into()),
        (
            custom_key("main", "custom#mail"),
            "3 new".to_string().into(),
        ),
        (
            custom_key("side", "custom"),
            "other panel".to_string().into(),
        ),
    ]
    .into();
    let extras = extras_of(None, None, None, &written, "main");
    assert_eq!(
        extras.custom,
        [
            ("custom".to_string(), "21 °C".to_string().into()),
            ("custom#mail".to_string(), "3 new".to_string().into()),
        ]
        .into()
    );
    // Each copy with a program of its own is asked by itself.
    let mut panel = PanelProfile {
        right: vec![PanelModule::Custom, PanelModule::Custom.copy_named("mail")],
        ..PanelProfile::default()
    };
    panel.custom.command = vec!["date".to_string()];
    panel.copies.insert(
        "custom#mail".to_string(),
        gevrek_model::settings::ModuleCopy {
            custom: Some(gevrek_model::settings::CustomModule {
                command: vec!["mail-count".to_string()],
                ..gevrek_model::settings::CustomModule::default()
            }),
            ..Default::default()
        },
    );
    let wanted = crate::extras::Wanted::of(&[panel]);
    let asked: Vec<(&str, &str)> = wanted
        .custom
        .iter()
        .map(|(key, custom)| (key.as_str(), custom.command[0].as_str()))
        .collect();
    assert_eq!(
        asked,
        [("main/custom", "date"), ("main/custom#mail", "mail-count")]
    );
}

#[test]
fn while_the_modules_are_placed_each_is_a_piece_and_does_nothing_else() {
    let bar = PanelProfile {
        left: vec![PanelModule::Launcher, PanelModule::Workspaces],
        centre: Vec::new(),
        right: vec![PanelModule::Sound, PanelModule::Power],
        ..Default::default()
    };
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let system = SystemView {
        volume: Some((40, false)),
        ..SystemView::default()
    };
    let size = egui::vec2(1200.0, 36.0);
    // The frames of a pointer's way: over `from`, down, to `to`, up.
    let drawn = |editing: bool, way: Option<(egui::Pos2, egui::Pos2)>| -> Asked {
        let context = egui::Context::default();
        let mut found = Asked::default();
        let steps: Vec<Vec<egui::Event>> = match way {
            None => vec![Vec::new(), Vec::new()],
            Some((from, to)) => {
                let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                vec![
                    Vec::new(),
                    vec![egui::Event::PointerMoved(from)],
                    vec![button(from, true)],
                    vec![egui::Event::PointerMoved(from + (to - from) * 0.5)],
                    vec![egui::Event::PointerMoved(to)],
                    vec![button(to, false)],
                    Vec::new(),
                ]
            }
        };
        for events in steps {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let mut asked = Asked::default();
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
            if asked.module_moved.is_some()
                || asked.module_grouped.is_some()
                || asked.pressed.is_some()
            {
                found.module_moved = asked.module_moved.or(found.module_moved);
                found.module_grouped = asked.module_grouped.or(found.module_grouped);
                found.pressed = asked.pressed.or(found.pressed);
            }
            found.pieces = asked.pieces;
        }
        found
    };
    // Not being placed: no pieces are noted.
    assert!(drawn(false, None).pieces.is_empty());
    // Being placed: a piece for each module that stands there.
    let pieces = drawn(true, None).pieces;
    let places: Vec<(usize, usize)> = pieces
        .iter()
        .map(|(side, index, _)| (*side, *index))
        .collect();
    assert_eq!(places.len(), 4, "{places:?}");
    assert!(
        places.contains(&(0, 0)) && places.contains(&(2, 1)),
        "{places:?}"
    );
    let at = |side: usize, index: usize| {
        pieces
            .iter()
            .find(|piece| (piece.0, piece.1) == (side, index))
            .map(|piece| piece.2.center())
            .expect("the piece")
    };
    let near_start = |side: usize, index: usize| {
        pieces
            .iter()
            .find(|piece| (piece.0, piece.1) == (side, index))
            .map(|piece| piece.2.left_center() + egui::vec2(2.0, 0.0))
            .expect("the piece")
    };
    // The power button taken and put down near the start of the
    // workspaces: it is to stand before them, and nothing was pressed.
    let moved = drawn(true, Some((at(2, 1), near_start(0, 1))));
    assert_eq!(moved.module_moved, Some(((2, 1), (0, 1))));
    assert_eq!(moved.module_grouped, None);
    assert_eq!(moved.pressed, None);
    // Put down on their middle: it joins them in a group.
    let grouped = drawn(true, Some((at(2, 1), at(0, 1))));
    assert_eq!(grouped.module_grouped, Some(((2, 1), (0, 1))));
    assert_eq!(grouped.module_moved, None);
    // Put down on the panel beside the pieces, in its middle third:
    // at the end of the middle.
    let beside = drawn(true, Some((at(0, 0), egui::pos2(600.0, 18.0))));
    assert_eq!(beside.module_moved, Some(((0, 0), (1, usize::MAX))));
    // A press on a piece does not do what its module does.
    let pressed = drawn(true, Some((at(0, 0), at(0, 0))));
    assert_eq!(pressed.pressed, None);
    // Not being placed, the same press opens the launcher.
    let pressed = drawn(false, Some((at(0, 0), at(0, 0))));
    assert_eq!(pressed.pressed, Some(PanelModule::Launcher));
}

#[test]
fn a_month_is_laid_out_in_weeks_from_monday_on() {
    // November 2026 begins on a Sunday and has thirty days.
    let november = month_grid(2026, 11);
    assert_eq!(november.len(), 6);
    assert_eq!(november[0], [None, None, None, None, None, None, Some(1)]);
    assert_eq!(november[1][0], Some(2));
    assert_eq!(november[5], [Some(30), None, None, None, None, None, None]);
    // February of a leap year that begins on a Thursday.
    let february = month_grid(2024, 2);
    assert_eq!(
        february[0],
        [None, None, None, Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(february.last().unwrap()[3], Some(29));
    let days: usize = february.iter().flatten().flatten().count();
    assert_eq!(days, 29);
    // A month that fills its weeks exactly: February 2021.
    assert_eq!(month_grid(2021, 2).len(), 4);
    // No such month: nothing.
    assert!(month_grid(2026, 13).is_empty());
    // The month before and after, across a year's end.
    assert_eq!(month_by(2026, 11, 1), (2026, 12));
    assert_eq!(month_by(2026, 12, 1), (2027, 1));
    assert_eq!(month_by(2026, 1, -1), (2025, 12));
}

#[test]
fn a_panels_own_menu_changes_the_configuration_as_it_is_asked() {
    use gevrek_model::settings::{PanelHide, PanelModel};
    let mut config = gevrek_model::config::Config::default();
    // Its settings change nothing: they are opened.
    assert!(!panel_asked(&mut config, "main", PanelAsk::Settings));
    // Another edge; the same edge is no change.
    assert!(panel_asked(
        &mut config,
        "main",
        PanelAsk::Move(PanelEdge::Left)
    ));
    assert!(!panel_asked(
        &mut config,
        "main",
        PanelAsk::Move(PanelEdge::Left)
    ));
    assert_eq!(config.desktop.shell.panels[0].edge, PanelEdge::Left);
    // Out of sight, and back.
    assert!(panel_asked(&mut config, "MAIN", PanelAsk::Hide(true)));
    assert_eq!(config.desktop.shell.panels[0].hide, PanelHide::Always);
    assert_eq!(config.desktop.shell.panels[0].reserved(), 0);
    assert!(!panel_asked(&mut config, "main", PanelAsk::Hide(true)));
    assert!(panel_asked(&mut config, "main", PanelAsk::Hide(false)));
    // A panel more, with an id of its own; and taken away again.
    assert!(panel_asked(
        &mut config,
        "main",
        PanelAsk::Add(PanelModel::Dock)
    ));
    assert!(panel_asked(
        &mut config,
        "main",
        PanelAsk::Add(PanelModel::Dock)
    ));
    let ids: Vec<&str> = config
        .desktop
        .shell
        .panels
        .iter()
        .map(|panel| panel.id.as_str())
        .collect();
    assert_eq!(ids, ["main", "dock", "dock-2"]);
    assert!(config.validate().is_empty(), "{:?}", config.validate());
    assert!(panel_asked(&mut config, "dock", PanelAsk::Remove));
    assert!(!panel_asked(&mut config, "dock", PanelAsk::Remove));
    assert!(!panel_asked(
        &mut config,
        "no such",
        PanelAsk::Move(PanelEdge::Top)
    ));
    assert_eq!(config.desktop.shell.panels.len(), 2);
    // The menu has a line for each, and the edge it is at is marked.
    assert!(!panel_asked(&mut config, "main", PanelAsk::Arrange(true)));
    let bar = &config.desktop.shell.panels[0];
    let lines = panel_lines(bar, 2, false);
    assert_eq!(lines.len(), 11);
    // (Marked while the modules are being placed, and a press ends it.)
    let arranging = panel_lines(bar, 2, true);
    assert_eq!(arranging[1].0, PanelAsk::Arrange(false));
    assert!(arranging[1].3);
    let marked: Vec<PanelAsk> = lines
        .iter()
        .filter(|line| line.3)
        .map(|line| line.0)
        .collect();
    assert_eq!(marked, [PanelAsk::Move(PanelEdge::Left)]);
    assert!(panel_menu_size(bar, 2).y > 200.0);
}

#[test]
fn the_other_button_on_the_panel_itself_asks_for_its_menu() {
    let bar = PanelProfile {
        left: vec![PanelModule::Launcher],
        centre: Vec::new(),
        right: vec![PanelModule::Power],
        ..Default::default()
    };
    let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    let context = egui::Context::default();
    let system = SystemView::default();
    let size = egui::vec2(1200.0, 36.0);
    // The other button, pressed and let go at `at`.
    let pressed_at = |at: egui::Pos2| -> Asked {
        let mut asked = Asked::default();
        for step in 0..4 {
            let events = match step {
                0 => vec![egui::Event::PointerMoved(at)],
                1 | 2 => vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Secondary,
                    pressed: step == 1,
                    modifiers: Default::default(),
                }],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let mut found = Asked::default();
            let mut output = context.run_ui(input, |ui| {
                found = draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
            if found.panel_menu.is_some() || found.pressed.is_some() {
                asked = found;
            }
        }
        asked
    };
    // In the middle, where nothing stands: the panel's own menu.
    let middle = pressed_at(egui::pos2(600.0, 18.0));
    assert!(middle.panel_menu.is_some());
    // On the launcher's button: not the panel's menu.
    let on_button = pressed_at(egui::pos2(24.0, 18.0));
    assert!(on_button.panel_menu.is_none());
}

#[test]
fn the_launchers_menu_offers_what_windows_start_button_does() {
    use gevrek_system::start_menu::QuickLink;
    let link = |key: &str, name: &str| QuickLink {
        name: name.to_string(),
        file: std::path::PathBuf::from(format!(r"C:\WinX\{key}.lnk")),
        key: key.to_string(),
        elevated: false,
    };
    let lines = quick_link_lines(&[
        vec![link("Device Manager", "Device Manager")],
        vec![
            link("Task Manager", "Task Manager"),
            link("Windows Explorer", "File Explorer"),
        ],
        vec![link("Desktop", "Desktop")],
    ]);
    let words: Vec<&str> = lines.iter().map(|line| line.words.as_str()).collect();
    // gevrek's power menu where Windows has its own: before the last.
    assert_eq!(
        words,
        [
            "Device Manager",
            "Task Manager",
            "File Explorer",
            "Shut down or sign out",
            "Desktop"
        ]
    );
    assert!(lines.iter().all(|line| line.live));
    // Each is opened as the shell opens its shortcut.
    assert_eq!(
        lines[1].doing,
        Some(Doing::Start(crate::pins::Start::Open(
            r"C:\WinX\Task Manager.lnk".to_string()
        )))
    );
    assert_eq!(lines[1].sign, icons::CPU);
    assert_eq!(lines[2].sign, icons::FOLDER);
    // The power menu is the shell's own, asked for as a binding does.
    assert_eq!(lines[3].doing, None);
    assert!(lines[3]
        .command
        .as_deref()
        .is_some_and(|command| command.contains("power_menu")));
    // What Windows does in its taskbar gevrek does itself: the desktop
    // shown, the launcher for the search, the Run dialog asked for.
    assert_eq!(lines[4].doing, None);
    assert_eq!(
        lines[4].command.as_deref(),
        Some(r#"{"command":"show_desktop"}"#)
    );
    let search = quick_link_lines(&[vec![link("Search", "Search")]]);
    assert!(search[0]
        .command
        .as_deref()
        .is_some_and(|command| command.contains("launcher")));
    // One group: the power menu last. None: the few everyone looks for.
    let one = quick_link_lines(&[vec![link("Run", "Run")]]);
    assert_eq!(one.len(), 2);
    assert_eq!(
        one[0].doing,
        Some(Doing::Start(crate::pins::Start::Command {
            exec: vec!["rundll32.exe".to_string(), "shell32.dll,#61".to_string()],
            cwd: None,
        }))
    );
    assert_eq!(one[1].words, "Shut down or sign out");
    let none: Vec<String> = quick_link_lines(&[])
        .into_iter()
        .map(|line| line.words)
        .collect();
    assert_eq!(
        none,
        [
            "Task Manager",
            "Settings",
            "File Explorer",
            "Shut down or sign out"
        ]
    );
}

#[test]
fn down_a_side_words_are_turned_kept_short_or_left_out() {
    use gevrek_model::settings::{PanelEdge, PanelStyle, SideText};
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.title = "a window with a title of some length".to_string();
    view.tabs = ["Web", "Mail", "Terminal"]
        .iter()
        .enumerate()
        .map(|(index, name)| Tab {
            name: name.to_string(),
            label: name.to_string(),
            configured: true,
            shown: index == 0,
            windows: 1,
            urgent: false,
        })
        .collect();
    // (Each group on a piece of its own: how long each came to be.)
    let drawn = |side_text: SideText| -> Vec<f32> {
        let bar = PanelProfile {
            edge: PanelEdge::Left,
            style: PanelStyle::Islands,
            height: 40,
            padding: 0,
            side_text,
            left: vec![PanelModule::Workspaces],
            centre: vec![PanelModule::Title],
            right: vec![PanelModule::Sound],
            ..Default::default()
        };
        panel_drawn(&bar, &view, egui::vec2(40.0, 1000.0), 6, None)
            .reach
            .iter()
            .map(|piece| piece.height())
            .collect()
    };
    let (turned, stacked, signs) = (
        drawn(SideText::Rotated),
        drawn(SideText::Stacked),
        drawn(SideText::Signs),
    );
    // Turned: the workspaces by their whole names, which makes them
    // longer than their first letters; the title in the middle, as
    // long as it is told to be; the sound with its number beside its
    // sign's place.
    assert_eq!(turned.len(), 3, "{turned:?}");
    assert!(turned[0] > stacked[0] + 20.0, "{turned:?} {stacked:?}");
    assert!((turned[1] - 260.0).abs() < 1.0, "{turned:?}");
    // Upright and short: no title (it is as long as it is), and the
    // sound's number under its sign.
    assert_eq!(stacked.len(), 2, "{stacked:?}");
    assert!(turned[2] > stacked[1], "{turned:?} {stacked:?}");
    // The signs alone: the sound without its number; the workspaces
    // still by their letters, which is all they have.
    assert_eq!(signs.len(), 2, "{signs:?}");
    assert!(signs[1] < stacked[1], "{signs:?} {stacked:?}");
    assert_eq!(signs[0], stacked[0]);
    // Along the top nothing of this counts.
    let lying = |side_text: SideText| {
        let bar = PanelProfile {
            side_text,
            style: PanelStyle::Islands,
            left: vec![PanelModule::Workspaces],
            centre: vec![PanelModule::Title],
            right: vec![PanelModule::Sound],
            ..Default::default()
        };
        panel_drawn(&bar, &view, egui::vec2(1600.0, 36.0), 6, None).reach
    };
    assert_eq!(lying(SideText::Rotated), lying(SideText::Signs));
}

#[test]
fn centre_title_yields_to_the_controls_on_a_narrow_display() {
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").unwrap();
    view.title = "Long project name ".repeat(25);
    for title_width in [0, 360] {
        let bar = PanelProfile {
            style: PanelStyle::Islands,
            title_width,
            left: vec![PanelModule::Launcher],
            centre: vec![PanelModule::Title],
            right: vec![
                PanelModule::Sound,
                PanelModule::Clock,
                PanelModule::ControlCentre,
                PanelModule::Power,
            ],
            ..Default::default()
        };
        for width in [600., 760., 1024.] {
            let mut pieces = panel_drawn(&bar, &view, egui::vec2(width, 36.), 3, None).reach;
            pieces.sort_by(|a, b| a.left().total_cmp(&b.left()));
            assert!(pieces.len() >= 2);
            assert!(
                pieces
                    .windows(2)
                    .all(|pair| pair[0].right() <= pair[1].left()),
                "{width} {pieces:?}"
            );
        }
    }
}

#[test]
fn down_a_side_the_ends_of_the_panel_keep_apart() {
    use gevrek_model::settings::{PanelEdge, PanelStyle};
    let bar = PanelProfile {
        edge: PanelEdge::Left,
        style: PanelStyle::Islands,
        height: 40,
        left: vec![
            PanelModule::Launcher,
            PanelModule::Workspaces,
            PanelModule::Layout,
            PanelModule::Taskbar,
        ],
        centre: Vec::new(),
        right: vec![
            PanelModule::Sound,
            PanelModule::Battery,
            PanelModule::Clock,
            PanelModule::Power,
        ],
        ..Default::default()
    };
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.tasks = (0..40)
        .map(|id| Task {
            id,
            title: format!("window {id}"),
            class: String::new(),
            icon: String::new(),
            focused: id == 3,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
        })
        .collect();
    let system = SystemView {
        volume: Some((40, false)),
        battery: Some(gevrek_system::status::Battery {
            percent: 60,
            charging: false,
        }),
        network: None,
        brightness: None,
        privacy: Default::default(),
    };
    let context = egui::Context::default();
    let mut reach = Vec::new();
    // (Thrice: what is at the end is placed by how long it was.)
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(40.0, 700.0),
            )),
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            reach = draw(
                ui,
                &Shown {
                    bar: &bar,
                    shadow: None,
                    icon_tint: None,
                    view: &view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            )
            .reach;
        });
        output.textures_delta.clear();
    }
    assert_eq!(reach.len(), 2, "{reach:?}");
    let (start, end) = (reach[0], reach[1]);
    assert!(start.top() < end.top());
    // (Each piece reaches as far beyond what stands on it as the
    // panel's own edge is from its first module.)
    let beyond = bar.padding as f32;
    assert!(
        start.bottom() - beyond <= end.top() + beyond + 0.5,
        "{start:?} and {end:?}"
    );
    assert!(end.bottom() <= 700.5, "{end:?}");
    assert!(start.height() > 200.0 && end.height() > 80.0);
}

/// All the buttons stand while each has the least a button is long;
/// then as many of the shortest as fit beside the one for the rest.
#[test]
fn the_buttons_of_the_taskbar_share_the_room_they_have() {
    // Room for all at the width that is wanted.
    assert_eq!(task_fit(1000.0, 8.0, 3, 150.0), (150.0, 3));
    // Narrower, each its share.
    let (each, fits) = task_fit(400.0, 8.0, 5, 150.0);
    assert_eq!(fits, 5);
    assert!((each - (400.0 - 32.0) / 5.0).abs() < 0.01, "{each}");
    // Down to the least, and not below it.
    assert_eq!(
        task_fit(5.0 * 28.0 + 4.0 * 8.0, 8.0, 5, 150.0),
        (TASK_LEAST, 5)
    );
    let (each, fits) = task_fit(5.0 * 28.0 + 4.0 * 8.0 - 1.0, 8.0, 5, 150.0);
    assert_eq!(each, TASK_LEAST);
    assert!(fits < 5);
    // What stands is never longer than the room.
    for room in [0.0_f32, 10.0, 29.0, 31.0, 66.0, 100.0, 333.0, 2000.0] {
        for count in [0_usize, 1, 2, 7, 40, 300] {
            for wanted in [0.0, 28.0, 150.0, f32::INFINITY] {
                let (each, fits) = task_fit(room, 8.0, count, wanted);
                assert!(each >= TASK_LEAST && fits <= count);
                let more = if fits < count { TASK_MORE } else { 0.0 };
                let pieces = fits + usize::from(fits < count);
                let long = each * fits as f32 + more + 8.0 * pieces.saturating_sub(1) as f32;
                // (But the button for the rest alone, which is there
                // whatever the room.)
                assert!(
                    long <= room.max(TASK_MORE) + 0.01,
                    "{long} in {room}: {count} at {wanted}"
                );
            }
        }
    }
}

/// The windows of one program under one button: always, never, or
/// when there is no room for a button each.
#[test]
fn the_windows_of_a_program_stand_under_one_button() {
    let task = |id: u64, icon: &str, class: &str| Task {
        id,
        title: format!("window {id}"),
        class: class.to_string(),
        icon: icon.to_string(),
        focused: false,
        shown: true,
        minimized: false,
        floating: false,
        on_top: false,
        urgent: false,
        facts: Default::default(),
        app: String::new(),
    };
    let tasks = [
        task(1, "firefox", "Navigator"),
        task(2, "", "term"),
        task(3, "firefox", "Navigator"),
        task(4, "", ""),
        task(5, "", "term"),
        task(6, "", ""),
    ];
    let ids = |buttons: Vec<Vec<&Task>>| -> Vec<Vec<u64>> {
        buttons
            .iter()
            .map(|button| button.iter().map(|task| task.id).collect())
            .collect()
    };
    let apart: Vec<Vec<u64>> = (1..=6).map(|id| vec![id]).collect();
    // (A window that says nothing of its program stands alone.)
    let together = vec![vec![1, 3], vec![2, 5], vec![4], vec![6]];
    use TaskGrouping::{Always, Never, WhenFull};
    assert_eq!(ids(task_buttons(&tasks, Never, false)), apart);
    assert_eq!(ids(task_buttons(&tasks, WhenFull, true)), apart);
    assert_eq!(ids(task_buttons(&tasks, WhenFull, false)), together);
    assert_eq!(ids(task_buttons(&tasks, Always, true)), together);
}

/// Where the groups of a panel came to stand (islands: each piece
/// reaches as far beyond its group as the panel's padding), and what
/// the last frame asked, after `frames` frames; a press at `press`
/// in the last one.
fn panel_drawn(
    bar: &PanelProfile,
    view: &View,
    size: egui::Vec2,
    frames: usize,
    press: Option<egui::Pos2>,
) -> Asked {
    panel_drawn_pinned(bar, view, &[], size, frames, press)
}

/// The same, with programs pinned to the taskbar.
fn panel_drawn_pinned(
    bar: &PanelProfile,
    view: &View,
    pins: &[Pinned],
    size: egui::Vec2,
    frames: usize,
    press: Option<egui::Pos2>,
) -> Asked {
    let system = SystemView {
        volume: Some((40, false)),
        battery: None,
        network: None,
        brightness: None,
        privacy: Default::default(),
    };
    let context = egui::Context::default();
    let mut asked = Asked::default();
    for frame in 0..frames {
        let mut events = Vec::new();
        if let Some(at) = press {
            // (Over it, down on it, and up again: three frames.)
            let step = frame + 3;
            if step == frames {
                events.push(egui::Event::PointerMoved(at));
            } else if step == frames + 1 {
                events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                });
            } else if step == frames + 2 {
                events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                });
            }
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut output = context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar,
                    shadow: None,
                    icon_tint: None,
                    view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins,
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            );
        });
        output.textures_delta.clear();
    }
    asked
}

fn pinned(key: &str, name: &str) -> Pinned {
    Pinned {
        key: key.to_string(),
        name: name.to_string(),
        icon: String::new(),
        pin: gevrek_system::pins::Pin::app(key),
        missing: false,
        starting: false,
    }
}

fn pinned_line() -> Pinned {
    Pinned {
        key: String::new(),
        name: String::new(),
        icon: String::new(),
        pin: gevrek_system::pins::Pin::of(gevrek_system::pins::What::Separator),
        missing: false,
        starting: false,
    }
}

#[test]
#[ignore = "local measurement of taskbar grouping"]
fn measure_taskbar_grouping() {
    for count in [12, 120, 600] {
        let tasks: Vec<_> = (0..count)
            .map(|id| task_of(id, "", &format!("app-{}", id % (count / 2))))
            .collect();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(task_buttons(&tasks, TaskGrouping::Always, false));
        }
        println!("{count} tasks, 100 groups: {:?}", start.elapsed());
    }
}

fn task_of(id: u64, app: &str, class: &str) -> Task {
    Task {
        id,
        title: format!("window {id}"),
        class: class.to_string(),
        icon: class.to_string(),
        focused: false,
        shown: true,
        minimized: false,
        floating: false,
        on_top: false,
        urgent: false,
        facts: gevrek_system::pins::Facts {
            class: class.to_string(),
            ..Default::default()
        },
        app: app.to_string(),
    }
}

/// What the places of a taskbar are, in words: a pinned program by
/// its key and its windows, a line, the windows of the others.
fn said(slots: &[Slot]) -> Vec<String> {
    slots
        .iter()
        .map(|slot| {
            let windows: Vec<String> = slot
                .windows
                .iter()
                .map(|task| task.id.to_string())
                .collect();
            if slot.is_line() {
                "|".to_string()
            } else if let Some(pin) = slot.pin {
                format!("{}[{}]", pin.key, windows.join(","))
            } else {
                format!("({})", windows.join(","))
            }
        })
        .collect()
}

/// Pinned programs stand in their order, lit with their windows where
/// they run; the others after them (a line between), among them, or
/// not at all.
#[test]
fn pinned_programs_have_their_places_and_the_others_stand_by_the_setting() {
    use RunningPlace::*;
    use TaskGrouping::*;
    let mut htop = pinned("/usr/bin/htop", "htop");
    htop.pin = gevrek_system::pins::Pin::of(gevrek_system::pins::What::Command {
        exec: vec!["/usr/bin/htop".to_string()],
        cwd: None,
    });
    htop.pin.windows.class = "htop".to_string();
    let pins = vec![
        pinned_line(),
        pinned("org.web", "Web"),
        pinned_line(),
        pinned_line(),
        htop,
        pinned("org.mail", "Mail"),
    ];
    let tasks = vec![
        task_of(1, "org.web", "web"),
        task_of(2, "", "editor"),
        task_of(3, "org.web", "web"),
        task_of(4, "", "htop"),
        task_of(5, "", "editor"),
    ];
    let slots = |grouping, running, order: &[String]| {
        said(&task_slots(&pins, &tasks, grouping, false, running, order))
    };
    // (No line at the start; one where two were.)
    assert_eq!(
        slots(Always, AfterSeparator, &[]),
        [
            "org.web[1,3]",
            "|",
            "/usr/bin/htop[4]",
            "org.mail[]",
            "|",
            "(2,5)"
        ]
    );
    assert_eq!(
        slots(Always, After, &[]),
        [
            "org.web[1,3]",
            "|",
            "/usr/bin/htop[4]",
            "org.mail[]",
            "(2,5)"
        ]
    );
    // A button for each window, in its pin's place.
    assert_eq!(
        slots(Never, Hidden, &[]),
        [
            "org.web[1]",
            "org.web[3]",
            "|",
            "/usr/bin/htop[4]",
            "org.mail[]"
        ]
    );
    // Among them: where the order put them; a pin the order does not
    // name after the one before it; the rest at the end.
    let order = [
        "exe:/x".to_string(),
        "class:editor".to_string(),
        "pin:org.web".to_string(),
    ];
    assert_eq!(
        said(&task_slots(&pins, &tasks, Always, false, Mixed, &order)),
        [
            "(2,5)",
            "org.web[1,3]",
            "|",
            "/usr/bin/htop[4]",
            "org.mail[]"
        ]
    );
    // Nothing pinned: as the taskbar was, and no line.
    assert_eq!(
        said(&task_slots(&[], &tasks, Always, false, AfterSeparator, &[])),
        ["(1,3)", "(2,5)", "(4)"]
    );
    let none: [Task; 0] = [];
    assert_eq!(
        said(&task_slots(
            &pins,
            &none,
            Always,
            false,
            AfterSeparator,
            &[]
        )),
        ["org.web[]", "|", "/usr/bin/htop[]", "org.mail[]"]
    );
    // What a place is known by when it is taken and put down.
    let all = task_slots(&pins, &tasks, Never, true, AfterSeparator, &[]);
    let keys: Vec<(String, String)> = all
        .iter()
        .map(|slot| (slot.key(), slot.program()))
        .collect();
    assert_eq!(
        keys[0],
        ("pin:org.web".to_string(), "pin:org.web".to_string())
    );
    assert_eq!(
        keys.last().unwrap(),
        &("window:5".to_string(), "class:editor".to_string())
    );
}

#[test]
fn a_windows_program_is_known_by_the_strongest_it_says() {
    let mut task = task_of(9, "", "");
    assert_eq!(task_key(&task), "lone:9");
    task.facts.class = "Editor".to_string();
    assert_eq!(task_key(&task), "class:editor");
    task.facts.exe = "C:\\Tools\\Edit.exe".to_string();
    assert_eq!(task_key(&task), "exe:c:/tools/edit.exe");
    task.app = "Org.Edit".to_string();
    assert_eq!(task_key(&task), "app:org.edit");
}

/// The menu of a button of the taskbar: a pinned program is opened
/// or taken off; a window's program is pinned (or taken off where it
/// is pinned), another window of it opened where it is installed; and
/// what can be done with the window.
#[test]
fn the_menu_of_a_button_pins_and_opens_its_program() {
    use gevrek_model::command::{DispatchCommand, PinsAction};
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "web", "class": "web", "is_floating": true},
                {"window_id": 2, "title": "tool", "class": "tool"},
            ]},
        ]
    });
    let mut view = view_of(&monitor);
    view.tasks[0].app = "org.web".to_string();
    let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
    let words = |lines: &[TaskLine]| -> Vec<String> {
        lines.iter().map(|line| line.words.clone()).collect()
    };
    let asks = |line: &TaskLine| -> PinsAction {
        match serde_json::from_str(line.command.as_deref().unwrap()).unwrap() {
            DispatchCommand::Pins { action } => action,
            other => panic!("{other:?}"),
        }
    };
    // A pinned program that does not run.
    let mail = TaskTarget {
        window: None,
        pin: Some("org.mail".to_string()),
    };
    let lines = task_lines(&view, &mail, &pins, "main", false, &Jump::default()).unwrap();
    assert_eq!(
        words(&lines),
        ["Open", "Unpin from panel", "Lock pinned programs"]
    );
    assert!(!lines[2].marked);
    assert_eq!(
        asks(&lines[2]),
        PinsAction::Lock {
            locked: Some(true),
            list: Some("main".to_string())
        }
    );
    let locked = task_lines(&view, &mail, &pins, "main", true, &Jump::default()).unwrap();
    assert!(locked[2].marked);
    assert_eq!(
        asks(&lines[1]),
        PinsAction::Unpin {
            pin: "org.mail".to_string(),
            list: Some("main".to_string())
        }
    );
    // A window of a pinned program.
    let web = TaskTarget {
        window: Some(1),
        pin: Some("org.web".to_string()),
    };
    let lines = task_lines(&view, &web, &pins, "main", false, &Jump::default()).unwrap();
    assert_eq!(
        words(&lines),
        [
            "Open another window",
            "Unpin from panel",
            "Lock pinned programs",
            "Centre on this display, or put back",
            "Keep on top",
            "Close window"
        ]
    );
    assert!(lines[4].live && !lines[4].marked);
    assert_eq!(lines[5].doing, Some(Doing::Close(vec![1])));
    // A window of a program that is not pinned or installed.
    let tool = TaskTarget {
        window: Some(2),
        pin: None,
    };
    let lines = task_lines(&view, &tool, &pins, "main", false, &Jump::default()).unwrap();
    assert_eq!(
        words(&lines),
        [
            "Pin to panel",
            "Centre on this display, or put back",
            "Keep on top (floating windows only)",
            "Close window"
        ]
    );
    assert_eq!(
        asks(&lines[0]),
        PinsAction::PinWindow {
            window: 2,
            list: Some("main".to_string()),
            at: None
        }
    );
    assert!(!lines[2].live);
    // A panel that shows no pinned programs pins none.
    let lines = task_lines(&view, &tool, &[], "", false, &Jump::default()).unwrap();
    assert_eq!(lines.len(), 3);
    // A window that is gone: no menu.
    let gone = TaskTarget {
        window: Some(77),
        pin: None,
    };
    assert_eq!(
        task_lines(&view, &gone, &pins, "main", false, &Jump::default()),
        None
    );
    assert_ne!(mail.menu_key(), web.menu_key());
}

/// A frame of a panel drawn again and again in one context: what
/// happens in it, and where something is dragged over it.
struct Frame {
    events: Vec<egui::Event>,
    drop_over: Option<egui::Pos2>,
}

fn at_rest() -> Frame {
    Frame {
        events: Vec::new(),
        drop_over: None,
    }
}

fn moved_to(at: egui::Pos2) -> Frame {
    Frame {
        events: vec![egui::Event::PointerMoved(at)],
        drop_over: None,
    }
}

fn button(at: egui::Pos2, pressed: bool) -> Frame {
    Frame {
        events: vec![egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }],
        drop_over: None,
    }
}

/// A taskbar and its pins, drawn a frame after another.
struct Bench {
    bar: PanelProfile,
    view: View,
    pins: Vec<Pinned>,
    locked: bool,
    numbers: bool,
    keys: bool,
    lively: Lively,
    wheel: Wheel,
    size: egui::Vec2,
    context: egui::Context,
    time: f64,
    /// What a screen reader was told in the last frame (where one
    /// asked).
    told: Option<egui::accesskit::TreeUpdate>,
}

impl Bench {
    fn new(view: View, pins: Vec<Pinned>) -> Bench {
        Bench {
            bar: PanelProfile {
                left: vec![PanelModule::Taskbar],
                right: Vec::new(),
                centre: Vec::new(),
                ..PanelProfile::default()
            },
            view,
            pins,
            locked: false,
            numbers: false,
            keys: false,
            lively: Lively::default(),
            wheel: Wheel::default(),
            size: egui::vec2(800.0, 36.0),
            context: egui::Context::default(),
            time: 0.0,
            told: None,
        }
    }

    fn frame(&mut self, frame: Frame) -> Asked {
        let system = SystemView {
            volume: None,
            battery: None,
            network: None,
            brightness: None,
            privacy: Default::default(),
        };
        self.time += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events: frame.events,
            time: Some(self.time),
            focused: true,
            ..Default::default()
        };
        let mut asked = Asked::default();
        let mut output = self.context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar: &self.bar,
                    shadow: None,
                    icon_tint: None,
                    view: &self.view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &self.pins,
                    order: &[],
                    pins_locked: self.locked,
                    drop_over: frame.drop_over,
                    numbers: self.numbers,
                    keys: self.keys,
                    lively: &self.lively,
                },
                Some(&mut self.wheel),
            );
        });
        output.textures_delta.clear();
        self.told = output.platform_output.accesskit_update.take();
        asked
    }

    /// Where the button that says these words stands (found by its
    /// hint, the pointer passed along the panel).
    fn find(&mut self, words: &str) -> egui::Rect {
        for _ in 0..3 {
            self.frame(at_rest());
        }
        let mut x = 0.0;
        while x < self.size.x {
            let asked = self.frame(moved_to(egui::pos2(x, self.size.y / 2.0)));
            if let Some((place, said)) = asked.hint {
                if said.starts_with(words) {
                    self.frame(moved_to(egui::pos2(-50.0, -50.0)));
                    return place;
                }
            }
            x += 4.0;
        }
        panic!("no button says {words:?}");
    }

    /// Take what stands at `from` and carry it to `to` in steps, let
    /// it go there, and let it settle: all that was asked meanwhile.
    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) -> Vec<Asked> {
        let mut all = vec![self.frame(moved_to(from)), self.frame(button(from, true))];
        for step in 1..=12 {
            let part = step as f32 / 12.0;
            all.push(self.frame(moved_to(from + (to - from) * part)));
        }
        all.push(self.frame(button(to, false)));
        for _ in 0..3 {
            all.push(self.frame(at_rest()));
        }
        all
    }
}

fn key(key: egui::Key, shift: bool) -> Frame {
    Frame {
        events: vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        }],
        drop_over: None,
    }
}

/// A program's two windows, the second with the keyboard, and a
/// window of another program; their buttons by program.
fn two_of_a_program() -> View {
    view_of(&serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "Draft", "class": "editor"},
                {"window_id": 2, "title": "Notes", "class": "editor", "is_focused": true},
                {"window_id": 3, "title": "Terminal", "class": "term"},
            ]},
        ]
    }))
}

/// The command that goes to a button by its number: a program that
/// does not run starts; one that runs is shown, or its next window
/// where it has the keyboard; another window where asked.
#[test]
fn a_button_is_gone_to_by_its_number() {
    let numbered = [
        Numbered {
            program: Some("org.web".into()),
            pinned: true,
            ..Default::default()
        },
        Numbered {
            program: Some("org.mail".into()),
            pinned: true,
            windows: vec![7, 8, 9],
            chosen: Some(8),
            has_keys: None,
        },
        Numbered {
            program: Some("org.files".into()),
            pinned: false,
            windows: vec![4, 5],
            chosen: Some(4),
            has_keys: Some(5),
        },
        Numbered {
            program: None,
            pinned: false,
            windows: vec![6],
            chosen: Some(6),
            has_keys: Some(6),
        },
    ];
    assert_eq!(
        activated(&numbered, 1, false),
        Some(Activation::Start("org.web".into()))
    );
    assert_eq!(activated(&numbered, 2, false), Some(Activation::Go(8)));
    assert_eq!(
        activated(&numbered, 2, true),
        Some(Activation::Start("org.mail".into()))
    );
    // (In use: the next of its windows, round to the first.)
    assert_eq!(activated(&numbered, 3, false), Some(Activation::Go(4)));
    // In use, and alone: nothing; nor where nothing is known to start.
    assert_eq!(activated(&numbered, 4, false), None);
    assert_eq!(activated(&numbered, 4, true), None);
    assert_eq!(activated(&numbered, 0, false), None);
    assert_eq!(activated(&numbered, 5, false), None);
}

/// The taskbar says its buttons in the order of their numbers; with
/// the keyboard, the arrows go along them and Enter presses one (with
/// Shift: another window), and Escape gives the keyboard back.
#[test]
fn the_taskbar_numbers_its_buttons_and_goes_along_them_by_the_keys() {
    let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
    let mut bench = Bench::new(two_of_a_program(), pins);
    bench.bar.task_grouping = TaskGrouping::Always;
    let asked = bench.frame(at_rest());
    let said: Vec<_> = asked
        .numbered
        .iter()
        .map(|button| (button.pinned, button.windows.clone(), button.has_keys))
        .collect();
    assert_eq!(
        said,
        [
            (true, vec![], None),
            (true, vec![], None),
            (false, vec![1, 2], Some(2)),
            (false, vec![3], None),
        ]
    );
    // (The numbers drawn change nothing that is asked.)
    bench.numbers = true;
    assert_eq!(bench.frame(at_rest()).numbered, asked.numbered);
    bench.numbers = false;

    // The keyboard starts on the button in use; back twice, Enter.
    bench.keys = true;
    bench.frame(at_rest());
    bench.frame(key(egui::Key::ArrowLeft, false));
    bench.frame(key(egui::Key::ArrowLeft, false));
    let asked = bench.frame(key(egui::Key::Enter, false));
    assert_eq!(asked.open_pin.as_deref(), Some("org.web"));
    assert!(asked.leave_keys);
    // End, then Enter: the last button's window.
    bench.frame(key(egui::Key::End, false));
    let asked = bench.frame(key(egui::Key::Enter, false));
    assert_eq!(asked.go, Some(3));
    // Escape.
    let asked = bench.frame(key(egui::Key::Escape, false));
    assert!(asked.leave_keys);
    assert!(asked.open_pin.is_none() && asked.go.is_none());
    // Without the keyboard, the keys do nothing.
    bench.keys = false;
    let asked = bench.frame(key(egui::Key::Enter, false));
    assert!(asked.open_pin.is_none() && asked.go.is_none() && !asked.leave_keys);
}

/// A press on a program's several windows lists them, or (as the
/// panel has it) goes to the next; the wheel over them goes through
/// them; a press on the window in use minimizes it where the panel
/// has it so, and does nothing otherwise.
#[test]
fn a_press_and_the_wheel_go_through_a_programs_windows() {
    let mut bench = Bench::new(two_of_a_program(), Vec::new());
    bench.bar.task_grouping = TaskGrouping::Always;
    let editor = bench.find("2 windows");
    let press = |bench: &mut Bench, at: egui::Pos2| {
        bench.frame(moved_to(at));
        bench.frame(button(at, true));
        let asked = bench.frame(button(at, false));
        bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
        asked
    };
    let asked = press(&mut bench, editor.center());
    assert_eq!(asked.task_menu.map(|(_, ids)| ids), Some(vec![1, 2]));
    assert_eq!(asked.go, None);
    bench.bar.task_press = TaskPress::Cycle;
    let asked = press(&mut bench, editor.center());
    assert_eq!(asked.go, Some(1));
    assert!(asked.task_menu.is_none());
    // The wheel: a notch towards the user, the next; away, the one
    // before (round to the last).
    bench.frame(moved_to(editor.center()));
    let notch = |towards: bool| Frame {
        events: vec![egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, if towards { -1.0 } else { 1.0 }),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        }],
        drop_over: None,
    };
    let turned: Vec<_> = [true, false]
        .into_iter()
        .map(|towards| {
            let asked = bench.frame(notch(towards));
            (asked.go, asked.show)
        })
        .collect();
    assert_eq!(turned, [(Some(1), None), (Some(1), None)]);
    bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
    // The window in use, alone on its button: nothing, or minimized.
    bench.bar.task_grouping = TaskGrouping::Never;
    let notes = bench.find("Notes");
    let asked = press(&mut bench, notes.center());
    assert!(!asked.minimize && asked.go.is_none());
    bench.bar.task_press = TaskPress::Minimize;
    let asked = press(&mut bench, notes.center());
    assert!(asked.minimize);
    let terminal = bench.find("Terminal");
    let asked = press(&mut bench, terminal.center());
    assert!(!asked.minimize);
    assert_eq!(asked.go, Some(3));
}

/// A screen reader is told each button of the taskbar as a button,
/// with what its hint says, and which window is in use.
#[test]
fn a_screen_reader_is_told_the_taskbars_buttons() {
    use egui::accesskit::Role;
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "Song", "class": "player", "is_focused": true},
                {"window_id": 2, "title": "Chat", "class": "chat", "is_urgent": true},
            ]},
        ]
    });
    let mut bench = Bench::new(view_of(&monitor), Vec::new());
    bench.bar.task_grouping = TaskGrouping::Never;
    bench.frame(at_rest());
    assert!(bench.told.is_none(), "nothing is made for nobody");
    bench.context.enable_accesskit();
    bench.frame(at_rest());
    bench.frame(at_rest());
    let told = bench.told.clone().expect("a tree for the screen reader");
    let button = |name: &str| {
        told.nodes
            .iter()
            .map(|(_, node)| node)
            .find(|node| node.label().is_some_and(|label| label.starts_with(name)))
            .unwrap_or_else(|| panic!("no node is called {name}"))
            .clone()
    };
    // (egui tells which is in use as a button that is pressed in.)
    let song = button("Song");
    assert_eq!(song.role(), Role::Button);
    assert_eq!(song.toggled(), Some(egui::accesskit::Toggled::True));
    let chat = button("Chat");
    assert_eq!(chat.label(), Some("Chat (asks for attention)"));
    assert_eq!(chat.toggled(), Some(egui::accesskit::Toggled::False));
}

/// Under the pointer a button grows the most and those beside it less,
/// moved aside so that they still lie side by side; a reach away
/// nothing grows.
#[test]
fn magnified_buttons_lie_side_by_side() {
    let (long, much) = (30.0, 0.6);
    let reach = MAGNIFY_REACH * long;
    let (none, most) = magnified_at(0.0, long, reach, much);
    assert_eq!(none, 0.0);
    assert!(most > 1.55 && most < 1.6, "{most}");
    let (far, scale) = magnified_at(500.0, long, reach, much);
    assert_eq!(scale, 1.0);
    assert!((far - much * reach / 2.0).abs() < 0.01);
    // Side by side: each ends where the next begins, all along.
    let mut at = -200.0;
    while at < 200.0 {
        let (one_aside, one) = magnified_at(at, long, reach, much);
        let (next_aside, next) = magnified_at(at + long, long, reach, much);
        let one_end = at + one_aside + long * one / 2.0;
        let next_start = at + long + next_aside - long * next / 2.0;
        assert!(
            (one_end - next_start).abs() < 0.01,
            "{one_end} {next_start} at {at}"
        );
        at += long / 3.0;
    }
    // (Mirrored on the other side.)
    let (left, _) = magnified_at(-20.0, long, reach, much);
    let (right, _) = magnified_at(20.0, long, reach, much);
    assert!((left + right).abs() < 0.001);
}

/// With magnification on, the button under the pointer grows as far as
/// the panel's thickness lets it, and shrinks back when it goes; with
/// it off, or less motion, nothing grows.
#[test]
fn a_tall_panels_buttons_grow_under_the_pointer() {
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "One", "class": "one"},
                {"window_id": 2, "title": "Two", "class": "two"},
                {"window_id": 3, "title": "Three", "class": "three"},
            ]},
        ]
    });
    let scale_of = |bench: &Bench, id: u64| {
        let layer = egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique(("gevrek-task", format!("window:{id}#0"))),
        );
        bench
            .context
            .layer_transform_to_global(layer)
            // (One that is not moved has no transform at all.)
            .map_or(1.0, |transform| transform.scaling)
    };
    let mut bench = Bench::new(view_of(&monitor), Vec::new());
    bench.bar.task_grouping = TaskGrouping::Never;
    bench.size = egui::vec2(800.0, 64.0);
    let two = bench.find("Two");
    let hover = |bench: &mut Bench| {
        for _ in 0..20 {
            bench.frame(moved_to(two.center()));
        }
    };
    hover(&mut bench);
    assert_eq!(scale_of(&bench, 2), 1.0, "off unless asked for");
    bench.bar.magnify = 60;
    hover(&mut bench);
    let grown = scale_of(&bench, 2);
    assert!(grown > 1.5 && grown <= 1.6, "{grown}");
    let beside = scale_of(&bench, 1);
    assert!(beside > 1.0 && beside < grown, "{beside}");
    // As far as the panel lets it: one as thin as its buttons, a
    // little.
    bench.size = egui::vec2(800.0, 36.0);
    hover(&mut bench);
    assert!(scale_of(&bench, 2) < 1.35, "{}", scale_of(&bench, 2));
    // Gone, it shrinks back.
    for _ in 0..20 {
        bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
    }
    assert_eq!(scale_of(&bench, 2), 1.0);
    // With less motion: not at all.
    bench.size = egui::vec2(800.0, 64.0);
    bench
        .context
        .all_styles_mut(|style| style.animation_time = 0.0);
    hover(&mut bench);
    assert_eq!(scale_of(&bench, 2), 1.0);
}

/// What a button shows besides its windows: its windows' badges and
/// its program's joined, what its program plays (by the program's
/// file), and attention where a window or the program asks; said in
/// words too.
#[test]
fn a_button_shows_its_programs_badges_sound_and_attention() {
    use gevrek_system::badges::{Badge, Progress, ProgressState};
    let mut editor = task_of(1, "org.gnome.TextEditor", "editor");
    editor.facts.exe = "/usr/bin/gnome-text-editor".into();
    let mut other = task_of(2, "org.gnome.TextEditor", "editor");
    other.facts.exe = "/usr/bin/gnome-text-editor".into();
    let mut lively = Lively::default();
    lively.windows.insert(
        1,
        Badge {
            progress: Some(Progress {
                part: Some(0.4),
                state: ProgressState::Going,
            }),
            ..Badge::default()
        },
    );
    lively.programs.insert(
        "org.gnome.texteditor".into(),
        Badge {
            count: Some(3),
            ..Badge::default()
        },
    );
    lively.sounds = vec![
        Sound {
            id: 70,
            program: "gnome-text-editor".into(),
            muted: true,
        },
        Sound {
            id: 71,
            program: "firefox".into(),
            muted: false,
        },
    ];
    let extra = Extra::of(&lively, None, &[&editor, &other]);
    assert_eq!(extra.badge.count, Some(3));
    assert_eq!(
        extra.badge.progress.and_then(|progress| progress.part),
        Some(0.4)
    );
    assert_eq!(
        (extra.sounds.clone(), extra.muted, extra.urgent),
        (vec![70], true, false)
    );
    assert_eq!(extra.words(), " (3 new, 40% done, muted)");
    other.urgent = true;
    let extra = Extra::of(&lively, None, &[&editor, &other]);
    assert!(extra.urgent);
    assert!(extra.words().contains("asks for attention"));
    // By its pin's key, with no window: the program's badge alone.
    let pinned = Extra::of(&lively, Some("org.gnome.TextEditor.desktop"), &[]);
    assert_eq!((pinned.badge.count, pinned.sounds.len()), (Some(3), 0));
    assert_eq!(Extra::of(&Lively::default(), None, &[&editor]).words(), "");
    assert_eq!(
        gevrek_system::recent::file_name(r"C:\Program Files\Mozilla\FIREFOX.EXE"),
        "firefox"
    );
}

/// The hint of a button says what it shows; a press on its speaker
/// mutes what its program plays and presses nothing else.
#[test]
fn a_buttons_speaker_mutes_its_program_and_its_hint_says_what_it_shows() {
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "Song", "class": "player", "exe": "/usr/bin/player"},
                {"window_id": 2, "title": "Chat", "class": "chat", "is_urgent": true},
            ]},
        ]
    });
    let mut bench = Bench::new(view_of(&monitor), Vec::new());
    bench.bar.task_grouping = TaskGrouping::Never;
    bench.lively.sounds = vec![Sound {
        id: 9,
        program: "player".into(),
        muted: false,
    }];
    let song = bench.find("Song");
    let chat = bench.find("Chat");
    let hint_of = |bench: &mut Bench, place: egui::Rect| {
        for _ in 0..40 {
            let asked = bench.frame(moved_to(place.center()));
            if let Some((_, said)) = asked.hint {
                bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
                return said;
            }
        }
        panic!("no hint");
    };
    assert_eq!(hint_of(&mut bench, song), "Song (playing sound)");
    assert_eq!(hint_of(&mut bench, chat), "Chat (asks for attention)");
    // Its speaker, in its upper corner.
    let speaker = song.left_top() + egui::vec2(8.0, 7.0);
    bench.frame(moved_to(speaker));
    bench.frame(button(speaker, true));
    let asked = bench.frame(button(speaker, false));
    assert_eq!(asked.mute, Some(vec![9]));
    assert_eq!(asked.go, None);
    // Elsewhere on it: the window.
    bench.frame(moved_to(song.center()));
    bench.frame(button(song.center(), true));
    let asked = bench.frame(button(song.center(), false));
    assert_eq!((asked.mute, asked.go), (None, Some(1)));
}

/// A button's menu has its program's own lines first: its actions,
/// its recent files under a line that says so, what it plays; then
/// mute, and closing all its windows where it has several.
#[test]
fn a_buttons_menu_has_its_programs_actions_files_and_player() {
    use crate::pins::Start;
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "Mail", "class": "mail"},
            ]},
        ]
    });
    let view = view_of(&monitor);
    let target = TaskTarget {
        window: Some(1),
        pin: None,
    };
    let jump = Jump {
        actions: vec![(
            "Write a message".into(),
            vec!["mail".into(), "--compose".into()],
        )],
        recent: vec![gevrek_system::recent::Recent {
            path: "/home/ada/notes.txt".into(),
            name: "notes.txt".into(),
        }],
        playing: Some(("A song  ·  Someone".into(), true)),
        extra: Extra {
            sounds: vec![4],
            ..Extra::default()
        },
        windows: vec![1, 5],
        own_list: true,
    };
    let lines = task_lines(&view, &target, &[], "", false, &jump).unwrap();
    let said: Vec<(TaskAction, &str, bool)> = lines
        .iter()
        .map(|line| (line.action, line.words.as_str(), line.live))
        .collect();
    assert_eq!(
        said[..8],
        [
            (TaskAction::Action, "Write a message", true),
            (TaskAction::Heading, "Recent", false),
            (TaskAction::Recent, "notes.txt", true),
            (TaskAction::Heading, "A song  ·  Someone", false),
            (TaskAction::Media, "Pause", true),
            (TaskAction::Media, "Next", true),
            (TaskAction::Media, "Previous", true),
            (TaskAction::Mute, "Mute", true),
        ]
    );
    assert_eq!(
        said.last(),
        Some(&(TaskAction::CloseAll, "Close all 2 windows", true))
    );
    // (A display's own pins can be the panel's again.)
    let on_display = task_lines(&view, &target, &[], "main@DP-2", false, &jump).unwrap();
    let share = on_display
        .iter()
        .find(|line| line.action == TaskAction::SharePins)
        .expect("the line to share the pins");
    assert!(share
        .command
        .as_deref()
        .is_some_and(|command| command.contains("\"reset\"")));
    assert_eq!(
        lines[0].doing,
        Some(Doing::Start(Start::Command {
            exec: vec!["mail".into(), "--compose".into()],
            cwd: None
        }))
    );
    assert_eq!(
        lines[2].doing,
        Some(Doing::Start(Start::Open("/home/ada/notes.txt".into())))
    );
    assert_eq!(lines[7].doing, Some(Doing::Mute(vec![4])));
    assert_eq!(lines.last().unwrap().doing, Some(Doing::Close(vec![1, 5])));
    // A player is a program's by its file or its name.
    assert!(plays_for(
        "firefox.instance_1_23",
        "Firefox",
        "/usr/lib/firefox/firefox"
    ));
    assert!(plays_for("Spotify", "Spotify", r"C:\Users\a\Spotify.exe"));
    assert!(plays_for(
        "chrome",
        "Google Chrome",
        r"C:\Program Files\Google\chrome.exe"
    ));
    assert!(!plays_for("spotify", "Firefox", "/usr/lib/firefox/firefox"));
    assert!(!plays_for("", "Firefox", "firefox"));
}

/// A pin taken and put down past another stands there; one let go off
/// the panel is taken off; with the pins locked, neither.
#[test]
fn a_pin_is_carried_to_another_place_or_off_the_panel() {
    let pins = vec![
        pinned("org.web", "Web"),
        pinned("org.mail", "Mail"),
        pinned("org.files", "Files"),
    ];
    let mut bench = Bench::new(View::default(), pins);
    let web = bench.find("Web.");
    let files = bench.find("Files.");
    let asked = bench.drag(web.center(), files.center() + egui::vec2(6.0, 0.0));
    let moved: Vec<_> = asked
        .iter()
        .filter_map(|asked| asked.slot_moved.clone())
        .collect();
    assert_eq!(
        moved,
        [("pin:org.web".to_string(), "pin:org.files".to_string())]
    );
    // (While it is carried, nothing under it says a word.)
    assert!(asked[4..12].iter().all(|asked| asked.hint.is_none()));
    // Off the panel: let go, it is taken off, and says so before.
    let mail = bench.find("Mail.");
    let asked = bench.drag(mail.center(), mail.center() + egui::vec2(0.0, -60.0));
    let unpinned: Vec<_> = asked
        .iter()
        .filter_map(|asked| asked.unpin.clone())
        .collect();
    assert_eq!(unpinned, ["org.mail"]);
    assert!(asked.iter().any(|asked| asked
        .hint
        .as_ref()
        .is_some_and(|(_, said)| said == "Let go to unpin Mail")));
    assert!(asked.iter().all(|asked| asked.slot_moved.is_none()));
    // Locked: it stays.
    bench.locked = true;
    let asked = bench.drag(web.center(), files.center() + egui::vec2(6.0, 0.0));
    assert!(asked
        .iter()
        .all(|asked| asked.slot_moved.is_none() && asked.unpin.is_none()));
    let asked = bench.drag(mail.center(), mail.center() + egui::vec2(0.0, -60.0));
    assert!(asked.iter().all(|asked| asked.unpin.is_none()));
}

/// A window's button put down among the pins pins its program there;
/// put down among the other windows, it takes its place there.
#[test]
fn a_windows_button_put_down_among_the_pins_is_pinned_there() {
    let monitor = serde_json::json!({
        "is_focused": true, "workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 1, "title": "Editor", "class": "editor"},
                {"window_id": 2, "title": "Terminal", "class": "term"},
            ]},
        ]
    });
    let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
    let mut bench = Bench::new(view_of(&monitor), pins);
    let web = bench.find("Web.");
    let mail = bench.find("Mail.");
    let terminal = bench.find("Terminal");
    let editor = bench.find("Editor");
    let asked = bench.drag(
        terminal.center(),
        (web.center() + mail.center().to_vec2()) / 2.0,
    );
    let pinned: Vec<_> = asked
        .iter()
        .filter_map(|asked| asked.window_pinned.clone())
        .collect();
    assert_eq!(
        pinned,
        [(
            2,
            PinPlace {
                before: Some("org.mail".to_string())
            }
        )]
    );
    assert!(asked.iter().all(|asked| asked.slot_moved.is_none()));
    // Among the windows: their order.
    let asked = bench.drag(
        terminal.center(),
        editor.left_center() - egui::vec2(10.0, 0.0),
    );
    let moved: Vec<_> = asked
        .iter()
        .filter_map(|asked| asked.slot_moved.clone())
        .collect();
    assert_eq!(moved, [("window:2".to_string(), "window:1".to_string())]);
    assert!(asked.iter().all(|asked| asked.window_pinned.is_none()));
}

/// Something another program drags over the panel opens a place among
/// the pins where it would be pinned, and the panel says where; not
/// where the pins are locked or the panel shows none.
#[test]
fn what_is_dragged_over_the_panel_opens_a_place_among_the_pins() {
    let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
    let mut bench = Bench::new(View::default(), pins);
    let web = bench.find("Web.");
    let mail = bench.find("Mail.");
    let over = |bench: &mut Bench, at: egui::Pos2| {
        let mut asked = Asked::default();
        for _ in 0..3 {
            asked = bench.frame(Frame {
                events: Vec::new(),
                drop_over: Some(at),
            });
        }
        asked.pin_drop
    };
    let before = |key: &str| {
        Some(PinPlace {
            before: Some(key.to_string()),
        })
    };
    assert_eq!(over(&mut bench, web.left_center()), before("org.web"));
    for _ in 0..3 {
        bench.frame(at_rest());
    }
    assert_eq!(over(&mut bench, mail.left_center()), before("org.mail"));
    // (Where it opened, what stood there moved aside: the pointer is
    // now over the place that opened.)
    assert_eq!(over(&mut bench, mail.left_center()), before("org.mail"));
    for _ in 0..3 {
        bench.frame(at_rest());
    }
    assert_eq!(
        over(&mut bench, egui::pos2(780.0, 18.0)),
        Some(PinPlace { before: None })
    );
    // The place that opened moves what stands after it.
    assert_eq!(bench.frame(at_rest()).pin_drop, None);
    bench.locked = true;
    assert_eq!(over(&mut bench, web.left_center()), None);
    bench.locked = false;
    bench.bar.pins = String::new();
    bench.pins.clear();
    assert_eq!(over(&mut bench, egui::pos2(100.0, 18.0)), None);
}

#[test]
fn a_value_on_its_way_slows_down_and_arrives() {
    let mut tween = Tween::at(0.0);
    assert!(!tween.moving(0.0, TASK_SLIDE));
    tween.toward(100.0, 1.0, TASK_SLIDE);
    assert!(tween.moving(1.0, TASK_SLIDE));
    let early = tween.value(1.0 + TASK_SLIDE as f64 * 0.25, TASK_SLIDE);
    let late = tween.value(1.0 + TASK_SLIDE as f64 * 0.75, TASK_SLIDE);
    // (More of the way in the first quarter than in the last.)
    assert!(
        early > 25.0 && late > early && 100.0 - late < 25.0,
        "{early} {late}"
    );
    assert_eq!(tween.value(2.0, TASK_SLIDE), 100.0);
    assert!(!tween.moving(2.0, TASK_SLIDE));
    // Turned on its way: from where it is.
    tween.toward(0.0, 2.0 + 0.05, TASK_SLIDE);
    assert_eq!(tween.value(2.05, TASK_SLIDE), 100.0);
    // Less motion: there at once.
    assert_eq!(tween.value(2.05, 0.0), 0.0);
    assert_eq!(ease(0.0), 0.0);
    assert_eq!(ease(1.0), 1.0);
}

/// A pinned program that does not run is a button of its own on the
/// taskbar, and a press on it asks for it to be started.
#[test]
fn a_press_on_a_pinned_program_starts_it() {
    let bar = PanelProfile {
        left: vec![PanelModule::Taskbar],
        right: Vec::new(),
        centre: Vec::new(),
        ..PanelProfile::default()
    };
    let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
    let view = View::default();
    let size = egui::vec2(800.0, 36.0);
    let asked = panel_drawn_pinned(&bar, &view, &pins, size, 3, None);
    assert_eq!(
        asked.slots,
        [
            ("pin:org.web".to_string(), "pin:org.web".to_string()),
            ("pin:org.mail".to_string(), "pin:org.mail".to_string())
        ]
    );
    // Where the second stands: past the taskbar's own button and the
    // first pin, on the panel's left.
    let reach = asked.reach.first().copied().expect("the panel");
    let mut found = None;
    for x in (reach.left() as i32..reach.right() as i32).step_by(4) {
        let at = egui::pos2(x as f32, size.y / 2.0);
        let asked = panel_drawn_pinned(&bar, &view, &pins, size, 6, Some(at));
        if let Some(pin) = asked.open_pin {
            found.get_or_insert(Vec::new()).push(pin);
        }
    }
    let found = found.expect("a pinned program was pressed");
    assert!(found.contains(&"org.web".to_string()), "{found:?}");
    assert!(found.contains(&"org.mail".to_string()), "{found:?}");
    // One that is not installed starts nothing.
    let mut gone = pinned("org.gone", "Gone");
    gone.missing = true;
    for x in (reach.left() as i32..reach.right() as i32).step_by(4) {
        let at = egui::pos2(x as f32, size.y / 2.0);
        let asked = panel_drawn_pinned(&bar, &view, std::slice::from_ref(&gone), size, 6, Some(at));
        assert_eq!(asked.open_pin, None);
    }
}

fn many_tasks(count: u64) -> Vec<Task> {
    (0..count)
        .map(|id| Task {
            id: id + 1,
            title: format!("window {id} of a program with a long title"),
            class: format!("program-{}", id % 7),
            icon: String::new(),
            focused: id == 3,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
        })
        .collect()
}

/// What was reported: with many windows the taskbar's buttons went on
/// over what stands in the middle of the panel and at its end. They
/// do not, however many windows there are, wherever on the panel the
/// taskbar stands, and whatever is set for it.
#[test]
fn the_taskbar_keeps_to_its_room_however_many_windows_there_are() {
    use gevrek_model::settings::{PanelEdge, PanelFit, PanelStyle};
    let size = egui::vec2(1100.0, 36.0);
    for count in [0, 1, 4, 13, 40, 300] {
        for grouping in [
            TaskGrouping::Never,
            TaskGrouping::WhenFull,
            TaskGrouping::Always,
        ] {
            for task_width in [0, 150] {
                for place in 0..3 {
                    for fit in [PanelFit::Full, PanelFit::Content] {
                        let mut bar = PanelProfile {
                            edge: PanelEdge::Top,
                            style: PanelStyle::Islands,
                            fit,
                            task_width,
                            task_grouping: grouping,
                            left: vec![PanelModule::Launcher, PanelModule::Workspaces],
                            centre: vec![PanelModule::Clock],
                            right: vec![PanelModule::Sound, PanelModule::Clock, PanelModule::Power],
                            ..Default::default()
                        };
                        match place {
                            0 => bar.left.push(PanelModule::Taskbar),
                            1 => bar.centre.insert(0, PanelModule::Taskbar),
                            _ => bar.right.insert(0, PanelModule::Taskbar),
                        }
                        let mut view =
                            view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
                        view.tasks = many_tasks(count);
                        let what = format!(
                                "{count} windows, {grouping:?}, {task_width} wide, in group {place}, {fit:?}"
                            );
                        let reach = panel_drawn(&bar, &view, size, 8, None).reach;
                        // (It has come to rest: a frame more is the same.)
                        let again = panel_drawn(&bar, &view, size, 9, None).reach;
                        assert_eq!(reach, again, "{what}");
                        assert_eq!(reach.len(), 3, "{what}: {reach:?}");
                        // What stands in a piece, without the room
                        // around it.
                        let beyond = bar.padding as f32;
                        let mut pieces: Vec<(f32, f32)> = reach
                            .iter()
                            .map(|piece| (piece.left() + beyond, piece.right() - beyond))
                            .collect();
                        pieces.sort_by(|one, other| one.0.total_cmp(&other.0));
                        assert!(pieces[0].0 >= -0.5, "{what}: {pieces:?}");
                        assert!(pieces[2].1 <= size.x + 0.5, "{what}: {pieces:?}");
                        for pair in pieces.windows(2) {
                            assert!(pair[0].1 <= pair[1].0 + 0.5, "{what}: {pieces:?}");
                        }
                    }
                }
            }
        }
    }
}

/// Windows there is no room for are behind a button of their own: a
/// press on it asks for the list of them, and of no others.
#[test]
fn the_windows_without_room_are_listed_by_a_button_of_their_own() {
    use gevrek_model::settings::PanelEdge;
    let size = egui::vec2(700.0, 36.0);
    let bar = PanelProfile {
        edge: PanelEdge::Top,
        task_grouping: TaskGrouping::Never,
        left: vec![PanelModule::Taskbar],
        centre: Vec::new(),
        right: vec![PanelModule::Power],
        ..Default::default()
    };
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.tasks = many_tasks(60);
    // Its button is the last of the taskbar: found from the panel's
    // end, where the power's button stands before it.
    let mut listed = None;
    for from_end in (30..160).step_by(6) {
        let at = egui::pos2(size.x - from_end as f32, size.y / 2.0);
        let asked = panel_drawn(&bar, &view, size, 8, Some(at));
        if let Some((_, windows)) = asked.task_menu {
            listed = Some(windows);
            break;
        }
    }
    let listed = listed.expect("a button for the windows without room");
    assert!(!listed.is_empty() && listed.len() < 60, "{listed:?}");
    // (The last ones, in their order.)
    let last: Vec<u64> = (61 - listed.len() as u64..=60).collect();
    assert_eq!(listed, last);
    assert_eq!(tasks_of_ids(&view, &listed).len(), listed.len());
    // With the windows of a program together there is room for all:
    // a press on a program's button lists its windows.
    let bar = PanelProfile {
        task_grouping: TaskGrouping::WhenFull,
        ..bar
    };
    let mut listed = None;
    for from_start in (50..200).step_by(6) {
        let at = egui::pos2(from_start as f32, size.y / 2.0);
        let asked = panel_drawn(&bar, &view, size, 8, Some(at));
        if let Some((_, windows)) = asked.task_menu {
            listed = Some(windows);
            break;
        }
    }
    let listed = listed.expect("a program's button");
    assert!(listed.len() >= 8, "{listed:?}");
    let program = |id: &u64| (id - 1) % 7;
    assert!(
        listed.iter().all(|id| program(id) == program(&listed[0])),
        "{listed:?}"
    );
}

/// A window the person minimized is read from the state as such, in
/// its place among the others, on the shown workspace and in the list
/// of every workspace's.
#[test]
fn a_minimized_window_is_a_task_that_says_so() {
    let monitor = serde_json::json!({
        "workspace": {"id": 2},
        "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [
                {"window_id": 7, "title": "away", "is_minimized": true}]},
            {"id": 2, "name": "2", "detailed_windows": [
                {"window_id": 1, "title": "editor", "is_focused": true},
                {"window_id": 2, "title": "notes", "is_minimized": true},
                {"window_id": 3, "title": "mail"}]},
        ]
    });
    let view = view_of(&monitor);
    let flags: Vec<(u64, bool)> = view
        .tasks
        .iter()
        .map(|task| (task.id, task.minimized))
        .collect();
    assert_eq!(flags, [(1, false), (2, true), (3, false)]);
    let away = view
        .all_tasks
        .iter()
        .find(|task| task.id == 7)
        .expect("listed");
    assert!(away.minimized && !away.shown);
    // (The list under a button has it as the view does.)
    assert!(tasks_of_ids(&view, &[2])[0].minimized);
}

/// A minimized window's button is hollow: a line around it in place
/// of the fill, its picture faded, never the accent's line; the
/// pointer over it fills it a little. The others are as they were.
#[test]
fn a_minimized_windows_button_is_hollow() {
    let (text, accent) = (egui::Color32::WHITE, egui::Color32::from_rgb(64, 224, 208));
    let resting = task_look(text, accent, false, false, true);
    assert_eq!(resting.fill, egui::Color32::TRANSPARENT);
    assert!(resting.outline.is_some() && !resting.keys_line);
    assert!(resting.picture.a() < 255, "its picture is faded");
    let hovered = task_look(text, accent, true, false, true);
    assert_ne!(hovered.fill, egui::Color32::TRANSPARENT);
    // (Even were it told to have the keyboard, nothing of it is seen.)
    assert!(!task_look(text, accent, false, true, true).keys_line);
    for (hovered, has_keys) in [(false, false), (true, false), (false, true), (true, true)] {
        let look = task_look(text, accent, hovered, has_keys, false);
        assert!(look.outline.is_none() && look.fill != egui::Color32::TRANSPARENT);
        assert_eq!(look.keys_line, has_keys);
        assert_eq!(look.picture, egui::Color32::WHITE);
    }
    // Its words and its line stand out seven to one in the
    // high-contrast palettes: white on black, and black on white.
    for (ink, ground) in [
        (egui::Color32::WHITE, egui::Color32::BLACK),
        (egui::Color32::BLACK, egui::Color32::WHITE),
    ] {
        let faded = ink.gamma_multiply(MINIMIZED_INK);
        let seen = blend(faded, ground);
        assert!(
            theme::contrast(seen, ground) >= 7.0,
            "{ink:?} on {ground:?}"
        );
    }
}

/// A colour with some of it see-through, as it is seen over `ground`.
fn blend(colour: egui::Color32, ground: egui::Color32) -> egui::Color32 {
    let over = colour.a() as f32 / 255.0;
    let mix = |front: u8, back: u8| {
        // (Premultiplied: what is in front is already as strong as
        // it is see-through.)
        (front as f32 + back as f32 * (1.0 - over))
            .round()
            .min(255.0) as u8
    };
    egui::Color32::from_rgb(
        mix(colour.r(), ground.r()),
        mix(colour.g(), ground.g()),
        mix(colour.b(), ground.b()),
    )
}

/// A press on a minimized window's button asks for it to be given the
/// keyboard: the window manager brings it back for that.
#[test]
fn a_press_on_a_minimized_windows_button_brings_it_back() {
    use gevrek_model::settings::PanelEdge;
    let size = egui::vec2(700.0, 36.0);
    let bar = PanelProfile {
        edge: PanelEdge::Top,
        task_grouping: TaskGrouping::Never,
        left: vec![PanelModule::Taskbar],
        centre: Vec::new(),
        right: vec![PanelModule::Power],
        ..Default::default()
    };
    let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
    view.tasks = vec![Task {
        minimized: true,
        floating: false,
        on_top: false,
        urgent: false,
        facts: Default::default(),
        app: String::new(),
        ..many_tasks(1).remove(0)
    }];
    let mut went = None;
    for from_start in (30..200).step_by(6) {
        let at = egui::pos2(from_start as f32, size.y / 2.0);
        let asked = panel_drawn(&bar, &view, size, 8, Some(at));
        if asked.go.is_some() {
            went = asked.go;
            break;
        }
    }
    assert_eq!(went, Some(1), "a press on its button");
    let command: serde_json::Value = serde_json::from_str(&go_to_window(1)).expect("a command");
    assert_eq!(command["command"], "focus_window");
    assert_eq!(command["selector"]["value"], 1);
    let parsed: gevrek_model::command::DispatchCommand =
        serde_json::from_value(command).expect("the window manager reads it");
    assert!(matches!(
        parsed,
        gevrek_model::command::DispatchCommand::FocusWindow { .. }
    ));
}

/// The windows of a program stand under one button with a minimized
/// one among them, in its place; a press on it lists them all.
#[test]
fn a_minimized_window_is_counted_with_its_programs_others() {
    let mut tasks = many_tasks(14);
    tasks[7].minimized = true;
    let buttons = task_buttons(&tasks, TaskGrouping::Always, false);
    let group = buttons
        .iter()
        .find(|button| button.iter().any(|task| task.minimized))
        .expect("its program's button");
    let ids: Vec<u64> = group.iter().map(|task| task.id).collect();
    assert_eq!(
        ids,
        [1, 8],
        "with the other window of its program, in its place"
    );
    assert!(
        !group.iter().all(|task| task.minimized),
        "the button itself is not hollow"
    );
}

/// A panel drawn into a picture, to be looked at while it is worked
/// on:
///
///     GEVREK_LOOK_OUT=panel.png cargo test -p gevrek-shell     ///         the_panel_is_drawn_to_be_looked_at -- --ignored
///
/// `GEVREK_LOOK=left` (or `right`, `bottom`) for another edge,
/// `GEVREK_LOOK_STYLE=islands` (or `bare`), `GEVREK_LOOK_HEIGHT=44`
/// for how thick it is, `GEVREK_LOOK_SIZE=1600x900` for the display,
/// `GEVREK_LOOK_WINDOWS=40` for so many windows on the taskbar.
#[test]
#[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
fn the_panel_is_drawn_to_be_looked_at() {
    use gevrek_model::settings::{PanelEdge, PanelStyle};
    let said = |name: &str| std::env::var(name).ok().filter(|text| !text.is_empty());
    let out = std::path::PathBuf::from(said("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file"));
    let edge = match said("GEVREK_LOOK").as_deref() {
        Some("left") => PanelEdge::Left,
        Some("right") => PanelEdge::Right,
        Some("bottom") => PanelEdge::Bottom,
        _ => PanelEdge::Top,
    };
    let style = match said("GEVREK_LOOK_STYLE").as_deref() {
        Some("islands") => PanelStyle::Islands,
        Some("bare") => PanelStyle::Bare,
        _ => PanelStyle::Bar,
    };
    let display = said("GEVREK_LOOK_SIZE")
        .and_then(|text| {
            let (wide, high) = text.split_once('x')?;
            Some((
                wide.trim().parse::<u32>().ok()?,
                high.trim().parse::<u32>().ok()?,
            ))
        })
        .unwrap_or((1600, 900));
    let mut bar = PanelProfile {
        edge,
        style,
        left: vec![
            PanelModule::Launcher,
            PanelModule::Workspaces,
            PanelModule::Layout,
            PanelModule::Taskbar,
        ],
        centre: vec![PanelModule::Title],
        right: vec![
            PanelModule::Stats,
            PanelModule::Keyboard,
            PanelModule::Network,
            PanelModule::Sound,
            PanelModule::Brightness,
            PanelModule::Battery,
            PanelModule::Notifications,
            PanelModule::ControlCentre,
            PanelModule::Clock,
            PanelModule::Power,
        ],
        ..Default::default()
    };
    if let Some(height) = said("GEVREK_LOOK_HEIGHT").and_then(|text| text.parse().ok()) {
        bar.height = height;
    }
    // (`GEVREK_LOOK_EXTRAS=1`: the later modules too, with something
    // to show.)
    let extras = Extras {
        load: Some(gevrek_system::status::Load {
            processor: 12,
            memory: 48,
        }),
        gpu: Some(gevrek_system::gpu::Gpu {
            busy: 37,
            memory: Some(31),
            temperature: Some(61),
        }),
        playing: Some(("Gymnopédie No. 1 — Erik Satie".to_string(), true)),
        custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
        remote: 2,
        programs: crate::programs::tests::some(),
    };
    if said("GEVREK_LOOK_EXTRAS").is_some() {
        bar.left = vec![
            PanelModule::Launcher,
            PanelModule::Workspaces,
            PanelModule::Separator,
            PanelModule::Media,
        ];
        bar.right = vec![
            PanelModule::Custom,
            PanelModule::Load,
            PanelModule::Gpu,
            PanelModule::RemoteWindows,
            PanelModule::Programs,
            PanelModule::Map,
            PanelModule::Separator,
            PanelModule::Sound,
            PanelModule::Clock,
        ];
    }
    // (`GEVREK_LOOK_TEXT=stacked` or `signs`: how words are written
    // down a side.)
    bar.side_text = match said("GEVREK_LOOK_TEXT").as_deref() {
        Some("stacked") => gevrek_model::settings::SideText::Stacked,
        Some("signs") => gevrek_model::settings::SideText::Signs,
        _ => gevrek_model::settings::SideText::Rotated,
    };
    // (`GEVREK_LOOK_FONT=Inter,130`: the workspaces in this font, so
    // large in percent.)
    if let Some(text) = said("GEVREK_LOOK_FONT") {
        let (font, size) = text.split_once(',').unwrap_or((&text, "100"));
        let look = gevrek_model::settings::ModuleLook {
            font: font.to_string(),
            size: size.trim().parse().expect("a size in percent"),
            ..Default::default()
        };
        bar.looks.insert("workspaces".to_string(), look);
    }
    // (`GEVREK_LOOK_NOTCH=50,885,1131`: beside a notch so high, from
    // there to there.)
    let mut camera = None;
    if let Some(notch) = said("GEVREK_LOOK_NOTCH") {
        let numbers: Vec<f32> = notch
            .split(',')
            .filter_map(|one| one.parse().ok())
            .collect();
        if let &[height, from, to] = numbers.as_slice() {
            bar = bar.at_notch(height as u32);
            camera = Some((from, to));
        }
    }
    let thick = bar.height.clamp(16, 200);
    let size = if edge.is_upright() {
        (thick, display.1)
    } else {
        (display.0, thick)
    };
    let tab = |name: &str, shown: bool, windows: usize| Tab {
        name: name.to_string(),
        label: name.to_string(),
        configured: true,
        shown,
        windows,
        urgent: false,
    };
    let task = |id: u64, title: &str, focused: bool| Task {
        id,
        title: title.to_string(),
        class: String::new(),
        icon: String::new(),
        focused,
        shown: true,
        minimized: false,
        floating: false,
        on_top: false,
        urgent: false,
        facts: Default::default(),
        app: String::new(),
    };
    let view = View {
        map: Some(crate::canvas_map::tests::some()),
        tabs: vec![
            tab("1", false, 2),
            tab("Web", true, 3),
            tab("3", false, 0),
            tab("Mail", false, 1),
        ],
        layout: "dwindle".to_string(),
        floating: false,
        title: "panel.rs - gevrek - a title that goes on for a while".to_string(),
        focused: true,
        place: gevrek_model::settings::DisplayRef::named("DP-1"),
        tasks: match said("GEVREK_LOOK_WINDOWS").and_then(|text| text.parse::<u64>().ok()) {
            Some(count) => many_tasks(count),
            None => vec![
                task(1, "Terminal", false),
                task(2, "Firefox", true),
                task(3, "Files", false),
                Task {
                    minimized: true,
                    floating: false,
                    on_top: false,
                    urgent: false,
                    facts: Default::default(),
                    app: String::new(),
                    ..task(4, "Notes (minimized)", false)
                },
            ],
        },
        all_tasks: Vec::new(),
        camera,
    };
    let system = SystemView {
        volume: Some((62, false)),
        battery: Some(gevrek_system::status::Battery {
            percent: 78,
            charging: false,
        }),
        network: Some(gevrek_system::status::Network {
            connected: true,
            wireless: true,
            name: "Home".to_string(),
        }),
        brightness: Some(70),
        privacy: Default::default(),
    };
    let keyboard = KeyboardLayout {
        short: "tr".to_string(),
        name: "Turkish".to_string(),
        index: 0,
        count: 2,
    };
    let mut painter = gevrek_ui::picture::Painter::sized(size)
        .expect("a graphics device that computes on the processor");
    let context = egui::Context::default();
    let settings = gevrek_ui::Settings::default();
    theme::install_fonts(&context, false);
    let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
    theme::apply(&context, &palette, &settings);
    let mut pixels = Vec::new();
    for step in 0..4 {
        pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
            draw(
                ui,
                &Shown {
                    bar: &bar,
                    shadow: None,
                    icon_tint: None,
                    view: &view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "DP-1",
                    tray: &[],
                    system: &system,
                    keyboard: Some(&keyboard),
                    extras: &extras,
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            );
        });
    }
    painter.save(&pixels, &out).expect("the picture is written");
    println!("drawn: {}", out.display());
}

#[test]
fn beside_a_notch_nothing_stands_under_the_camera() {
    // A MacBook Pro 14" at one and a half: the state's own words.
    let monitor = serde_json::json!({
        "scale": 1.5, "notch": {"height": 74, "left": 1328, "width": 368}
    });
    let notch = notch_of(&monitor).expect("a notch");
    assert_eq!(notch.height, 50);
    assert!((notch.from - 885.33).abs() < 0.1 && (notch.to - 1130.67).abs() < 0.1);
    assert_eq!(notch_of(&serde_json::json!({"scale": 1.5})), None);
    assert_eq!(notch_of(&serde_json::json!({"notch": null})), None);

    let bar = PanelProfile {
        left: vec![PanelModule::Launcher, PanelModule::Workspaces],
        centre: vec![PanelModule::Clock],
        right: vec![PanelModule::Power, PanelModule::ControlCentre],
        ..PanelProfile::default()
    }
    .at_notch(notch.height);
    let pieces = |camera: Option<(f32, f32)>| {
        let view = View {
            camera,
            ..View::default()
        };
        let context = egui::Context::default();
        let mut asked = Asked::default();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(2016.0, 50.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::WHITE,
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "eDP-1",
                        tray: &[],
                        system: &SystemView::default(),
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: true,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
        }
        asked.pieces
    };
    let under = |stood: &egui::Rect| stood.right() > notch.from && stood.left() < notch.to;
    // Without one the clock is in the middle, where the camera is.
    assert!(pieces(None).iter().any(|(_, _, stood)| under(stood)));
    // With one it stands after it, and before what is at the end.
    let placed = pieces(Some((notch.from, notch.to)));
    assert!(placed.len() >= 4, "{placed:?}");
    assert!(
        !placed.iter().any(|(_, _, stood)| under(stood)),
        "{placed:?}"
    );
    let clock = placed.iter().find(|(side, _, _)| *side == 1).unwrap().2;
    assert!(clock.left() >= notch.to && clock.left() < notch.to + 40.0);
    assert!(placed
        .iter()
        .filter(|(side, _, _)| *side == 2)
        .all(|(_, _, stood)| stood.left() > clock.right()));
}

#[test]
fn a_panel_begins_after_those_down_the_left_that_come_before_it() {
    let panel = |id: &str, edge: PanelEdge| PanelProfile {
        id: id.to_string(),
        edge,
        height: 40,
        margin: 0,
        ..PanelProfile::default()
    };
    let rail = panel("rail", PanelEdge::Left);
    let main = panel("main", PanelEdge::Top);
    assert_eq!(begins_at([&rail, &main], "main"), 40.0);
    assert_eq!(begins_at([&main, &rail], "main"), 0.0);
}
