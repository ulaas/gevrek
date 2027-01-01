//! What the tutorial has of the configuration for the time of a lesson: a
//! scratchpad, two keys and a window rule of its own, to be tried by hand.
//!
//! The window manager runs them beside the person's configuration and they
//! never become a part of it: what is published (to the studio, to the
//! shell) and what is written to the file is without them ([`take_off`]).

use crate::command::DispatchCommand;
use crate::rules::{MatchKind, MatchStrategy};
use crate::settings::{
    BindingProfile, RuleEffect, RulePredicate, ScratchpadPosition, ScratchpadProfile,
    WindowRuleProfile,
};
use crate::Config;

/// What all of it is known by: the scratchpad's id, the keys' names and the
/// rule's.
pub const NAME: &str = "gevrek-tutorial";
/// The title of the practice window that is the scratchpad.
pub const SCRATCHPAD: &str = "Scratchpad (practice)";
/// The title of the practice window the rule is about.
pub const CALCULATOR: &str = "Calculator (practice)";
/// The command of the scratchpad's key, as a binding holds it.
pub const TOGGLE: &str = r#"{"command":"toggle_scratchpad","id":"gevrek-tutorial"}"#;
/// The command of the other key.
pub const SAY: &str = r#"{"command":"notify","title":"Your key works","text":"It was made for this lesson, and goes with it."}"#;

/// The keys that are tried, in turn, until one is free.
const LETTERS: [&str; 12] = ["Y", "B", "X", "G", "J", "T", "Z", "U", "I", "K", "P", "W"];

/// Two sets of keys the configuration has nothing on (fewer where there
/// are none).
fn free_keys(config: &Config) -> Vec<BindingProfile> {
    let taken: std::collections::HashSet<String> = crate::shortcuts::shortcuts_of(config)
        .into_iter()
        .map(|one| one.keys.to_ascii_uppercase())
        .collect();
    let mut free = Vec::new();
    for (shift, alt) in [(true, false), (false, true), (true, true)] {
        for key in LETTERS {
            let binding = BindingProfile {
                name: NAME.to_string(),
                enabled: true,
                key: key.to_string(),
                win: true,
                ctrl: false,
                shift,
                alt,
                ..Default::default()
            };
            let keys = crate::shortcuts::keys_of(&binding).to_ascii_uppercase();
            if !taken.contains(&keys) {
                free.push(binding);
            }
            if free.len() == 2 {
                return free;
            }
        }
    }
    free
}

/// A configuration with what the tutorial has of it. (Once: what was there
/// of it is taken off before.)
pub fn put_on(config: &mut Config) {
    take_off(config);
    let commands = [TOGGLE, SAY].map(serde_json::from_str::<DispatchCommand>);
    let keys = free_keys(config);
    let desktop = &mut config.desktop;
    for (mut binding, command) in keys.into_iter().zip(commands) {
        match command {
            Ok(command) => {
                binding.command = command;
                desktop.bindings.push(binding);
            }
            Err(error) => log::warn!("a key of the tutorial's is not one: {error}"),
        }
    }
    desktop.scratchpads.push(ScratchpadProfile {
        id: NAME.to_string(),
        enabled: true,
        match_kind: MatchKind::Title,
        match_strategy: MatchStrategy::Equals,
        pattern: SCRATCHPAD.to_string(),
        launch: None,
        width_percent: 60,
        height_percent: 45,
        position: ScratchpadPosition::Top,
        ..Default::default()
    });
    // (Before the person's own, and about a practice window only.)
    let rule = WindowRuleProfile {
        name: NAME.to_string(),
        predicates: vec![RulePredicate {
            kind: MatchKind::Title,
            strategy: MatchStrategy::Equals,
            value: CALCULATOR.to_string(),
            ..Default::default()
        }],
        effects: vec![RuleEffect::Float],
        ..Default::default()
    };
    desktop.window_rules.insert(0, rule);
}

/// The configuration without what the tutorial had of it. Whether it had
/// anything.
pub fn take_off(config: &mut Config) -> bool {
    let desktop = &mut config.desktop;
    let count = |desktop: &crate::settings::DesktopConfig| {
        desktop.bindings.len() + desktop.scratchpads.len() + desktop.window_rules.len()
    };
    let before = count(desktop);
    desktop.bindings.retain(|one| one.name != NAME);
    desktop.scratchpads.retain(|one| one.id != NAME);
    desktop.window_rules.retain(|one| one.name != NAME);
    count(desktop) != before
}

/// The configuration as it is to be told of and written down: the same one
/// where nothing is lent.
pub fn without(config: &Config) -> std::borrow::Cow<'_, Config> {
    let desktop = &config.desktop;
    let lent = desktop.bindings.iter().any(|one| one.name == NAME)
        || desktop.scratchpads.iter().any(|one| one.id == NAME)
        || desktop.window_rules.iter().any(|one| one.name == NAME);
    if !lent {
        return std::borrow::Cow::Borrowed(config);
    }
    let mut own = config.clone();
    take_off(&mut own);
    std::borrow::Cow::Owned(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_lent_is_on_free_keys_and_comes_off_again() {
        let plain = crate::examples::starting_configuration();
        let mut config = plain.clone();
        let taken: Vec<String> = crate::shortcuts::shortcuts_of(&plain)
            .into_iter()
            .map(|one| one.keys)
            .collect();
        put_on(&mut config);
        put_on(&mut config);
        assert!(config
            .validate()
            .iter()
            .all(|issue| issue.severity != crate::settings::ConfigIssueSeverity::Error));
        for command in [TOGGLE, SAY] {
            let wanted = serde_json::from_str(command).unwrap();
            let keys = crate::shortcuts::keys_of_command(&config, &wanted);
            assert_eq!(keys.len(), 1, "{command}");
            assert!(!taken.contains(&keys[0]), "{keys:?}");
        }
        let written = |config: &Config| serde_json::to_string(config).unwrap();
        assert_eq!(written(&without(&config)), written(&plain));
        assert!(take_off(&mut config));
        assert!(!take_off(&mut config));
        assert_eq!(written(&config), written(&plain));
    }
}
