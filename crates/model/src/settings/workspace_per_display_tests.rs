use super::*;
use crate::command::{DispatchCommand, WorkspaceSelector};

fn labels(desktop: &DesktopConfig, display: &str) -> Vec<String> {
    desktop
        .workspaces_on(&DisplayRef::named(display))
        .iter()
        .map(|profile| profile.label().to_string())
        .collect()
}

#[test]
fn a_workspace_titled_on_one_display_keeps_its_name_everywhere() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let before = desktop.workspaces.len();
    let bindings = serde_json::to_value(&desktop.bindings).unwrap();
    let (one, two) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
    assert_eq!(
        desktop.title_workspace_on(&one, "1", "web"),
        Titled::Changed
    );
    // The entry for every display is as it was; this display has one
    // of its own for the same workspace, right after it.
    assert_eq!(desktop.workspaces.len(), before + 1);
    let shared = desktop
        .workspaces
        .iter()
        .position(|p| p.name == "1")
        .unwrap();
    let own = &desktop.workspaces[shared + 1];
    assert_eq!(
        (own.name.as_str(), own.title.as_deref()),
        ("1", Some("web"))
    );
    assert_eq!(own.monitor, MonitorSelector::Name("DP-1".to_string()));
    assert_eq!(desktop.workspaces[shared].title, None);
    // Nothing that names the workspace has changed, and nothing has to.
    assert_eq!(serde_json::to_value(&desktop.bindings).unwrap(), bindings);
    assert!(desktop.bindings.iter().any(|binding| matches!(
            &binding.command,
            DispatchCommand::SwitchWorkspaceSelector { selector: WorkspaceSelector::Name(name) } if name == "1"
        )));
    assert_eq!(labels(&desktop, "DP-1")[0], "web");
    assert_eq!(labels(&desktop, "DP-2")[0], "1");
    assert_eq!(
        labels(&desktop, "DP-1").len(),
        labels(&desktop, "DP-2").len()
    );
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

    // Titled again there, as often as one likes: the same entry.
    assert_eq!(
        desktop.title_workspace_on(&one, "1", "mail"),
        Titled::Changed
    );
    assert_eq!(
        desktop.title_workspace_on(&one, "1", " mail "),
        Titled::Same
    );
    assert_eq!(desktop.workspaces.len(), before + 1);
    assert_eq!(labels(&desktop, "DP-1")[0], "mail");
    // Another display has a title of its own for it.
    assert_eq!(
        desktop.title_workspace_on(&two, "1", "chat"),
        Titled::Changed
    );
    assert_eq!(desktop.workspaces.len(), before + 2);
    assert_eq!(
        (
            labels(&desktop, "DP-1")[0].as_str(),
            labels(&desktop, "DP-2")[0].as_str()
        ),
        ("mail", "chat")
    );
    // The same title on two displays is nobody's trouble.
    assert_eq!(
        desktop.title_workspace_on(&two, "2", "mail"),
        Titled::Changed
    );
    // What another workspace of the display is shown by or named,
    // and a workspace nobody has.
    assert_eq!(desktop.title_workspace_on(&one, "2", "mail"), Titled::Taken);
    assert_eq!(desktop.title_workspace_on(&one, "2", "3"), Titled::Taken);
    assert_eq!(
        desktop.title_workspace_on(&one, "nothing", "x"),
        Titled::Unknown
    );
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

    // The title given back: the display's own entry says nothing of
    // its own any more and is gone.
    assert_eq!(desktop.title_workspace_on(&one, "1", ""), Titled::Changed);
    assert_eq!(labels(&desktop, "DP-1")[0], "1");
    assert_eq!(desktop.workspaces.len(), before + 2);
    assert!(!desktop.workspaces.iter().any(|profile| {
        profile.name == "1" && profile.monitor == MonitorSelector::Name("DP-1".to_string())
    }));
}

#[test]
fn a_title_for_every_display_is_written_in_every_entry() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let before = desktop.workspaces.len();
    let one = DisplayRef::named("DP-1");
    assert!(desktop.title_workspace_on(&one, "1", "web").changed());
    assert_eq!(desktop.title_workspace("1", "Mail"), Titled::Changed);
    // (The display's own entry said only its title: it is not needed.)
    assert_eq!(desktop.workspaces.len(), before);
    assert_eq!(labels(&desktop, "DP-1")[0], "Mail");
    assert_eq!(labels(&desktop, "DP-9")[0], "Mail");
    assert_eq!(desktop.title_workspace("2", "mail"), Titled::Taken);
    assert_eq!(desktop.title_workspace("nothing", "x"), Titled::Unknown);
    assert_eq!(desktop.title_workspace("1", "Mail"), Titled::Same);
}

