//! The overview of the windows.

use super::*;

impl WindowManager {
    pub(super) fn overview_holds(&self, handle: WindowHandle) -> bool {
        self.overview
            .0
            .as_ref()
            .is_some_and(|overview| overview.items.iter().any(|(held, _)| *held == handle))
    }

    /// Whether the overview of a workspace's windows is shown.
    pub fn window_overview_is_shown(&self) -> bool {
        self.overview.0.is_some()
    }

    /// The room a space is shown in from far away, while it is.
    pub fn space_from_far(&self) -> Option<crate::dwm::container::Rect> {
        let far = self.overview.0.as_ref()?.far.as_ref()?;
        Some(far.area)
    }

    /// Whether a space that stays far away is seen.
    pub fn space_rests_far(&self) -> bool {
        self.overview
            .0
            .as_ref()
            .is_some_and(|overview| overview.stays)
    }

    /// Whether the overview is still getting as dark as it is to be.
    pub fn overview_gets_dark(&self) -> bool {
        self.overview
            .0
            .as_ref()
            .is_some_and(|overview| overview.opened.elapsed() < Duration::from_millis(250))
    }

    /// Show `windows` as live pictures of themselves, small, in `area`,
    /// to choose one of; or put that away where it is shown. `true`: it
    /// is shown now.
    ///
    /// The windows stay where they are and as large as they are, unseen;
    /// only their pictures move, to the places `expose::arrange` gives
    /// them, and back when the overview is over. A window that cannot be
    /// made unseen (one its program makes see-through itself, one that
    /// does not answer) is left out, as it is.
    pub fn toggle_window_overview(
        &mut self,
        windows: &[WindowHandle],
        area: crate::dwm::container::Rect,
    ) -> bool {
        if self.overview_is_put_away() {
            return false;
        }
        let there: Vec<(WindowHandle, crate::dwm::container::Rect)> = windows
            .iter()
            .filter_map(|handle| {
                let hwnd = handle.to_hwnd();
                // SAFETY: plain questions about a window that may be gone.
                let shown = unsafe {
                    IsWindow(Some(hwnd)).as_bool()
                        && IsWindowVisible(hwnd).as_bool()
                        && !IsIconic(hwnd).as_bool()
                };
                if !shown || is_hung(hwnd) {
                    return None;
                }
                let rect = self.get_window_rect(*handle).ok()?;
                (rect.width > 0 && rect.height > 0).then_some((*handle, rect))
            })
            .collect();
        let places = gevrek_engine::expose::arrange(&there, area)
            .into_iter()
            .filter_map(|(handle, place)| {
                let (_, home) = there.iter().find(|(known, _)| *known == handle)?;
                Some((handle, *home, place))
            })
            .collect();
        self.open_overview(places, None, area, None)
    }

    /// The overview's key: one that is shown is put away by it. One that
    /// stays makes room for this one, and is back after it.
    fn overview_is_put_away(&mut self) -> bool {
        if self.space_rests_far() {
            self.close_window_overview(OverviewEnd::Away);
            return false;
        }
        let shown = self.overview.0.is_some();
        self.close_window_overview(OverviewEnd::Back);
        shown
    }

    /// As `toggle_window_overview`, of a space: each picture where its
    /// window is on the canvas. A window that is out of view is hidden;
    /// it is shown for its picture, see-through, and hidden again after.
    pub fn toggle_space_overview(&mut self, far: gevrek_engine::far_view::FarView) -> bool {
        if self.overview_is_put_away() {
            return false;
        }
        self.open_space(far, None)
    }

    /// The space is seen from far away until it is left
    /// (`leave_space_far`), by this or by a hand.
    pub fn rest_space_far(
        &mut self,
        far: gevrek_engine::far_view::FarView,
        keyboard: bool,
    ) -> bool {
        match &self.overview.0 {
            None => {}
            // (Its key's: it is put away first.)
            Some(overview) if !overview.stays => return false,
            Some(overview) => {
                let same_room = overview
                    .far
                    .as_ref()
                    .is_some_and(|old| old.area == far.area);
                if same_room {
                    return self.space_has_now(far, keyboard);
                }
                self.close_window_overview(OverviewEnd::Away);
            }
        }
        self.open_space(far, Some(keyboard))
    }

