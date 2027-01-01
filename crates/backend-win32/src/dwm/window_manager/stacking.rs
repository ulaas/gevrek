//! Which window lies above which, and which has the keyboard.

use super::*;

/// Make `hwnd` the foreground window.
///
/// Windows lets a process do that only when it "received the last input
/// event" (or is the foreground process already). The window manager does
/// when a key binding of its own ran, but not when the command came from
/// somewhere else: the command line, the settings program, the panel, the
/// automation graph on a timer or a window event. `SetForegroundWindow`
/// then returns without changing anything, and the window only flashes in
/// the taskbar. An input event of our own (a mouse movement of nothing)
/// makes this process the one that received the last input, after which
/// the call is honoured.
///
/// # Safety
/// Nothing is asked of who calls: plain calls about a window that may be
/// gone.
pub(super) unsafe fn take_foreground(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    // (A window of a program that runs as an administrator is given the
    // keyboard by the helper that runs so too.)
    if super::super::reach::foreground_by_helper(hwnd) {
        return;
    }
    if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
        return;
    }
    let nothing = INPUT {
        r#type: INPUT_MOUSE,
        ..Default::default()
    };
    SendInput(&[nothing], std::mem::size_of::<INPUT>() as i32);
    if !SetForegroundWindow(hwnd).as_bool() {
        log::debug!("Windows did not give {hwnd:?} the foreground");
    }
}

impl WindowManager {
    /// Put a window below all of `above` in the order the windows lie in,
    /// leaving the keyboard where it is. (For the window that has the
    /// keyboard: Windows lets no other program put a window above that
    /// one, but it lets that one be put below another.) Its border goes
    /// with it. Nothing happens when none of `above` is on the screen.
    ///
    /// Never below the desktop: a minimized window is still "visible" to
    /// Windows and lies at the very bottom, under the surface the zones
    /// are drawn on and under Explorer's own desktop. A window put below
    /// that one would be covered by the desktop. So minimized windows are
    /// not counted, and the search ends where the desktop begins.
    pub fn put_below(&mut self, handle: WindowHandle, above: &[WindowHandle]) -> Result<()> {
        // SAFETY: plain queries of the windows' order, and one change of it.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }
            // The windows from the top down, as far as the desktop.
            let topmost =
                |window: HWND| GetWindowLongW(window, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0;
            let mut order = Vec::new();
            let mut next = GetTopWindow(None).unwrap_or_default();
            while !next.is_invalid() && order.len() < 4096 {
                if is_desktop_band(next) {
                    break;
                }
                let counted = above.iter().any(|window| window.to_hwnd() == next)
                    && IsWindowVisible(next).as_bool()
                    && !IsIconic(next).as_bool();
                order.push((next, counted, topmost(next)));
                next = GetWindow(next, GW_HWNDNEXT).unwrap_or_default();
            }
            let Some(lowest) = lowest_of_its_band(&order, topmost(hwnd)) else {
                return Ok(());
            };
            super::super::reach::set_window_pos(
                hwnd,
                Some(lowest),
                0,
                0,
                0,
                0,
                nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
            )?;
        }
        // (Its border lies behind it, wherever it is.)
        let _ = self.update_border_position(handle);
        Ok(())
    }

    pub fn bring_to_front(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // Use HWND_TOP to bring window to top of Z-order
                super::super::reach::set_window_pos(
                    hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
                )?;
                log::trace!("Brought window to front");
            }
        }
        Ok(())
    }

    pub fn focus_window(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // A window that waits for a dialog of its own to be answered
                // takes no input (Windows has it disabled): the keyboard
                // goes to the dialog, as it does when the window's button
                // in the taskbar is pressed. Given to the window itself, it
                // would be with a window that hears nothing.
                let hwnd = window_to_activate(hwnd);
                // First bring to front, then give it focus
                super::super::reach::set_window_pos(
                    hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE),
                )?;
                // Give the window keyboard focus
                take_foreground(hwnd);
                log::trace!("Focused window");
            }
        }
        Ok(())
    }

    pub fn send_to_back(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // Use HWND_BOTTOM to send window to bottom of Z-order
                super::super::reach::set_window_pos(
                    hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
                )?;
                log::trace!("Sent window to back");
            }
        }
        Ok(())
    }

    pub fn set_always_on_top(&self, handle: WindowHandle, enabled: bool) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // Use HWND_TOPMOST to make window always on top, or HWND_NOTOPMOST to remove it
                let z_order = if enabled {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let was = GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0;
                if !enabled {
                    self.made_topmost.borrow_mut().remove(&handle);
                } else if !was {
                    self.made_topmost.borrow_mut().insert(handle);
                }
                super::super::reach::set_window_pos(
                    hwnd,
                    Some(z_order),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
                )?;
                log::debug!("Set always on top: {} for window", enabled);
            }
        }
        Ok(())
    }

    /// Move foreground activation back to the Windows shell when no eligible
    /// managed window exists. This is the final fallback for a no-focus rule.
    pub fn focus_desktop(&self) -> bool {
        *DESKTOP_KEPT
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(std::time::Instant::now());
        self.refocus_desktop()
    }

    /// Give the desktop the keyboard again, without counting it as asked
    /// for anew (`desktop_kept_just_now`).
    pub fn refocus_desktop(&self) -> bool {
        // SAFETY: plain questions.
        unsafe {
            let shell = GetShellWindow();
            if shell.is_invalid() {
                return false;
            }
            // (As for a window: Windows refuses a plain request from a
            // program that did not get the last input, and a command that
            // came from elsewhere than a key is exactly that.)
            take_foreground(shell);
            GetForegroundWindow() == shell
        }
    }
}