#[test]
fn a_display_has_its_own_entry_before_the_one_for_every_display() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let shared = desktop
        .workspaces
        .iter()
        .position(|p| p.name == "2")
        .unwrap();
    // DP-1 lays workspace 2 out another way, and does not have 3.
    let mut own = desktop.workspaces[shared].clone();
    own.monitor = MonitorSelector::Name("dp-1".to_string());
    own.layout = Some(crate::layout::LayoutType::Monocle);
    desktop.workspaces.push(own);
    let mut off = desktop
        .workspaces
        .iter()
        .find(|p| p.name == "3")
        .unwrap()
        .clone();
    off.monitor = MonitorSelector::Name("DP-1".to_string());
    off.enabled = false;
    desktop.workspaces.push(off);
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

    let one = DisplayRef::named("DP-1");
    let there: Vec<&str> = desktop
        .workspaces_on(&one)
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    // In the order they are written in, the display's own in the
    // place of the one it stands for.
    assert_eq!(&there[..3], ["1", "2", "4"]);
    assert_eq!(
        desktop.workspace_on(&one, "2").unwrap().layout,
        Some(crate::layout::LayoutType::Monocle)
    );
    let two = DisplayRef::named("DP-2");
    assert_ne!(
        desktop.workspace_on(&two, "2").unwrap().layout,
        Some(crate::layout::LayoutType::Monocle)
    );
    assert!(desktop.workspace_on(&two, "3").is_some());

    // Twice for the same display: told of.
    let again = desktop.workspaces[shared].clone();
    desktop.workspaces.push(again);
    assert!(!desktop.validate().is_empty());
}

#[test]
fn a_workspace_of_the_moment_is_written_down_for_its_display() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let one = DisplayRef::named("DP-1");
    assert!(desktop.keep_workspace_on(&one, "10", "music"));
    let kept = desktop.workspace_on(&one, "10").unwrap();
    assert_eq!(kept.label(), "music");
    assert!(kept.persistent && !kept.default);
    assert!(desktop
        .workspace_on(&DisplayRef::named("DP-2"), "10")
        .is_none());
    // It is the display's last, and one it has is not written twice.
    assert_eq!(desktop.workspaces_on(&one).last().unwrap().name, "10");
    assert!(!desktop.keep_workspace_on(&one, "10", "again"));
    assert!(!desktop.keep_workspace_on(&one, "1", "again"));
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
}

#[test]
fn a_workspace_is_changed_for_one_display_or_for_all() {
    use crate::layout::LayoutType;
    let mut desktop = crate::examples::starting_configuration().desktop;
    let before = desktop.workspaces.len();
    let (one, two) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
    let layout = |desktop: &DesktopConfig, display: &DisplayRef, name: &str| {
        desktop
            .workspace_on(display, name)
            .map(|profile| profile.layout_in(&desktop.layouts))
    };
    let shared = layout(&desktop, &one, "2").unwrap();
    // (As every display's entry says it: its own, or none.)
    let shared_written = desktop.workspace_on(&one, "2").unwrap().layout;
    let other = if shared == LayoutType::Monocle {
        LayoutType::BSP
    } else {
        LayoutType::Monocle
    };

    // For one display: an entry of its own, and gone again when it
    // says what every display has.
    assert!(desktop.edit_workspace_on(&one, "2", |profile| profile.layout = Some(other)));
    assert_eq!(desktop.workspaces.len(), before + 1);
    assert_eq!(layout(&desktop, &one, "2"), Some(other));
    assert_eq!(layout(&desktop, &two, "2"), Some(shared));
    assert!(desktop.own_workspace_entry(&one, "2").is_some());
    // (Its name and its display are not `change`'s to touch.)
    assert!(desktop.edit_workspace_on(&one, "2", |profile| {
        profile.name = "x".to_string();
        profile.monitor = MonitorSelector::Any;
    }));
    assert_eq!(layout(&desktop, &one, "2"), Some(other));
    assert!(desktop.edit_workspace_on(&one, "2", |profile| profile.layout = shared_written));
    assert_eq!(desktop.workspaces.len(), before);
    assert!(!desktop.edit_workspace_on(&one, "nothing", |_| {}));

    // For every display: in every entry.
    assert!(desktop.title_workspace_on(&one, "2", "mail").changed());
    assert!(desktop.edit_workspace("2", |profile| profile.layout = Some(other)));
    assert_eq!(layout(&desktop, &one, "2"), Some(other));
    assert_eq!(layout(&desktop, &two, "2"), Some(other));
    // As every display has it again.
    assert!(desktop.share_workspace_on(&one, "2"));
    assert_eq!(desktop.workspace_on(&one, "2").unwrap().label(), "2");
    assert!(!desktop.share_workspace_on(&one, "2"));

    // Not on this display, and back.
    assert!(desktop.have_workspace_on(&one, "3", false));
    assert!(desktop.workspace_on(&one, "3").is_none());
    assert!(desktop.workspace_on(&two, "3").is_some());
    assert!(desktop.have_workspace_on(&one, "3", true));
    assert!(desktop.workspace_on(&one, "3").is_some());
    assert_eq!(desktop.workspaces.len(), before);

    // The one a display starts with: no other is that there.
    desktop.start_with_workspace(Some(&one), "2");
    let starts = |desktop: &DesktopConfig, display: &DisplayRef| -> Vec<String> {
        desktop
            .workspaces_on(display)
            .iter()
            .filter(|profile| profile.default)
            .map(|profile| profile.name.clone())
            .collect()
    };
    assert_eq!(starts(&desktop, &one), ["2"]);
    assert_eq!(starts(&desktop, &two), ["1"]);
    desktop.start_with_workspace(None, "4");
    assert_eq!(starts(&desktop, &one), ["4"]);
    assert_eq!(starts(&desktop, &two), ["4"]);
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
}

