//! Windows put at their places, one by one and many at once.

use super::*;

/// Move windows in one batch (`WindowManager::defer_window_positions`), and
/// wait for it no longer than `BATCH_LIMIT`.
///
/// `EndDeferWindowPos` comes back when every window's program has answered.
/// One that answered a moment ago (`is_hung`) may stop for good while it
/// is being moved (a terminal that waited for itself did), and the window
/// manager stood still with it: no key, no command, no other window. So
/// another thread waits. When it takes too long it is left to its wait
/// (it ends by itself, should the program go on or end), and the windows
/// are sent their places by post, as after any batch that failed.
pub(super) fn move_together_in_time(targets: &Batch) -> std::result::Result<(), Option<usize>> {
    // SAFETY: plain questions about windows that may be gone.
    let own = unsafe {
        let this = windows::Win32::System::Threading::GetCurrentThreadId();
        targets
            .iter()
            .any(|target| GetWindowThreadProcessId(target.1, None) == this)
    };
    // (A window of this thread's answers only while this thread does not
    // wait for another.)
    if own {
        return WindowManager::defer_window_positions(targets);
    }
    let (done, answer) = std::sync::mpsc::channel();
    let asked = BatchAsked {
        batch: targets.clone(),
        done,
    };
    let sent = MOVER.with(|mover| {
        let mut mover = mover.borrow_mut();
        if mover.is_none() {
            let (sender, batches) = std::sync::mpsc::channel::<BatchAsked>();
            std::thread::Builder::new()
                .name("gevrek-mover".into())
                .spawn(move || {
                    for asked in batches {
                        let how = WindowManager::defer_window_positions(&asked.batch);
                        let _ = asked.done.send(how);
                    }
                })
                .ok()?;
            *mover = Some(sender);
        }
        mover.as_ref()?.send(asked).ok()
    });
    if sent.is_none() {
        MOVER.with(|mover| mover.borrow_mut().take());
        return Err(None);
    }
    if let Ok(how) = answer.recv_timeout(BATCH_LIMIT) {
        return how;
    }
    log::warn!(
        "{} windows were not moved in {BATCH_LIMIT:?}: a program among them does not answer; \
         they are sent their places by post",
        targets.len()
    );
    MOVER.with(|mover| mover.borrow_mut().take());
    // (Whoever answered before is asked again.)
    RESPONSIVENESS.with(|cache| {
        let mut cache = cache.borrow_mut();
        for target in targets {
            cache.remove(&(target.1 .0 as isize));
        }
    });
    Err(None)
}

/// A window that is given another size: it, from where, to where.
pub(super) type Resized = (
    WindowHandle,
    crate::dwm::container::Rect,
    crate::dwm::container::Rect,
);

/// Whether windows are given another size as pictures of themselves
/// (`WindowManager::resize_as_pictures`), or, with `GEVREK_LIVE_RESIZE`
/// set when gevrek starts, themselves at every frame.
pub(super) fn resizing_as_pictures() -> bool {
    static PICTURES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PICTURES.get_or_init(|| std::env::var_os("GEVREK_LIVE_RESIZE").is_none())
}

/// Whether both places lie wholly on one display and neither fills it (or
/// both lie on none, where nothing is seen).
pub(super) fn on_one_display(
    one: crate::dwm::container::Rect,
    other: crate::dwm::container::Rect,
) -> bool {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONULL,
    };
    let places = [one, other].map(|place| RECT {
        left: place.x,
        top: place.y,
        right: place.x + place.width,
        bottom: place.y + place.height,
    });
    // SAFETY: plain questions; what is answered is written into a place of
    // ours, of the size told.
    unsafe {
        let displays = places.map(|place| MonitorFromRect(&place, MONITOR_DEFAULTTONULL));
        if displays[0] != displays[1] {
            return false;
        }
        if displays[0].is_invalid() {
            return true;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let all = |display: &RECT, place: &RECT| {
            place.left >= display.left
                && place.top >= display.top
                && place.right <= display.right
                && place.bottom <= display.bottom
                && place != display
        };
        GetMonitorInfoW(displays[0], &mut info).as_bool()
            && places.iter().all(|place| all(&info.rcMonitor, place))
    }
}

