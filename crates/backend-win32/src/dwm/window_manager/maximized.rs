//! Windows that fill a display or a room.

use super::*;

impl WindowManager {
    /// Bring a minimized window back, without giving it the keyboard:
    /// whoever asks for it gives the keyboard to the window that is to
    /// have it.
    ///
    /// `SW_RESTORE` gives the keyboard to the window it brings back. A
    /// workspace whose windows had minimized themselves while it was away
    /// (Windows Terminal's do, when they are hidden) had them brought
    /// back one after the other as it was shown: each took the keyboard
    /// in its turn, and the border of the focused window went from one to
    /// the next before it came to the window that was to have it.
    pub fn restore_window(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() && IsIconic(hwnd).as_bool() {
                let mut placement = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let to_maximized = GetWindowPlacement(hwnd, &mut placement).is_ok()
                    && placement.flags.contains(WPF_RESTORETOMAXIMIZED);
                show_window_nonblocking(hwnd, restore_command(to_maximized));
                if !to_maximized {
                    // (Minimized, it went below every window, and brought
                    // back without the keyboard it stays there: it is
                    // put above, as it was when it took the keyboard.)
                    let _ = super::super::reach::set_window_pos(
                        hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
                    );
                }
                log::debug!("Restored minimized window: {:?}", handle);
            }
        }
        Ok(())
    }

    /// Whether a window is maximized: as gevrek maximizes, or as Windows
    /// does (a window in no workspace, which is left to Windows).
    pub fn is_window_maximized(&self, handle: WindowHandle) -> bool {
        self.filled.borrow().contains_key(&handle)
            // SAFETY: a plain question about a window that may be gone.
            || unsafe { IsZoomed(handle.to_hwnd()).as_bool() }
    }

    /// Maximize a window as gevrek does it: it is to fill the room its
    /// display has for windows, which it is given by `fill` (the room is
    /// the window manager's to say: the panel's is taken off it). It is
    /// not maximized as Windows maximizes, and is taken out of that where
    /// it was: such a window lies under the panel, whose room Windows
    /// knows nothing of, and is no window to move.
    pub fn maximize_window(&mut self, handle: WindowHandle) -> Result<()> {
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                anyhow::bail!("Window {:?} no longer exists", handle);
            }
            if IsZoomed(hwnd).as_bool() && !self.is_window_fullscreen(handle) {
                show_window_nonblocking(hwnd, SW_RESTORE);
            }
        }
        let from = self.unzoomed_from.remove(&handle);
        let mut filled = self.filled.borrow_mut();
        let filled = filled.entry(handle).or_default();
        // (One that is still as large as Windows had made it goes back to
        // where it was before that.)
        if from.is_some() {
            filled.restore = from;
        }
        Ok(())
    }

    /// A window is maximized no longer, by gevrek or by Windows: one
    /// gevrek maximized goes back to where it was (a tiled one to its
    /// tile).
    pub fn unmaximize_window(&mut self, handle: WindowHandle) -> Result<()> {
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() && IsZoomed(hwnd).as_bool() {
                show_window_nonblocking(hwnd, SW_RESTORE);
                log::debug!("Unmaximized window: {:?}", handle);
            }
        }
        let Some(filled) = self.let_go_of_fill(handle) else {
            return Ok(());
        };
        if let Some(restore) = filled.restore {
            if !self.is_window_fullscreen(handle) {
                self.move_for_fill(handle, restore);
            }
        }
        Ok(())
    }

    /// Where a window gevrek maximized is now (on its way into its room,
    /// or in it); `None` for every other window.
    pub fn place_while_maximized(
        &self,
        handle: WindowHandle,
    ) -> Option<crate::dwm::container::Rect> {
        if !self.filled.borrow().contains_key(&handle) {
            return None;
        }
        self.get_window_rect(handle).ok()
    }

    /// The windows gevrek maximized.
    pub fn maximized_windows(&self) -> Vec<WindowHandle> {
        self.filled.borrow().keys().copied().collect()
    }

    /// A window gevrek maximized is given `room`, what its display has
    /// for windows now, where it does not fill that already. Not while it
    /// is minimized, fullscreen, or still maximized as Windows does it
    /// (it is asked again). `true` when it was moved.
    pub fn fill(&mut self, handle: WindowHandle, room: crate::dwm::container::Rect) -> bool {
        let Some(filled) = self.filled.borrow().get(&handle).copied() else {
            return false;
        };
        if filled.at == Some(room) || room.width <= 0 || room.height <= 0 {
            return false;
        }
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let (there, waits) = unsafe {
            (
                IsWindow(Some(hwnd)).as_bool(),
                IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool(),
            )
        };
        if !there {
            self.let_go_of_fill(handle);
            return false;
        }
        if waits || self.is_window_fullscreen(handle) {
            return false;
        }
        let Some(restore) = filled
            .restore
            .or_else(|| self.hidden_place(handle))
            .or_else(|| self.get_window_rect(handle).ok())
        else {
            return false;
        };
        self.filled.borrow_mut().insert(
            handle,
            Filled {
                restore: Some(restore),
                at: Some(room),
            },
        );
        self.tell_drag_of_fill(handle, Some(restore));
        self.move_for_fill(handle, room);
        true
    }

    /// Put a window where a maximizing, or the end of one, has it: over
    /// time where it is seen and such movement is on, at once where not.
    pub(super) fn move_for_fill(&mut self, handle: WindowHandle, to: crate::dwm::container::Rect) {
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let (seen, minimized) =
            unsafe { (IsWindowVisible(hwnd).as_bool(), IsIconic(hwnd).as_bool()) };
        // (A minimized window has no place to put it at: it is where it
        // was when it comes back.)
        if minimized {
            return;
        }
        let moved = if seen {
            self.animate_rectangles(&[(handle, to)], TransitionScope::Explicit)
        } else {
            self.move_and_resize_now(handle, to.x, to.y, to.width, to.height)
        };
        if let Err(error) = moved {
            log::debug!("{handle:?} was not put at {to:?}: {error:#}");
        }
    }

    /// A window is gevrek's to maximize no longer, and stays where it is
    /// (it is dragged away, or gone). What was kept of it.
    pub(super) fn let_go_of_fill(&self, handle: WindowHandle) -> Option<Filled> {
        let filled = self.filled.borrow_mut().remove(&handle)?;
        self.tell_drag_of_fill(handle, None);
        Some(filled)
    }

    /// Whether this window is one gevrek maximized; if so, `place` is
    /// where it goes back to from now on (it is not put there).
    pub(super) fn keep_for_later(
        &self,
        handle: WindowHandle,
        place: crate::dwm::container::Rect,
    ) -> bool {
        let news = {
            let mut filled = self.filled.borrow_mut();
            let Some(kept) = filled.get_mut(&handle) else {
                return false;
            };
            let news = kept.restore != Some(place);
            kept.restore = Some(place);
            news
        };
        if news {
            self.tell_drag_of_fill(handle, Some(place));
        }
        true
    }

    /// Of these placements, those that are carried out: a window gevrek
    /// maximized stays as it is, and its place is kept for later.
    pub(super) fn without_filled(
        &self,
        operations: &[(WindowHandle, crate::dwm::container::Rect)],
    ) -> Option<Vec<(WindowHandle, crate::dwm::container::Rect)>> {
        if self.filled.borrow().is_empty() {
            return None;
        }
        Some(
            operations
                .iter()
                .copied()
                .filter(|(handle, place)| !self.keep_for_later(*handle, *place))
                .collect(),
        )
    }

    /// Whether a window may be moved to `place` by what moves windows
    /// (a layout, a frame of a motion): every window but one gevrek
    /// maximized, which is moved only into its room.
    pub(super) fn may_be_moved(
        &self,
        handle: WindowHandle,
        place: &crate::dwm::container::Rect,
    ) -> bool {
        match self.filled.borrow().get(&handle) {
            None => true,
            Some(filled) => filled.at.is_some_and(|room| {
                room == *place || self.animation_scheduler.rect_target(handle) == Some(room)
            }),
        }
    }

    /// The hooks that drag windows with the Windows key are told how
    /// large a window gevrek maximized is when it is dragged out of that
    /// (its whole rectangle, with the edges Windows does not draw), or
    /// that it is maximized no longer.
    pub(super) fn tell_drag_of_fill(
        &self,
        handle: WindowHandle,
        restore: Option<crate::dwm::container::Rect>,
    ) {
        let hwnd = handle.to_hwnd();
        let size = restore.map(|restore| {
            let (left, top, right, bottom) = self.get_window_frame_offsets(hwnd);
            (restore.width + left + right, restore.height + top + bottom)
        });
        crate::windows_key::set_maximized_size(hwnd.0 as isize, size);
    }

    /// A window Windows maximized its own way (the box in the title bar,
    /// a double press on the title bar, a drag to the top edge) is taken
    /// out of that. `Some(true)`: it is to be maximized as gevrek does
    /// it; `Some(false)`: it was so already, and the press meant that it
    /// is to be so no longer. `None`: Windows has not maximized it, or it
    /// was asked to leave that a moment ago and has not got to it.
    ///
    /// `goes_on`: `maximize_window` follows at once where it is to be
    /// maximized, and the window stays as large as it is until then.
    pub fn own_maximize_taken_back(&mut self, handle: WindowHandle, goes_on: bool) -> Option<bool> {
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let zoomed = unsafe { IsWindow(Some(hwnd)).as_bool() && IsZoomed(hwnd).as_bool() };
        if !zoomed {
            self.unzooming.remove(&handle);
            return None;
        }
        // (Fullscreen is its own state, with its own way back.)
        if self.is_window_fullscreen(handle) {
            return None;
        }
        // A window without a title bar of its own that Windows has
        // maximized is one that fills its display on purpose (many games
        // do so in place of a real fullscreen): nobody pressed its title
        // bar, and it is left as it is. (Not one gevrek took the title
        // bar from: that is an ordinary window.)
        // SAFETY: a plain question about a window that is there.
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
        let titled = style & WS_CAPTION.0 as i32 == WS_CAPTION.0 as i32;
        if !titled && !self.title_bar_hidden.contains_key(&handle) {
            return None;
        }
        let now = Instant::now();
        if self
            .unzooming
            .get(&handle)
            .is_some_and(|asked| now.duration_since(*asked) < UNZOOM_PATIENCE)
        {
            return None;
        }
        let wanted = !self.filled.borrow().contains_key(&handle);
        if goes_on && wanted {
            if let Some(from) = self.unzoomed_in_place(handle) {
                self.unzoomed_from.insert(handle, from);
                self.unzooming.remove(&handle);
                return Some(true);
            }
        }
        show_window_nonblocking(hwnd, SW_RESTORE);
        // SAFETY: a plain question.
        if unsafe { IsZoomed(hwnd) }.as_bool() {
            self.unzooming.insert(handle, now);
        } else {
            self.unzooming.remove(&handle);
        }
        Some(wanted)
    }

    /// Take a window out of Windows' own maximizing without its getting
    /// smaller: it stands as a plain window where it stood maximized.
    /// Where it was before that, as it is seen; `None` where it could not
    /// be done so (nothing was changed then, or `SW_RESTORE` does the
    /// rest).
    ///
    /// Asked to leave it the plain way, a window that is to be maximized
    /// as gevrek does it was large, then small for a moment, then grew to
    /// nearly the size it had had.
    pub(super) fn unzoomed_in_place(
        &self,
        handle: WindowHandle,
    ) -> Option<crate::dwm::container::Rect> {
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };
        let hwnd = handle.to_hwnd();
        // (The placement is sent, and waits for an answer; and a window of
        // a program with more rights takes none from here.)
        if is_hung(hwnd) || crate::elevated::window_is_beyond_reach(hwnd.0 as isize) {
            return None;
        }
        let seen = self.get_window_rect(handle).ok()?;
        // SAFETY: plain questions and one request about a window that may
        // be gone; what is filled in is ours, and says how large it is.
        let (normal, across, down) = unsafe {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(hwnd, &mut placement).ok()?;
            let mut display = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut display,
            )
            .as_bool()
            {
                return None;
            }
            // (A placement is counted from the corner of the display's
            // work area. A tool window's is not, and is none of these.)
            let across = display.rcWork.left - display.rcMonitor.left;
            let down = display.rcWork.top - display.rcMonitor.top;
            let normal = placement.rcNormalPosition;
            if normal.right <= normal.left || normal.bottom <= normal.top {
                return None;
            }
            placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
            placement.flags = Default::default();
            placement.rcNormalPosition = RECT {
                left: seen.x - across,
                top: seen.y - down,
                right: seen.x + seen.width - across,
                bottom: seen.y + seen.height - down,
            };
            SetWindowPlacement(hwnd, &placement).ok()?;
            if IsZoomed(hwnd).as_bool() {
                // (It did not take it: it is to go back to where it was.)
                placement.rcNormalPosition = normal;
                let _ = SetWindowPlacement(hwnd, &placement);
                return None;
            }
            (normal, across, down)
        };
        // (Without the edges Windows does not draw, which are a plain
        // window's now.)
        let (left, top, right, bottom) = self.get_window_frame_offsets(hwnd);
        Some(crate::dwm::container::Rect::new(
            normal.left + across + left,
            normal.top + down + top,
            (normal.right - normal.left - left - right).max(1),
            (normal.bottom - normal.top - top - bottom).max(1),
        ))
    }
}