#[test]
fn workspaces_are_added_taken_out_and_put_in_order() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let one = DisplayRef::named("DP-1");
    let names = |desktop: &DesktopConfig, display: &str| -> Vec<String> {
        desktop
            .workspaces_on(&DisplayRef::named(display))
            .iter()
            .map(|profile| profile.name.clone())
            .collect()
    };
    let before = names(&desktop, "DP-1");
    assert_eq!(&before[..4], ["1", "2", "3", "4"]);

    // A new one for every display, and one for a single display: the
    // lowest numbers that are free, after the others.
    let everywhere = desktop.add_workspace(None);
    let here = desktop.add_workspace(Some(&one));
    assert_eq!(everywhere, (before.len() + 1).to_string());
    assert_eq!(here, (before.len() + 2).to_string());
    assert_eq!(names(&desktop, "DP-1").len(), before.len() + 2);
    assert_eq!(names(&desktop, "DP-2").len(), before.len() + 1);
    let added = desktop.workspace_on(&one, &here).unwrap();
    assert!(added.persistent && !added.default && added.title.is_none());
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

    // Put in another order, with every entry a workspace has.
    assert!(desktop.title_workspace_on(&one, "3", "mail").changed());
    assert!(desktop.move_workspace("3", Some("1")));
    assert_eq!(&names(&desktop, "DP-1")[..4], ["3", "1", "2", "4"]);
    assert_eq!(&names(&desktop, "DP-2")[..4], ["3", "1", "2", "4"]);
    assert_eq!(desktop.workspace_on(&one, "3").unwrap().label(), "mail");
    assert!(desktop.move_workspace("3", None));
    assert_eq!(
        names(&desktop, "DP-1").last().map(String::as_str),
        Some("3")
    );
    assert!(!desktop.move_workspace("3", None));
    assert!(!desktop.move_workspace("3", Some("3")));

    // Taken out: every entry.
    assert!(desktop.remove_workspace("3"));
    assert!(!names(&desktop, "DP-1").contains(&"3".to_string()));
    assert!(!desktop.workspaces.iter().any(|profile| profile.name == "3"));
    assert!(!desktop.remove_workspace("3"));
    // One that only this display has, not wanted there: gone.
    assert!(desktop.have_workspace_on(&one, &here, false));
    assert!(!desktop
        .workspaces
        .iter()
        .any(|profile| profile.name == here));
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
}

#[test]
fn a_display_of_the_state_is_named_as_the_configuration_names_it() {
    let monitor = serde_json::json!({
        "name": "Monitor ACM2702", "connector": r"\\?\DISPLAY#ACM", "is_primary": true
    });
    let display = DisplayRef::of_state(&monitor, Some(1));
    assert_eq!(display.name(), r"\\?\DISPLAY#ACM");
    assert!(display.is_called("monitor acm2702"));
    assert!(display.is_meant_by(&MonitorSelector::Primary));
    assert!(display.is_meant_by(&MonitorSelector::Index(1)));
    assert!(!display.is_meant_by(&MonitorSelector::Index(0)));
    assert!(display.is_meant_by(&MonitorSelector::Name("Monitor ACM2702".to_string())));
    let bare = DisplayRef::of_state(&serde_json::json!({"name": "eDP-1", "connector": ""}), None);
    assert_eq!(bare.name(), "eDP-1");
}

#[test]
fn an_entry_in_the_place_of_another_becomes_that_workspaces_entry() {
    // (As a panel's renaming wrote it before version 25.)
    let config = crate::Config::from_json(
        r#"{"desktop": {"schema_version": 24, "workspaces": [
                {"name": "Saturn", "monitor": "Any"},
                {"name": "1", "also_called": ["Saturn"], "monitor": {"Name": "DP-1"}},
                {"name": "3", "monitor": "Any"}
            ]}}"#,
    )
    .expect("a configuration");
    let desktop = config.desktop;
    assert_eq!(desktop.schema_version, DESKTOP_CONFIG_SCHEMA_VERSION);
    assert_eq!(desktop.workspaces.len(), 3);
    assert_eq!(labels(&desktop, "DP-1"), ["1", "3"]);
    assert_eq!(labels(&desktop, "DP-2"), ["Saturn", "3"]);
    let own = desktop
        .workspace_on(&DisplayRef::named("DP-1"), "saturn")
        .unwrap();
    assert_eq!(
        (own.name.as_str(), own.title.as_deref()),
        ("Saturn", Some("1"))
    );
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());
    // Written again, nothing of the old way is left.
    let text = serde_json::to_string(&desktop).unwrap();
    assert!(!text.contains("also_called"));
}
