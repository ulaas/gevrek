//! Windows that leave the screen and come back to it.

use super::borders::apply_border_window_region;
use super::*;

/// A window's shape: this part of it, in its own coordinates, or whole.
fn shape(hwnd: HWND, part: Option<Place>) {
    // SAFETY: the shape is the window's once it is given to it; none makes
    // the window whole. A window that is gone, or takes no shape, is left as
    // it is.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        match part {
            Some((left, top, right, bottom)) => {
                let _ = give_region(hwnd, CreateRectRgn(left, top, right, bottom));
            }
            None => {
                let _ = SetWindowRgn(hwnd, Some(HRGN::default()), true);
            }
        }
    }
}

/// The corners a window asked the system for (`WindowCorner`): none in
/// particular where the system does not say, or knows of none.
pub(super) fn corners_asked(hwnd: HWND) -> i32 {
    let mut asked = WindowCorner::Default as i32;
    // SAFETY: a plain question; the answer is ours, of the size told.
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
            &mut asked as *mut _ as *mut _,
            std::mem::size_of::<i32>() as u32,
        )
    };
    asked
}

/// The corners a window without the system's frame is given, to have those
/// it has with it: one that asked for none in particular has round ones
/// only where there is a frame.
fn corners_without_frame(hwnd: HWND, asked: i32) -> i32 {
    // SAFETY: plain questions about a window that may be gone.
    let framed = unsafe {
        GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 && !IsZoomed(hwnd).as_bool()
    };
    if asked == WindowCorner::Default as i32 && framed {
        WindowCorner::Round as i32
    } else {
        asked
    }
}

pub(super) fn give_corners(hwnd: HWND, corners: i32) {
    // SAFETY: a number of the size told. A window that is gone takes none.
    let _ = unsafe {
        super::super::reach::dwm_set_window_attribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33), // DWMWA_WINDOW_CORNER_PREFERENCE
            &corners as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        )
    };
}

/// Whether the system's thin outline around a window has its colour, or
/// none.
fn give_outline(hwnd: HWND, shown: bool) {
    // (DWMWA_COLOR_DEFAULT and DWMWA_COLOR_NONE. What colour a program chose
    // itself the system does not tell.)
    let colour: u32 = if shown { 0xffff_ffff } else { 0xffff_fffe };
    // SAFETY: a number of the size told. A window that is gone takes none.
    let _ = unsafe {
        super::super::reach::dwm_set_window_attribute(
            hwnd,
            DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
            &colour as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        )
    };
}

/// Whether a program draws all of its window, and none of it is a frame of
/// the system's.
fn draws_all_of_itself(hwnd: HWND) -> bool {
    let (mut outer, mut inner) = (RECT::default(), RECT::default());
    // SAFETY: plain queries.
    unsafe {
        GetWindowRect(hwnd, &mut outer).is_ok()
            && GetClientRect(hwnd, &mut inner).is_ok()
            && outer.right - outer.left - inner.right <= 1
            && outer.bottom - outer.top - inner.bottom <= 1
    }
}

pub(super) fn rect_of(hwnd: HWND) -> Option<Place> {
    let mut rect = RECT::default();
    // SAFETY: a plain query.
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

/// The rectangle around the shape a window has now; none for a window that
/// has no shape.
pub(super) fn shape_box(hwnd: HWND) -> Option<Place> {
    use windows::Win32::Graphics::Gdi::{GetRgnBox, GetWindowRgn, RGN_ERROR};
    // SAFETY: a region of ours, filled with a copy of the window's and let
    // go of below.
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_invalid() {
            return None;
        }
        let mut around = RECT::default();
        let has =
            GetWindowRgn(hwnd, region) != RGN_ERROR && GetRgnBox(region, &mut around) != RGN_ERROR;
        let _ = DeleteObject(region.into());
        has.then_some((around.left, around.top, around.right, around.bottom))
    }
}

impl WindowManager {
    /// Cut these windows at their displays' edges (each with its
    /// display's rectangle: left, top, right, bottom), and let every
    /// other window that was cut be whole again. A window's shape is in
    /// its own coordinates, so it is made again when the window has
    /// moved; where nothing is another, nothing is asked of the system.
    /// What is around a window (its border, its glow and shadow, its strip
    /// of tabs) is cut too, also where the window itself lies on its
    /// display and only that reaches past it.
    pub fn cut_at_displays(&self, windows: &[(WindowHandle, Place)]) {
        // (One that goes out with its workspace stays cut until it is
        // hidden: whole, it would be seen on the display beside.)
        let mut all = windows.to_vec();
        let goes_out = |window: &WindowHandle| {
            self.going_out.leaving.contains_key(window)
                || self
                    .going_out
                    .waiting
                    .iter()
                    .any(|(waiting, _)| waiting == window)
        };
        let add = |all: &mut Vec<(WindowHandle, Place)>, window: &WindowHandle, display: Place| {
            if goes_out(window) && !all.iter().any(|(known, _)| known == window) {
                all.push((*window, display));
            }
        };
        for (window, (_, display)) in self.cut.borrow().iter() {
            add(&mut all, window, *display);
        }
        for (window, display) in self.trimmed.borrow().iter() {
            add(&mut all, window, *display);
        }
        *self.to_cut.borrow_mut() = all.iter().copied().collect();
        // (A picture in an overview is of the whole window, which is not
        // seen itself meanwhile.)
        let seen: Vec<(WindowHandle, Place)> = all
            .iter()
            .filter(|(window, _)| !self.is_overview_picture(*window))
            .copied()
            .collect();
        // (Gevrek's own first: a program is asked to take its shape, and may
        // be slow to answer. The borders waited for that meanwhile, and
        // were seen on the display beside.)
        self.trim_around(&all);
        self.cut_windows(&seen, &all);
    }

