use crate::command::{DispatchCommand, WorkspaceSelector};

#[test]
fn a_renamed_workspace_keeps_its_entry_and_its_keys() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    let shows = |desktop: &super::DesktopConfig, wanted: &str| {
        desktop.bindings.iter().any(|binding| {
            matches!(&binding.command, DispatchCommand::SwitchWorkspaceSelector {
                    selector: WorkspaceSelector::Name(name),
                } if name == wanted)
        })
    };
    assert!(
        shows(&desktop, "1"),
        "the starting keys show workspace 1 by its name"
    );

    assert!(desktop.rename_workspace("1", " web "));
    assert!(desktop
        .workspaces
        .iter()
        .any(|profile| profile.name == "web"));
    assert!(!desktop.workspaces.iter().any(|profile| profile.name == "1"));
    // The key that showed it shows it still.
    assert!(shows(&desktop, "web") && !shows(&desktop, "1"));
    assert!(desktop.validate().is_empty(), "{:?}", desktop.validate());

    // No workspace by that name, a name that is taken, no name at all.
    assert!(!desktop.rename_workspace("1", "mail"));
    assert!(!desktop.rename_workspace("web", "2"));
    assert!(!desktop.rename_workspace("web", "  "));
    // Only its letters' case is another: still the same workspace.
    assert!(desktop.rename_workspace("web", "Web"));
}
