//! The borders and glows around the windows.

use super::*;

/// The shape of a border's window: the ring around its window.
///
/// # Safety
/// `border_hwnd` is a border window of this thread, or was (one that is
/// gone takes no shape, and the region made for it is let go of).
pub(super) unsafe fn apply_border_window_region(
    border_hwnd: HWND,
    width: i32,
    height: i32,
    border_width: i32,
    border_offset: i32,
    style: BorderStyle,
) {
    if width <= 0 || height <= 0 {
        return;
    }

    let inset = (border_width + border_offset).max(1);
    // (One the compositor draws is given its picture, and no shape.)
    if composed::draws(border_hwnd) {
        composed::ring(border_hwnd, (width, height), inset, style);
        return;
    }
    if width <= inset * 2 || height <= inset * 2 {
        return;
    }

    match style {
        BorderStyle::Rounded => {
            let radius = 16;
            let outer = CreateRoundRectRgn(0, 0, width, height, radius, radius);
            let inner_radius = (radius - inset).max(0);
            let inner = CreateRoundRectRgn(
                inset,
                inset,
                width - inset,
                height - inset,
                inner_radius,
                inner_radius,
            );
            let _ = CombineRgn(Some(outer), Some(outer), Some(inner), RGN_DIFF);
            let _ = DeleteObject(inner.into());
            let _ = give_region(border_hwnd, outer);
        }
        BorderStyle::Double => {
            // Two concentric square rings separated by a transparent gap.
            let ring_thickness = (inset / 3).max(1);
            let gap = (inset - 2 * ring_thickness).max(1);
            let inner_start = ring_thickness + gap;
            let region = rect_ring_region(0, 0, width, height, ring_thickness);
            if width > inner_start * 2 && height > inner_start * 2 {
                let inner_ring = rect_ring_region(
                    inner_start,
                    inner_start,
                    width - inner_start * 2,
                    height - inner_start * 2,
                    ring_thickness,
                );
                let _ = CombineRgn(Some(region), Some(region), Some(inner_ring), RGN_OR);
                let _ = DeleteObject(inner_ring.into());
            }
            let _ = give_region(border_hwnd, region);
        }
        BorderStyle::Dashed => {
            // Dash segments along the four edges of the border band.
            let dash_len = (inset * 4).max(8);
            let gap_len = (inset * 2).max(4);
            let region = CreateRectRgn(0, 0, 0, 0);
            // Top and bottom edges.
            let mut x = 0;
            while x < width {
                let end = (x + dash_len).min(width);
                for band_y in [0, height - inset] {
                    let segment = CreateRectRgn(x, band_y, end, band_y + inset);
                    let _ = CombineRgn(Some(region), Some(region), Some(segment), RGN_OR);
                    let _ = DeleteObject(segment.into());
                }
                x += dash_len + gap_len;
            }
            // Left and right edges.
            let mut y = 0;
            while y < height {
                let end = (y + dash_len).min(height);
                for band_x in [0, width - inset] {
                    let segment = CreateRectRgn(band_x, y, band_x + inset, end);
                    let _ = CombineRgn(Some(region), Some(region), Some(segment), RGN_OR);
                    let _ = DeleteObject(segment.into());
                }
                y += dash_len + gap_len;
            }
            let _ = give_region(border_hwnd, region);
        }
        _ => {
            let ring = rect_ring_region(0, 0, width, height, inset);
            let _ = give_region(border_hwnd, ring);
        }
    }
}

