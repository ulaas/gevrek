//! A window of another machine that runs gevrek, as a window of this one.
//!
//! The program runs there; its picture comes here, and the keys and the
//! mouse go there (`gevrek-remote`'s single windows: VNC with a window in the
//! displays' place). Closing the window here only hides it.
//!
//! - [`machines`]: the machines that are known, each with its certificate.
//! - [`line`]: the way to one, and signing in. [`control`]: its windows and
//!   programs. [`carry`]: files. [`notes`]: its notifications.
//! - [`picture`]: what is sent, made into pixels. [`viewer`]: the messages of
//!   one window. [`window`]: the window here. [`keys`]: its keys.

#![cfg(any(windows, target_os = "linux"))]

pub mod carry;
pub mod control;
pub mod keys;
pub mod line;
pub mod machines;
pub mod notes;
pub mod picture;
pub mod viewer;
pub mod window;

/// (The studio's, which has the same trouble with the same library. Its test
/// is run there: a process has one event loop, which a test here needs.)
#[cfg(all(windows, not(test)))]
#[path = "../../studio/src/taskbar.rs"]
mod taskbar;
