//! What the login (`gevrek-dm`) takes over from the configuration of the
//! person who logged in last, so that it looks as their desktop does: the
//! contrast, whether things move, the pointer, and how the displays are
//! set up. Nothing else of a configuration leaves the person's home: no
//! key, no rule, no program.
//!
//! It is kept as a configuration that has these and is gevrek's own in
//! everything else ([`of`]), and put over the one the login's gevrek runs
//! with ([`put_on`]).

use crate::Config;
use std::path::Path;

/// The folder the login finds it in (in its environment).
pub const VARIABLE: &str = "GEVREK_LOGIN_LOOK";
/// The file with what [`of`] says.
pub const LOOK: &str = "look.json";
/// The file with the theme and the fonts, as the studio keeps them.
pub const APPEARANCE: &str = "appearance";
/// What [`LOOK`] is at most; a larger one is none.
const MOST: u64 = 1024 * 1024;

/// What the login takes over from this configuration.
pub fn of(config: &Config) -> Config {
    let mut look = Config::default();
    put_on(&mut look, config);
    look
}

/// Give a configuration the look of another.
pub fn put_on(config: &mut Config, look: &Config) {
    let (to, from) = (&mut config.desktop, &look.desktop);
    to.appearance.high_contrast = from.appearance.high_contrast;
    to.animations.reduce_motion = from.animations.reduce_motion;
    to.animations.speed = from.animations.speed;
    to.cursor.set = from.cursor.set;
    to.cursor.size = from.cursor.size;
    let (to_wayland, from_wayland) = (&mut to.platform.wayland, &from.platform.wayland);
    // (A theme is a folder's name, and never the way to one.)
    let theme = from_wayland.cursor_theme.trim();
    to_wayland.cursor_theme = if theme.contains(['/', '\\']) || theme.starts_with('.') {
        String::new()
    } else {
        theme.to_string()
    };
    to_wayland.cursor_size = from_wayland.cursor_size;
    to_wayland.output_scale = from_wayland.output_scale;
    to_wayland.output_scales = from_wayland.output_scales.clone();
    // Every display is on at the login: the one that is off on the desktop
    // may be the only one that is plugged in now.
    to.outputs = from
        .outputs
        .iter()
        .map(|output| crate::outputs::OutputProfile {
            enabled: true,
            extra: Default::default(),
            ..output.clone()
        })
        .collect();
}

/// The look that was kept in this folder, where there is one.
pub fn kept_in(folder: &Path) -> Option<Config> {
    use std::io::Read;
    let mut written = Vec::new();
    std::fs::File::open(folder.join(LOOK))
        .ok()?
        .take(MOST + 1)
        .read_to_end(&mut written)
        .ok()?;
    if written.len() as u64 > MOST {
        return None;
    }
    serde_json::from_slice(&written)
        .map_err(|error| log::debug!("the look kept for the login is not one: {error}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_is_taken_over_and_nothing_else() {
        let person: Config = serde_json::from_value(serde_json::json!({
            "desktop": {
                "appearance": {"high_contrast": true},
                "animations": {"reduce_motion": true, "speed": 150},
                "cursor": {"set": "ember", "size": 32},
                "outputs": [
                    {"name": "eDP-1", "enabled": false, "scale": 2.0, "note": "hush-hush"},
                    {"name": "DP-1", "position": [0, 0], "primary": true}
                ],
                "platform": {"wayland": {"cursor_theme": "../../evil", "output_scale": 1.25}},
                "bindings": [{"name": "Mine", "key": "K", "command": {"command": "exec", "program": "hush-hush"}}],
                "session": {"lock_command": "hush-hush"}
            }
        }))
        .expect("a configuration");
        let look = of(&person);
        let written = serde_json::to_string(&look).unwrap();
        assert!(!written.contains("hush-hush"), "{written}");
        let folder = std::env::temp_dir().join(format!("gevrek-login-look-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(kept_in(&folder).is_none());
        std::fs::write(folder.join(LOOK), &written).unwrap();
        let kept = kept_in(&folder).expect("the look");
        std::fs::write(folder.join(LOOK), "{").unwrap();
        assert!(kept_in(&folder).is_none());
        let _ = std::fs::remove_dir_all(&folder);

        let mut login = crate::examples::starting_configuration();
        let keys = login.desktop.bindings.len();
        put_on(&mut login, &kept);
        let desktop = &login.desktop;
        assert!(desktop.appearance.high_contrast && desktop.animations.reduce_motion);
        assert_eq!((desktop.animations.speed, desktop.cursor.size), (150, 32));
        assert_eq!(desktop.cursor.set, person.desktop.cursor.set);
        assert_eq!(desktop.platform.wayland.output_scale, 1.25);
        assert_eq!(desktop.platform.wayland.cursor_theme, "");
        // Both displays, and both on.
        assert_eq!(desktop.outputs.len(), 2);
        assert!(desktop.outputs.iter().all(|output| output.enabled));
        assert_eq!(desktop.outputs[0].scale, Some(2.0));
        assert_eq!(desktop.bindings.len(), keys);
    }
}