    /// The windows of a space that is seen so are these now: one that came
    /// has its picture, one that went has none.
    fn space_has_now(&mut self, mut far: gevrek_engine::far_view::FarView, keyboard: bool) -> bool {
        let Some(mut overview) = self.overview.0.take() else {
            return false;
        };
        if let Some(old) = &overview.far {
            far.seen_as(old);
        }
        let now = Instant::now();
        let held: HashSet<WindowHandle> = overview.items.iter().map(|(one, _)| *one).collect();
        let pictures = far.pictures();
        for gone in &held {
            if !pictures.iter().any(|picture| picture.window == *gone) {
                self.end_stand_in(*gone);
            }
        }
        for picture in &pictures {
            let window = picture.window;
            if held.contains(&window) && self.stand_ins.has(window) {
                continue;
            }
            let Some(home) = far.home(window, far.camera()) else {
                continue;
            };
            if Self::can_be_pictured(window)
                && self.picture_for_overview(window, home, picture.rect, now)
            {
                self.stand_ins.keep_within(window, far.area);
                self.stand_ins.raise(window);
                self.effects_resting.insert(window);
                self.undressed(window);
                overview
                    .titles
                    .insert(window, self.get_window_title_live(window));
            }
        }
        far.keep(|window| self.stand_ins.has(window));
        overview.far = Some(far);
        overview.follow_far_view();
        let empty = overview.items.is_empty();
        self.overview.0 = Some(overview);
        super::super::hidden_journal::flush();
        if empty {
            self.close_window_overview(OverviewEnd::Away);
            return false;
        }
        self.show_far_view();
        if keyboard {
            self.overview_takes_keyboard();
        }
        true
    }

    /// The space is not seen from far away any more.
    pub fn leave_space_far(&mut self, leaves: gevrek_engine::far_view::Leaves) {
        use gevrek_engine::far_view::Leaves;
        let Some(overview) = self.overview.0.as_ref().filter(|overview| overview.stays) else {
            return;
        };
        let end = match leaves {
            Leaves::Away => OverviewEnd::Away,
            Leaves::For(window) => OverviewEnd::Chosen(window),
            Leaves::ForThePointed => overview
                .marked_window()
                .or(overview.before)
                .or_else(|| overview.items.last().map(|(window, _)| *window))
                .map_or(OverviewEnd::Back, OverviewEnd::Chosen),
        };
        self.close_window_overview(end);
    }

    /// What is done by keys is done to the overview.
    fn overview_takes_keyboard(&self) {
        let Some(overview) = &self.overview.0 else {
            return;
        };
        let window = overview.backdrop.window();
        // SAFETY: a plain question, and a request for a window of this
        // program's own. (Not in a test: the keyboard is whoever runs it's.)
        unsafe {
            if !cfg!(test) && GetForegroundWindow() != window {
                super::stacking::take_foreground(window);
            }
        }
    }

    /// What is around a window is put away, for as long as it has a picture.
    fn undressed(&self, handle: WindowHandle) {
        let _ = self.hide_border(handle);
        self.hide_stackbar(handle);
    }

    fn can_be_pictured(window: WindowHandle) -> bool {
        let hwnd = window.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let there = unsafe {
            IsWindow(Some(hwnd)).as_bool()
                && !IsIconic(hwnd).as_bool()
                && (IsWindowVisible(hwnd).as_bool()
                    || super::super::hidden_journal::is_hidden(window))
        };
        there && !is_hung(hwnd)
    }

    /// `stays`: the space goes on so, and whether it takes the keyboard.
    fn open_space(
        &mut self,
        mut far: gevrek_engine::far_view::FarView,
        stays: Option<bool>,
    ) -> bool {
        far.keep(Self::can_be_pictured);
        far.fit();
        let places = far
            .pictures()
            .iter()
            .filter_map(|picture| {
                let home = far.home(picture.window, far.camera())?;
                Some((picture.window, home, picture.rect))
            })
            .collect();
        let area = far.area;
        self.open_overview(places, Some(far), area, stays)
    }

