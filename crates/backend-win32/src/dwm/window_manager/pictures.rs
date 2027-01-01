//! Pictures that stand in for windows on their way.

use super::*;

impl WindowManager {
    /// Where a window's border goes: around the window, or around its
    /// picture while that stands in for it (the window is unseen then, and
    /// may be elsewhere). `outer` and `insets` are the window's own.
    pub(super) fn border_rect_now(
        &self,
        handle: WindowHandle,
        outer: (i32, i32, i32, i32),
        insets: (i32, i32, i32, i32),
        border_width: i32,
        border_offset: i32,
    ) -> (i32, i32, i32, i32) {
        match self.stand_ins.rect(handle) {
            Some(seen) => border_rect_around_frame(
                (seen.x, seen.y, seen.width, seen.height),
                border_width,
                border_offset,
            ),
            None => border_rect_for_window(outer, insets, border_width, border_offset),
        }
    }

    /// Whether a window that is given another size goes there as a picture
    /// of itself. Not one that only moves (that costs its program
    /// nothing), nor one that is not seen, not drawn yet, held by the
    /// mouse, fills its display (a game), or goes to another display (its
    /// picture would be seen on both, and its program told of two scales).
    pub(super) fn resizes_as_picture(
        &self,
        handle: WindowHandle,
        start: crate::dwm::container::Rect,
        target: crate::dwm::container::Rect,
    ) -> bool {
        if !resizing_as_pictures()
            || (start.width, start.height) == (target.width, target.height)
            || self.first_paint.contains_key(&handle)
            || self.going_out.leaving.contains_key(&handle)
            || self.animation_scheduler.is_close_pending(handle)
            || self.window_alphas.get(&handle) == Some(&0)
        {
            return false;
        }
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone; what is
        // answered is written into places of ours, of the size told.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || IsZoomed(hwnd).as_bool()
                || move_must_be_posted(hwnd)
            {
                return false;
            }
            // (Made see-through by its program: it cannot be made unseen.)
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            if ex_style & WS_EX_LAYERED.0 as i32 != 0
                && !self.gevrek_layered_windows.contains(&handle)
            {
                return false;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut _ as *mut _,
                std::mem::size_of::<u32>() as u32,
            );
            let mut held = windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO {
                cbSize: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::GUITHREADINFO>(
                ) as u32,
                ..Default::default()
            };
            let thread = GetWindowThreadProcessId(hwnd, None);
            let in_hand =
                windows::Win32::UI::WindowsAndMessaging::GetGUIThreadInfo(thread, &mut held)
                    .is_ok()
                    && held.hwndMoveSize == hwnd;
            if cloaked != 0 || in_hand {
                return false;
            }
        }
        on_one_display(start, target)
    }

    /// Give these windows, each `(window, from, to)`, their new sizes as
    /// pictures of themselves that are uncovered or covered
    /// (`stand_in`). Returns those that have to go there themselves.
    pub(super) fn resize_as_pictures(
        &mut self,
        windows: Vec<Resized>,
        scope: TransitionScope,
    ) -> Vec<Resized> {
        let mut themselves = Vec::new();
        let mut pictured = Vec::new();
        for (handle, start, target) in windows {
            let hwnd = handle.to_hwnd();
            let alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
            // The picture first, then the window unseen: what is seen is
            // never nothing.
            let opened = self
                .seen_part(hwnd)
                .is_some_and(|part| self.stand_ins.open(handle, hwnd, alpha, start, part));
            if !opened {
                themselves.push((handle, start, target));
                continue;
            }
            if self.apply_window_alpha(handle, 0).is_err() {
                self.stand_ins.take(handle);
                themselves.push((handle, start, target));
                continue;
            }
            self.window_alphas.insert(handle, alpha);
            self.stand_ins.cut_until(handle, target);
            pictured.push((handle, start, target));
        }
        let held: Vec<_> = pictured
            .iter()
            .map(|(handle, start, target)| {
                (*handle, super::super::stand_in::hold_for(*start, *target))
            })
            .collect();
        if let Err(error) = self.batch_move_resize(&held) {
            log::debug!("Windows not sized behind their pictures: {error}");
        }
        // (The programs have laid their windows out by now, which may have
        // taken them a while: the way begins here, not before.)
        let now = Instant::now();
        for (handle, start, target) in pictured {
            if let Some(part) = self.seen_part(handle.to_hwnd()) {
                self.stand_ins.place(handle, start, part);
            }
            if !self
                .animation_scheduler
                .schedule_rect(handle, start, target, scope, now)
            {
                self.end_stand_in(handle);
            }
        }
        themselves
    }

    /// What is seen of a window (it without its invisible frame), in the
    /// window's own coordinates: the part of it a picture of it shows.
    pub(super) fn seen_part(&self, hwnd: HWND) -> Option<RECT> {
        let mut outer = RECT::default();
        // SAFETY: a plain question about a window that may be gone.
        unsafe { GetWindowRect(hwnd, &mut outer) }.ok()?;
        let (left, top, right, bottom) = self.get_window_frame_offsets(hwnd);
        let width = outer.right - outer.left;
        let height = outer.bottom - outer.top;
        (width - left - right > 0 && height - top - bottom > 0).then_some(RECT {
            left,
            top,
            right: width - right,
            bottom: height - bottom,
        })
    }

    /// Slide a window with its workspace as a picture of itself, from
    /// `from` to `to`: the window is unseen meanwhile, at `stays_at`
    /// (where it is, if none is given), and only its picture moves.
    /// `false` where that cannot be done: the caller moves the window
    /// itself, as before.
    pub(super) fn slide_as_picture(
        &mut self,
        handle: WindowHandle,
        from: crate::dwm::container::Rect,
        to: crate::dwm::container::Rect,
        stays_at: Option<crate::dwm::container::Rect>,
        now: Instant,
    ) -> bool {
        self.end_stand_in(handle);
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let (exists, ex_style) = unsafe {
            (
                IsWindow(Some(hwnd)).as_bool(),
                GetWindowLongW(hwnd, GWL_EXSTYLE),
            )
        };
        if !exists || is_hung(hwnd) {
            return false;
        }
        // A window its program makes see-through itself cannot be made
        // unseen without spoiling it (`set_window_alpha`).
        let layered = ex_style & WS_EX_LAYERED.0 as i32 != 0;
        if layered && !self.gevrek_layered_windows.contains(&handle) {
            return false;
        }
        let alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
        if alpha == 0 {
            return false;
        }
        if let Some(at) = stays_at {
            if self.batch_move_resize(&[(handle, at)]).is_err() {
                return false;
            }
        }
        let Some(part) = self.seen_part(hwnd) else {
            return false;
        };
        // The picture first, then the window unseen: what is seen never
        // shows nothing where the window was.
        if !self.stand_ins.open(handle, hwnd, alpha, from, part) {
            return false;
        }
        if self.apply_window_alpha(handle, 0).is_err() {
            self.stand_ins.take(handle);
            return false;
        }
        self.window_alphas.insert(handle, alpha);
        let _ =
            self.update_border_position_explicit(handle, from.x, from.y, from.width, from.height);
        if !self.animation_scheduler.schedule_rect(
            handle,
            from,
            to,
            TransitionScope::Workspace,
            now,
        ) {
            self.end_stand_in(handle);
            return false;
        }
        true
    }

    /// The shadow and glow of a window are left out while it slides with
    /// its workspace, where the configuration says so.
    pub(super) fn rest_effects(&mut self, handle: WindowHandle) {
        if !self
            .animation_scheduler
            .profile()
            .workspace_slides_without_shadows
        {
            return;
        }
        self.effects_resting.insert(handle);
        self.auras.borrow().set_visible(handle.to_hwnd(), false);
    }

    /// The windows that have arrived (or are gone) have their shadow and
    /// glow again.
    pub(super) fn settle_resting_effects(&mut self) {
        if self.effects_resting.is_empty() {
            return;
        }
        let arrived: Vec<WindowHandle> = self
            .effects_resting
            .iter()
            .copied()
            .filter(|handle| {
                self.animation_scheduler.rect_target(*handle).is_none()
                    && !self.going_out.leaving.contains_key(handle)
                    && !self.overview_holds(*handle)
            })
            .collect();
        for handle in arrived {
            self.effects_resting.remove(&handle);
            let _ = self.update_border_position(handle);
        }
    }

    /// Bring a window in from `start` to `target` as a picture of itself
    /// (`stand_in`): the window is put at `target` at once, unseen, and
    /// only the picture moves. `false` where that cannot be done (the
    /// caller moves the window itself, as before).
    pub(super) fn enter_by_stand_in(
        &mut self,
        handle: WindowHandle,
        start: crate::dwm::container::Rect,
        target: crate::dwm::container::Rect,
        duration_ms: u32,
    ) -> bool {
        self.end_stand_in(handle);
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let (exists, ex_style) = unsafe {
            (
                IsWindow(Some(hwnd)).as_bool(),
                GetWindowLongW(hwnd, GWL_EXSTYLE),
            )
        };
        if !exists || is_hung(hwnd) || !self.animation_scheduler.moves(TransitionScope::Explicit) {
            return false;
        }
        // A window its program makes see-through itself cannot be made
        // unseen without spoiling it (`set_window_alpha`).
        let layered = ex_style & WS_EX_LAYERED.0 as i32 != 0;
        if layered && !self.gevrek_layered_windows.contains(&handle) {
            return false;
        }
        let alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
        if alpha == 0 {
            return false;
        }
        let Some(part) = self.seen_part(hwnd) else {
            return false;
        };
        // The picture first, then the window unseen, then the window in
        // its place: what is seen never shows the window jump, nor nothing.
        if !self.stand_ins.open(handle, hwnd, alpha, start, part) {
            return false;
        }
        if self.apply_window_alpha(handle, 0).is_err() {
            self.stand_ins.take(handle);
            return false;
        }
        self.window_alphas.insert(handle, alpha);
        if self.batch_move_resize(&[(handle, target)]).is_err() {
            self.end_stand_in(handle);
            return false;
        }
        if let Some(part) = self.seen_part(hwnd) {
            self.stand_ins.place(handle, start, part);
        }
        let _ = self.update_border_position_explicit(
            handle,
            start.x,
            start.y,
            start.width,
            start.height,
        );
        // (Its program has laid the window out by now, which may have taken
        // it a while: the way in begins here. Counted from before, much of
        // it was over, or all, by the time the first of it was seen.)
        let now = Instant::now();
        if !self
            .animation_scheduler
            .schedule_explicit_rect(handle, start, target, duration_ms, now)
        {
            self.end_stand_in(handle);
            return false;
        }
        log::debug!("Window {} comes in as a picture of itself", handle.0);
        true
    }

    /// A window that came in as a picture of itself is seen again, where
    /// it is (where its movement was to end), and its picture goes.
    pub(super) fn end_stand_in(&mut self, handle: WindowHandle) {
        self.pictures_going.remove(&handle);
        let settles = self.stand_ins.settles(handle);
        let Some(alpha) = self.stand_ins.take(handle) else {
            return;
        };
        // (Its movement was the picture's: the window is already there,
        // or goes there now, behind the picture's last moment.)
        self.animation_scheduler.cancel_rect(handle);
        self.space_landing.remove(&handle);
        // One that was shown for its picture alone is hidden again, and is
        // as solid as it was once it is.
        if self.shown_for_pictures.remove(&handle) {
            super::super::hidden_journal::record_hidden(handle, false);
            super::super::reach::show_window_async(handle.to_hwnd(), SW_HIDE);
            self.solid_later
                .insert(handle, (alpha, Instant::now() + HIDDEN_AT_THE_LATEST));
            self.window_alphas.insert(handle, alpha);
            return;
        }
        if let Some(place) = settles {
            let there = self.get_window_rect(handle).is_ok_and(|now| now == place);
            if !there && self.window_exists(handle) {
                if let Err(error) = self.batch_move_resize(&[(handle, place)]) {
                    log::debug!("Window {} not sized at the end: {error}", handle.0);
                }
            }
        }
        self.cut_before_it_is_seen(handle);
        if let Err(error) = self.apply_window_alpha(handle, alpha) {
            log::debug!(
                "Window {} not seen again after coming in: {error}",
                handle.0
            );
        }
        // (A program may not take the size it is given: the border goes
        // around the window it is, now, however lately it was placed.)
        match self.get_window_rect(handle) {
            Ok(seen) if settles.is_some() => {
                let _ = self.update_border_position_explicit(
                    handle,
                    seen.x,
                    seen.y,
                    seen.width,
                    seen.height,
                );
            }
            _ => {
                let _ = self.update_border_position(handle);
            }
        }
    }

    /// The pictures of the windows that are coming in: put away, once
    /// their movement is over or their window is gone, hidden or
    /// minimised.
    pub(super) fn settle_stand_ins(&mut self) {
        self.stand_ins.sweep();
        for handle in self.stand_ins.handles() {
            let hwnd = handle.to_hwnd();
            // SAFETY: plain questions about a window that may be gone.
            // (One that gevrek has asked to be shown and that is not there
            // yet is as good as shown: it is shown by a message it answers
            // when it gets to it. Taken as hidden, a window that came in
            // with its workspace lost its picture at the first step, and
            // was there all at once instead of coming in.)
            let shown = unsafe {
                IsWindow(Some(hwnd)).as_bool()
                    && (IsWindowVisible(hwnd).as_bool()
                        || self.coming_into_sight.contains(&handle)
                        || self.shown_for_pictures.contains(&handle))
                    && !IsIconic(hwnd).as_bool()
            };
            // A window that went out with its workspace as a picture is
            // hidden a moment after its picture has gone aside, and by a
            // message it answers when it gets to it. Seen again before
            // that, it would flash where it was: its picture stays until
            // it is hidden (and no longer than a moment, should it never
            // be).
            if shown
                && self
                    .pictures_going
                    .get(&handle)
                    .is_some_and(|latest| Instant::now() < *latest)
            {
                continue;
            }
            // (The pictures of an overview stay while it is shown.)
            if shown && self.overview_holds(handle) {
                continue;
            }
            if !shown || self.animation_scheduler.rect_target(handle).is_none() {
                self.end_stand_in(handle);
            }
        }
    }
}
