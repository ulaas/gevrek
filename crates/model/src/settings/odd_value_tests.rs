use super::*;

#[test]
fn every_animation_runs_at_the_speed_asked() {
    let mut animations = AnimationProfile::default();
    assert_eq!(animations.scaled(), animations);
    animations.speed = 200;
    let scaled = animations.scaled();
    assert_eq!(scaled.layout.duration_ms, animations.layout.duration_ms / 2);
    assert_eq!(scaled.window.duration_ms, animations.window.duration_ms / 2);
    assert_eq!(
        scaled.session.duration_ms,
        animations.session.duration_ms / 2
    );
    assert_eq!(scaled.speed, 100);
    // Within reason: a quarter to four times.
    animations.speed = 1;
    assert_eq!(animations.at_speed(100), 400);
    animations.speed = 10_000;
    assert_eq!(animations.at_speed(100), 25);
}

fn problems(desktop: &DesktopConfig) -> Vec<String> {
    desktop
        .validate()
        .into_iter()
        .map(|issue| issue.path)
        .collect()
}

#[test]
fn a_key_by_its_other_name_is_the_same_key() {
    let mut desktop = crate::examples::starting_configuration().desktop;
    assert!(problems(&desktop).is_empty(), "{:?}", desktop.validate());
    let mut first = BindingProfile {
        name: "one".to_string(),
        key: "ENTER".to_string(),
        win: true,
        ctrl: true,
        alt: true,
        ..BindingProfile::default()
    };
    first.enabled = true;
    let second = BindingProfile {
        name: "two".to_string(),
        key: "return".to_string(),
        ..first.clone()
    };
    assert_eq!(first.chord_key(), second.chord_key());
    desktop.bindings.push(first);
    desktop.bindings.push(second);
    assert!(
        !problems(&desktop).is_empty(),
        "two bindings on one key are told of"
    );
    assert_eq!(crate::keys::canonical_key_name(" esc "), "ESCAPE");
    assert_eq!(crate::keys::canonical_key_name("oem_minus"), "MINUS");
    assert_eq!(crate::keys::canonical_key_name("X1"), "X1");
}

#[test]
fn values_no_desktop_can_have_are_told_of() {
    let good = crate::examples::starting_configuration().desktop;
    let told = |change: &dyn Fn(&mut DesktopConfig), place: &str| {
        let mut desktop = good.clone();
        change(&mut desktop);
        assert!(
            problems(&desktop).iter().any(|path| path.contains(place)),
            "{place}: {:?}",
            problems(&desktop)
        );
    };
    told(
        &|desktop| desktop.workspaces[0].overrides.gaps_in = Some(-4),
        "workspaces[0].gaps_in",
    );
    told(
        &|desktop| desktop.workspaces[0].overrides.gaps_out = Some(100_000),
        "gaps_out",
    );
    told(&|desktop| desktop.layouts.gaps_in = -1, "layouts.gaps_in");
    told(
        &|desktop| desktop.layouts.master.ratio = 0.95,
        "layouts.master.ratio",
    );
    told(
        &|desktop| desktop.layouts.centered.count = 0,
        "layouts.centered.count",
    );
    told(
        &|desktop| desktop.layouts.scrolling.column_width = 2.0,
        "layouts.scrolling.column_width",
    );
    told(
        &|desktop| desktop.layouts.space.snap = 500,
        "layouts.space.snap",
    );
    told(
        &|desktop| desktop.layouts.rows.by_place = vec![0.05],
        "layouts.rows.by_place.0",
    );
    told(
        &|desktop| desktop.layouts.bsp.split = Some(1.0),
        "layouts.bsp.split",
    );
    told(
        &|desktop| desktop.appearance.effects.shadow.radius = u32::MAX,
        "shadow.radius",
    );
    told(
        &|desktop| desktop.appearance.effects.shadow.offset_x = i32::MIN,
        "shadow.offset_x",
    );
    told(
        &|desktop| desktop.appearance.effects.glow.radius = 5000,
        "glow.radius",
    );
    told(
        &|desktop| desktop.animations.session.duration_ms = 600_000,
        "session.duration_ms",
    );
    // (And none of them overflows where it is used.)
    let mut desktop = good.clone();
    desktop.appearance.effects.shadow.enabled = true;
    desktop.appearance.effects.shadow.radius = u32::MAX;
    desktop.appearance.effects.shadow.offset_x = i32::MIN;
    assert_eq!(desktop.appearance.effects.margin(), 160);
}

#[test]
fn a_pattern_that_cannot_be_read_is_told_of_wherever_it_is_written() {
    let command: DispatchCommand = serde_json::from_value(serde_json::json!({
        "command": "focus_window",
        "selector": {"kind": "title", "value": "re:(unclosed"}
    }))
    .expect("a command");
    assert!(selector_pattern_problem(&command).is_some());
    let command: DispatchCommand = serde_json::from_value(serde_json::json!({
        "command": "focus_window",
        "selector": {"kind": "title", "value": "re:^Mail"}
    }))
    .expect("a command");
    assert!(selector_pattern_problem(&command).is_none());
}