    fn is_overview_picture(&self, window: WindowHandle) -> bool {
        self.stand_ins.has(window)
            && (self.overview_holds(window) || self.overview_leaving.contains(&window))
    }

    /// A window that was whole for its picture is about to be seen again:
    /// cut, where it is to be, before it is.
    pub(super) fn cut_before_it_is_seen(&self, window: WindowHandle) {
        let display = self.to_cut.borrow().get(&window).copied();
        if let Some(display) = display {
            self.cut_window(window, display);
        }
    }

    /// Whole again, if it was cut, while it is not seen: for its picture, or
    /// hidden. It goes on without the system's frame. (Given back and taken
    /// again at once, the system gave the window a shape of its own a moment
    /// later, as large as the window, and it was seen on the display
    /// beside.)
    pub(super) fn whole_for_now(&self, window: WindowHandle) {
        self.cut_since.borrow_mut().remove(&window);
        if self.cut.borrow_mut().remove(&window).is_some() {
            shape(window.to_hwnd(), None);
        }
    }

    /// Whether a window was cut a moment ago, and is to be looked at again
    /// soon: its program may have been given another shape since.
    pub fn cut_lately(&self) -> bool {
        let lately = |(since, _): &(Instant, u8)| since.elapsed() < Duration::from_millis(300);
        self.cut_since.borrow().values().any(lately)
    }

    /// Every window that is cut, or was and has not all of its own back, is
    /// as it was: gevrek ends.
    pub fn give_back_cut_windows(&self) {
        self.cut_at_displays(&[]);
        let left: Vec<WindowHandle> = self.no_outline.borrow().iter().copied().collect();
        for window in left {
            self.uncut(window);
        }
    }

    /// Whole again, if it was cut, and with all that was its own.
    pub(super) fn uncut(&self, window: WindowHandle) {
        self.whole_for_now(window);
        if self.plain_frame.borrow_mut().remove(&window) {
            self.system_frame(window, true);
        }
        if self.no_outline.borrow_mut().remove(&window) {
            give_outline(window.to_hwnd(), true);
        }
        if let Some(asked) = self.corners_kept.borrow_mut().remove(&window) {
            give_corners(window.to_hwnd(), asked);
        }
    }

    /// Whether the system draws the window's frame (its title bar): as the
    /// configuration or a rule has it (the window's shadow is the same
    /// setting: `set_window_shadow_policy`), or not at all. The bar the
    /// system draws is not cut by a window's shape (seen on Windows 11: it
    /// stays on the display beside); the plain one a window gets without it
    /// is.
    fn system_frame(&self, window: WindowHandle, drawn: bool) {
        let policy = if drawn {
            self.window_shadow_policy(window)
        } else {
            ShadowPolicy::Disabled
        };
        set_frame_rendering(window.to_hwnd(), policy);
    }