    /// Show an overview of these windows: each with where it is seen now
    /// and where its picture goes.
    pub(super) fn open_overview(
        &mut self,
        places: Vec<(
            WindowHandle,
            crate::dwm::container::Rect,
            crate::dwm::container::Rect,
        )>,
        mut far: Option<gevrek_engine::far_view::FarView>,
        area: crate::dwm::container::Rect,
        stays: Option<bool>,
    ) -> bool {
        // (One that is still on its way out is out.)
        for handle in std::mem::take(&mut self.overview_leaving) {
            self.end_stand_in(handle);
        }
        let now = Instant::now();
        // SAFETY: a plain question.
        let foreground = unsafe { GetForegroundWindow() };
        // (Not in a test: the keyboard is whoever runs it's, and stays.)
        let keyboard = stays.unwrap_or(true);
        let before = (!cfg!(test) && keyboard && !foreground.is_invalid())
            .then(|| WindowHandle::from_hwnd(foreground));
        // The pictures first, each where its window is; then what is
        // behind them, and the pictures over that.
        let mut items = Vec::new();
        for (handle, home, place) in places {
            if self.picture_for_overview(handle, home, place, now) {
                // (The canvas goes on beyond the display; what is seen of
                // it does not.)
                if far.is_some() {
                    self.stand_ins.keep_within(handle, area);
                }
                items.push((handle, place));
            }
        }
        if items.is_empty() {
            return false;
        }
        if let Some(far) = far.as_mut() {
            far.keep(|window| items.iter().any(|(handle, _)| *handle == window));
        }
        let titles = items
            .iter()
            .map(|(handle, _)| (*handle, self.get_window_title_live(*handle)))
            .collect();
        let accent = self
            .border_windows
            .values()
            .next()
            .map(|border| border.active_color)
            .unwrap_or((90, 150, 255));
        let Some(backdrop) =
            super::super::overview::Backdrop::open(area, Vec::new(), accent, keyboard)
        else {
            for (handle, _) in items {
                self.end_stand_in(handle);
            }
            return false;
        };
        // (Those of the other displays stay, beside an overview that does.)
        if stays.is_none() {
            self.hide_all_borders();
            self.hide_all_stackbars();
        }
        super::super::hidden_journal::flush();
        for (handle, _) in &items {
            self.undressed(*handle);
            self.stand_ins.raise(*handle);
            self.effects_resting.insert(*handle);
        }
        // The window that had the keyboard is the one pointed at first:
        // Enter goes back to it, the arrows go on from it.
        let marked =
            before.and_then(|before| items.iter().position(|(handle, _)| *handle == before));
        let overview = Overview {
            backdrop,
            items,
            marked,
            before,
            opened: now,
            stays: stays.is_some(),
            titles,
            titled: now,
            far,
        };
        overview.backdrop.show(overview.shown(), overview.marked);
        self.overview.0 = Some(overview);
        if stays == Some(true) {
            self.overview_takes_keyboard();
        }
        true
    }

    /// A window of an overview as a picture of itself, from `from` (where
    /// the window is) to `to`: the window stays, unseen. `false` where
    /// that cannot be done.
    pub(super) fn picture_for_overview(
        &mut self,
        handle: WindowHandle,
        from: crate::dwm::container::Rect,
        to: crate::dwm::container::Rect,
        now: Instant,
    ) -> bool {
        self.end_stand_in(handle);
        let hwnd = handle.to_hwnd();
        // SAFETY: a plain question about a window that may be gone.
        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
        // A window its program makes see-through itself cannot be made
        // unseen without spoiling it (`set_window_alpha`).
        let layered = ex_style & WS_EX_LAYERED.0 as i32 != 0;
        if layered && !self.gevrek_layered_windows.contains(&handle) {
            return false;
        }
        // (One that waits to be hidden to be solid again is see-through
        // now, and goes on so.)
        let alpha = match self.solid_later.remove(&handle) {
            Some((alpha, _)) => alpha,
            None => self.window_alphas.get(&handle).copied().unwrap_or(255),
        };
        if alpha == 0 {
            return false;
        }
        let Some(part) = self.seen_part(hwnd) else {
            return false;
        };
        // The picture first, then the window unseen: what is seen never
        // shows nothing where the window was.
        if !self.stand_ins.open(handle, hwnd, alpha, from, part) {
            return false;
        }
        // (Written down first: a gevrek that ends meanwhile leaves no
        // window unseen.)
        super::super::hidden_journal::record_unseen(handle);
        if self.apply_window_alpha(handle, 0).is_err() {
            self.stand_ins.take(handle);
            return false;
        }
        self.window_alphas.insert(handle, alpha);
        // (One that is cut at its display's edge is whole for its picture,
        // now that it is not seen itself.)
        self.whole_for_now(handle);
        let part = self.seen_part(hwnd).unwrap_or(part);
        // (See-through by now: nothing of it is seen where it waits.)
        if super::super::hidden_journal::is_hidden(handle) {
            self.shown_for_pictures.insert(handle);
            super::super::reach::show_window_async(hwnd, SW_SHOWNA);
        }
        if !self.animation_scheduler.schedule_rect(
            handle,
            from,
            to,
            TransitionScope::Workspace,
            now,
        ) {
            // (No movement is asked for: it is there at once.)
            self.stand_ins.place(handle, to, part);
        }
        true
    }

