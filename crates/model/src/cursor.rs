//! The pointer: which of gevrek's own sets of pictures it is drawn with,
//! and how large. The sets themselves are drawn in `gevrek-cursors`; each
//! backend puts the chosen one on its system.

use crate::settings::DesktopConfig;
use serde::{Deserialize, Serialize};

/// A set of pictures for the pointer.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CursorSet {
    /// Dark, with a light line around it.
    #[default]
    Molasses,
    /// Light, with a dark line around it.
    Sesame,
    /// An arrow without a tail, in the colour of the crust.
    Ember,
    /// Drawn in large square pixels.
    Pixel,
    /// Larger, yellow between black and white lines: easy to find.
    Beacon,
    /// None of gevrek's: the pointer is the system's own.
    System,
}

impl CursorSet {
    /// gevrek's own sets.
    pub const OWN: [CursorSet; 5] = [
        CursorSet::Molasses,
        CursorSet::Sesame,
        CursorSet::Ember,
        CursorSet::Pixel,
        CursorSet::Beacon,
    ];

    /// What it is called.
    pub fn title(self) -> &'static str {
        match self {
            CursorSet::Molasses => "Molasses",
            CursorSet::Sesame => "Sesame",
            CursorSet::Ember => "Ember",
            CursorSet::Pixel => "Pixel",
            CursorSet::Beacon => "Beacon",
            CursorSet::System => "The system's",
        }
    }

    /// The name of its cursor theme on Linux; none for the system's own.
    pub fn theme_name(self) -> Option<&'static str> {
        match self {
            CursorSet::Molasses => Some("gevrek-molasses"),
            CursorSet::Sesame => Some("gevrek-sesame"),
            CursorSet::Ember => Some("gevrek-ember"),
            CursorSet::Pixel => Some("gevrek-pixel"),
            CursorSet::Beacon => Some("gevrek-beacon"),
            CursorSet::System => None,
        }
    }
}

/// The size of a pointer nobody gave another, in logical pixels.
pub const USUAL_SIZE: u32 = 24;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct CursorConfig {
    /// The pictures of the pointer: `molasses`, `sesame`, `ember`,
    /// `pixel`, `beacon`, or `system` for the system's own. On Linux a
    /// theme named in `platform.wayland.cursor_theme` counts for more.
    pub set: CursorSet,
    /// How large the pointer is, in logical pixels (16 to 96); 0: the
    /// usual size, 24. On Windows and macOS this is for gevrek's own sets.
    pub size: u32,
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl CursorConfig {
    /// The size in logical pixels, the usual one where none is set.
    pub fn logical_size(&self) -> u32 {
        if self.size == 0 {
            USUAL_SIZE
        } else {
            self.size.clamp(16, 96)
        }
    }

    /// What is wrong with it: where, and what.
    pub fn problems(&self) -> Vec<(String, String)> {
        if self.size == 0 || (16..=96).contains(&self.size) {
            return Vec::new();
        }
        vec![(
            "desktop.cursor.size".to_string(),
            "The pointer's size must be between 16 and 96 pixels, or 0 for the usual one"
                .to_string(),
        )]
    }
}

/// The pointer of a Wayland session: what `XCURSOR_THEME` and
/// `XCURSOR_SIZE` are to say. `None` and 0: they are left as they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaylandPointer {
    pub theme: Option<String>,
    pub size: u32,
    /// The set of gevrek's the theme is.
    pub own: Option<CursorSet>,
}

impl DesktopConfig {
    /// What the pointer of a Wayland session is. A theme or a size named
    /// for Wayland alone, or as a variable of the session, was asked for
    /// more exactly than the set, and counts for more.
    pub fn wayland_pointer(&self) -> WaylandPointer {
        let wayland = &self.platform.wayland;
        let environment = &self.session.environment;
        let named = wayland.cursor_theme.trim();
        let (theme, own) = if !named.is_empty() {
            let own = CursorSet::OWN
                .into_iter()
                .find(|set| set.theme_name() == Some(named));
            (Some(named.to_string()), own)
        } else if environment.contains_key("XCURSOR_THEME") {
            (None, None)
        } else {
            let theme = self.cursor.set.theme_name();
            (theme.map(str::to_string), theme.map(|_| self.cursor.set))
        };
        let size = if wayland.cursor_size > 0 {
            wayland.cursor_size
        } else if environment.contains_key("XCURSOR_SIZE") {
            0
        } else if self.cursor.size > 0 {
            self.cursor.logical_size()
        } else {
            0
        };
        WaylandPointer { theme, size, own }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_set_is_there_unless_another_theme_was_asked_for() {
        let mut desktop = DesktopConfig::default();
        let pointer = desktop.wayland_pointer();
        assert_eq!(pointer.theme.as_deref(), Some("gevrek-molasses"));
        assert_eq!(pointer.own, Some(CursorSet::Molasses));
        assert_eq!(pointer.size, 0);

        desktop.cursor.size = 32;
        assert_eq!(desktop.wayland_pointer().size, 32);
        // What a file from before the sets names stays in effect.
        desktop.platform.wayland.cursor_theme = "Adwaita".to_string();
        desktop.platform.wayland.cursor_size = 48;
        let pointer = desktop.wayland_pointer();
        assert_eq!(pointer.theme.as_deref(), Some("Adwaita"));
        assert_eq!((pointer.own, pointer.size), (None, 48));
        // One of gevrek's by the name of its theme is that set.
        desktop.platform.wayland.cursor_theme = "gevrek-pixel".to_string();
        assert_eq!(desktop.wayland_pointer().own, Some(CursorSet::Pixel));

        desktop.platform.wayland.cursor_theme.clear();
        desktop
            .session
            .environment
            .insert("XCURSOR_THEME".to_string(), "breeze".to_string());
        assert_eq!(desktop.wayland_pointer().theme, None);
        desktop.session.environment.clear();
        desktop.cursor.set = CursorSet::System;
        assert_eq!(desktop.wayland_pointer().theme, None);
    }

    #[test]
    fn a_size_nobody_could_use_is_said() {
        for (size, wrong) in [(0, false), (16, false), (96, false), (5, true), (500, true)] {
            let config = CursorConfig {
                size,
                ..Default::default()
            };
            assert_eq!(!config.problems().is_empty(), wrong, "{size}");
        }
    }
}
