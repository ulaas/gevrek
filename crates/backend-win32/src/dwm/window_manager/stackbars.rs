//! The bars of tabs above groups of windows.

use super::*;

/// The titles' font: of `family`, or Segoe UI where none is named. (A
/// family Windows does not have is given another by Windows itself.)
///
/// # Safety
/// Nothing is asked of who calls. The font is theirs: to keep in a strip's
/// data, which lets go of it, or to let go of.
pub(super) unsafe fn stackbar_create_font(bar_height: i32, family: &str) -> HFONT {
    let font_height = (bar_height - 16).clamp(10, 20);
    let family = if family.trim().is_empty() {
        "Segoe UI"
    } else {
        family.trim()
    };
    // (LOGFONT's face holds 31 letters and the end.)
    let face: Vec<u16> = family
        .encode_utf16()
        .take(31)
        .chain(std::iter::once(0))
        .collect();
    CreateFontW(
        -font_height,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        windows::core::PCWSTR(face.as_ptr()),
    )
}

/// Window procedure for stackbar tab strips. Paint/click state lives in a
/// heap-allocated [`StackbarWndData`] whose pointer is stored in
/// `GWLP_USERDATA` by `create_stackbar` and reclaimed here on `WM_DESTROY`.
///
/// # Safety
/// Called by Windows alone, on the thread that made the window, with the
/// window and what belongs to the message. What a strip keeps is nought or
/// the address `create_stackbar` put there, of a box that lives until
/// `WM_DESTROY` here makes a box of it again and lets it go (nought is put in
/// its place first). `update_stackbar` reaches the same on this thread, never
/// while this runs.
pub(super) unsafe extern "system" fn stackbar_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackbarWndData;
            if data_ptr.is_null() {
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }
            let data = &*data_ptr;

            let mut client = RECT::default();
            if GetClientRect(hwnd, &mut client).is_err() {
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }

            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                // Bar background.
                let brush = CreateSolidBrush(data.background);
                FillRect(hdc, &client, brush);
                let _ = DeleteObject(brush.into());

                let width = client.right - client.left;
                // (The tabs are as high as the strip above the window; what
                // of the strip's own window lies lower is behind the
                // program's window, and only its colour is seen there.)
                let height = data.bar_height.min(client.bottom - client.top);
                let tabs = stackbar_tab_rects(width, data.titles.len());

                let old_font = if data.font.is_invalid() {
                    HGDIOBJ::default()
                } else {
                    SelectObject(hdc, data.font.into())
                };
                SetBkMode(hdc, TRANSPARENT);

                for (index, ((tab_x, tab_width), title)) in
                    tabs.iter().zip(data.titles.iter()).enumerate()
                {
                    let focused = index == data.focused_tab;
                    SetTextColor(
                        hdc,
                        if focused {
                            data.active_text
                        } else {
                            data.inactive_text
                        },
                    );
                    let mut tab_rect = RECT {
                        left: *tab_x,
                        top: 0,
                        right: tab_x + tab_width,
                        bottom: height,
                    };
                    let mut title_wide: Vec<u16> =
                        title.encode_utf16().chain(std::iter::once(0)).collect();
                    DrawTextW(
                        hdc,
                        &mut title_wide,
                        &mut tab_rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    if focused {
                        // The tab of the window that is shown is marked in
                        // that window's border colour.
                        let accent = CreateSolidBrush(data.mark);
                        let underline = RECT {
                            left: *tab_x,
                            top: height - 3,
                            right: tab_x + tab_width,
                            bottom: height,
                        };
                        FillRect(hdc, &underline, accent);
                        let _ = DeleteObject(accent.into());
                    }
                }

                if !data.font.is_invalid() {
                    SelectObject(hdc, old_font);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackbarWndData;
            if !data_ptr.is_null() {
                let hdc = HDC(wparam.0 as *mut _);
                if !hdc.is_invalid() {
                    let mut rect = RECT::default();
                    if GetClientRect(hwnd, &mut rect).is_ok() {
                        let brush = CreateSolidBrush((*data_ptr).background);
                        FillRect(hdc, &rect, brush);
                        let _ = DeleteObject(brush.into());
                    }
                }
            }
            LRESULT(1)
        }
        WM_LBUTTONUP => {
            // Map the click x-coordinate to a tab and queue a focus request;
            // the runtime loop drains the queue and dispatches the group
            // focus path (same as FocusGroupIndex).
            let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackbarWndData;
            if !data_ptr.is_null() {
                let data = &*data_ptr;
                let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
                let mut client = RECT::default();
                if GetClientRect(hwnd, &mut client).is_ok() {
                    if let Some(index) =
                        stackbar_tab_index_at(client.right - client.left, data.titles.len(), x)
                    {
                        if let Ok(mut queue) = data.click_queue.lock() {
                            queue.push((data.key, index));
                        }
                    }
                }
            }
            LRESULT(0)
        }
        // (As a border: only gevrek takes a strip away.)
        WM_CLOSE => LRESULT(0),
        WM_DESTROY => {
            let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackbarWndData;
            if !data_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let data = Box::from_raw(data_ptr);
                if !data.font.is_invalid() {
                    let _ = DeleteObject(data.font.into());
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl WindowManager {
    /// Create, update, reposition, or remove the stackbar of every grouped
    /// container so the live windows exactly match `desired`. Bars whose key
    /// is absent from `desired` (group dissolved, focus moved to another tab,
    /// stackbar disabled) are destroyed. A bar is shown only while its key
    /// window is visible.
    pub fn sync_stackbars(
        &mut self,
        desired: &[StackbarContainerState],
        config: &StackbarProfile,
    ) -> Result<()> {
        let desired_keys: HashSet<WindowHandle> = if config.enabled {
            desired.iter().map(|state| state.key).collect()
        } else {
            HashSet::new()
        };
        let stale: Vec<WindowHandle> = self
            .stackbar_windows
            .keys()
            .filter(|key| !desired_keys.contains(*key))
            .copied()
            .collect();
        for key in stale {
            self.remove_stackbar(key)?;
        }
        if !config.enabled {
            return Ok(());
        }

        for state in desired {
            if state.tabs.len() < 2 {
                continue;
            }
            let (x, y, width, height) = state.rect;
            if width <= 0 || height <= 0 {
                continue;
            }
            let titles: Vec<String> = state
                .tabs
                .iter()
                .map(|tab| {
                    self.windows
                        .get(tab)
                        .map(|info| info.title.clone())
                        .filter(|title| !title.trim().is_empty())
                        .unwrap_or_else(|| "Untitled".to_string())
                })
                .collect();
            let focused_tab = state.focused_tab.min(state.tabs.len() - 1);

            if self.stackbar_windows.contains_key(&state.key) {
                self.update_stackbar(state.key, &titles, focused_tab, config)?;
                self.position_stackbar(state.key, x, y, width, config.height)?;
            } else {
                self.create_stackbar(state, titles, focused_tab, config)?;
            }
        }
        Ok(())
    }

    /// How high the strip of tabs above a window is, where it has one:
    /// the window's border, glow and shadow go around both.
    pub(super) fn strip_above(&self, handle: WindowHandle) -> i32 {
        self.stackbar_windows
            .get(&handle)
            .map_or(0, |info| info.height)
    }

    /// What marks the tab of the window that is shown: the colour of that
    /// window's border, where it has one.
    pub(super) fn stackbar_mark(&self, key: WindowHandle, config: &StackbarProfile) -> COLORREF {
        match self.border_windows.get(&key) {
            Some(border) => stackbar_color(border.current_color),
            None => stackbar_color(config.active_text_color),
        }
    }

    /// How far a window's strip reaches down behind it.
    pub(super) fn stackbar_overlap_of(key: WindowHandle) -> i32 {
        // SAFETY: a plain query; 0 for a window that is gone.
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(key.to_hwnd()) };
        stackbar_overlap(dpi)
    }

    /// The strip is the upper end of its window's frame: its upper
    /// corners are round as a window's are, its lower end is straight
    /// (and lies behind the window).
    pub(super) fn round_stackbar(stackbar_hwnd: HWND, width: i32, height: i32, radius: i32) {
        // SAFETY: the region is made here and given away at once: the
        // window's where it takes it, let go of where it does not.
        unsafe {
            let region = CreateRoundRectRgn(
                0,
                0,
                width + 1,
                height + radius * 2 + 1,
                radius * 2,
                radius * 2,
            );
            let _ = give_region(stackbar_hwnd, region);
        }
    }

    /// The window a strip lies right behind: its window's border, where
    /// that has one (the border is drawn over the strip's edge, as it is
    /// over the window's), else the window.
    pub(super) fn stackbar_goes_behind(&self, key: WindowHandle) -> HWND {
        self.border_windows
            .get(&key)
            .map(|border| border.border_hwnd.to_hwnd())
            // SAFETY: a plain query.
            .filter(|border| unsafe { IsWindow(Some(*border)).as_bool() })
            .unwrap_or_else(|| key.to_hwnd())
    }

    /// Create the stackbar window for one grouped container.
    pub(super) fn create_stackbar(
        &mut self,
        state: &StackbarContainerState,
        titles: Vec<String>,
        focused_tab: usize,
        config: &StackbarProfile,
    ) -> Result<()> {
        // SAFETY: the class's name ends with a zero and outlives the calls
        // that read it. The strip is this thread's own window from here on:
        // held in `stackbar_windows`, or destroyed here where it could not be
        // placed. What it keeps is handed to it as a box's address, which its
        // procedure makes a box of again once, as the window is destroyed
        // (`WM_DESTROY`); the font goes with it there.
        unsafe {
            let key_hwnd = state.key.to_hwnd();
            if !IsWindow(Some(key_hwnd)).as_bool() {
                return Ok(());
            }
            let (x, y, width, _) = state.rect;
            let overlap = Self::stackbar_overlap_of(state.key);

            let class_name_wide: Vec<u16> = "Gevrek_Stackbar\0".encode_utf16().collect();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(stackbar_window_proc),
                hInstance: HINSTANCE(std::ptr::null_mut()),
                lpszClassName: windows::core::PCWSTR(class_name_wide.as_ptr()),
                hbrBackground: HBRUSH(std::ptr::null_mut()), // We paint manually
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                style: CS_HREDRAW | CS_VREDRAW,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc); // Ignore if already registered

            // Clickable (no WS_EX_TRANSPARENT) but never activatable, and kept
            // out of the taskbar/Alt-Tab like the border windows.
            let stackbar_hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows::core::PCWSTR(class_name_wide.as_ptr()),
                windows::core::w!(""),
                WS_POPUP,
                x,
                y,
                width,
                config.height + overlap,
                None,
                None,
                Some(HINSTANCE(std::ptr::null_mut())),
                None,
            )?;
            Self::round_stackbar(stackbar_hwnd, width, config.height + overlap, overlap);

            let data = Box::new(StackbarWndData {
                titles,
                focused_tab,
                background: stackbar_color(config.background_color),
                active_text: stackbar_color(config.active_text_color),
                inactive_text: stackbar_color(config.inactive_text_color),
                mark: self.stackbar_mark(state.key, config),
                bar_height: config.height,
                font: stackbar_create_font(config.height, &config.font),
                font_height: config.height,
                font_family: config.font.clone(),
                key: state.key,
                click_queue: Arc::clone(&self.stackbar_click_queue),
            });
            SetWindowLongPtrW(stackbar_hwnd, GWLP_USERDATA, Box::into_raw(data) as isize);

            // Place below the container's focused window (and its border):
            // the strip is reserved space, and what of it lies lower is
            // behind the window.
            if let Err(error) = SetWindowPos(
                stackbar_hwnd,
                Some(self.stackbar_goes_behind(state.key)),
                x,
                y,
                width,
                config.height + overlap,
                SWP_NOACTIVATE,
            ) {
                // (Nobody knows of the window yet: left as it was,
                // it stayed on the screen until gevrek ended.)
                let _ = DestroyWindow(stackbar_hwnd);
                return Err(error.into());
            }

            let stackbar_handle = WindowHandle::from_hwnd(stackbar_hwnd);
            self.stackbar_windows.insert(
                state.key,
                StackbarInfo {
                    stackbar_hwnd: stackbar_handle,
                    height: config.height,
                },
            );
            self.stackbar_hwnd_set.insert(stackbar_handle);
            // The window's frame goes around its strip from now on.
            self.reframe(state.key);

            if self.is_window_visible(state.key) {
                let _ = ShowWindow(stackbar_hwnd, SW_SHOWNOACTIVATE);
                let _ = UpdateWindow(stackbar_hwnd);
            }
        }
        Ok(())
    }

    /// Push new titles/colors/focus into an existing stackbar and repaint.
    pub(super) fn update_stackbar(
        &mut self,
        key: WindowHandle,
        titles: &[String],
        focused_tab: usize,
        config: &StackbarProfile,
    ) -> Result<()> {
        let mark = self.stackbar_mark(key, config);
        // (Another height: the frame around it is another.)
        let reframe = match self.stackbar_windows.get_mut(&key) {
            Some(info) if info.height != config.height => {
                info.height = config.height;
                true
            }
            _ => false,
        };
        if reframe {
            self.reframe(key);
        }
        // SAFETY: `stackbar_data_of` gives an address only for a strip of
        // this thread, whose procedure (the one that frees it) runs on this
        // thread and not during this block. The font that is replaced is in
        // no device context (the procedure takes it out after each paint) and
        // is let go of once, when the new one is in its place.
        unsafe {
            let Some(info) = self.stackbar_windows.get(&key) else {
                return Ok(());
            };
            let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
            if !IsWindow(Some(stackbar_hwnd)).as_bool() {
                return Ok(());
            }
            let Some(data_ptr) = stackbar_data_of(stackbar_hwnd) else {
                return Ok(());
            };
            // (Nothing below runs the window's procedure, which reads
            // the same: it is called by this thread's look at its
            // messages alone.)
            let data = &mut *data_ptr;
            let changed = data.titles != titles
                || data.focused_tab != focused_tab
                || data.background != stackbar_color(config.background_color)
                || data.active_text != stackbar_color(config.active_text_color)
                || data.inactive_text != stackbar_color(config.inactive_text_color)
                || data.mark != mark
                || data.font_height != config.height
                || data.font_family != config.font;
            data.mark = mark;
            data.bar_height = config.height;
            data.titles = titles.to_vec();
            data.focused_tab = focused_tab;
            data.background = stackbar_color(config.background_color);
            data.active_text = stackbar_color(config.active_text_color);
            data.inactive_text = stackbar_color(config.inactive_text_color);
            if data.font_height != config.height || data.font_family != config.font {
                let new_font = stackbar_create_font(config.height, &config.font);
                if !new_font.is_invalid() {
                    let _ = DeleteObject(data.font.into());
                    data.font = new_font;
                    data.font_height = config.height;
                    data.font_family = config.font.clone();
                }
            }
            if changed {
                let _ = InvalidateRect(Some(stackbar_hwnd), None, true);
            }
        }
        Ok(())
    }

    /// Move/resize a stackbar to the top strip of its container rect and
    /// reconcile visibility with the key window.
    pub(super) fn position_stackbar(
        &self,
        key: WindowHandle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<()> {
        // SAFETY: the strip is a window of this thread's own
        // (`stackbar_windows`), which only gevrek destroys; one that is gone
        // is left. The window it belongs to is only asked about.
        unsafe {
            let Some(info) = self.stackbar_windows.get(&key) else {
                return Ok(());
            };
            let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
            if !IsWindow(Some(stackbar_hwnd)).as_bool() {
                return Ok(());
            }
            let key_hwnd = key.to_hwnd();
            // (As high as its tabs, and on behind the window's corners.)
            let overlap = Self::stackbar_overlap_of(key);
            let height = height + overlap;
            let mut current = RECT::default();
            GetWindowRect(stackbar_hwnd, &mut current)?;
            if IsWindow(Some(key_hwnd)).as_bool()
                && (current.left != x
                    || current.top != y
                    || current.right - current.left != width
                    || current.bottom - current.top != height)
            {
                SetWindowPos(
                    stackbar_hwnd,
                    Some(self.stackbar_goes_behind(key)),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE,
                )?;
                if current.right - current.left != width || current.bottom - current.top != height {
                    Self::round_stackbar(stackbar_hwnd, width, height, overlap);
                }
            }
            if self.is_window_visible(key) {
                let _ = ShowWindow(stackbar_hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(stackbar_hwnd, SW_HIDE);
            }
        }
        Ok(())
    }

    /// Destroy the stackbar keyed by `key`, if any.
    pub fn remove_stackbar(&mut self, key: WindowHandle) -> Result<()> {
        // SAFETY: the strip is this thread's own window and is taken out of
        // `stackbar_windows` with this: destroyed once, by who made it (what
        // it keeps goes with it, in its procedure).
        unsafe {
            if let Some(info) = self.stackbar_windows.remove(&key) {
                self.stackbar_hwnd_set.remove(&info.stackbar_hwnd);
                let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
                if IsWindow(Some(stackbar_hwnd)).as_bool() {
                    DestroyWindow(stackbar_hwnd)?;
                }
                // (The window's frame is around the window alone again.)
                self.reframe(key);
            }
        }
        Ok(())
    }

    /// The frame of a window (border, glow, shadow) put where it belongs
    /// now, whenever it was last moved: its strip of tabs has come, gone,
    /// or is of another height.
    pub(super) fn reframe(&mut self, key: WindowHandle) {
        if let Some(border) = self.border_windows.get_mut(&key) {
            let now = Instant::now();
            border.last_update = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        }
        let _ = self.update_border_position(key);
    }

    /// Hide the stackbar keyed by `key` (coupled to `hide_window`).
    pub fn hide_stackbar(&self, key: WindowHandle) {
        // SAFETY: the strip is a window of this thread's own
        // (`stackbar_windows`), which only gevrek destroys; one that is gone
        // is left.
        unsafe {
            if let Some(info) = self.stackbar_windows.get(&key) {
                let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
                if IsWindow(Some(stackbar_hwnd)).as_bool() {
                    let _ = ShowWindow(stackbar_hwnd, SW_HIDE);
                }
            }
        }
    }

    /// Show the stackbar keyed by `key` (coupled to `show_window`).
    pub(super) fn show_stackbar(&self, key: WindowHandle) {
        // SAFETY: the strip is a window of this thread's own
        // (`stackbar_windows`), which only gevrek destroys; one that is gone
        // is left.
        unsafe {
            if let Some(info) = self.stackbar_windows.get(&key) {
                let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
                if IsWindow(Some(stackbar_hwnd)).as_bool() {
                    let _ = ShowWindow(stackbar_hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
    }

    /// Hide every stackbar (used during expose mode).
    pub fn hide_all_stackbars(&self) {
        // SAFETY: the strip is a window of this thread's own
        // (`stackbar_windows`), which only gevrek destroys; one that is gone
        // is left.
        unsafe {
            for info in self.stackbar_windows.values() {
                let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
                if IsWindow(Some(stackbar_hwnd)).as_bool() {
                    let _ = ShowWindow(stackbar_hwnd, SW_HIDE);
                }
            }
        }
    }

    /// Show every stackbar whose key window is visible (expose mode exit).
    pub fn show_all_stackbars(&self) {
        // SAFETY: the strip is a window of this thread's own
        // (`stackbar_windows`), which only gevrek destroys; one that is gone
        // is left.
        unsafe {
            for (key, info) in &self.stackbar_windows {
                if !self.is_window_visible(*key) {
                    continue;
                }
                let stackbar_hwnd = info.stackbar_hwnd.to_hwnd();
                if IsWindow(Some(stackbar_hwnd)).as_bool() {
                    let _ = ShowWindow(stackbar_hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
    }

    /// Destroy stackbars whose key or bar HWND no longer exists. Returns the
    /// number destroyed. Mirrors `cleanup_stale_borders`.
    pub fn cleanup_stale_stackbars(&mut self) -> Result<usize> {
        let stale_keys = self
            .stackbar_windows
            .iter()
            // SAFETY: plain questions about a window that may be gone:
            // Windows answers no for a handle that names none.
            .filter_map(|(key, info)| unsafe {
                let key_valid = IsWindow(Some(key.to_hwnd())).as_bool();
                let bar_valid = IsWindow(Some(info.stackbar_hwnd.to_hwnd())).as_bool();
                (!key_valid || !bar_valid).then_some(*key)
            })
            .collect::<Vec<_>>();

        let mut removed = 0;
        for key in stale_keys {
            self.remove_stackbar(key)?;
            removed += 1;
        }
        Ok(removed)
    }

    /// Destroy every stackbar owned by the WM (shutdown path).
    pub fn destroy_all_stackbars(&mut self) -> Result<usize> {
        let keys = self.stackbar_windows.keys().copied().collect::<Vec<_>>();
        let mut destroyed = 0;
        for key in keys {
            self.remove_stackbar(key)?;
            destroyed += 1;
        }
        Ok(destroyed)
    }

    /// Drain tab clicks queued by the stackbar window procedures. Each entry
    /// is `(key window, tab index)`; the runtime dispatches the group-focus
    /// path for them.
    pub fn poll_stackbar_clicks(&self) -> Vec<(WindowHandle, usize)> {
        match self.stackbar_click_queue.lock() {
            Ok(mut queue) => std::mem::take(&mut *queue),
            Err(_) => Vec::new(),
        }
    }
}