    /// The windows of gevrek's own that belong to this one: its border, its
    /// glow, its tint, and its strip of tabs.
    pub(super) fn around(&self, window: WindowHandle) -> Vec<HWND> {
        let border = self.border_windows.get(&window);
        let strip = self.stackbar_windows.get(&window);
        let [aura, tint] = self.auras.borrow().of(window.to_hwnd());
        [
            border.map(|border| border.border_hwnd.to_hwnd()),
            aura,
            tint,
            strip.map(|strip| strip.stackbar_hwnd.to_hwnd()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Cut what is around these windows at their displays' edges, and let
    /// what is around every other window be whole. Looked at each time:
    /// whenever one of them is placed or drawn anew it is given its own
    /// shape again.
    fn trim_around(&self, windows: &[(WindowHandle, Place)]) {
        let mut trimmed = self.trimmed.borrow_mut();
        let gone: Vec<WindowHandle> = trimmed
            .keys()
            .filter(|known| !windows.iter().any(|(window, _)| window == *known))
            .copied()
            .collect();
        for window in gone {
            trimmed.remove(&window);
            self.whole_around(window);
        }
        for (window, display) in windows {
            let mut any = false;
            let parts: Vec<(HWND, Option<Place>)> = self
                .around(*window)
                .into_iter()
                .filter_map(|hwnd| Some((hwnd, part_on_display(rect_of(hwnd)?, *display))))
                .collect();
            for (hwnd, part) in &parts {
                any |= part.is_some();
                // (A shape is a rectangle: a ring's hole, a strip's round
                // corners lie behind the window or go with them.)
                if part.is_some() && shape_box(*hwnd) != *part {
                    shape(*hwnd, *part);
                }
            }
            if any {
                trimmed.insert(*window, *display);
                // (Of a window that is cut still, what lies wholly on the
                // display now was perhaps cut before.)
                for (hwnd, part) in &parts {
                    let drawn = composed::draws(*hwnd);
                    if part.is_none() && drawn && shape_box(*hwnd).is_some() {
                        shape(*hwnd, None);
                    }
                }
            } else if trimmed.remove(window).is_some() {
                self.whole_around(*window);
            }
        }
    }

    /// What is around this window was placed or drawn anew: cut at once,
    /// where the window is one of those to be cut. Left for the next look
    /// (`cut_at_displays`), it was seen on the display beside until then.
    pub(super) fn trim_as_placed(&self, window: WindowHandle) {
        let Some(display) = self.to_cut.borrow().get(&window).copied() else {
            return;
        };
        let mut any = false;
        for hwnd in self.around(window) {
            let Some(place) = rect_of(hwnd) else {
                continue;
            };
            let part = part_on_display(place, display);
            any |= part.is_some();
            let has = shape_box(hwnd);
            // (What the compositor draws has no shape but this one.)
            if has != part && (part.is_some() || composed::draws(hwnd)) {
                shape(hwnd, part);
            }
        }
        if any {
            self.trimmed.borrow_mut().insert(window, display);
        }
    }

    /// A border is about to be moved there: cut for that place first, so
    /// that it is never seen past its display's edge on the way.
    pub(super) fn trim_before_it_moves(&self, window: WindowHandle, border: HWND, to: (i32, i32)) {
        let Some(display) = self.to_cut.borrow().get(&window).copied() else {
            return;
        };
        let Some((left, top, right, bottom)) = rect_of(border) else {
            return;
        };
        let there = (to.0, to.1, to.0 + right - left, to.1 + bottom - top);
        let part = part_on_display(there, display);
        if part.is_some() && shape_box(border) != part {
            shape(border, part);
            self.trimmed.borrow_mut().insert(window, display);
        }
    }

    /// What is around a window has its own shape again.
    fn whole_around(&self, window: WindowHandle) {
        for hwnd in self.around(window) {
            shape(hwnd, None);
        }
        if let Some(border) = self.border_windows.get(&window) {
            let hwnd = border.border_hwnd.to_hwnd();
            if let Some((left, top, right, bottom)) = rect_of(hwnd) {
                // SAFETY: a border of this thread's own, or one that is
                // gone, which takes no shape.
                unsafe {
                    apply_border_window_region(
                        hwnd,
                        right - left,
                        bottom - top,
                        border.width,
                        border.offset,
                        border.style,
                    );
                }
            }
        }
        if let Some(strip) = self.stackbar_windows.get(&window) {
            let hwnd = strip.stackbar_hwnd.to_hwnd();
            if let Some((left, top, right, bottom)) = rect_of(hwnd) {
                let corner = Self::stackbar_overlap_of(window);
                Self::round_stackbar(hwnd, right - left, bottom - top, corner);
            }
        }
        self.auras.borrow().round_tint(window.to_hwnd());
    }

    /// `all`: those that are to be cut and those that are whole for their
    /// picture meanwhile.
    fn cut_windows(&self, windows: &[(WindowHandle, Place)], all: &[(WindowHandle, Place)]) {
        // Those that are no longer to be cut are whole again.
        let gone: Vec<WindowHandle> = self
            .cut
            .borrow()
            .keys()
            .filter(|known| !windows.iter().any(|(window, _)| window == *known))
            .copied()
            .collect();
        for window in gone {
            self.whole_for_now(window);
        }
        // (One that is hidden has its frame back once it is seen whole.)
        let whole: Vec<WindowHandle> = self
            .no_outline
            .borrow()
            .iter()
            .filter(|known| !all.iter().any(|(window, _)| window == *known))
            .filter(|known| {
                !self.window_exists(**known) || !super::super::hidden_journal::is_hidden(**known)
            })
            .copied()
            .collect();
        for window in whole {
            self.uncut(window);
        }
        for (window, display) in windows {
            self.cut_window(*window, *display);
        }
    }

    fn cut_window(&self, window: WindowHandle, display: Place) {
        // Whether a window has a title bar the system draws: what it
        // draws in itself begins well below its top.
        let has_title_bar = |hwnd: HWND| -> bool {
            let (mut outer, mut inner) = (RECT::default(), POINT::default());
            // SAFETY: plain queries.
            unsafe {
                GetWindowRect(hwnd, &mut outer).is_ok()
                    && ClientToScreen(hwnd, &mut inner).as_bool()
                    && inner.y - outer.top >= 16
            }
        };
        let hwnd = window.to_hwnd();
        let Some(place) = rect_of(hwnd) else {
            return;
        };
        let Some(part) = part_on_display(place, display) else {
            // (One that lies wholly on its display, and was never cut,
            // is not touched at all.)
            if self.no_outline.borrow().contains(&window) {
                self.uncut(window);
            }
            return;
        };
        if self.cut.borrow().get(&window) == Some(&(place, display)) {
            // Cut there already, and so it is still, or it is again. (Not
            // without end: a program may insist on a shape of its own.)
            if shape_box(hwnd) != Some(part) {
                if let Some((_, again)) = self.cut_since.borrow_mut().get_mut(&window) {
                    if *again < 8 {
                        *again += 1;
                        shape(hwnd, Some(part));
                    }
                }
            }
            return;
        }
        // (Before the shape: the frame's change takes a shape away.)
        // (The system goes on drawing its outline, as large as the window
        // is, around a window of another program that is given a shape. One
        // with edges of the system's keeps its frame: without, they are
        // drawn as they were long ago, and the window's bounds are others.)
        if !self.no_outline.borrow().contains(&window) {
            self.no_outline.borrow_mut().insert(window);
            give_outline(hwnd, false);
            if has_title_bar(hwnd) || draws_all_of_itself(hwnd) {
                self.plain_frame.borrow_mut().insert(window);
                self.system_frame(window, false);
                let asked = corners_asked(hwnd);
                self.corners_kept.borrow_mut().insert(window, asked);
            }
        }
        // (Round corners are the system's work still, as soft as ever.)
        if let Some(asked) = self.corners_kept.borrow().get(&window) {
            let corners = corners_without_frame(hwnd, *asked);
            if corners_asked(hwnd) != corners {
                give_corners(hwnd, corners);
            }
        }
        shape(hwnd, Some(part));
        self.cut.borrow_mut().insert(window, (place, display));
        let now = (Instant::now(), 0);
        self.cut_since.borrow_mut().insert(window, now);
    }

    /// The windows hidden next are a workspace's that gives way to
    /// another: they stay shown until `begin_workspace_transition` says
    /// how they go (or, if that never comes, until the next pass).
    pub fn workspace_gives_way(&mut self) {
        // (One that stays is left by the engine, where it is that
        // workspace's.)
        if !self.space_rests_far() {
            self.close_window_overview(OverviewEnd::Away);
        }
        self.going_out.expected = true;
    }

    /// A window that was kept shown to go out is as any other again: one
    /// that waits is forgotten, one on its way is stopped and put where
    /// it belongs, as solid as it was. `hide`: and hidden.
    pub(super) fn stop_going_out(&mut self, handle: WindowHandle, hide: bool) {
        let waited = self
            .going_out
            .waiting
            .iter()
            .position(|(waiting, _)| *waiting == handle)
            .map(|at| self.going_out.waiting.remove(at));
        let left = self.going_out.leaving.remove(&handle);
        if waited.is_none() && left.is_none() {
            return;
        }
        // (One that went out as a picture and stays in sight after all is
        // seen itself again. One that is hidden keeps its picture until
        // it is: `settle_stand_ins`.)
        if !hide {
            self.end_stand_in(handle);
        } else {
            // (Its border, which went out with it, goes with it: left
            // shown, it stayed around nothing on the workspace that came.)
            let _ = self.hide_border(handle);
        }
        // SAFETY: plain calls on a window that may be gone meanwhile; both
        // are posted to the window's own thread, in this order, so that a
        // window is not seen where it belongs before it is hidden.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return;
            }
            if hide {
                super::super::reach::show_window_async(hwnd, SW_HIDE);
            }
            if let Some((home, alpha, _)) = left {
                self.animation_scheduler.cancel_window(handle);
                if hide {
                    // (Posted after the hiding, so that it is not seen
                    // where it belongs first. Where it belongs is where
                    // what is seen of it is: the window itself is larger
                    // by its frame that is not seen.)
                    let (left, top, right, bottom) = self.get_window_frame_offsets(hwnd);
                    let outer = (
                        home.x - left,
                        home.y - top,
                        home.width + left + right,
                        home.height + top + bottom,
                    );
                    if super::super::reach::set_window_pos(
                        hwnd,
                        None,
                        outer.0,
                        outer.1,
                        outer.2,
                        outer.3,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    )
                    .is_ok()
                    {
                        note_posted_move(hwnd, outer);
                    }
                    self.note_placed(handle, home);
                } else {
                    // (It stays in sight: put there now, as every window is.)
                    let _ = self.batch_move_resize(&[(handle, home)]);
                }
                match alpha {
                    Some(alpha) if hide => {
                        self.solid_later
                            .insert(handle, (alpha, Instant::now() + HIDDEN_AT_THE_LATEST));
                        self.window_alphas.insert(handle, alpha);
                    }
                    Some(alpha) => {
                        let _ = self.set_window_alpha(handle, alpha);
                    }
                    None => {}
                }
            }
        }
    }

    /// The windows that faded out with their workspace are as solid as
    /// they were, once they are hidden.
    ///
    /// A window is hidden by a message it answers when it gets to it, and
    /// is solid the moment that is asked: a program that was busy had its
    /// window seen again, whole, over the workspace that came.
    pub(super) fn solid_once_hidden(&mut self, now: Instant) {
        let due: Vec<WindowHandle> = self
            .solid_later
            .iter()
            .filter(|(handle, (_, latest))| {
                // SAFETY: a plain question about a window that may be gone.
                *latest <= now || !unsafe { IsWindowVisible(handle.to_hwnd()) }.as_bool()
            })
            .map(|(handle, _)| *handle)
            .collect();
        for handle in due {
            self.solid_again(handle);
        }
    }

    /// A window that waits to be hidden to be solid again is so now.
    ///
    /// (One whose program does not answer cannot be made so: it is asked
    /// again with the next pass, and not forgotten unseen.)
    pub(super) fn solid_again(&mut self, handle: WindowHandle) {
        if is_hung(handle.to_hwnd()) {
            return;
        }
        if let Some((alpha, _)) = self.solid_later.remove(&handle) {
            if let Err(error) = self.set_window_alpha(handle, alpha) {
                log::debug!("{handle:?} is not as solid as it was: {error:#}");
            }
        }
    }

    /// The windows that were kept shown and are not to go out after all,
    /// and those whose way out is over, are hidden.
    pub(super) fn finish_going_out(&mut self, now: Instant) {
        self.going_out.expected = false;
        let waiting: Vec<WindowHandle> = self
            .going_out
            .waiting
            .iter()
            .map(|(handle, _)| *handle)
            .collect();
        let over: Vec<WindowHandle> = self
            .going_out
            .leaving
            .iter()
            .filter(|(_, (_, _, until))| *until <= now)
            .map(|(handle, _)| *handle)
            .collect();
        for handle in waiting.into_iter().chain(over) {
            self.stop_going_out(handle, true);
        }
    }

    /// Where a window is, or is on its way to: where it belongs while it
    /// goes out with its workspace, where a movement of it ends, else
    /// where it is now.
    ///
    /// What Windows says of a window that is being moved is where it is
    /// in that moment. Taken as the window's place, that was a place
    /// beside the display: a window hidden a second time on its way out
    /// was put back, once hidden, where its way out ended.
    pub(super) fn settled_rect(&self, handle: WindowHandle) -> Option<crate::dwm::container::Rect> {
        if let Some((home, _, _)) = self.going_out.leaving.get(&handle) {
            return Some(*home);
        }
        if let Some((_, home)) = self
            .going_out
            .waiting
            .iter()
            .find(|(waiting, _)| *waiting == handle)
        {
            return Some(*home);
        }
        self.animation_scheduler
            .rect_target(handle)
            .or_else(|| self.get_window_rect(handle).ok())
    }

    /// Where a window that gevrek has hidden belongs, and is put when it
    /// is shown again (`hidden_places`). `None` for a window that is not
    /// hidden by gevrek, and for one hidden while it was minimised or
    /// maximised (Windows keeps the place of such a window itself).
    ///
    /// Only while it is out of sight, or on its way out: a window that its
    /// program has shown again by itself is where Windows says it is.
    pub fn hidden_place(&self, handle: WindowHandle) -> Option<crate::dwm::container::Rect> {
        let place = self.hidden_places.borrow().get(&handle).copied()?;
        let going = self.going_out.leaving.contains_key(&handle)
            || self
                .going_out
                .waiting
                .iter()
                .any(|(waiting, _)| *waiting == handle);
        // SAFETY: a plain question about a window that may be gone.
        (going || !unsafe { IsWindowVisible(handle.to_hwnd()) }.as_bool()).then_some(place)
    }

    /// gevrek puts a window somewhere: if it is hidden, that is where it
    /// belongs from now on.
    pub(super) fn note_placed(&self, handle: WindowHandle, place: crate::dwm::container::Rect) {
        if let Some(kept) = self.hidden_places.borrow_mut().get_mut(&handle) {
            *kept = place;
        }
    }

    /// A window that is shown again is where it belongs. While it was
    /// hidden it was moved by messages its program answered when it got to
    /// them, in an order that is not always the order they were sent in:
    /// a window of a program that was busy for a moment (Unreal Editor is,
    /// often) was left where its workspace's way in began, beside the
    /// display, and was shown there: on a workspace whose windows float,
    /// where no layout puts it right, it was gone.
    pub(super) fn put_back_where_it_belongs(&mut self, handle: WindowHandle) {
        let Some(place) = self.hidden_places.borrow_mut().remove(&handle) else {
            return;
        };
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let placed = unsafe {
            IsWindow(Some(hwnd)).as_bool() && !IsIconic(hwnd).as_bool() && !IsZoomed(hwnd).as_bool()
        };
        // (One that is on its way somewhere arrives there by itself, and
        // one that comes in as a picture is in its place already.)
        if !placed
            || self.animation_scheduler.rect_target(handle).is_some()
            || self.stand_ins.has(handle)
            || self.is_window_fullscreen(handle)
        {
            return;
        }
        if self.get_window_rect(handle).is_ok_and(|now| now != place) {
            log::debug!(
                "Window {} is shown again where it belongs: {place:?}",
                handle.0
            );
            if let Err(error) = self.batch_move_resize(&[(handle, place)]) {
                log::debug!(
                    "window {} was not put back where it belongs: {error:#}",
                    handle.0
                );
            }
            let _ = self.update_border_position_explicit(
                handle,
                place.x,
                place.y,
                place.width,
                place.height,
            );
        }
    }

    /// The borders of the windows that were shown again and are there now.
    ///
    /// A window is shown by a message it answers when it gets to it, and
    /// until then Windows calls it hidden. Its border, asked for in that
    /// moment (`show_window`, the layout, the first step of its way in),
    /// was left hidden, and nothing showed it once the window was there:
    /// that a window gevrek knows is shown is no news to anybody. After a
    /// change of workspace the windows were without borders, but the one
    /// with the keyboard (its border is drawn anew for its colour), until
    /// each had had the keyboard once.
    pub(super) fn borders_come_into_sight(&mut self) {
        if self.coming_into_sight.is_empty() {
            return;
        }
        let waiting: Vec<WindowHandle> = self.coming_into_sight.iter().copied().collect();
        for handle in waiting {
            let hwnd = handle.to_hwnd();
            // SAFETY: plain questions about a window that may be gone.
            let (exists, shown) = unsafe {
                (
                    IsWindow(Some(hwnd)).as_bool(),
                    IsWindowVisible(hwnd).as_bool(),
                )
            };
            // SAFETY: as above.
            let iconic = unsafe { IsIconic(hwnd) }.as_bool();
            if exists && (!shown || iconic || cloaked_by_the_shell(hwnd)) {
                continue;
            }
            self.coming_into_sight.remove(&handle);
            // (One on its way is given its border with its next step, and
            // the borders are put away for an overview.)
            if !exists
                || self.animation_scheduler.rect_target(handle).is_some()
                || self.overview_holds(handle)
                || self.overview_leaving.contains(&handle)
            {
                continue;
            }
            let _ = self.show_border(handle);
        }
    }

    /// A window that gets its first border waits for it until the window
    /// is drawn.
    ///
    /// A window is put in its tile the moment it opens, and its program
    /// draws it at that size when it gets to it: a moment later, and a
    /// program that is only starting takes longer. A border shown at
    /// once stood around nothing until then. So the first border is
    /// left hidden while the window is cloaked, still has something to
    /// draw (Windows keeps what is to be drawn again of any window, and
    /// tells it to anybody), or was somewhere else at the last look
    /// (moved by a pass, it is drawn again where it stays); and no
    /// longer than `FIRST_PAINT_LONGEST`.
    pub(super) fn borders_after_first_paint(&mut self) {
        if self.first_paint.is_empty() {
            return;
        }
        let now = Instant::now();
        let waiting: Vec<(WindowHandle, FirstPaint)> = self
            .first_paint
            .iter()
            .map(|(handle, wait)| (*handle, *wait))
            .collect();
        for (handle, wait) in waiting {
            let hwnd = handle.to_hwnd();
            // SAFETY: plain questions about a window that may be gone; the
            // rectangle and the number are ours.
            let (exists, rect, drawn) = unsafe {
                let exists = IsWindow(Some(hwnd)).as_bool();
                let mut window_rect = RECT::default();
                let rect = (exists && GetWindowRect(hwnd, &mut window_rect).is_ok()).then_some((
                    window_rect.left,
                    window_rect.top,
                    window_rect.right,
                    window_rect.bottom,
                ));
                let mut cloaked: u32 = 0;
                let is_cloaked = DwmGetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
                    &mut cloaked as *mut _ as *mut _,
                    std::mem::size_of::<u32>() as u32,
                )
                .is_ok()
                    && cloaked != 0;
                let drawn = exists
                    && IsWindowVisible(hwnd).as_bool()
                    && !is_cloaked
                    && !GetUpdateRect(hwnd, None, false).as_bool();
                (exists, rect, drawn)
            };
            let still = rect.is_some() && rect == wait.rect;
            let too_long = now.saturating_duration_since(wait.since) >= FIRST_PAINT_LONGEST;
            if exists && !(drawn && still) && !too_long {
                if let Some(wait) = self.first_paint.get_mut(&handle) {
                    wait.rect = rect;
                }
                continue;
            }
            self.first_paint.remove(&handle);
            // (One on its way is given its border with its next step, and
            // the borders are put away for an overview.)
            if !exists
                || self.animation_scheduler.rect_target(handle).is_some()
                || self.overview_holds(handle)
                || self.overview_leaving.contains(&handle)
            {
                continue;
            }
            if too_long && !drawn {
                log::debug!(
                    "Window {} was not seen drawn in time; its border is shown all the same",
                    handle.0
                );
            }
            // (Kept from sight by the shell: its border comes with it.)
            if cloaked_by_the_shell(hwnd) {
                self.coming_into_sight.insert(handle);
                continue;
            }
            let _ = self.show_border(handle);
        }
    }