/// # Safety
/// Called by Windows alone, on the thread that made the window, with the
/// window and what belongs to the message. What a border keeps is its colour,
/// a number.
pub(super) unsafe extern "system" fn border_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // (One the compositor draws has nothing to paint on.)
        // (Begun and ended all the same: a window asked to paint that only
        // says it is valid is asked again, without end.)
        WM_PAINT if composed::draws(hwnd) => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND if composed::draws(hwnd) => LRESULT(1),
        WM_PAINT => {
            // Get window dimensions
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect).is_err() {
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }

            // Begin paint
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);

            if !hdc.is_invalid() {
                // Get border color from window user data
                let color_ref = GetWindowLongW(hwnd, GWLP_USERDATA) as u32;
                // (Nought is black, a colour as any other: it was drawn
                // red, as a sign that no colour was set.)
                let color = COLORREF(color_ref);

                // Fill the ENTIRE window with the border color.
                // The border window sits behind the target window in z-order,
                // so the interior (behind target) is hidden. Only edges extending
                // past the target window are visible = the border effect.
                // During resize, any temporarily exposed interior shows the border
                // color (not black), which is much less jarring.
                let brush = CreateSolidBrush(color);
                FillRect(hdc, &rect, brush);
                let _ = DeleteObject(brush.into());

                let _ = EndPaint(hwnd, &ps);
            }

            LRESULT(0)
        }
        WM_ERASEBKGND => {
            // Fill background with border color IMMEDIATELY on resize.
            // This runs before WM_PAINT and prevents black flash in newly exposed areas.
            let hdc = HDC(wparam.0 as *mut _);
            if !hdc.is_invalid() {
                let color_ref = GetWindowLongW(hwnd, GWLP_USERDATA) as u32;
                let color = COLORREF(color_ref);
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    let brush = CreateSolidBrush(color);
                    FillRect(hdc, &rect, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
            LRESULT(1)
        }
        // Only gevrek takes a border away (it destroys the window): a
        // border closed by another program was still held here, and its
        // handle could come to name another window.
        WM_CLOSE => LRESULT(0),
        WM_DESTROY => {
            // Clean up when border window is destroyed
            composed::forget(hwnd);
            SetWindowLongW(hwnd, GWLP_USERDATA, 0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl WindowManager {
    /// The alpha of the classic border window: nothing while the border is
    /// drawn together with the effects.
    pub(super) fn classic_border_alpha(&self, alpha: u8) -> u8 {
        if self.auras.borrow().draws_border() {
            0
        } else {
            alpha
        }
    }

    /// Take the effects settings (shadow, glow, gradient border, tint) and
    /// bring every bordered window in line with them.
    /// A glow of its own reach and strength around one window (a floating
    /// one's), or the configuration's again; what is drawn follows at once.
    /// Whether the windows of programs that run as an administrator are
    /// told from the others by their border
    /// (`desktop.platform.windows.mark_elevated_windows`). Returns whether
    /// it is another than before (the borders are then to be made anew).
    pub fn set_mark_elevated(&mut self, mark: bool) -> bool {
        if std::mem::replace(&mut self.mark_elevated, mark) == mark {
            return false;
        }
        if !mark {
            // (Their glow is the configuration's again.)
            let mut auras = self.auras.borrow_mut();
            for target in self.border_windows.keys() {
                if crate::elevated::window_is_elevated(target.to_hwnd().0 as isize) {
                    auras.set_glow(target.to_hwnd(), None);
                }
            }
        }
        true
    }

    /// Whether a window's border is the one of an elevated program's
    /// window: crimson, a lighter red while it has the keyboard, no glow.
    pub(super) fn marks(&self, handle: WindowHandle) -> bool {
        self.mark_elevated && crate::elevated::window_is_elevated(handle.to_hwnd().0 as isize)
    }

    pub fn set_window_glow(
        &mut self,
        handle: WindowHandle,
        glow: Option<gevrek_engine::contract::GlowStrength>,
    ) {
        // (An elevated program's window has none, whatever is asked.)
        let glow = if self.marks(handle) {
            Some(NO_GLOW)
        } else {
            glow
        };
        if !self.auras.borrow_mut().set_glow(handle.to_hwnd(), glow) {
            return;
        }
        if let Some((color, alpha)) = self
            .border_windows
            .get(&handle)
            .map(|info| (info.current_color, info.current_alpha))
        {
            let _ = self.apply_border_visual(handle, color, alpha);
        }
    }

    pub fn set_window_effects(&mut self, effects: gevrek_model::settings::WindowEffectsProfile) {
        if !self.auras.borrow_mut().set_effects(effects) {
            return;
        }
        let targets: Vec<(WindowHandle, (u8, u8, u8), u8)> = self
            .border_windows
            .iter()
            .map(|(target, info)| (*target, info.current_color, info.current_alpha))
            .collect();
        for (target, color, alpha) in targets {
            // Sets the classic border's alpha for the new settings, and syncs.
            let _ = self.apply_border_visual(target, color, alpha);
        }
    }

    /// Draw what surrounds `target` for its current place, colour and focus.
    pub(super) fn sync_effects(&self, target: WindowHandle) {
        self.place_effects(target);
        // (Whoever places a border comes by here.)
        self.trim_as_placed(target);
    }

    fn place_effects(&self, target: WindowHandle) {
        let mut auras = self.auras.borrow_mut();
        if !auras.effects().any() && auras.count() == (0, 0) {
            return;
        }
        let target_hwnd = target.to_hwnd();
        // (Left out while the window slides with its workspace.)
        if self.effects_resting.contains(&target) {
            return;
        }
        let Some(info) = self.border_windows.get(&target) else {
            auras.remove(target_hwnd);
            return;
        };
        // SAFETY: plain questions about a border of this thread's own and the
        // window it is around; either may be gone.
        unsafe {
            let border_hwnd = info.border_hwnd.to_hwnd();
            let mut rect = RECT::default();
            if GetWindowRect(border_hwnd, &mut rect).is_err() {
                return;
            }
            let grow = info.width + info.offset;
            let visible = IsWindowVisible(border_hwnd).as_bool()
                && IsWindowVisible(target_hwnd).as_bool()
                && !IsIconic(target_hwnd).as_bool();
            auras.sync(super::super::aura::Target {
                hwnd: target_hwnd,
                behind: border_hwnd,
                frame: (
                    rect.left + grow,
                    rect.top + grow,
                    rect.right - rect.left - grow * 2,
                    rect.bottom - rect.top - grow * 2,
                ),
                border_width: info.width,
                border_offset: info.offset,
                color: info.current_color,
                alpha: info.current_alpha,
                focused: info.is_focused,
                visible,
            });
        }
    }

    /// Whether `tick_effects` has something to advance every frame.
    pub fn effects_animate(&self) -> bool {
        self.auras.borrow().spins() && self.border_windows.values().any(|info| info.is_focused)
    }

    /// Called from the runtime loop: turns the focused window's gradient
    /// border one step further, if it is set to turn.
    pub fn tick_effects(&self) {
        if !self.auras.borrow().spins() {
            return;
        }
        let focused: Vec<WindowHandle> = self
            .border_windows
            .iter()
            .filter(|(_, info)| info.is_focused)
            .map(|(target, _)| *target)
            .collect();
        for target in focused {
            self.sync_effects(target);
        }
    }

    /// Decorate a window with a colored border
    /// Creates an overlay window behind the target window to simulate a border
    pub fn decorate_window(
        &mut self,
        handle: WindowHandle,
        look: &gevrek_engine::workspace::BorderLook,
        is_focused: bool,
    ) -> Result<()> {
        let gevrek_engine::workspace::BorderLook {
            width,
            offset,
            style,
            active_color,
            inactive_color,
            active_alpha,
            inactive_alpha,
            ..
        } = *look;
        // A window of a program that runs as an administrator has a
        // border of its own colours, and no glow (`marks`).
        let (active_color, inactive_color, active_alpha, inactive_alpha) = if self.marks(handle) {
            self.auras
                .borrow_mut()
                .set_glow(handle.to_hwnd(), Some(NO_GLOW));
            (ELEVATED_FOCUSED, ELEVATED, 255, 255)
        } else {
            (active_color, inactive_color, active_alpha, inactive_alpha)
        };
        // What goes with a window (a dialog) has no border: the border is
        // for a program's own window (`window_kind.rs`).
        if crate::window_kind::of_window(handle.to_hwnd().0 as isize)
            != crate::window_kind::Kind::Ordinary
        {
            return Ok(());
        }
        // CRITICAL: Never create borders for our own border windows!
        // This prevents infinite recursion of borders-for-borders
        if self.is_border_window(handle) {
            log::warn!("Attempted to create border for a border window! Rejected.");
            return Ok(());
        }

        // Also check by class name in case border_hwnd_set isn't populated yet
        let class = class_of(handle.to_hwnd());
        if class.starts_with("Gevrek_") {
            log::warn!(
                "gevrek's own window {handle:?} ({class}) was to have a border: it has none"
            );
            return Ok(());
        }

        // SAFETY: the class's name ends with a zero and outlives the calls
        // that read it. The border is this thread's own window from here on:
        // held in `border_windows`, or destroyed here where it could not be
        // placed. Its region is given to it or let go of
        // (`apply_border_window_region`).
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            let first_border = !self.border_windows.contains_key(&handle);
            // Remove existing border if any (must remove from HashMap to prevent double borders)
            if let Some(old_border_info) = self.border_windows.remove(&handle) {
                // CRITICAL: Remove from border_hwnd_set BEFORE destroying.
                // Without this, stale entries accumulate. Since Windows recycles HWNDs,
                // a new app window could get a recycled HWND still in the set,
                // causing is_border_window() to incorrectly return true.
                self.border_hwnd_set.remove(&old_border_info.border_hwnd);
                let old_border_hwnd = old_border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(old_border_hwnd)).as_bool() {
                    let _ = DestroyWindow(old_border_hwnd);
                    log::trace!("Removed old border before creating new one");
                }
            }

            // A window that gets its first border is shown it once it is
            // drawn (`borders_after_first_paint`); until then the border
            // is made hidden, as it is for a window that is out of sight.
            if first_border {
                self.first_paint.insert(
                    handle,
                    FirstPaint {
                        since: Instant::now(),
                        rect: None,
                    },
                );
            }
            let in_sight = !self.kept_out_of_sight(handle);

            // Compute invisible frame insets and the border rect around the
            // visible window area. The insets are stored as the initial
            // last-known-good value and refreshed at position time.
            let mut window_rect = RECT::default();
            GetWindowRect(hwnd, &mut window_rect)?;
            let cached_frame_offsets = self.query_frame_insets(hwnd).unwrap_or((0, 0, 0, 0));
            let (border_x, border_y, border_width_total, border_height_total) = self
                .border_rect_now(
                    handle,
                    (
                        window_rect.left,
                        window_rect.top,
                        window_rect.right,
                        window_rect.bottom,
                    ),
                    cached_frame_offsets,
                    width,
                    offset,
                );
            // (Around the strip of tabs too, where the window has one.)
            let (border_y, border_height_total) =
                border_rect_with_strip(border_y, border_height_total, self.strip_above(handle));

            // Create color value for the border based on focus state (RGB to COLORREF)
            let (r, g, b) = if is_focused {
                active_color
            } else {
                inactive_color
            };
            let color = COLORREF((b as u32) << 16 | (g as u32) << 8 | (r as u32));
            let alpha = if is_focused {
                active_alpha
            } else {
                inactive_alpha
            };

            // Create unique class name
            let class_name_str = "Gevrek_Border\0".to_string();
            let class_name_wide: Vec<u16> = class_name_str.encode_utf16().collect();

            // Register a window class for borders (once)
            let wc = WNDCLASSW {
                lpfnWndProc: Some(border_window_proc),
                hInstance: HINSTANCE(std::ptr::null_mut()),
                lpszClassName: windows::core::PCWSTR(class_name_wide.as_ptr()),
                hbrBackground: HBRUSH(std::ptr::null_mut()), // No background - we paint manually
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC, // Own DC for better performance
                ..Default::default()
            };
            let _ = RegisterClassW(&wc); // Ignore if already registered

            // Create the border overlay window with layered style for better performance
            let border_hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | composed::window_style(), // Layered for performance, transparent to mouse, not in taskbar
                windows::core::PCWSTR(class_name_wide.as_ptr()),
                windows::core::w!(""),
                if in_sight {
                    WS_POPUP | WS_VISIBLE
                } else {
                    WS_POPUP
                },
                border_x,
                border_y,
                border_width_total,
                border_height_total,
                None,
                None,
                Some(HINSTANCE(std::ptr::null_mut())),
                None,
            )?;

            // Store the border color in window user data for WM_PAINT
            SetWindowLongW(border_hwnd, GWLP_USERDATA, color.0 as i32);

            // Set layered window attributes: color key (magenta = transparent interior) + alpha
            tone_border_window(border_hwnd, (r, g, b), self.classic_border_alpha(alpha));

            // Position border behind the target window
            // NOTE: No SWP_ASYNCWINDOWPOS here - border must be positioned synchronously
            // on creation to prevent flicker at wrong position
            if let Err(error) = SetWindowPos(
                border_hwnd,
                Some(hwnd), // Place behind the target window
                border_x,
                border_y,
                border_width_total,
                border_height_total,
                if in_sight {
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS
                } else {
                    SWP_NOACTIVATE | SWP_NOCOPYBITS
                },
            ) {
                // (Nobody knows of the window yet: left as it was,
                // it stayed on the screen until gevrek ended.)
                let _ = DestroyWindow(border_hwnd);
                return Err(error.into());
            }

            apply_border_window_region(
                border_hwnd,
                border_width_total,
                border_height_total,
                width,
                offset,
                style,
            );

            // Force window to show and redraw
            if in_sight {
                let _ = ShowWindow(border_hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = UpdateWindow(border_hwnd);

            // Verify window was created
            if IsWindow(Some(border_hwnd)).as_bool() {
                log::trace!(
                    "Border created for window: {}x{} with {}px border",
                    border_width_total - (width * 2) - (offset * 2),
                    border_height_total - (width * 2) - (offset * 2),
                    width
                );
            } else {
                log::error!("Border window creation failed!");
                return Ok(());
            }

            // Store the border window info
            let border_handle = WindowHandle::from_hwnd(border_hwnd);
            let border_info = BorderInfo {
                border_hwnd: border_handle,
                width,
                offset,
                style,
                active_color,
                inactive_color,
                active_alpha,
                inactive_alpha,
                is_focused,
                current_color: if is_focused {
                    active_color
                } else {
                    inactive_color
                },
                current_alpha: if is_focused {
                    active_alpha
                } else {
                    inactive_alpha
                },
                last_update: Instant::now(),
                frame_offsets: cached_frame_offsets,
            };
            self.border_windows.insert(handle, border_info);
            // Also add to O(1) lookup set
            self.border_hwnd_set.insert(border_handle);
        }
        self.sync_effects(handle);
        Ok(())
    }

    /// Decorate a window with a colored border at an EXPLICIT position
    /// This is preferred during tiling operations to avoid timing issues with GetWindowRect
    pub fn decorate_window_at(
        &mut self,
        handle: WindowHandle,
        at: gevrek_engine::container::Rect,
        look: &gevrek_engine::workspace::BorderLook,
        is_focused: bool,
    ) -> Result<()> {
        let (x, y, target_width, target_height) = (at.x, at.y, at.width, at.height);
        let gevrek_engine::workspace::BorderLook {
            width,
            offset,
            style,
            active_color,
            inactive_color,
            active_alpha,
            inactive_alpha,
            ..
        } = *look;
        // A window of a program that runs as an administrator has a
        // border of its own colours, and no glow (`marks`).
        let (active_color, inactive_color, active_alpha, inactive_alpha) = if self.marks(handle) {
            self.auras
                .borrow_mut()
                .set_glow(handle.to_hwnd(), Some(NO_GLOW));
            (ELEVATED_FOCUSED, ELEVATED, 255, 255)
        } else {
            (active_color, inactive_color, active_alpha, inactive_alpha)
        };
        // What goes with a window (a dialog) has no border: the border is
        // for a program's own window (`window_kind.rs`).
        if crate::window_kind::of_window(handle.to_hwnd().0 as isize)
            != crate::window_kind::Kind::Ordinary
        {
            return Ok(());
        }
        // CRITICAL: Never create borders for our own border windows!
        // This prevents infinite recursion of borders-for-borders
        if self.is_border_window(handle) {
            log::warn!("Attempted to create border for a border window! Rejected.");
            return Ok(());
        }

        // Also check by class name in case border_hwnd_set isn't populated yet
        let class = class_of(handle.to_hwnd());
        if class.starts_with("Gevrek_") {
            log::warn!(
                "gevrek's own window {handle:?} ({class}) was to have a border: it has none"
            );
            return Ok(());
        }

        // SAFETY: the class's name ends with a zero and outlives the calls
        // that read it. The border is this thread's own window from here on:
        // held in `border_windows`, or destroyed here where it could not be
        // placed. Its region is given to it or let go of
        // (`apply_border_window_region`).
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            let first_border = !self.border_windows.contains_key(&handle);
            // Remove existing border if any
            if let Some(old_border_info) = self.border_windows.remove(&handle) {
                // CRITICAL: Clean up border_hwnd_set to prevent stale HWND entries
                self.border_hwnd_set.remove(&old_border_info.border_hwnd);
                let old_border_hwnd = old_border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(old_border_hwnd)).as_bool() {
                    let _ = DestroyWindow(old_border_hwnd);
                }
            }

            // A window that gets its first border is shown it once it is
            // drawn (`borders_after_first_paint`); until then the border
            // is made hidden, as it is for a window that is out of sight.
            if first_border {
                self.first_paint.insert(
                    handle,
                    FirstPaint {
                        since: Instant::now(),
                        rect: None,
                    },
                );
            }
            let in_sight = !self.kept_out_of_sight(handle);

            // Initial last-known-good frame insets; refreshed at position time.
            let cached_frame_offsets = self.query_frame_insets(hwnd).unwrap_or((0, 0, 0, 0));

            // Create color value for the border based on focus state (RGB to COLORREF)
            let (r, g, b) = if is_focused {
                active_color
            } else {
                inactive_color
            };
            let color = COLORREF((b as u32) << 16 | (g as u32) << 8 | (r as u32));
            let alpha = if is_focused {
                active_alpha
            } else {
                inactive_alpha
            };

            // Create unique class name
            let class_name_str = "Gevrek_Border\0".to_string();
            let class_name_wide: Vec<u16> = class_name_str.encode_utf16().collect();

            // Register a window class for borders (once)
            let wc = WNDCLASSW {
                lpfnWndProc: Some(border_window_proc),
                hInstance: HINSTANCE(std::ptr::null_mut()),
                lpszClassName: windows::core::PCWSTR(class_name_wide.as_ptr()),
                hbrBackground: HBRUSH(std::ptr::null_mut()),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                style: CS_HREDRAW | CS_VREDRAW | CS_OWNDC,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            // Calculate border dimensions with offset using EXPLICIT position.
            // The explicit rect is the window's visible frame (the layout
            // engine compensates for invisible frame insets when placing
            // windows), so no frame inset conversion is needed here.
            let (border_x, border_y, border_width_total, border_height_total) =
                border_rect_around_frame((x, y, target_width, target_height), width, offset);
            // (Around the strip of tabs too, where the window has one.)
            let (border_y, border_height_total) =
                border_rect_with_strip(border_y, border_height_total, self.strip_above(handle));

            log::trace!(
                "Creating border at EXPLICIT position: window ({},{}) {}x{}, border ({},{}) {}x{}",
                x,
                y,
                target_width,
                target_height,
                border_x,
                border_y,
                border_width_total,
                border_height_total
            );

            // Create the border overlay window
            let border_hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | composed::window_style(),
                windows::core::PCWSTR(class_name_wide.as_ptr()),
                windows::core::w!(""),
                if in_sight {
                    WS_POPUP | WS_VISIBLE
                } else {
                    WS_POPUP
                },
                border_x,
                border_y,
                border_width_total,
                border_height_total,
                None,
                None,
                Some(HINSTANCE(std::ptr::null_mut())),
                None,
            )?;

            // Store the border color in window user data for WM_PAINT
            SetWindowLongW(border_hwnd, GWLP_USERDATA, color.0 as i32);

            // Set layered window attributes: color key (magenta = transparent interior) + alpha
            tone_border_window(border_hwnd, (r, g, b), self.classic_border_alpha(alpha));

            // Position border behind the target window
            // NOTE: No SWP_ASYNCWINDOWPOS - synchronous on creation to prevent flicker
            if let Err(error) = SetWindowPos(
                border_hwnd,
                Some(hwnd),
                border_x,
                border_y,
                border_width_total,
                border_height_total,
                if in_sight {
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS
                } else {
                    SWP_NOACTIVATE | SWP_NOCOPYBITS
                },
            ) {
                // (Nobody knows of the window yet: left as it was,
                // it stayed on the screen until gevrek ended.)
                let _ = DestroyWindow(border_hwnd);
                return Err(error.into());
            }

            apply_border_window_region(
                border_hwnd,
                border_width_total,
                border_height_total,
                width,
                offset,
                style,
            );

            if in_sight {
                let _ = ShowWindow(border_hwnd, SW_SHOWNOACTIVATE);
            }
            let _ = UpdateWindow(border_hwnd);

            // Store the border window info
            let border_handle = WindowHandle::from_hwnd(border_hwnd);
            let border_info = BorderInfo {
                border_hwnd: border_handle,
                width,
                offset,
                style,
                active_color,
                inactive_color,
                active_alpha,
                inactive_alpha,
                is_focused,
                current_color: if is_focused {
                    active_color
                } else {
                    inactive_color
                },
                current_alpha: if is_focused {
                    active_alpha
                } else {
                    inactive_alpha
                },
                last_update: Instant::now(),
                frame_offsets: cached_frame_offsets,
            };
            self.border_windows.insert(handle, border_info);
            self.border_hwnd_set.insert(border_handle);
        }
        self.sync_effects(handle);
        Ok(())
    }

    /// Update border position when target window moves
    /// Throttled to max 144 FPS (7ms minimum between updates) for smooth rendering
    pub fn update_border_position(&mut self, target_handle: WindowHandle) -> Result<()> {
        const MIN_UPDATE_INTERVAL: Duration = Duration::from_millis(7); // ~144 FPS for smooth desktop-like rendering

        // Copy what we need, then drop the map borrow so fresh frame insets
        // can be queried through &self below.
        let Some(border_info) = self.border_windows.get(&target_handle) else {
            return Ok(());
        };
        let border_hwnd_handle = border_info.border_hwnd;
        let border_width = border_info.width;
        let border_offset = border_info.offset;
        let border_style = border_info.style;
        let cached_insets = border_info.frame_offsets;

        // Throttle updates to prevent event storm
        let now = Instant::now();
        if now.duration_since(border_info.last_update) < MIN_UPDATE_INTERVAL {
            return Ok(()); // Skip this update, too soon
        }

        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about.
        unsafe {
            let target_hwnd = target_handle.to_hwnd();
            let border_hwnd = border_hwnd_handle.to_hwnd();

            if !IsWindow(Some(target_hwnd)).as_bool() || !IsWindow(Some(border_hwnd)).as_bool() {
                return Ok(());
            }

            if IsIconic(target_hwnd).as_bool()
                || !IsWindowVisible(target_hwnd).as_bool()
                || self.kept_out_of_sight(target_handle)
            {
                let _ = ShowWindow(border_hwnd, SW_HIDE);
                self.auras.borrow().set_visible(target_hwnd, false);
                if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
                    border_info.last_update = now;
                }
                return Ok(());
            }

            // Refresh the invisible frame insets at position time: they go
            // stale after DPI, style, or theme changes. Fall back to the last
            // known good value when DWM reports transient garbage during a
            // live resize.
            let frame_insets = match self.query_frame_insets(target_hwnd) {
                Some(fresh) => {
                    if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
                        border_info.frame_offsets = fresh;
                    }
                    fresh
                }
                None => cached_insets,
            };

            // Get real-time window rect and compute the border rect around the
            // VISIBLE window area (single authoritative computation).
            let mut rect = RECT::default();
            GetWindowRect(target_hwnd, &mut rect)?;
            let (border_x, border_y, border_width_total, border_height_total) = self
                .border_rect_now(
                    target_handle,
                    (rect.left, rect.top, rect.right, rect.bottom),
                    frame_insets,
                    border_width,
                    border_offset,
                );
            // (Around the strip of tabs too, where the window has one.)
            let (border_y, border_height_total) = border_rect_with_strip(
                border_y,
                border_height_total,
                self.strip_above(target_handle),
            );

            // Move and resize border window, keeping it behind its target window.
            // No SWP_NOCOPYBITS: let Windows copy old content and only invalidate new areas.
            // This is faster and avoids full-window black flash during resize.
            SetWindowPos(
                border_hwnd,
                Some(target_hwnd), // Place immediately behind the target window in z-order
                border_x,
                border_y,
                border_width_total,
                border_height_total,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;

            apply_border_window_region(
                border_hwnd,
                border_width_total,
                border_height_total,
                border_width,
                border_offset,
                border_style,
            );

            // Invalidate + force synchronous repaint so new area is filled
            // before DWM composites the next frame (prevents black flash).
            let _ = InvalidateRect(Some(border_hwnd), None, true); // true = trigger WM_ERASEBKGND
            let _ = UpdateWindow(border_hwnd); // Synchronous: sends WM_PAINT now
        }

        self.sync_effects(target_handle);

        // Update timestamp after successful move
        if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
            border_info.last_update = now;
        }
        Ok(())
    }

    /// Update border position to an explicit rect (used when tiling to avoid timing issues with GetWindowRect)
    /// This is preferred over update_border_position when we know the intended position
    pub fn update_border_position_explicit(
        &mut self,
        target_handle: WindowHandle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<()> {
        // Get border info data we need before the mutable borrow
        let border_data = self.border_windows.get(&target_handle).map(|border_info| {
            (
                border_info.border_hwnd,
                border_info.width,
                border_info.offset,
                border_info.style,
            )
        });

        if let Some((border_hwnd_handle, border_width, border_offset, border_style)) = border_data {
            // SAFETY: the border is a window of this thread's own
            // (`border_windows`), which only gevrek destroys; one that is
            // gone is left, and the window it is around is only asked about.
            unsafe {
                let border_hwnd = border_hwnd_handle.to_hwnd();
                let target_hwnd = target_handle.to_hwnd();

                if !IsWindow(Some(border_hwnd)).as_bool() {
                    return Ok(());
                }

                if IsIconic(target_hwnd).as_bool()
                    || !IsWindowVisible(target_hwnd).as_bool()
                    || self.kept_out_of_sight(target_handle)
                {
                    let _ = ShowWindow(border_hwnd, SW_HIDE);
                    self.auras.borrow().set_visible(target_hwnd, false);
                    return Ok(());
                }

                // The explicit rect IS the visible window area (the layout
                // engine compensates for invisible frame insets when placing
                // windows); compute the border rect around it with the same
                // authoritative math as the live path.
                let (border_x, border_y, border_width_total, border_height_total) =
                    border_rect_around_frame((x, y, width, height), border_width, border_offset);
                // (Around the strip of tabs too, where the window has one.)
                let (border_y, border_height_total) = border_rect_with_strip(
                    border_y,
                    border_height_total,
                    self.strip_above(target_handle),
                );

                log::trace!(
                    "Border position explicit: window at ({},{}) {}x{}, border at ({},{}) {}x{}",
                    x,
                    y,
                    width,
                    height,
                    border_x,
                    border_y,
                    border_width_total,
                    border_height_total
                );

                // A border that only moves (its window slides: a change of
                // workspace, a window coming in) keeps its shape and its
                // picture. Cut and painted again on every frame, each
                // border of both workspaces was drawn anew and handed to
                // the compositor sixty times a second for nothing.
                let mut was = RECT::default();
                let same_size = IsWindowVisible(border_hwnd).as_bool()
                    && GetWindowRect(border_hwnd, &mut was).is_ok()
                    && was.right - was.left == border_width_total
                    && was.bottom - was.top == border_height_total;

                // Move and resize border window
                SetWindowPos(
                    border_hwnd,
                    Some(target_hwnd), // Keep border behind target
                    border_x,
                    border_y,
                    border_width_total,
                    border_height_total,
                    if same_size {
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE
                    } else {
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    },
                )?;

                if !same_size {
                    apply_border_window_region(
                        border_hwnd,
                        border_width_total,
                        border_height_total,
                        border_width,
                        border_offset,
                        border_style,
                    );

                    // Invalidate border window to trigger repaint
                    let _ = InvalidateRect(Some(border_hwnd), None, false);
                }
            }

            self.sync_effects(target_handle);

            // Update timestamp
            if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
                border_info.last_update = Instant::now();
            }
        }
        Ok(())
    }

    /// Check if a window handle IS a border window (not whether it HAS a border)
    /// This checks if the handle is one of our border windows
    /// O(1) lookup using HashSet instead of O(n) iteration
    pub fn is_border_window(&self, handle: WindowHandle) -> bool {
        // Stackbar windows are Gevrek-owned decoration windows too: every
        // caller that skips borders (management, focus-follows-mouse, state
        // save, appearance application) must skip them as well.
        self.border_hwnd_set.contains(&handle)
            || self.stackbar_hwnd_set.contains(&handle)
            || self.auras.borrow().owns(handle.to_hwnd())
    }

    /// Check if a window has a border
    pub fn has_border(&self, handle: WindowHandle) -> bool {
        self.border_windows.contains_key(&handle)
    }

    /// Set border focus state and update color/alpha accordingly
    pub fn set_border_focus(
        &mut self,
        target_handle: WindowHandle,
        is_focused: bool,
    ) -> Result<()> {
        let Some((current_color, current_alpha, target_color, target_alpha)) =
            self.border_windows.get(&target_handle).map(|border_info| {
                (
                    border_info.current_color,
                    border_info.current_alpha,
                    if is_focused {
                        border_info.active_color
                    } else {
                        border_info.inactive_color
                    },
                    if is_focused {
                        border_info.active_alpha
                    } else {
                        border_info.inactive_alpha
                    },
                )
            })
        else {
            return Ok(());
        };

        if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
            border_info.is_focused = is_focused;
        }
        if self.animation_scheduler.schedule_border(
            target_handle,
            current_color,
            target_color,
            current_alpha,
            target_alpha,
            Instant::now(),
        ) {
            return Ok(());
        }
        self.apply_border_visual(target_handle, target_color, target_alpha)
    }

    pub(super) fn apply_border_visual(
        &mut self,
        target_handle: WindowHandle,
        color_rgb: (u8, u8, u8),
        alpha: u8,
    ) -> Result<()> {
        // Copy what we need, then drop the map borrow so fresh frame insets
        // can be queried through &self below.
        let Some(border_info) = self.border_windows.get(&target_handle) else {
            return Ok(());
        };
        let border_hwnd_handle = border_info.border_hwnd;
        let border_width = border_info.width;
        let border_offset = border_info.offset;
        let border_style = border_info.style;
        let cached_insets = border_info.frame_offsets;

        if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
            border_info.current_color = color_rgb;
            border_info.current_alpha = alpha;
        }

        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about. What the
        // border keeps is a colour (a number), never an address.
        unsafe {
            let border_hwnd = border_hwnd_handle.to_hwnd();
            if !IsWindow(Some(border_hwnd)).as_bool() {
                return Ok(());
            }

            let (r, g, b) = color_rgb;

            // Update layered window attributes: color key + alpha
            tone_border_window(border_hwnd, (r, g, b), self.classic_border_alpha(alpha));

            // Update border color in window user data
            let color = COLORREF((b as u32) << 16 | (g as u32) << 8 | (r as u32));
            SetWindowLongW(border_hwnd, GWLP_USERDATA, color.0 as i32);

            // Recompute border position from TARGET window (not from border's current rect).
            // Using the border's own GetWindowRect and re-applying the same coords causes
            // Windows to optimize away the SetWindowPos (no geometry change detected),
            // so DWM never recomposites the layered window surface with the new color.
            let target_hwnd = target_handle.to_hwnd();
            if IsWindow(Some(target_hwnd)).as_bool() {
                // Refresh frame insets (see update_border_position); fall back
                // to the last known good value on transient DWM failure.
                let frame_insets = match self.query_frame_insets(target_hwnd) {
                    Some(fresh) => {
                        if let Some(border_info) = self.border_windows.get_mut(&target_handle) {
                            border_info.frame_offsets = fresh;
                        }
                        fresh
                    }
                    None => cached_insets,
                };

                let mut rect = RECT::default();
                let _ = GetWindowRect(target_hwnd, &mut rect);
                let (border_x, border_y, border_w, border_h) = self.border_rect_now(
                    target_handle,
                    (rect.left, rect.top, rect.right, rect.bottom),
                    frame_insets,
                    border_width,
                    border_offset,
                );
                // (Around the strip of tabs too, where the window has one.)
                let (border_y, border_h) =
                    border_rect_with_strip(border_y, border_h, self.strip_above(target_handle));

                let _ = SetWindowPos(
                    border_hwnd,
                    Some(target_hwnd),
                    border_x,
                    border_y,
                    border_w,
                    border_h,
                    // (A border that is kept out of sight stays so, and so
                    // does one whose window its program has hidden: the
                    // keyboard goes elsewhere as a window closes, and the
                    // change of colour showed the border again.)
                    if !IsWindowVisible(target_hwnd).as_bool()
                        || IsIconic(target_hwnd).as_bool()
                        || self.kept_out_of_sight(target_handle)
                    {
                        SWP_NOACTIVATE | SWP_FRAMECHANGED
                    } else {
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED
                    },
                );

                apply_border_window_region(
                    border_hwnd,
                    border_w,
                    border_h,
                    border_width,
                    border_offset,
                    border_style,
                );
            }

            // Force synchronous full repaint with new color
            let _ = RedrawWindow(
                Some(border_hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
            );

            // Re-apply layered attributes AFTER painting to force DWM to
            // re-read the window surface (DWM caches layered window surfaces
            // and only re-reads them when it detects a change).
            tone_border_window(border_hwnd, (r, g, b), self.classic_border_alpha(alpha));

            log::trace!(
                "Updated animated border visual for window {} to rgb({},{},{}) alpha {}",
                target_handle.0,
                r,
                g,
                b,
                alpha,
            );
        }
        self.sync_effects(target_handle);
        Ok(())
    }

    /// Hide border window (when target window is hidden)
    pub fn hide_border(&self, target_handle: WindowHandle) -> Result<()> {
        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about.
        unsafe {
            if let Some(border_info) = self.border_windows.get(&target_handle) {
                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    let _ = ShowWindow(border_hwnd, SW_HIDE);
                    log::trace!("Hid border for window");
                }
            }
        }
        self.auras
            .borrow()
            .set_visible(target_handle.to_hwnd(), false);
        Ok(())
    }

    /// Show border window (when target window is shown)
    pub fn show_border(&self, target_handle: WindowHandle) -> Result<()> {
        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about.
        unsafe {
            if let Some(border_info) = self.border_windows.get(&target_handle) {
                let target_hwnd = target_handle.to_hwnd();
                if !IsWindow(Some(target_hwnd)).as_bool()
                    || IsIconic(target_hwnd).as_bool()
                    || !IsWindowVisible(target_hwnd).as_bool()
                    || self.kept_out_of_sight(target_handle)
                {
                    return Ok(());
                }

                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    // Refresh frame insets (see update_border_position); fall
                    // back to the last known good value on transient failure.
                    let frame_insets = self
                        .query_frame_insets(target_hwnd)
                        .unwrap_or(border_info.frame_offsets);

                    let mut rect = RECT::default();
                    GetWindowRect(target_hwnd, &mut rect)?;
                    let (border_x, border_y, border_w, border_h) = self.border_rect_now(
                        target_handle,
                        (rect.left, rect.top, rect.right, rect.bottom),
                        frame_insets,
                        border_info.width,
                        border_info.offset,
                    );
                    // (Around the strip of tabs too, where the window has one.)
                    let (border_y, border_h) =
                        border_rect_with_strip(border_y, border_h, self.strip_above(target_handle));

                    SetWindowPos(
                        border_hwnd,
                        Some(target_hwnd),
                        border_x,
                        border_y,
                        border_w,
                        border_h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )?;
                    apply_border_window_region(
                        border_hwnd,
                        border_w,
                        border_h,
                        border_info.width,
                        border_info.offset,
                        border_info.style,
                    );
                    let _ = ShowWindow(border_hwnd, SW_SHOWNOACTIVATE);
                    let _ = RedrawWindow(
                        Some(border_hwnd),
                        None,
                        None,
                        RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
                    );
                    log::trace!("Showed border for window");
                }
            }
        }
        self.sync_effects(target_handle);
        Ok(())
    }

    /// Hide all border windows (used during expose mode)
    pub fn hide_all_borders(&self) {
        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about.
        unsafe {
            for border_info in self.border_windows.values() {
                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    let _ = ShowWindow(border_hwnd, SW_HIDE);
                }
            }
        }
        self.auras.borrow().set_all_visible(false);
    }

    /// Show all border windows (used when exiting expose mode)
    pub fn show_all_borders(&self) {
        // SAFETY: the border is a window of this thread's own
        // (`border_windows`), which only gevrek destroys; one that is gone is
        // left, and the window it is around is only asked about.
        unsafe {
            for (target_handle, border_info) in &self.border_windows {
                let target_hwnd = target_handle.to_hwnd();
                if !IsWindow(Some(target_hwnd)).as_bool()
                    || IsIconic(target_hwnd).as_bool()
                    || !IsWindowVisible(target_hwnd).as_bool()
                    || self.kept_out_of_sight(*target_handle)
                {
                    continue;
                }

                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    let _ = ShowWindow(border_hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
        let targets: Vec<WindowHandle> = self.border_windows.keys().copied().collect();
        for target in targets {
            self.sync_effects(target);
        }
    }

    /// Remove border when target window is destroyed
    pub fn remove_border(&mut self, target_handle: WindowHandle) -> Result<()> {
        self.first_paint.remove(&target_handle);
        self.auras.borrow_mut().remove(target_handle.to_hwnd());
        // SAFETY: the border is this thread's own window and is taken out of
        // `border_windows` with this: destroyed once, by who made it.
        unsafe {
            if let Some(border_info) = self.border_windows.remove(&target_handle) {
                // Also remove from O(1) lookup set
                self.border_hwnd_set.remove(&border_info.border_hwnd);

                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    DestroyWindow(border_hwnd)?;
                    log::debug!("Removed border for destroyed window");
                }
            }
        }
        Ok(())
    }

    /// Remove border overlays whose target or border HWND no longer exists.
    pub fn cleanup_stale_borders(&mut self) -> Result<usize> {
        let stale_targets = self
            .border_windows
            .iter()
            // SAFETY: plain questions about a window that may be gone:
            // Windows answers no for a handle that names none.
            .filter_map(|(target, border_info)| unsafe {
                let target_valid = IsWindow(Some(target.to_hwnd())).as_bool();
                let border_valid = IsWindow(Some(border_info.border_hwnd.to_hwnd())).as_bool();
                // (And a border around what is no program's own window:
                // one that became a menu's or a palette's after it was
                // given its border, or was given one before it was known
                // for what it is.)
                let bordered = crate::window_kind::of_window(target.to_hwnd().0 as isize)
                    == crate::window_kind::Kind::Ordinary;
                (!target_valid || !border_valid || !bordered).then_some(*target)
            })
            .collect::<Vec<_>>();

        let mut removed = 0;
        // SAFETY: the border is this thread's own window and is taken out of
        // `border_windows` with this: destroyed once, by who made it.
        unsafe {
            for target in stale_targets {
                self.auras.borrow_mut().remove(target.to_hwnd());
                if let Some(border_info) = self.border_windows.remove(&target) {
                    self.border_hwnd_set.remove(&border_info.border_hwnd);
                    let border_hwnd = border_info.border_hwnd.to_hwnd();
                    if IsWindow(Some(border_hwnd)).as_bool() {
                        DestroyWindow(border_hwnd)?;
                    }
                    removed += 1;
                }
            }
        }

        self.border_hwnd_set = self
            .border_windows
            .values()
            .map(|info| info.border_hwnd)
            .collect();
        // What was drawn around a window that has no border any more (a
        // border that could not be made again, for one) goes too.
        let bordered: HashSet<isize> = self
            .border_windows
            .keys()
            .map(|target| target.to_hwnd().0 as isize)
            .collect();
        self.auras
            .borrow_mut()
            .retain(|key| bordered.contains(&key));

        Ok(removed)
    }

    /// Destroy every border overlay owned by the WM.
    ///
    /// Used during shutdown and hard cleanup so border HWNDs cannot outlive the
    /// runtime if a target window was hidden, minimized, or destroyed mid-cycle.
    pub fn destroy_all_borders(&mut self) -> Result<usize> {
        self.auras.borrow_mut().clear();
        let borders = self.border_windows.drain().collect::<Vec<_>>();
        let mut destroyed = 0;

        // SAFETY: the border is this thread's own window and is taken out of
        // `border_windows` with this: destroyed once, by who made it.
        unsafe {
            for (_, border_info) in borders {
                self.border_hwnd_set.remove(&border_info.border_hwnd);
                let border_hwnd = border_info.border_hwnd.to_hwnd();
                if IsWindow(Some(border_hwnd)).as_bool() {
                    DestroyWindow(border_hwnd)?;
                    destroyed += 1;
                }
            }
        }

        Ok(destroyed)
    }

    // These use DWM's built-in border color API - much simpler and more reliable than overlay windows.
    // Only available on Windows 11 Build 22000+. Falls back gracefully on older versions.

    /// Set the native DWM border color on a window (Windows 11+)
    /// Uses DWMWA_BORDER_COLOR (attribute 34) for a thin, perfectly z-ordered border
    /// that is composited by DWM itself - no overlay window needed.
    pub fn set_native_border_color(
        &self,
        handle: WindowHandle,
        r: u8,
        g: u8,
        b: u8,
    ) -> Result<bool> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(false);
            }

            // COLORREF format: 0x00BBGGRR
            let color: u32 = (b as u32) << 16 | (g as u32) << 8 | (r as u32);

            let result = super::super::reach::dwm_set_window_attribute(
                hwnd,
                DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
                &color as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            if result.is_ok() {
                log::trace!(
                    "Set native border color ({},{},{}) on window {:?}",
                    r,
                    g,
                    b,
                    handle
                );
                Ok(true)
            } else {
                log::trace!("DWMWA_BORDER_COLOR not supported (requires Windows 11 22000+)");
                Ok(false)
            }
        }
    }
}