impl WindowManager {
    pub fn move_window(&self, handle: WindowHandle, x: i32, y: i32) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let mut rect = RECT::default();
                if let Err(e) = GetWindowRect(hwnd, &mut rect) {
                    log::warn!("where window {handle:?} is was not told, it is not moved: {e}");
                    return Ok(()); // Skip this window
                }
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;

                // Use ASYNCWINDOWPOS and NOACTIVATE to prevent visible shuffling
                if let Err(e) = super::super::reach::set_window_pos(
                    hwnd,
                    None,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                ) {
                    log::warn!(
                        "window {handle:?} was not moved to {x},{y} (a protected window, or the system's): {e}"
                    );
                    return Ok(()); // Continue without crashing
                }
                note_posted_move(hwnd, (x, y, width, height));
            }
        }
        Ok(())
    }

    /// Query the current invisible frame insets (left, top, right, bottom),
    /// clamped to a plausible range.
    ///
    /// Returns `None` when DWM cannot report the extended frame bounds or
    /// reports transient garbage (e.g. while a live resize is in flight), so
    /// callers can keep their last known good value instead of caching it.
    /// Frame insets go stale after DPI, style, or theme changes, so border
    /// positioning calls this instead of trusting a creation-time cache.
    pub(super) fn query_frame_insets(&self, hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
        // SAFETY: plain questions; the frame is written into a local RECT,
        // whose size the call is told.
        unsafe {
            let mut window_rect = RECT::default();
            GetWindowRect(hwnd, &mut window_rect).ok()?;

            let mut frame_rect = RECT::default();
            DwmGetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(9), // DWMWA_EXTENDED_FRAME_BOUNDS
                &mut frame_rect as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .ok()?;

            // The visible frame is always inside the window rect, and the
            // invisible DWM margins are a few pixels per side. Anything
            // outside 0..=64 is a transient artifact; reject the sample.
            let plausible = |value: i32| (0..=64).contains(&value).then_some(value);
            Some((
                plausible(frame_rect.left - window_rect.left)?,
                plausible(frame_rect.top - window_rect.top)?,
                plausible(window_rect.right - frame_rect.right)?,
                plausible(window_rect.bottom - frame_rect.bottom)?,
            ))
        }
    }

    /// Get the window frame offsets (invisible borders)
    /// Returns (left, top, right, bottom) offsets between window rect and visible rect.
    /// Uses the same plausibility clamp as `query_frame_insets`, so a transient
    /// or DPI-mixed DWM sample never shifts a tile by a huge bogus inset.
    pub(super) fn get_window_frame_offsets(&self, hwnd: HWND) -> (i32, i32, i32, i32) {
        self.query_frame_insets(hwnd).unwrap_or((0, 0, 0, 0))
    }

    /// The same for a window that is being moved frame by frame: asked of
    /// Windows once in a motion and kept for its other frames. (The frame
    /// around a window is as wide wherever the window stands; it was asked
    /// for, with two calls, for every window in every frame.) Outside a
    /// motion nothing is kept, and what is kept is let go when the motion
    /// ends and a second after it was asked at the latest.
    pub(super) fn frame_offsets_in_motion(&self, hwnd: HWND) -> (i32, i32, i32, i32) {
        if !self.insets_in_motion.get() {
            return self.get_window_frame_offsets(hwnd);
        }
        let key = hwnd.0 as isize;
        let now = Instant::now();
        if let Some((insets, asked)) = self.insets_kept.borrow().get(&key) {
            if now.saturating_duration_since(*asked) < INSETS_KEPT_FOR {
                return *insets;
            }
        }
        match self.query_frame_insets(hwnd) {
            Some(insets) => {
                self.insets_kept.borrow_mut().insert(key, (insets, now));
                insets
            }
            // (A sample that cannot be: not kept, asked again next frame.)
            None => (0, 0, 0, 0),
        }
    }

    /// Where a window that is on its way is in this frame, as it is seen
    /// (without the frame Windows keeps around it that is not): what its
    /// border and its strip of tabs go around.
    ///
    /// That is where it was asked to be when it went there. A window
    /// does not always: one that will not be as small as it was asked to
    /// be (a window that grows in from a small size has a smallest size
    /// of its own), one whose program is busy and is sent its moves by
    /// post, one of an elevated program, one gevrek maximized. The border
    /// was placed around what was asked for all the same, and stood off
    /// the window until the way was over and the window was looked at
    /// again. A window that comes in as a picture is where its picture
    /// is: where it was asked to be.
    pub(super) fn frame_in_motion(
        &self,
        handle: WindowHandle,
        asked: crate::dwm::container::Rect,
    ) -> crate::dwm::container::Rect {
        if self.stand_ins.has(handle) {
            return asked;
        }
        let hwnd = handle.to_hwnd();
        let mut outer = RECT::default();
        // SAFETY: plain questions about a window that may be gone.
        let there =
            unsafe { IsWindow(Some(hwnd)).as_bool() && GetWindowRect(hwnd, &mut outer).is_ok() };
        if !there {
            return asked;
        }
        let seen = seen_frame(
            (
                outer.left,
                outer.top,
                outer.right - outer.left,
                outer.bottom - outer.top,
            ),
            self.frame_offsets_in_motion(hwnd),
            asked,
        );
        if seen != asked {
            log::trace!(
                "window {} is at {:?} in this frame, not at {:?} as asked: what belongs to it goes around where it is",
                handle.0,
                seen,
                asked
            );
        }
        seen
    }

    /// Move and resize window in one operation (more efficient)
    /// Accounts for Windows' invisible window borders to ensure pixel-perfect positioning
    ///
    /// A window gevrek maximized stays as it is: the place is where it
    /// goes back to.
    pub fn move_and_resize_window(
        &self,
        handle: WindowHandle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<()> {
        if self.keep_for_later(
            handle,
            crate::dwm::container::Rect::new(x, y, width, height),
        ) {
            return Ok(());
        }
        self.move_and_resize_now(handle, x, y, width, height)
    }

    /// As `move_and_resize_window`, of whatever window it is.
    pub(super) fn move_and_resize_now(
        &self,
        handle: WindowHandle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // Get window frame offsets to account for invisible borders
                let (left_offset, top_offset, right_offset, bottom_offset) =
                    self.get_window_frame_offsets(hwnd);

                // Adjust position and size to account for invisible borders
                // We want the VISIBLE window to be at (x, y) with size (width, height)
                // So we need to offset the window position by the invisible border size
                let adjusted_x = x - left_offset;
                let adjusted_y = y - top_offset;
                let adjusted_width = width + left_offset + right_offset;
                let adjusted_height = height + top_offset + bottom_offset;

                log::trace!("SetWindowPos: hwnd={:?}, requested=({},{} {}x{}), offsets=({},{},{},{}), adjusted=({},{} {}x{})",
                    hwnd, x, y, width, height,
                    left_offset, top_offset, right_offset, bottom_offset,
                    adjusted_x, adjusted_y, adjusted_width, adjusted_height);

                // Use NOACTIVATE to prevent visible shuffling
                // Removed SWP_ASYNCWINDOWPOS to ensure synchronous positioning
                let flags = nonblocking_swp(hwnd, SWP_NOZORDER | SWP_NOACTIVATE);
                if let Err(e) = super::super::reach::set_window_pos(
                    hwnd,
                    None,
                    adjusted_x,
                    adjusted_y,
                    adjusted_width,
                    adjusted_height,
                    flags,
                ) {
                    log::warn!(
                        "window {handle:?} was not put at {x},{y} {width}x{height} (a protected window, or the system's): {e}"
                    );
                    return Ok(()); // Continue without crashing
                }
                if flags.contains(SWP_ASYNCWINDOWPOS) {
                    note_posted_move(
                        hwnd,
                        (adjusted_x, adjusted_y, adjusted_width, adjusted_height),
                    );
                }
                self.note_placed(
                    handle,
                    crate::dwm::container::Rect::new(x, y, width, height),
                );
                log::trace!("SetWindowPos succeeded for hwnd={:?}", hwnd);
            } else {
                log::debug!("window {handle:?} is gone: it is not placed");
            }
        }
        Ok(())
    }

    /// Batch move and resize multiple windows in a single operation
    ///
    /// Uses BeginDeferWindowPos/DeferWindowPos/EndDeferWindowPos for
    /// flicker-free, atomic window positioning. If any deferred call fails,
    /// the system has already freed the HDWP, so continuing with it would
    /// make `EndDeferWindowPos` fail and move nothing at all. In that case
    /// every window is positioned on its own with an async `SetWindowPos`,
    /// skipping only the window that failed.
    pub fn batch_move_resize(
        &self,
        operations: &[(WindowHandle, crate::dwm::container::Rect)],
    ) -> Result<()> {
        if operations.is_empty() {
            return Ok(());
        }

        // Target outer rectangles (visible rect plus the invisible frame).
        let targets: Vec<(WindowHandle, HWND, i32, i32, i32, i32)> = operations
            .iter()
            .filter_map(|(handle, rect)| {
                let hwnd = handle.to_hwnd();
                // SAFETY: a plain question about a window that may be gone.
                if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                    return None;
                }
                // (A window gevrek maximized is moved into its room and
                // by nothing else: not by a motion that was on its way
                // when it was maximized, not out of sight with its
                // workspace.)
                if !self.may_be_moved(*handle, rect) {
                    return None;
                }
                let (left, top, right, bottom) = self.frame_offsets_in_motion(hwnd);
                Some((
                    *handle,
                    hwnd,
                    rect.x - left,
                    rect.y - top,
                    rect.width + left + right,
                    rect.height + top + bottom,
                ))
            })
            .collect();
        if targets.is_empty() {
            return Ok(());
        }

        // EndDeferWindowPos waits for every window in the batch; one hung app
        // would freeze the whole layout. Hung windows get a posted, async
        // move instead and land in place once they recover.
        // (And a window that was sent a move by post before, which it may
        // not have carried out yet, is sent this one by post as well: see
        // `move_must_be_posted`.)
        // (The windows of elevated programs first, all of them in one
        // question to the helper.)
        let (helpers, targets): (Vec<_>, Vec<_>) = targets
            .into_iter()
            .partition(|target| super::super::reach::by_helper(target.1));
        if !helpers.is_empty() {
            let places: Vec<_> = helpers
                .iter()
                .map(|(_, hwnd, x, y, width, height)| (*hwnd, *x, *y, *width, *height))
                .collect();
            if let Err(error) = super::super::reach::place_many_by_helper(
                &places,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            ) {
                log::trace!(
                    "the helper placed not all of {} windows: {error}",
                    places.len()
                );
            }
        }
        let (hung, targets): (Vec<_>, Vec<_>) = targets
            .into_iter()
            .partition(|target| move_must_be_posted(target.1));
        for (handle, hwnd, x, y, width, height) in &hung {
            log::trace!(
                "Window {} is not responding; positioning it asynchronously",
                handle.0
            );
            // SAFETY: the window may be gone, or another program's: Windows
            // refuses each of these for a handle that names none, and nothing
            // is read or written through the handle here.
            let posted = unsafe {
                super::super::reach::set_window_pos(
                    *hwnd,
                    None,
                    *x,
                    *y,
                    *width,
                    *height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                )
            };
            if posted.is_ok() {
                note_posted_move(*hwnd, (*x, *y, *width, *height));
            }
        }
        if targets.is_empty() {
            return Ok(());
        }

        let skip = match move_together_in_time(&targets) {
            Ok(()) => {
                log::trace!("Batch positioned {} windows", targets.len());
                return Ok(());
            }
            Err(failed) => failed,
        };

        let mut positioned = 0;
        for (index, (handle, hwnd, x, y, width, height)) in targets.iter().enumerate() {
            if Some(index) == skip {
                continue;
            }
            // Async, so one hung window cannot block the rest of the layout.
            // SAFETY: the window may be gone, or another program's: Windows
            // refuses each of these for a handle that names none, and nothing
            // is read or written through the handle here.
            match unsafe {
                super::super::reach::set_window_pos(
                    *hwnd,
                    None,
                    *x,
                    *y,
                    *width,
                    *height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                )
            } {
                Ok(()) => {
                    positioned += 1;
                    note_posted_move(*hwnd, (*x, *y, *width, *height));
                }
                Err(error) => log::warn!("SetWindowPos failed for window {}: {}", handle.0, error),
            }
        }
        log::debug!(
            "Positioned {} of {} windows individually after a deferred batch failed",
            positioned,
            targets.len()
        );
        Ok(())
    }

    /// The borders that only move, each to its place behind its window,
    /// in one go. `false` where that could not be done (nothing was moved
    /// then, or not all of them: whoever asks places each by itself).
    pub(super) fn move_borders_together(borders: &[(WindowHandle, HWND, HWND, i32, i32)]) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{
            BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos,
        };
        // SAFETY: the windows are this thread's own borders, each put
        // behind the window it is around.
        unsafe {
            let Ok(mut batch) = BeginDeferWindowPos(borders.len() as i32) else {
                return false;
            };
            for (_, border, target, x, y) in borders {
                match DeferWindowPos(
                    batch,
                    *border,
                    Some(*target),
                    *x,
                    *y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE,
                ) {
                    Ok(next) => batch = next,
                    // (The batch is gone with the call that failed.)
                    Err(_) => return false,
                }
            }
            EndDeferWindowPos(batch).is_ok()
        }
    }

    /// Applies `targets` as one deferred batch. On failure returns the index
    /// of the window whose `DeferWindowPos` failed (`None` if the batch
    /// itself could not be started or committed).
    pub(super) fn defer_window_positions(
        targets: &[(WindowHandle, HWND, i32, i32, i32, i32)],
    ) -> std::result::Result<(), Option<usize>> {
        use windows::Win32::UI::WindowsAndMessaging::{
            BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos,
        };

        // SAFETY: the batch is Windows' own: ended once where every step
        // took, and gone by itself with the step that failed (it is not ended
        // then). A window that is gone fails its step.
        unsafe {
            let mut hdwp = BeginDeferWindowPos(targets.len() as i32).map_err(|error| {
                log::warn!("BeginDeferWindowPos failed: {}", error);
                None
            })?;
            for (index, (handle, hwnd, x, y, width, height)) in targets.iter().enumerate() {
                hdwp = DeferWindowPos(
                    hdwp,
                    *hwnd,
                    None, // No z-order change
                    *x,
                    *y,
                    *width,
                    *height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .map_err(|error| {
                    log::warn!(
                        "DeferWindowPos failed for window {}: {}; falling back to per-window positioning",
                        handle.0,
                        error
                    );
                    Some(index)
                })?;
            }
            EndDeferWindowPos(hdwp).map_err(|error| {
                log::warn!("EndDeferWindowPos failed: {}", error);
                None
            })
        }
    }

    pub fn get_window_position(&self, handle: WindowHandle) -> Result<(i32, i32)> {
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                let (left_offset, top_offset, _, _) = self.get_window_frame_offsets(hwnd);
                Ok((rect.left + left_offset, rect.top + top_offset))
            } else {
                Err(anyhow::anyhow!("Invalid window handle"))
            }
        }
    }

    pub fn get_window_size(&self, handle: WindowHandle) -> Result<(i32, i32)> {
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                let (left_offset, top_offset, right_offset, bottom_offset) =
                    self.get_window_frame_offsets(hwnd);
                Ok((
                    (rect.right - rect.left - left_offset - right_offset).max(0),
                    (rect.bottom - rect.top - top_offset - bottom_offset).max(0),
                ))
            } else {
                Err(anyhow::anyhow!("Invalid window handle"))
            }
        }
    }

    ///
    /// One that is given another size as a picture of itself is where it is
    /// bound for: where it is unseen meanwhile is nobody's business.
    pub fn get_window_rect(&self, handle: WindowHandle) -> Result<crate::dwm::container::Rect> {
        if let Some(place) = self.stand_ins.settles(handle) {
            if self.window_exists(handle) {
                return Ok(place);
            }
        }
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect)?;
                let (left_offset, top_offset, right_offset, bottom_offset) =
                    self.get_window_frame_offsets(hwnd);
                Ok(crate::dwm::container::Rect::new(
                    rect.left + left_offset,
                    rect.top + top_offset,
                    (rect.right - rect.left - left_offset - right_offset).max(0),
                    (rect.bottom - rect.top - top_offset - bottom_offset).max(0),
                ))
            } else {
                Err(anyhow::anyhow!("Invalid window handle"))
            }
        }
    }
}