    /// Whether gevrek has hidden this window, or has asked for it to be
    /// and Windows has not done so yet. A window is hidden by a message it
    /// answers when it gets to it, and until then Windows still calls it
    /// visible. A border that was placed in that moment was shown again,
    /// and stayed around nothing once the window was gone: nothing hid it
    /// a second time. So a window that is to be out of sight has no
    /// border, whatever Windows says of it meanwhile. One that goes out
    /// with its workspace keeps its border on the way; it is hidden with
    /// the window (`stop_going_out`).
    /// The window's program showed it again while gevrek has it put away
    /// with its workspace: hidden by gevrek, yet on the screen. Not one
    /// that is on its way out with its workspace (it stays shown until it
    /// has gone), nor one gevrek hid a moment ago (the hide is posted, and
    /// may not have happened yet).
    pub fn shown_while_put_away(&self, handle: WindowHandle) -> bool {
        super::super::hidden_journal::is_hidden(handle)
            && !super::super::hidden_journal::changed_by_wm_lately(handle)
            && !self.shown_for_pictures.contains(&handle)
            && !self.going_out.leaving.contains_key(&handle)
            && !self
                .going_out
                .waiting
                .iter()
                .any(|(waiting, _)| *waiting == handle)
            && self.is_window_visible(handle)
    }