    /// The overview is over: the pictures go back to where their windows
    /// are, and the windows are seen themselves again when they have.
    pub(super) fn close_window_overview(&mut self, end: OverviewEnd) {
        let Some(overview) = self.overview.0.take() else {
            return;
        };
        let now = Instant::now();
        // The pictures of a space go to where the windows will be: the
        // view moves to the one that was chosen, and what was dragged
        // stays where it was let go of.
        let camera = overview.far.as_ref().map_or((0, 0), |far| {
            let changes = far.changes();
            let camera = match end {
                OverviewEnd::Chosen(chosen) => far.camera_for(Some(chosen)),
                OverviewEnd::There { camera, .. } => camera,
                OverviewEnd::Back if !changes.is_empty() => far.camera_for(None),
                OverviewEnd::Back | OverviewEnd::Away => far.camera(),
            };
            self.canvas_changes.extend(changes);
            self.canvas_changes.extend(far.floated(camera));
            camera
        });
        if let OverviewEnd::There { camera, window } = end {
            self.canvas_changes
                .push(gevrek_engine::far_view::CanvasChange::Viewed { window, camera });
        }
        let of_space = |handle: WindowHandle| {
            let far = overview.far.as_ref()?;
            far.is_moving(handle).then(|| far.home(handle, camera))?
        };
        for (handle, place) in &overview.items {
            if !self.stand_ins.has(*handle) {
                continue;
            }
            let from = self.stand_ins.rect(*handle).unwrap_or(*place);
            let home = match of_space(*handle) {
                Some(home) => {
                    if end != OverviewEnd::Away {
                        self.space_landing.insert(*handle);
                    }
                    Ok(home)
                }
                None => self.get_window_rect(*handle),
            };
            let moves = home.is_ok_and(|home| {
                self.animation_scheduler.schedule_rect(
                    *handle,
                    from,
                    home,
                    TransitionScope::Workspace,
                    now,
                )
            });
            if moves {
                self.overview_leaving.insert(*handle);
            } else {
                self.end_stand_in(*handle);
            }
        }
        let before = overview.before;
        // (Its window goes: the pictures fly back over the desktop.)
        drop(overview);
        let to = match end {
            OverviewEnd::Chosen(window) | OverviewEnd::There { window, .. } => Some(window),
            OverviewEnd::Back => before,
            OverviewEnd::Away => None,
        };
        if let Some(window) = to.filter(|window| self.window_exists(*window)) {
            // (Over the others on its way back, as it will be there.)
            self.stand_ins.raise(window);
            log::debug!("the overview is over: the keyboard goes to {window:?}");
            if let Err(error) = self.focus_window(window) {
                log::debug!("{window:?} did not take the keyboard after the overview: {error:#}");
            }
        }
        if self.overview_leaving.is_empty() {
            self.window_overview_is_over();
        }
    }

    /// Every picture of an overview has arrived: what was put away for
    /// it is back.
    pub(super) fn window_overview_is_over(&mut self) {
        self.show_all_borders();
        self.show_all_stackbars();
    }

