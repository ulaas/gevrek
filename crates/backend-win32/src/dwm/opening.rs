//! A window that gevrek brings in is not brought in by Windows as well.
//!
//! Windows lets every window that is shown grow and appear, in a movement
//! of the compositor's own. gevrek's entrance shows a picture of the window
//! coming and leaves the window itself unseen (`stand_in`), but how solid
//! a window is does not count while the compositor moves it: the window
//! was seen growing in its tile, over its own picture that grew around it.
//!
//! The same goes for every other movement of the system's: a window fades
//! where it stands when it is hidden (one that had slid away with its
//! workspace faded once more in the place it was put back to, over the
//! workspace that came), grows when it is maximised and flies when it is
//! minimised and brought back. Whatever gevrek manages or hides does
//! without them (`set_transitions_off`), and has them again when gevrek
//! ends (`give_all_back`).
//!
//! The movement begins as the window is shown and is not called back after
//! that, so a window is told to do without while it is still being made
//! (`window_made`). Most programs make their window a good while before
//! they show it. One that is made shown is told too late, and is seen as
//! before.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindow, GetWindowLongW, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
};

const WS_CAPTION: u32 = 0x00C0_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// Whether gevrek brings windows in with a movement of its own.
static BROUGHT_IN: AtomicBool = AtomicBool::new(false);

/// The windows that were told as they were made, and are not shown yet.
static TOLD: Mutex<Option<HashSet<isize>>> = Mutex::new(None);

/// The windows that do without the system's movements.
static STILLED: Mutex<Option<HashSet<isize>>> = Mutex::new(None);

fn stilled<T>(with: impl FnOnce(&mut HashSet<isize>) -> T) -> T {
    let mut stilled = STILLED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    with(stilled.get_or_insert_default())
}

fn told<T>(with: impl FnOnce(&mut HashSet<isize>) -> T) -> T {
    let mut told = TOLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    with(told.get_or_insert_default())
}

/// How windows open from now on: brought in by gevrek, or not.
pub fn configure(brought_in: bool) {
    BROUGHT_IN.store(brought_in, Ordering::Relaxed);
}

/// Whether gevrek brings windows in with a movement of its own.
pub fn brought_in() -> bool {
    BROUGHT_IN.load(Ordering::Relaxed)
}

/// Whether a window of this kind is one gevrek may bring in: a program's
/// own window with a title bar, not a menu, a hint or a dialog.
fn may_be_brought_in(style: u32, extended: u32, owned: bool) -> bool {
    style & WS_CAPTION == WS_CAPTION
        && style & WS_CHILD == 0
        && extended & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
        && !owned
}

/// A window was made: it is to be shown without the system's movement.
///
/// # Safety
/// Plain questions about a window that may be gone, and one request to the
/// compositor about it.
pub unsafe fn window_made(hwnd: HWND) {
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    // (Most of what is made is a part of a window: before anything else.)
    if style & WS_CHILD != 0 {
        return;
    }
    let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
    if may_be_brought_in(style, extended, owned) && set_transitions_off(hwnd, true) {
        told(|told| told.insert(hwnd.0 as isize));
    }
}

/// Whether this window was told as it was made. Asked once, when it is
/// shown: from then on it is as any other.
pub fn take(hwnd: HWND) -> bool {
    told(|told| told.remove(&(hwnd.0 as isize)))
}

/// A window is gone: nothing is kept of it.
pub fn gone(hwnd: HWND) {
    take(hwnd);
    stilled(|stilled| stilled.remove(&(hwnd.0 as isize)));
}

/// Every window that does without the system's movements has them again:
/// the window manager ends.
pub fn give_all_back() {
    for window in stilled(std::mem::take) {
        // SAFETY: a plain attribute of a window; one that is gone has none.
        unsafe {
            set_transitions_off(HWND(window as *mut _), false);
        }
    }
}

/// Switch Windows' own movements of a window off, or on again.
///
/// # Safety
/// A plain attribute of a window; one that is gone has none.
pub unsafe fn set_transitions_off(hwnd: HWND, off: bool) -> bool {
    let value: i32 = i32::from(off);
    let done = super::reach::dwm_set_window_attribute(
        hwnd,
        windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED,
        (&value as *const i32).cast(),
        std::mem::size_of::<i32>() as u32,
    )
    .is_ok();
    stilled(|stilled| {
        if off && done {
            stilled.insert(hwnd.0 as isize);
        } else if !off {
            stilled.remove(&(hwnd.0 as isize));
        }
    });
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_programs_own_window_is_told() {
        assert!(may_be_brought_in(WS_CAPTION, 0, false));
        assert!(!may_be_brought_in(0x8000_0000, 0, false), "a menu");
        assert!(!may_be_brought_in(WS_CAPTION | WS_CHILD, 0, false));
        assert!(!may_be_brought_in(WS_CAPTION, WS_EX_TOOLWINDOW, false));
        assert!(!may_be_brought_in(WS_CAPTION, WS_EX_NOACTIVATE, false));
        assert!(!may_be_brought_in(WS_CAPTION, 0, true), "a dialog");
    }

    #[test]
    fn a_window_was_told_once() {
        let hwnd = HWND(-11isize as *mut _);
        assert!(!take(hwnd));
        told(|told| told.insert(-11));
        assert!(take(hwnd));
        assert!(!take(hwnd));
    }

    #[test]
    fn nothing_is_kept_of_a_window_that_is_gone() {
        let hwnd = HWND(-13isize as *mut _);
        told(|told| told.insert(-13));
        stilled(|stilled| stilled.insert(-13));
        gone(hwnd);
        assert!(!take(hwnd));
        assert!(!stilled(|stilled| stilled.contains(&-13)));
    }
}
