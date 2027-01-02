//! gevrek-shell: what a desktop has around its windows.
//!
//! One program for all of it, started with the session. It listens to the
//! window manager: a key bound to a shell action (`{"command": "shell",
//! "action": "launcher"}`, Super+D in the standard keys) arrives here as
//! an event and opens the surface that does it.
//!
//! The panel is the same on every system ([`panel`]: what it shows, which
//! events change that, the drawing of its modules), on the surfaces of
//! the system's host (`gevrek_shellkit::host`). So are the launcher
//! ([`launcher`]: what it lists and how it is drawn), the notifications
//! with their history ([`notifications`]: the stack and its drawing), the
//! on-screen display ([`osd`]) and the power menu ([`power`]). What
//! differs is where they come from and who carries them out: on Linux
//! programs send notifications over the session's bus and the login
//! service ends the session; on Windows the notifications are gevrek's
//! own and the system's calls end the session. Linux has the clipboard,
//! screenshots, the portal and the authentication agent besides (the
//! `linux` half below); Windows has the list of shortcuts as a surface
//! ([`shortcuts`], [`windows`]).

// Each system's half uses its part of the panel's code (who keeps the
// panel's room differs between them), and the tests use all of it: what
// one half leaves unused is not dead.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod panel;

#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg(target_os = "linux")]
mod accessible;
#[cfg(target_os = "linux")]
mod activate;
#[cfg(target_os = "linux")]
mod clipboard;
// The control centre is the same on both; what it asks is carried out by
// each system's half.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
mod control;
// The tutorial's card. (Drawn here; put on a surface by each system's
// half as that is written.)
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod coach;
mod confetti;
mod frost;
#[cfg(target_os = "linux")]
mod inhibit;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod launcher;
mod layout_picker;
#[cfg(target_os = "linux")]
mod media;
mod surface;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod tutoring;
// (On Windows: the keyboard's own keys for what plays.)
#[cfg(any(windows, target_os = "macos"))]
#[path = "media_keys.rs"]
mod media;
// The stack is the same on both; the service on the bus is Linux's.
#[cfg(target_os = "linux")]
mod app_shortcuts;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod notifications;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod osd;
mod patience;
#[cfg(target_os = "linux")]
mod polkit;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod power;
// The menus a panel opens next to itself, the same on every system.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod canvas_map;
/// The small dialogs' card, as tall as what it says.
mod dialog;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod minimap;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod panel_menus;
mod programs;
mod questions;
mod remote_windows;
// The programs pinned to the panels, the same on every system; each
// system's half starts them.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod pins;
// The display's own corners rounded, the same on every system.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod screen_corners;
// What the taskbar's buttons hear of their programs besides their windows.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod lively;
// What the panel's later modules show, looked at beside the shell.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod extras;
mod live;
// The session's and the system's bus, waited on from the shell's threads.
#[cfg(target_os = "linux")]
mod bus;
#[cfg(target_os = "linux")]
mod record;
#[cfg(target_os = "linux")]
mod remote;
#[cfg(target_os = "linux")]
mod screencast;
#[cfg(target_os = "linux")]
mod screenshot;
#[cfg(target_os = "linux")]
mod sleep;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod switcher;
#[cfg(target_os = "linux")]
mod thumbs;
// What the tray shows is the same wherever it is drawn; the tray on the
// bus is Linux's.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[allow(dead_code)]
mod tray;
// Which icons of the tray stand on the panel: the same on both systems.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod tray_choice;
// What the automation graph waits for: on every system.
mod triggers;
// Shown by the shell on Windows; on Linux the settings program's window
// is still the list, and only the tests use this.
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod shortcuts;
// The overview of every workspace, where the shell draws it (a
// compositor shows the workspaces themselves).
// The zones of the desktop: containers that hold its icons.
#[cfg(any(windows, target_os = "macos"))]
mod overview;
#[cfg(any(windows, target_os = "macos"))]
mod windows;
#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
mod zones;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn main() {
    eprintln!("gevrek-shell runs on Linux and on Windows.");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::run()
}

#[cfg(any(windows, target_os = "macos"))]
fn main() -> anyhow::Result<()> {
    windows::run()
}

#[cfg(target_os = "linux")]
mod linux;