    /// The overview, each pass: it gets dark, its pictures that are gone
    /// are forgotten, and what the person did at it is done.
    pub(super) fn tick_window_overview(&mut self) {
        use super::super::overview::Said;
        if !self.overview_leaving.is_empty() {
            let stand_ins = &self.stand_ins;
            self.overview_leaving
                .retain(|handle| stand_ins.has(*handle));
            if self.overview_leaving.is_empty() && self.overview.0.is_none() {
                self.window_overview_is_over();
            }
        }
        let Some(overview) = self.overview.0.as_mut() else {
            return;
        };
        // Darker over a moment, not at once.
        let dark = (overview.opened.elapsed().as_millis() as f32 / 160.0).min(1.0);
        overview
            .backdrop
            .darken((f32::from(super::super::overview::DARK) * dark) as u8);
        // A window of it went (closed, minimised): the overview is over.
        // One that stays goes on without it.
        if overview.stays {
            self.tend_to_resting_space();
        } else if overview
            .items
            .iter()
            .any(|(handle, _)| !self.stand_ins.has(*handle))
        {
            self.close_window_overview(OverviewEnd::Back);
            return;
        }
        let Some(overview) = self.overview.0.as_mut() else {
            return;
        };
        use gevrek_engine::far_view::{LetGo, Zoomed};
        let stays = overview.stays;
        let mut end = None;
        let mut wants_keyboard = false;
        let mut stands_elsewhere = false;
        // Whether the pictures of a space are elsewhere.
        let mut moved = false;
        for said in overview.backdrop.said() {
            let places: Vec<crate::dwm::container::Rect> =
                overview.items.iter().map(|(_, place)| *place).collect();
            let at = |x: i32, y: i32| {
                // (Of two on one another the one on top: the last.)
                places.iter().rposition(|place| {
                    x >= place.x
                        && x < place.x + place.width
                        && y >= place.y
                        && y < place.y + place.height
                })
            };
            let mut zoomed = Zoomed::Same;
            let mut changed = false;
            match (said, overview.far.as_mut()) {
                (Said::Pointed(x, y), Some(far)) if far.is_pressed() => {
                    changed = far.drag((x, y));
                }
                (Said::Pointed(x, y), _) => {
                    // (Off the pictures, the one the keys went to stays.)
                    if let Some(pointed) = at(x, y) {
                        overview.marked = Some(pointed);
                    }
                }
                (Said::Down(x, y), Some(far)) => {
                    far.press((x, y));
                    wants_keyboard = stays;
                }
                (Said::Pressed(x, y), Some(far)) => {
                    changed = far.drag((x, y));
                    match far.let_go() {
                        Some(LetGo::Chosen(window)) => end = Some(OverviewEnd::Chosen(window)),
                        Some(LetGo::Ground) if !stays => end = Some(OverviewEnd::Back),
                        Some(LetGo::Dragged(Some(_))) => stands_elsewhere = true,
                        Some(LetGo::Ground | LetGo::Dragged(None)) | None => {}
                    }
                }
                (Said::LetGo, Some(far)) => {
                    far.let_go();
                }
                (Said::Wheel(x, y, steps), Some(far)) => zoomed = far.zoom((x, y), steps),
                (Said::Pressed(x, y), None) => {
                    end = Some(match at(x, y) {
                        Some(pressed) => OverviewEnd::Chosen(overview.items[pressed].0),
                        None => OverviewEnd::Back,
                    });
                }
                (Said::Down(..) | Said::LetGo | Said::Wheel(..), None) => {}
                // Escape. (There is nothing to go back to from a space that
                // stays.)
                (Said::Key(0x1B), _) if stays => {}
                (Said::Key(0x1B), _) => end = Some(OverviewEnd::Back),
                // Enter and the space bar.
                (Said::Key(0x0D | 0x20), _) => {
                    end = Some(match overview.marked {
                        Some(marked) => OverviewEnd::Chosen(overview.items[marked].0),
                        None => OverviewEnd::Back,
                    });
                }
                // Plus and minus, beside the letters and on the number pad:
                // a space nearer and further. Nought: all of it.
                (Said::Key(key @ (0xBB | 0x6B | 0xBD | 0x6D)), Some(far)) => {
                    let steps = if matches!(key, 0xBB | 0x6B) {
                        1.0
                    } else {
                        -1.0
                    };
                    let marked = overview.marked.and_then(|at| overview.items.get(at));
                    zoomed = far.zoom_by_key(marked.map(|(window, _)| *window), steps);
                }
                (Said::Key(0x30 | 0x60), Some(far)) => changed = far.fit(),
                // T: the windows in even rows.
                (Said::Key(0x54), Some(far)) => {
                    changed = far.tidy();
                    stands_elsewhere = true;
                }
                // The arrows, and Tab for the next.
                (Said::Key(key @ (0x25..=0x28 | 0x09)), far) => {
                    let count = places.len();
                    let next = match (overview.marked, key) {
                        (None, _) => 0,
                        (Some(from), 0x09) => (from + 1) % count,
                        (Some(from), key) => {
                            let (across, down) = match key {
                                0x25 => (-1, 0),
                                0x26 => (0, -1),
                                0x27 => (1, 0),
                                _ => (0, 1),
                            };
                            gevrek_engine::expose::towards(&places, from, across, down)
                                .unwrap_or(from)
                        }
                    };
                    overview.marked = Some(next);
                    if let (Some(far), Some((window, _))) = (far, overview.items.get(next)) {
                        changed = far.reveal(*window);
                    }
                }
                (Said::Key(_), _) => {}
                (Said::Left, _) if stays => {}
                (Said::Left, _) => end = Some(OverviewEnd::Away),
            }
            match zoomed {
                Zoomed::Same => {}
                Zoomed::Changed => changed = true,
                Zoomed::There { camera, window } => {
                    end = Some(OverviewEnd::There { camera, window });
                }
            }
            if changed {
                moved = true;
                overview.follow_far_view();
                if let Some(dragged) = overview.far.as_ref().and_then(|far| far.dragged()) {
                    overview.mark_window(Some(dragged));
                }
            }
            if end.is_some() {
                break;
            }
        }
        if moved {
            self.show_far_view();
        } else if let Some(overview) = &self.overview.0 {
            overview.backdrop.mark(overview.marked);
        }
        // (The engine knows at once where a window stands that was dragged:
        // it may be long until the space is left.)
        if stays && stands_elsewhere {
            let far = self.overview.0.as_mut().and_then(|one| one.far.as_mut());
            let changes = far.map(|far| far.take_changes()).unwrap_or_default();
            self.canvas_changes.extend(changes);
            gevrek_host::wake::now();
        }
        if let Some(end) = end {
            self.close_window_overview(end);
            if let (true, OverviewEnd::Chosen(window) | OverviewEnd::There { window, .. }) =
                (stays, end)
            {
                self.canvas_changes
                    .push(gevrek_engine::far_view::CanvasChange::Near { window });
                gevrek_host::wake::now();
            }
        } else if wants_keyboard {
            self.overview_takes_keyboard();
        }
    }

