//! gevrek's remote desktop: this machine's displays, keyboard and mouse for
//! a VNC viewer on another one.
//!
//! It is a server and nothing else: any VNC viewer is the other end. It
//! runs as a program of its own (`gevrek-remote`), started and ended by
//! the window manager as `desktop.remote` says; so a picture that takes
//! the processor, or a viewer that sends nonsense, takes no window with it.
//!
//! ```text
//!   displays ──capture──> screen ──taken by──> session ──encode──> viewer
//!   (windows, linux)      (what changed,       (one for each)
//!   keyboard, mouse <──────for whom)───────────── input
//! ```
//!
//! - [`screen`]: the displays' pictures, and what of them each viewer has
//!   not been sent.
//! - [`encode`]: the pictures as VNC writes them.
//! - [`session`]: a viewer that was let in. [`security`]: who is.
//!   [`clients`]: the machines that have a key of their own.
//! - [`server`]: the ports, and what the window manager is told.
//! - [`windows`]: single windows, for gevrek on another machine;
//!   [`files`], [`notes`]: what it is given besides. [`pairing`]: added by
//!   a code. [`programs`]: what it can start here. [`wm`]: the gevrek of this one.
//! - `win` and `linux`: the displays, the keyboard, the mouse and the
//!   clipboard of each. Nothing is captured while nobody looks.

#![cfg(any(windows, target_os = "linux"))]
#![cfg_attr(windows, warn(clippy::undocumented_unsafe_blocks))]

pub mod clients;
pub mod clipboard;
pub mod encode;
pub mod files;
pub mod line;
pub mod notes;
pub mod pairing;
pub mod programs;
pub mod screen;
pub mod security;
pub mod server;
pub mod session;
pub mod windows;
pub mod wm;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
pub mod system;
#[cfg(windows)]
#[path = "win/mod.rs"]
pub mod system;

/// A key of a viewer's keyboard: what it types there (an X11 keysym), and,
/// where the viewer knows it, which key it is (a PC keyboard's scan code,
/// the ones with a prefix having the highest bit set). The second is
/// better: this machine's own layout then says what it types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub sym: u32,
    pub code: Option<u8>,
}

/// The keyboard and the mouse, for one viewer, on the thread that hears it.
/// What it holds down is let go of when this goes.
pub trait Input {
    fn key(&mut self, key: Key, down: bool);
    /// The pointer to a place of the whole picture.
    fn point(&mut self, layout: &screen::Layout, x: i32, y: i32);
    /// 0 left, 1 middle, 2 right; 3 and 4 the wheel up and down, 5 and 6
    /// left and right (a turn is a press); 7 back, 8 forward.
    fn button(&mut self, button: u8, down: bool);
    /// Put a text on the clipboard.
    fn copy(&mut self, text: &str);
    /// Let go of everything that is held.
    fn let_go(&mut self);
    /// The viewer would have what it sees this large. The displays are the
    /// person's and stay as they are; a window follows.
    fn resize(&mut self, _width: i32, _height: i32) -> bool {
        false
    }
}
