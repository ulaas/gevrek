use super::*;

#[test]
fn a_copy_is_a_module_with_a_suffix_and_has_settings_of_its_own() {
    let copy: PanelModule = serde_json::from_value(serde_json::json!("clock#2")).unwrap();
    assert_eq!(copy.copy_of(), Some((PanelModule::Clock, "2")));
    assert_eq!(copy.kind(), PanelModule::Clock);
    assert_eq!(copy.key(), "clock#2");
    assert_eq!(
        serde_json::to_value(&copy).unwrap(),
        serde_json::json!("clock#2")
    );
    assert_eq!(PanelModule::Clock.copy_named("2"), copy);
    // Not copies: of nothing this version knows, with no suffix, or
    // with another one than small letters, digits and '-'.
    for name in ["weather#2", "clock#", "clock#Big", "clock"] {
        let module = PanelModule::Other(name.to_string());
        assert_eq!(module.copy_of(), None, "{name}");
    }
    assert_eq!(PanelModule::Clock.kind(), PanelModule::Clock);

    let mut panel = PanelProfile {
        left: vec![PanelModule::Clock],
        right: vec![copy.clone()],
        clock_format: "%H:%M".to_string(),
        ..PanelProfile::default()
    };
    assert!(panel.shows(PanelModule::Clock));
    assert_eq!(panel.named(&PanelModule::Clock), ["clock", "clock#2"]);
    // A copy without settings of its own has the panel's.
    assert_eq!(panel.clock_format_of("clock#2"), "%H:%M");
    panel.copies.insert(
        "clock#2".to_string(),
        ModuleCopy {
            clock_format: Some("%d %b".to_string()),
            ..ModuleCopy::default()
        },
    );
    assert_eq!(panel.clock_format_of("clock#2"), "%d %b");
    assert_eq!(panel.clock_format_of("clock"), "%H:%M");
    assert_eq!(panel.custom_of("custom#2"), &panel.custom);

    // Taken off by its name, the module it is a copy of stays.
    panel.set_shown(copy.clone(), false);
    assert!(panel.shows(PanelModule::Clock));
    assert!(!panel.modules().any(|module| *module == copy));
    // Put on, it goes where a clock goes.
    panel.set_shown(copy.clone(), true);
    assert_eq!(panel.right.last(), Some(&copy));
}

#[test]
fn a_copys_settings_are_checked_against_what_it_is_a_copy_of() {
    let mut shell = ShellConfig::default();
    let panel = &mut shell.panels[0];
    panel.copies.insert(
        "clock#2".to_string(),
        ModuleCopy {
            clock_format: Some("%H".to_string()),
            ..ModuleCopy::default()
        },
    );
    assert!(shell.problems().is_empty(), "{:?}", shell.problems());
    let panel = &mut shell.panels[0];
    panel
        .copies
        .insert("clock2".to_string(), ModuleCopy::default());
    panel.copies.insert(
        "sound#2".to_string(),
        ModuleCopy {
            clock_format: Some("%H".to_string()),
            ..ModuleCopy::default()
        },
    );
    let places: Vec<String> = shell
        .problems()
        .into_iter()
        .map(|(place, _)| place)
        .collect();
    assert!(
        places.iter().any(|place| place.ends_with("copies.clock2")),
        "{places:?}"
    );
    assert!(
        places
            .iter()
            .any(|place| place.ends_with("copies.sound#2.clock_format")),
        "{places:?}"
    );
}

#[test]
fn the_first_panel_at_the_top_stands_beside_the_notch() {
    let panel = |id: &str, edge: PanelEdge| PanelProfile {
        id: id.to_string(),
        edge,
        fit: PanelFit::Content,
        ..PanelProfile::default()
    };
    let mut panels = vec![
        panel("dock", PanelEdge::Bottom),
        panel("main", PanelEdge::Top),
        panel("second", PanelEdge::Top),
    ];
    let found = PanelProfile::beside_notch(&panels).expect("on by default");
    assert_eq!(found.id, "main");
    let there = found.at_notch(50);
    assert_eq!((there.thickness(), there.gap()), (50, 0));
    assert_eq!(there.fit, PanelFit::Full);
    assert_eq!(there.corners, Some([0, 0, 10, 10]));
    // Not wanted: the second does not take its place.
    panels[1].apple_notch = false;
    assert!(PanelProfile::beside_notch(&panels).is_none());
    // A file from before it was there has it on.
    let old: PanelProfile = serde_json::from_str(r#"{"id": "main"}"#).unwrap();
    assert!(old.apple_notch);
}