    /// Whether a window is on its way out to be closed or minimised, or
    /// has been asked to close and has not answered yet: it has faded to
    /// nothing by then, and its program may take its time to end. One that
    /// stays open after all is itself again (`undo_cancelled_exits`).
    pub(super) fn is_going_away(&self, handle: WindowHandle) -> bool {
        self.animation_scheduler.is_close_pending(handle) || self.close_checks.contains_key(&handle)
    }

    /// The borders around nothing go: whatever took their window out of
    /// sight, and whether or not it was told of. (A program hides its
    /// window within a second of gevrek showing it, which is taken for
    /// gevrek's own doing; the shell cloaks the window of a Store app that
    /// closes, and hides nothing.) One whose window is still there comes
    /// back with it (`borders_come_into_sight`).
    pub(super) fn borders_around_nothing_go(&mut self) {
        let left: Vec<WindowHandle> = self
            .border_windows
            .iter()
            .filter(|(target, border)| {
                let hwnd = target.to_hwnd();
                // SAFETY: plain questions about a border of this thread's
                // own and a window that may be gone.
                unsafe {
                    IsWindowVisible(border.border_hwnd.to_hwnd()).as_bool()
                        && (!IsWindowVisible(hwnd).as_bool()
                            || IsIconic(hwnd).as_bool()
                            || cloaked_by_the_shell(hwnd))
                }
            })
            .map(|(target, _)| *target)
            .collect();
        for handle in left {
            log::debug!("Window {} is out of sight; its border goes", handle.0);
            let _ = self.hide_border(handle);
            if self.window_exists(handle) {
                self.coming_into_sight.insert(handle);
            }
        }
    }

