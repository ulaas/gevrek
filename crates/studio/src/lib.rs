//! gevrek-studio: the settings program.
//!
//! - [`document`]: the configuration being edited, with undo and the
//!   model's own check after every change;
//! - [`form`]: forms drawn from the schema (`gevrek-schema`), so that every
//!   setting has one;
//! - [`pages`]: which settings each page shows;
//! - [`session`]: revisions and conflicts with the window manager;
//! - [`link`]: the line to the window manager, on its own thread;
//! - [`graph`]: the automation graph, on a sheet;
//! - [`app`]: the window.
#[cfg(target_os = "linux")]
pub mod all_keys;
pub mod app;
pub mod bindings;
pub mod cursor_card;
pub mod default_apps_page;
pub mod displays;
pub mod document;
pub mod fonts_card;
pub mod form;
pub mod gesture_live;
pub mod graph;
pub mod history;
pub mod hot_corners;
pub mod inspect;
pub mod keyboard_layouts;
pub mod night_light;
pub mod remote;
pub mod remote_machines;
/// The line to the window manager (its own crate: the shell uses it too).
pub use gevrek_link as link;
pub mod pages;
pub mod panel_modules;
pub mod panel_text;
pub mod panels_page;
#[cfg(target_os = "linux")]
pub mod pinch;
pub mod pins_card;
pub mod preview;
pub mod rawtext;
pub mod reorder;
pub mod rules_live;
pub mod sample;
pub mod sandbox;
pub mod session;
pub mod shortcuts;
mod simple;
mod styles;
/// The system's own idle times, where the system keeps them.
#[cfg(windows)]
pub mod system_idle;
#[cfg(windows)]
pub mod taskbar;
pub mod theme_card;
pub mod tryout;
pub mod wallpaper_preview;
pub mod welcome;
pub mod workspaces;
/// The zones that hold the desktop's icons.
pub mod zones_page;