    /// A space that stays far away may be seen so for hours: a window that
    /// went is left out, a title is what it is now, and what something else
    /// put around a window meanwhile is put away.
    fn tend_to_resting_space(&mut self) {
        let Some(mut overview) = self.overview.0.take() else {
            return;
        };
        let before = overview.items.len();
        if let Some(far) = overview.far.as_mut() {
            far.keep(|window| self.stand_ins.has(window));
        }
        let has = overview.far.as_ref().map_or(0, |far| far.windows().len());
        if has != before {
            overview.follow_far_view();
            overview.backdrop.show(overview.shown(), overview.marked);
        }
        if overview.titled.elapsed() >= Duration::from_secs(1) {
            overview.titled = Instant::now();
            let titles: HashMap<WindowHandle, String> = overview
                .items
                .iter()
                .map(|(one, _)| (*one, self.get_window_title_live(*one)))
                .collect();
            if titles != overview.titles {
                overview.titles = titles;
                overview.backdrop.show(overview.shown(), overview.marked);
            }
        }
        for (window, _) in &overview.items {
            let around = self
                .border_windows
                .get(window)
                .map(|border| border.border_hwnd.to_hwnd());
            // SAFETY: a plain question about a window of this thread's own.
            if around.is_some_and(|border| unsafe { IsWindowVisible(border) }.as_bool()) {
                self.undressed(*window);
            }
        }
        let empty = overview.items.is_empty();
        self.overview.0 = Some(overview);
        if empty {
            self.close_window_overview(OverviewEnd::Away);
        }
    }

    /// The pictures of a space were dragged, or made nearer or further:
    /// each is where it is now, at once.
    pub(super) fn show_far_view(&mut self) {
        let Some(overview) = &self.overview.0 else {
            return;
        };
        overview.backdrop.show(overview.shown(), overview.marked);
        let dragged = overview.far.as_ref().and_then(|far| far.dragged());
        let items = overview.items.clone();
        if let Some(dragged) = dragged {
            self.stand_ins.raise(dragged);
        }
        for (handle, place) in items {
            // (One still on its way here from its home is here now.)
            self.animation_scheduler.cancel_rect(handle);
            if self.stand_ins.rect(handle) == Some(place) {
                continue;
            }
            if let Some(part) = self.seen_part(handle.to_hwnd()) {
                self.stand_ins.place(handle, place, part);
            }
        }
    }
}