    pub(super) fn kept_out_of_sight(&self, handle: WindowHandle) -> bool {
        if self.first_paint.contains_key(&handle)
            || self.is_going_away(handle)
            || cloaked_by_the_shell(handle.to_hwnd())
        {
            return true;
        }
        super::super::hidden_journal::is_hidden(handle)
            && !self.going_out.leaving.contains_key(&handle)
            && !self
                .going_out
                .waiting
                .iter()
                .any(|(waiting, _)| *waiting == handle)
    }

    /// Hide a window (for workspace switching)
    pub fn hide_window(&mut self, handle: WindowHandle) -> Result<()> {
        self.coming_into_sight.remove(&handle);
        // A window of a space whose picture is on its way out of view: it
        // is unseen already, and is hidden when the picture is there.
        // (Not one that goes with its workspace: that hides it its own way.)
        if !self.going_out.expected
            && self.space_landing.contains(&handle)
            && self.stand_ins.has(handle)
        {
            if let Ok(place) = self.get_window_rect(handle) {
                self.hidden_places
                    .borrow_mut()
                    .entry(handle)
                    .or_insert(place);
            }
            self.shown_for_pictures.insert(handle);
            super::super::hidden_journal::record_hidden(handle, false);
            self.hide_owned_windows(handle);
            self.hide_border(handle)?;
            self.hide_stackbar(handle);
            return Ok(());
        }
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                // A workspace's window that may go out first stays shown
                // for now (`workspace_gives_way`); all else about hiding
                // it is done at once.
                // (Not one that is minimized: where it "is" then is
                // where its mark is kept, far off every display and as
                // small as a title. Put back there when it had gone out,
                // that became where the window is when it is brought
                // back: very small, and out of sight.)
                let placed = !IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
                let kept = self.going_out.expected && self.is_window_visible(handle) && placed;
                // (Where it belongs, asked before anything about its way
                // out is undone: `settled_rect`.)
                let settled = placed.then(|| self.settled_rect(handle)).flatten();
                // Where it is to be when it is shown again. One that is
                // hidden already keeps the place it has: what Windows says
                // of a hidden window's place is not to be relied on.
                if let Some(place) = settled {
                    if self.hidden_place(handle).is_none() {
                        self.hidden_places.borrow_mut().insert(handle, place);
                    }
                }
                let home = kept.then_some(settled).flatten();
                match home {
                    Some(home) => {
                        self.stop_going_out(handle, false);
                        self.going_out.waiting.push((handle, home));
                    }
                    None => {
                        self.stop_going_out(handle, false);
                        // Async: a busy app must not stall a workspace
                        // switch. Posted show/hide requests are applied in
                        // order.
                        super::super::reach::show_window_async(hwnd, SW_HIDE);
                    }
                }
                super::super::hidden_journal::record_hidden(handle, false);
                self.hide_owned_windows(handle);

                // Also hide border to prevent ghost windows
                self.hide_border(handle)?;
                // A stackbar keyed by this window (its container's focused
                // tab) must disappear with it, e.g. on a workspace switch.
                self.hide_stackbar(handle);

                log::trace!("Hid window: {:?}", handle);
            }
        }
        Ok(())
    }

    /// Show a window (for workspace switching)
    pub fn show_window(&mut self, handle: WindowHandle) -> Result<()> {
        // (One that was on its way out is where it belongs again.)
        self.stop_going_out(handle, false);
        self.solid_again(handle);
        self.put_back_where_it_belongs(handle);
        // (Its picture goes on; it is no longer hidden after it.)
        self.shown_for_pictures.remove(&handle);
        // Forget the window even when it is gone, so the journal never keeps
        // dead handles. A window hidden by a cloak path (e.g. the graph's
        // workspace nodes) needs an uncloak; SW_SHOW alone leaves it invisible.
        let journaled = super::super::hidden_journal::record_shown(handle);
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                if journaled.is_some_and(|entry| entry.cloaked) {
                    let uncloak: i32 = 0;
                    let _ = super::super::reach::dwm_set_window_attribute(
                        hwnd,
                        DWMWINDOWATTRIBUTE(13), // DWMWA_CLOAK
                        &uncloak as *const _ as *const _,
                        std::mem::size_of::<i32>() as u32,
                    );
                }
                // SW_SHOWNA shows the window in its current state;
                // SW_SHOWNOACTIVATE would restore a maximized window.
                super::super::reach::show_window_async(hwnd, SW_SHOWNA);

                // Also show border if it exists
                self.show_border(handle)?;
                self.show_stackbar(handle);
                // (Not there yet: its border comes when it is.)
                if !IsWindowVisible(hwnd).as_bool() {
                    self.coming_into_sight.insert(handle);
                }

                log::trace!("Showed window: {:?}", handle);
            }
        }
        // (After the window itself: what belongs to it lies above it.)
        self.show_owned_windows(handle);
        Ok(())
    }

    /// Hide what belongs to a window that gevrek hides: the dialogs it has
    /// open, a palette of it. Windows keeps such a window above its owner
    /// and minimises it with it, and leaves it on the screen when the
    /// owner is hidden: a "Save as" would stay behind on a workspace its
    /// program is not on. They are no windows of gevrek's (`window_kind`),
    /// so they are remembered here, by the window they went with.
    ///
    /// And what a program shows beside its windows that belongs to none
    /// of them: Unreal Editor's notifications ("Compiling shaders", up for
    /// minutes), its menus and the small window it keeps from its start
    /// belong to no window, and stayed on the screen over the workspace
    /// that came. They go with the last of the program's windows that is
    /// in sight (`companions_on_screen`).
    pub(super) fn hide_owned_windows(&self, owner: WindowHandle) {
        let mut owned = owned_windows_on_screen(owner.to_hwnd());
        owned.extend(companions_on_screen(owner.to_hwnd(), |hwnd| {
            let handle = WindowHandle::from_hwnd(hwnd);
            self.windows.contains_key(&handle) && !super::super::hidden_journal::is_hidden(handle)
        }));
        if owned.is_empty() {
            return;
        }
        let mut hidden = self.hidden_with_owner.borrow_mut();
        let list = hidden.entry(owner).or_default();
        for hwnd in owned {
            let handle = WindowHandle::from_hwnd(hwnd);
            // (Gone at once, not fading where it stood: `opening`.)
            self.set_system_transitions(handle, true);
            // (Posted to the window's own thread; a window that is gone
            // meanwhile takes no harm.)
            super::super::reach::show_window_async(hwnd, SW_HIDE);
            // (In the journal as every window gevrek hides: a gevrek that
            // ends, in whatever way, shows it again.)
            super::super::hidden_journal::record_hidden(handle, false);
            if !list.contains(&handle) {
                list.push(handle);
            }
        }
        log::trace!("Hid {} window(s) that belong to {:?}", list.len(), owner);
    }

    /// A window that is no window of gevrek's was shown just now: where
    /// it belongs to a window gevrek has hidden with its workspace, or is
    /// something a program shows beside its windows while all of them are
    /// hidden, it is hidden too, and shown again with that window
    /// (`show_owned_windows`). `hide_owned_windows` sees to what is there
    /// at the moment a window is hidden; this is for what comes after: a
    /// dialog a program opens while the person works on another workspace
    /// (it came up there, with the keyboard), a notification it puts up
    /// meanwhile. Returns the window it was hidden with.
    ///
    /// In the journal as every window gevrek hides, so that a gevrek that
    /// ends, in whatever way, shows it again.
    pub fn hide_late_arrival(&self, handle: WindowHandle) -> Option<WindowHandle> {
        let hwnd = handle.to_hwnd();
        // SAFETY: plain questions about a window that may be gone.
        let in_sight = unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() };
        if !in_sight {
            return None;
        }
        let class = class_of(hwnd);
        let owners: Vec<(WindowHandle, bool)> = owners_of(hwnd)
            .into_iter()
            .map(|owner| {
                let owner = WindowHandle::from_hwnd(owner);
                (owner, super::super::hidden_journal::is_hidden(owner))
            })
            .collect();
        let kind = crate::window_kind::of_window(hwnd.0 as isize);
        // (Asked only for what could go with something: most windows that
        // are shown belong to no window, and are windows of gevrek's.)
        let arrival = LateArrival {
            already_hidden: super::super::hidden_journal::is_hidden(handle),
            passes_in_a_moment: class.starts_with("Gevrek_")
                || crate::window_kind::is_a_popups_class(&class),
            gevreks_own: owners.iter().any(|(_, hidden)| *hidden)
                && !self.should_ignore_window(handle),
            kind,
            sized: {
                let mut rect = RECT::default();
                // SAFETY: a plain question with a valid out pointer.
                unsafe {
                    GetWindowRect(hwnd, &mut rect).is_ok()
                        && rect.right > rect.left
                        && rect.bottom > rect.top
                }
            },
        };
        let with = arrival.goes_with(&owners, || {
            let mut program = Program::default();
            for other in thread_windows(hwnd) {
                if other == hwnd {
                    continue;
                }
                let other = WindowHandle::from_hwnd(other);
                if !self.windows.contains_key(&other) {
                    continue;
                }
                if super::super::hidden_journal::is_hidden(other) {
                    program.hidden.get_or_insert(other);
                } else {
                    program.in_sight = true;
                }
            }
            program
        })?;
        let mut hidden = self.hidden_with_owner.borrow_mut();
        // What it goes with may itself have been hidden with a window (a
        // dialog's own dialog): it comes back with that one.
        let key = hidden
            .iter()
            .find(|(_, list)| list.contains(&with))
            .map_or(with, |(key, _)| *key);
        self.set_system_transitions(handle, true);
        super::super::reach::show_window_async(hwnd, SW_HIDE);
        super::super::hidden_journal::record_hidden(handle, false);
        let list = hidden.entry(key).or_default();
        if !list.contains(&handle) {
            list.push(handle);
        }
        log::debug!("{handle:?} was shown while {key:?} is hidden: it is hidden with it");
        Some(key)
    }

    /// Show again what was hidden with a window (`hide_owned_windows`).
    /// Also when that window is gone: Windows ends a window's dialogs with
    /// it, and one that is still there is a window of its own again.
    pub(super) fn show_owned_windows(&self, owner: WindowHandle) {
        let Some(owned) = self.hidden_with_owner.borrow_mut().remove(&owner) else {
            return;
        };
        for handle in owned {
            super::super::hidden_journal::record_shown(handle);
            let hwnd = handle.to_hwnd();
            // SAFETY: plain calls; a window that closed meanwhile is skipped.
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    super::super::reach::show_window_async(hwnd, SW_SHOWNA);
                }
            }
        }
    }
}
