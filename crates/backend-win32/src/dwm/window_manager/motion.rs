//! Windows on their way: what moves, and a step of it.

use super::*;

impl WindowManager {
    /// Schedule a set of layout rectangles through the shared runtime
    /// animation profile. Disabled scopes are applied atomically immediately.
    ///
    /// A window gevrek maximized stays as it is: its rectangle is where
    /// it goes back to.
    pub fn apply_animated_rectangles(
        &mut self,
        operations: &[(WindowHandle, crate::dwm::container::Rect)],
        scope: TransitionScope,
    ) -> Result<()> {
        match self.without_filled(operations) {
            Some(rest) => self.animate_rectangles(&rest, scope),
            None => self.animate_rectangles(operations, scope),
        }
    }

    /// As `apply_animated_rectangles`, of whatever windows they are.
    pub(super) fn animate_rectangles(
        &mut self,
        operations: &[(WindowHandle, crate::dwm::container::Rect)],
        scope: TransitionScope,
    ) -> Result<()> {
        if operations.is_empty() {
            return Ok(());
        }
        // (Windows are laid out anew: an overview of them is over. One that
        // stays is not over for those of another display.)
        if !self.space_rests_far() || operations.iter().any(|(one, _)| self.overview_holds(*one)) {
            self.close_window_overview(OverviewEnd::Away);
        }
        // (A window that is hidden belongs where it is laid out.)
        for (handle, target) in operations {
            self.note_placed(*handle, *target);
        }

        let now = Instant::now();
        // A window coming in as a picture of itself: the window goes to
        // its new place at once (it is unseen), and the picture turns
        // there from where it is. A place it is already bound for is no
        // news (a layout pass while it comes in).
        let mut operations = operations.to_vec();
        let pictured: Vec<(WindowHandle, crate::dwm::container::Rect)> = operations
            .iter()
            .filter(|(handle, _)| self.stand_ins.has(*handle))
            .copied()
            .collect();
        operations.retain(|(handle, _)| !self.stand_ins.has(*handle));
        for (handle, target) in pictured {
            // (On its way from an overview of a space: the window goes to
            // its place, and the picture keeps to its way, which ends
            // there, or out of view where the window only waits.)
            if self.space_landing.contains(&handle) {
                let _ = self.batch_move_resize(&[(handle, target)]);
                if let (Some(now), Some(part)) = (
                    self.stand_ins.rect(handle),
                    self.seen_part(handle.to_hwnd()),
                ) {
                    self.stand_ins.place(handle, now, part);
                }
                continue;
            }
            if self.animation_scheduler.rect_target(handle) == Some(target) {
                continue;
            }
            let start = self.stand_ins.rect(handle).unwrap_or(target);
            // (One whose picture is cut stays large enough for it.)
            let cut = self.stand_ins.is_cut(handle);
            let place = if cut && on_one_display(start, target) {
                super::super::stand_in::hold_for(start, target)
            } else {
                target
            };
            if cut {
                self.stand_ins.cut_until(handle, target);
            }
            let _ = self.batch_move_resize(&[(handle, place)]);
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
        let operations = operations.as_slice();
        if operations.is_empty() {
            return Ok(());
        }
        if !self.animation_scheduler.scope_enabled(scope) {
            self.batch_move_resize(operations)?;
            for (handle, rect) in operations {
                let _ = self.update_border_position_explicit(
                    *handle,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                );
            }
            return Ok(());
        }

        let candidates = operations
            .iter()
            .map(|(handle, target)| {
                (
                    *handle,
                    self.get_window_rect(*handle).unwrap_or(*target),
                    *target,
                )
            })
            .collect::<Vec<_>>();
        let candidates =
            if scope == TransitionScope::Layout && self.animation_scheduler.moves(scope) {
                let (resized, mut moved): (Vec<_>, Vec<_>) =
                    candidates.into_iter().partition(|(handle, start, target)| {
                        self.resizes_as_picture(*handle, *start, *target)
                    });
                moved.extend(self.resize_as_pictures(resized, scope));
                moved
            } else {
                candidates
            };
        // (After the windows that were sized: all set out together.)
        let now = Instant::now();
        let mut immediate = Vec::new();
        for (handle, start, target) in candidates {
            if !self
                .animation_scheduler
                .schedule_rect(handle, start, target, scope, now)
            {
                immediate.push((handle, target));
            }
        }

        if !immediate.is_empty() {
            self.batch_move_resize(&immediate)?;
            for (handle, rect) in &immediate {
                let _ = self.update_border_position_explicit(
                    *handle,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                );
            }
        }
        Ok(())
    }

    /// Place an incoming workspace just outside its monitor, then animate it
    /// into the layout rectangles already calculated for that workspace.
    ///
    /// The windows are real windows on Windows, seen wherever they are: a
    /// workspace that came in from the side would be seen crossing the
    /// display that lies on that side. So it comes from a side where no
    /// other display is (`slide_clear_of_displays`): from the side asked
    /// for where that is free, else from the other side, from below or
    /// from above; with a display on every side it does not slide.
    pub fn begin_workspace_transition(
        &mut self,
        operations: &[(WindowHandle, crate::dwm::container::Rect)],
        offset_x: i32,
        offset_y: i32,
    ) -> Result<bool> {
        // The old workspace's windows, kept shown until now
        // (`workspace_gives_way`): those that come back in at once are no
        // longer going.
        self.going_out.expected = false;
        // (A window that is minimized comes nowhere and is moved by
        // nothing: see `hide_window`. Nor does one gevrek maximized: it
        // is shown where it fills its room, and its place in the layout
        // is where it goes back to.)
        let coming: Vec<(WindowHandle, crate::dwm::container::Rect)> = operations
            .iter()
            .copied()
            .filter(|(handle, place)| !self.keep_for_later(*handle, *place))
            // SAFETY: a plain question about a window that may be gone.
            .filter(|(handle, _)| !unsafe { IsIconic(handle.to_hwnd()) }.as_bool())
            .collect();
        let operations = coming.as_slice();
        // (A window still coming in is moved as a workspace's window now.)
        let taken_over: Vec<WindowHandle> = operations
            .iter()
            .chain(self.going_out.waiting.iter())
            .map(|(handle, _)| *handle)
            .collect();
        for handle in taken_over {
            self.end_stand_in(handle);
        }
        let waiting: Vec<(WindowHandle, crate::dwm::container::Rect)> =
            std::mem::take(&mut self.going_out.waiting)
                .into_iter()
                .filter(|(handle, _)| !operations.iter().any(|(coming, _)| coming == handle))
                .collect();
        let hide_at_once =
            |manager: &mut Self, windows: &[(WindowHandle, crate::dwm::container::Rect)]| {
                for (handle, _) in windows {
                    // (A plain call on a window that may be gone.)
                    super::super::reach::show_window_async(handle.to_hwnd(), SW_HIDE);
                    manager.going_out.leaving.remove(handle);
                }
            };
        // (With motion reduced the windows are put in their places at once:
        // nothing may be moved aside first that is then not brought in.)
        //
        // The old one's windows stay where they are a moment longer, and
        // are hidden when the new one's are there (`finish_going_out`).
        // Hidden at once, they were gone before the others were drawn
        // (every window is hidden and shown by its own program, when it
        // gets to it), and the bare desktop was seen between the two.
        if !self.animation_scheduler.moves(TransitionScope::Workspace) {
            let until = Instant::now() + HELD_FOR_THE_NEXT;
            for (handle, home) in waiting {
                self.going_out.leaving.insert(handle, (home, None, until));
            }
            return Ok(false);
        }
        let displays: Vec<(i32, i32, i32, i32)> = crate::dwm::monitor::all_displays()
            .into_iter()
            .map(|(_, info)| (info.x, info.y, info.width, info.height))
            .collect();
        let targets: Vec<(i32, i32, i32, i32)> = operations
            .iter()
            .map(|(_, rect)| (rect.x, rect.y, rect.width, rect.height))
            .collect();
        let homes: Vec<(i32, i32, i32, i32)> = waiting
            .iter()
            .map(|(_, rect)| (rect.x, rect.y, rect.width, rect.height))
            .collect();
        let ways = workspace_ways(
            self.animation_scheduler.profile().workspace_style,
            &displays,
            &targets,
            &homes,
            (offset_x, offset_y),
        );
        let now = Instant::now();
        let until = now
            + Duration::from_millis(
                u64::from(
                    self.animation_scheduler
                        .profile()
                        .workspace
                        .duration_ms
                        .max(16),
                ) + 60,
            );
        let pictures = self
            .animation_scheduler
            .profile()
            .workspace_slides_as_pictures;

        // The old one's windows go: aside, or fainter, and are hidden
        // when they have gone (`finish_going_out`).
        let mut went = false;
        for (handle, home) in &waiting {
            let going = if ways.fade {
                let alpha = self.window_alphas.get(handle).copied().unwrap_or(255);
                self.animation_scheduler
                    .schedule_workspace_opacity(*handle, alpha, 0, now)
                    .then_some(Some(alpha))
            } else {
                match ways.go {
                    Some((x, y)) => {
                        let away = crate::dwm::container::Rect::new(
                            home.x + x,
                            home.y + y,
                            home.width,
                            home.height,
                        );
                        // As a picture of itself where that is asked for
                        // and can be had; else the window itself is moved.
                        let pictured =
                            pictures && self.slide_as_picture(*handle, *home, away, None, now);
                        if pictured {
                            self.pictures_going
                                .insert(*handle, until + Duration::from_millis(1500));
                        }
                        let moves = pictured
                            || self.animation_scheduler.schedule_rect(
                                *handle,
                                *home,
                                away,
                                TransitionScope::Workspace,
                                now,
                            );
                        if moves {
                            self.rest_effects(*handle);
                        }
                        moves.then_some(None)
                    }
                    None => None,
                }
            };
            match going {
                Some(alpha) => {
                    self.going_out
                        .leaving
                        .insert(*handle, (*home, alpha, until));
                    went = true;
                }
                None => hide_at_once(self, &[(*handle, *home)]),
            }
        }

        // The new one's windows appear where they belong, from nothing.
        if ways.fade {
            let mut came = false;
            for (handle, _) in operations {
                let alpha = self.window_alphas.get(handle).copied().unwrap_or(255);
                if alpha == 0 {
                    continue;
                }
                self.set_window_alpha(*handle, 0)?;
                came |= self
                    .animation_scheduler
                    .schedule_workspace_opacity(*handle, 0, alpha, now);
            }
            return Ok(came || went);
        }
        let Some((offset_x, offset_y)) = ways.come else {
            return Ok(went);
        };
        let starts = operations
            .iter()
            .map(|(handle, target)| {
                (
                    *handle,
                    crate::dwm::container::Rect::new(
                        target.x + offset_x,
                        target.y + offset_y,
                        target.width,
                        target.height,
                    ),
                )
            })
            .collect::<Vec<_>>();
        // As pictures of themselves where that is asked for and can be
        // had: such a window is in its place from the start, unseen, and
        // its picture comes in. The others are moved themselves.
        let mut moved: Vec<(
            WindowHandle,
            crate::dwm::container::Rect,
            crate::dwm::container::Rect,
        )> = Vec::new();
        for ((handle, start), (_, target)) in starts.iter().zip(operations.iter()) {
            if pictures && self.slide_as_picture(*handle, *start, *target, Some(*target), now) {
                self.rest_effects(*handle);
                continue;
            }
            moved.push((*handle, *start, *target));
        }
        let starts: Vec<(WindowHandle, crate::dwm::container::Rect)> = moved
            .iter()
            .map(|(handle, start, _)| (*handle, *start))
            .collect();
        self.batch_move_resize(&starts)?;
        for (handle, start) in &starts {
            let _ = self.update_border_position_explicit(
                *handle,
                start.x,
                start.y,
                start.width,
                start.height,
            );
        }
        for (handle, start, target) in &moved {
            self.animation_scheduler.schedule_rect(
                *handle,
                *start,
                *target,
                TransitionScope::Workspace,
                now,
            );
            self.rest_effects(*handle);
        }
        Ok(true)
    }

    /// Animate a newly managed window using the configured window channel.
    pub fn start_configured_window_enter(&mut self, handle: WindowHandle) -> Result<bool> {
        if self.animation_scheduler.is_close_pending(handle) {
            return Ok(false);
        }
        if !self
            .animation_scheduler
            .scope_enabled(TransitionScope::Explicit)
        {
            return Ok(false);
        }
        let style = self.animation_scheduler.profile().window_enter_style;
        if style == WindowTransitionStyle::None {
            return Ok(false);
        }
        // Sliding and growing are movement; fading in is not.
        if style != WindowTransitionStyle::Fade
            && !self.animation_scheduler.moves(TransitionScope::Explicit)
        {
            return Ok(false);
        }

        // A new window usually has a layout transition in flight (adoption
        // just tiled it). The entrance replaces that transition, so it must
        // end where the layout puts the window, not where the window is now;
        // otherwise new windows never reach their tile.
        let target = match self.animation_scheduler.rect_target(handle) {
            Some(target) => target,
            None => self.get_window_rect(handle)?,
        };
        let now = Instant::now();
        match style {
            WindowTransitionStyle::None => Ok(false),
            WindowTransitionStyle::Fade => {
                self.end_stand_in(handle);
                let target_alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
                if target_alpha == 0 {
                    return Ok(false);
                }
                self.set_window_alpha(handle, 0)?;
                Ok(self
                    .animation_scheduler
                    .schedule_opacity(handle, 0, target_alpha, 0, now))
            }
            WindowTransitionStyle::Slide => {
                let start = animation_styles::offset_rect(target, -target.width / 3, 0);
                if self.enter_by_stand_in(handle, start, target, 0) {
                    return Ok(true);
                }
                self.batch_move_resize(&[(handle, start)])?;
                let _ = self.update_border_position_explicit(
                    handle,
                    start.x,
                    start.y,
                    start.width,
                    start.height,
                );
                Ok(self
                    .animation_scheduler
                    .schedule_explicit_rect(handle, start, target, 0, now))
            }
            WindowTransitionStyle::Scale => {
                let start = animation_styles::centered_scaled_rect(target, 20);
                if self.enter_by_stand_in(handle, start, target, 0) {
                    return Ok(true);
                }
                self.batch_move_resize(&[(handle, start)])?;
                let _ = self.update_border_position_explicit(
                    handle,
                    start.x,
                    start.y,
                    start.width,
                    start.height,
                );
                Ok(self
                    .animation_scheduler
                    .schedule_explicit_rect(handle, start, target, 0, now))
            }
        }
    }

    /// Run an explicit graph animation through the same non-blocking
    /// scheduler used by layouts, workspaces, and borders.
    pub fn start_window_animation(
        &mut self,
        handle: WindowHandle,
        animation_type: DwmAnimationType,
        duration_ms: u32,
    ) -> Result<bool> {
        if !self
            .animation_scheduler
            .scope_enabled(TransitionScope::Explicit)
        {
            return Ok(false);
        }

        let target = self.get_window_rect(handle)?;
        let now = Instant::now();
        match animation_styles::start_rect(animation_type, target) {
            // Fade tweens opacity instead of geometry.
            None => {
                self.end_stand_in(handle);
                let target_alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
                self.set_window_alpha(handle, 0)?;
                Ok(self.animation_scheduler.schedule_opacity(
                    handle,
                    0,
                    target_alpha,
                    duration_ms,
                    now,
                ))
            }
            Some(_) if !self.animation_scheduler.moves(TransitionScope::Explicit) => Ok(false),
            Some(start) => {
                if self.enter_by_stand_in(handle, start, target, duration_ms) {
                    return Ok(true);
                }
                self.batch_move_resize(&[(handle, start)])?;
                let _ = self.update_border_position_explicit(
                    handle,
                    start.x,
                    start.y,
                    start.width,
                    start.height,
                );
                Ok(self.animation_scheduler.schedule_explicit_rect(
                    handle,
                    start,
                    target,
                    duration_ms,
                    now,
                ))
            }
        }
    }

    /// Advance every runtime-owned animation by one event-loop frame.
    pub fn tick_runtime_animations(&mut self) -> Result<()> {
        if composed::to_be_drawn_again() {
            let borders: Vec<_> = self
                .border_windows
                .iter()
                .map(|(target, info)| (*target, info.current_color, info.current_alpha))
                .collect();
            for (target, color, alpha) in borders {
                let _ = self.apply_border_visual(target, color, alpha);
            }
        }
        let frame = self.animation_scheduler.tick(Instant::now());
        let close_windows = frame.close_windows;
        if frame.rectangles.is_empty() {
            // (No window moves: what was kept of their frames, and of
            // their borders, is let go.)
            if !self.insets_kept.borrow().is_empty() {
                self.insets_kept.borrow_mut().clear();
            }
            self.borders_in_motion.clear();
        }
        if !frame.rectangles.is_empty() {
            gevrek_engine::counts::count(gevrek_engine::counts::Counted::MotionFrame);
            // A window coming in stays where it is: its picture moves.
            let (pictured, moved): (Vec<_>, Vec<_>) = frame
                .rectangles
                .iter()
                .partition(|(handle, _)| self.stand_ins.has(*handle));
            self.insets_in_motion.set(true);
            let batch = self.batch_move_resize(&moved);
            self.insets_in_motion.set(false);
            batch?;
            for (handle, rect) in pictured {
                if let Some(part) = self.seen_part(handle.to_hwnd()) {
                    self.stand_ins.place(handle, rect, part);
                }
            }
            // The borders of the windows that moved. One that was seen to
            // be there, around a window that is there, as large as it is
            // to be now, only moves: those are placed together, in one
            // go, without each being asked again what it was asked a
            // frame ago. Every other (the first frame of a motion, a
            // border that changes its size, one that was hidden) is
            // placed by itself with every look at what is there, as
            // before, and is known from then on.
            let now = Instant::now();
            // (Every border's picture changes in the same picture of the
            // display.)
            let _together = composed::together();
            let mut only_moved: Vec<(WindowHandle, HWND, HWND, i32, i32)> = Vec::new();
            // (The frames around the windows are asked for once in a
            // motion, here as in the moving itself.)
            self.insets_in_motion.set(true);
            for (handle, rect) in &frame.rectangles {
                // (The pictures of an overview have none: the borders are
                // put away for it, and are back when it is over.)
                if self.overview_holds(*handle) || self.overview_leaving.contains(handle) {
                    continue;
                }
                // What belongs to the window goes around where the window
                // is, which is where it was asked to be only if it went
                // there (`frame_in_motion`).
                let rect = &self.frame_in_motion(*handle, *rect);
                // Its strip of tabs goes with it. (It stood at the
                // window's place from the first moment of the way there,
                // off the window, with the border drawn around the room
                // it was not in.)
                let strip = self.strip_above(*handle);
                if strip > 0 && !self.kept_out_of_sight(*handle) {
                    let _ =
                        self.position_stackbar(*handle, rect.x, rect.y - strip, rect.width, strip);
                }
                let Some((border_hwnd, border_width, border_offset)) = self
                    .border_windows
                    .get(handle)
                    .map(|border| (border.border_hwnd.to_hwnd(), border.width, border.offset))
                else {
                    continue;
                };
                let (x, y, wide, high) = border_rect_around_frame(
                    (rect.x, rect.y, rect.width, rect.height),
                    border_width,
                    border_offset,
                );
                let (y, high) = border_rect_with_strip(y, high, self.strip_above(*handle));
                let known = self
                    .borders_in_motion
                    .get(&(border_hwnd.0 as isize))
                    .is_some_and(|(size, seen)| {
                        *size == (wide, high)
                            && now.saturating_duration_since(*seen) < INSETS_KEPT_FOR
                    });
                // (Its program may have hidden it since the last frame.)
                // SAFETY: a plain question about a window that may be gone.
                let there = unsafe { IsWindowVisible(handle.to_hwnd()) }.as_bool();
                if known && there && !self.kept_out_of_sight(*handle) {
                    only_moved.push((*handle, border_hwnd, handle.to_hwnd(), x, y));
                    continue;
                }
                let _ = self.update_border_position_explicit(
                    *handle,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                );
                // (Known for the frames to come where it is in sight now.)
                // SAFETY: a plain question about a window of this thread's.
                if unsafe { IsWindowVisible(border_hwnd) }.as_bool() {
                    self.borders_in_motion
                        .insert(border_hwnd.0 as isize, ((wide, high), now));
                } else {
                    self.borders_in_motion.remove(&(border_hwnd.0 as isize));
                }
            }
            self.insets_in_motion.set(false);
            if !only_moved.is_empty() {
                for (handle, border, _, x, y) in &only_moved {
                    self.trim_before_it_moves(*handle, *border, (*x, *y));
                }
                if !Self::move_borders_together(&only_moved) {
                    // (Not together: each by itself, as it would have been.)
                    for (_, border, target, x, y) in &only_moved {
                        // SAFETY: a window of this thread's is placed.
                        let _ = unsafe {
                            SetWindowPos(
                                *border,
                                Some(*target),
                                *x,
                                *y,
                                0,
                                0,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE,
                            )
                        };
                    }
                }
                for (handle, ..) in &only_moved {
                    self.sync_effects(*handle);
                    if let Some(border) = self.border_windows.get_mut(handle) {
                        border.last_update = now;
                    }
                }
            }
        }
        for border in frame.borders {
            self.apply_border_visual(border.handle, border.color, border.alpha)?;
        }
        for (handle, alpha) in frame.opacities {
            self.set_window_alpha(handle, alpha)?;
        }
        let now = Instant::now();
        for handle in close_windows {
            // A window that went out to be minimised: minimised now, and
            // as solid as it was for when it is brought back.
            if self.minimise_after_exit.remove(&handle) {
                self.animation_scheduler.cancel_window(handle);
                self.minimize_window_at_once(handle);
                if let Some(restore) = self.exit_restore.remove(&handle) {
                    let _ = self.set_window_alpha(handle, restore.alpha);
                }
                continue;
            }
            if let Some(restore) = self.exit_restore.remove(&handle) {
                self.close_checks
                    .insert(handle, (now + CLOSE_CHECK_DELAY, restore));
            }
            self.close_window_immediate(handle)?;
        }
        self.undo_cancelled_exits(now);
        self.finish_going_out(now);
        self.solid_once_hidden(now);
        self.settle_stand_ins();
        self.settle_resting_effects();
        self.borders_around_nothing_go();
        self.borders_come_into_sight();
        self.borders_after_first_paint();
        self.tick_window_overview();
        Ok(())
    }

    /// A window that is still alive a while after `WM_CLOSE` refused to
    /// close. Undo its exit animation so it is not left invisible or shrunk.
    pub(super) fn undo_cancelled_exits(&mut self, now: Instant) {
        if self.close_checks.is_empty() {
            return;
        }
        let due: Vec<(WindowHandle, ExitRestore)> = self
            .close_checks
            .iter()
            .filter(|(_, (deadline, _))| *deadline <= now)
            .map(|(handle, (_, restore))| (*handle, *restore))
            .collect();
        for (handle, restore) in due {
            self.close_checks.remove(&handle);
            if !self.window_exists(handle) {
                continue;
            }
            log::debug!(
                "Window {} is still open after its exit animation; restoring it",
                handle.0
            );
            let _ = self.batch_move_resize(&[(handle, restore.rect)]);
            let _ = self.set_window_alpha(handle, restore.alpha);
            let _ = self.update_border_position(handle);
        }
    }
}
