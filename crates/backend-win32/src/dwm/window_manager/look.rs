//! How a window looks: clear or solid, its frame, its colours.

use super::*;

impl WindowManager {
    /// Remove minimize and maximize buttons from a window's title bar
    /// This is used by tiling WMs to prevent users from minimizing/maximizing
    pub fn remove_min_max_buttons(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            // A style change sends the window a message and waits for it.
            if !IsWindow(Some(hwnd)).as_bool() || is_hung(hwnd) {
                return Ok(());
            }

            // Get current window style
            let style = GetWindowLongW(hwnd, GWL_STYLE);

            // Remove minimize and maximize box styles
            const WS_MINIMIZEBOX: i32 = 0x00020000;
            const WS_MAXIMIZEBOX: i32 = 0x00010000;
            const WS_THICKFRAME: i32 = 0x00040000;
            // (Not from a window without a frame to resize it by, nor
            // from one without a title bar: what kind of window it is is
            // read from these very boxes there (`window_kind`), and it
            // would be another kind without them. A window without a
            // title bar shows no boxes to take away in any case.)
            const WS_CAPTION: i32 = 0x00C0_0000;
            if style & WS_THICKFRAME == 0 || style & WS_CAPTION != WS_CAPTION {
                return Ok(());
            }
            let new_style = style & !(WS_MINIMIZEBOX | WS_MAXIMIZEBOX);

            if new_style != style {
                *self
                    .caption_buttons_removed
                    .borrow_mut()
                    .entry(handle)
                    .or_insert(0) |= style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
                super::super::reach::set_window_long(hwnd, GWL_STYLE, new_style);
                // Force window to redraw its non-client area (title bar)
                super::super::reach::set_window_pos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(
                        hwnd,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                    ),
                )?;
                log::trace!("Removed min/max buttons from window: {:?}", handle);
            }
        }
        Ok(())
    }

    /// Restore minimize and maximize buttons to a window's title bar
    /// Used when a window is unmanaged (e.g., becomes floating)
    pub fn restore_min_max_buttons(&self, handle: WindowHandle) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() || is_hung(hwnd) {
                return Ok(());
            }

            // Get current window style
            let style = GetWindowLongW(hwnd, GWL_STYLE);

            // The boxes gevrek took away, and no other: a window that
            // never had a box to maximise it by does not get one.
            let Some(removed) = self.caption_buttons_removed.borrow_mut().remove(&handle) else {
                return Ok(());
            };
            let new_style = style | removed;

            if new_style != style {
                super::super::reach::set_window_long(hwnd, GWL_STYLE, new_style);
                // Force window to redraw its non-client area (title bar)
                super::super::reach::set_window_pos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(
                        hwnd,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                    ),
                )?;
                log::trace!("Restored min/max buttons to window: {:?}", handle);
            }
        }
        Ok(())
    }

    pub fn set_window_title(&self, handle: WindowHandle, title: &str) -> Result<()> {
        // SAFETY: the title ends with a zero and outlives the call; a window
        // that is gone is left.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                SetWindowTextW(hwnd, windows::core::PCWSTR(title_wide.as_ptr()))?;
            }
        }
        Ok(())
    }

    /// Restore native composition when Gevrek no longer needs per-window alpha.
    ///
    /// `WS_EX_LAYERED` is intentionally removed only when Gevrek added it.
    /// Application-owned layered windows retain their original rendering path.
    pub(super) fn restore_native_window_alpha(&mut self, handle: WindowHandle) -> Result<bool> {
        if is_hung(handle.to_hwnd()) {
            return Ok(false);
        }
        if !self.gevrek_layered_windows.remove(&handle) {
            return Ok(false);
        }
        super::super::hidden_journal::record_seen(handle);

        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowLongW, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED,
            };

            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if (ex_style & WS_EX_LAYERED.0 as i32) != 0 {
                    super::super::reach::set_window_long(
                        hwnd,
                        GWL_EXSTYLE,
                        ex_style & !(WS_EX_LAYERED.0 as i32),
                    );
                    super::super::reach::set_window_pos(
                        hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        nonblocking_swp(
                            hwnd,
                            SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER
                                | SWP_NOACTIVATE
                                | SWP_FRAMECHANGED,
                        ),
                    )?;
                }
            }
        }
        Ok(true)
    }

    /// Remove every layered style owned by Gevrek.
    ///
    /// This is part of graceful shutdown so applications return to their native
    /// DirectComposition path even if the WM exits during a fade.
    /// Give every window back what gevrek took from its frame: the boxes
    /// of its title bar, and the title bar itself. (When gevrek ends:
    /// they would else stay away until the window's program is started
    /// again.)
    /// Let down every window gevrek put above all others (one that was
    /// so before it is left so). Returns how many.
    pub fn give_back_topmost(&mut self) -> usize {
        let windows: Vec<WindowHandle> = self.made_topmost.borrow_mut().drain().collect();
        let mut given = 0;
        for handle in windows {
            let hwnd = handle.to_hwnd();
            // SAFETY: plain questions and one change of the order of a
            // window that may be gone (Windows refuses it then).
            unsafe {
                if !IsWindow(Some(hwnd)).as_bool()
                    || GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 == 0
                {
                    continue;
                }
                if super::super::reach::set_window_pos(
                    hwnd,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE),
                )
                .is_ok()
                {
                    given += 1;
                }
            }
        }
        given
    }

    pub fn restore_all_window_frames(&mut self) {
        let without_buttons: Vec<WindowHandle> = self
            .caption_buttons_removed
            .borrow()
            .keys()
            .copied()
            .collect();
        for handle in without_buttons {
            let _ = self.restore_min_max_buttons(handle);
        }
        let without_title: Vec<WindowHandle> = self.title_bar_hidden.keys().copied().collect();
        for handle in without_title {
            let _ = self.set_title_bar_visible(handle, true);
        }
        // A window gevrek made fullscreen gets its frame and its place
        // back. (It stayed without a frame, as large as the display,
        // until its program was started again.)
        let fullscreen: Vec<WindowHandle> = self.fullscreen_windows.keys().copied().collect();
        for handle in fullscreen {
            let _ = self.toggle_fullscreen(handle);
        }
        // One whose program does not answer keeps its fullscreen shape
        // (its style is changed by a message it would have to answer),
        // but it is not left above every other window: that change is
        // sent to it by post and asks nothing of it.
        for (handle, restore) in std::mem::take(&mut self.fullscreen_windows) {
            if restore.ex_style & WS_EX_TOPMOST.0 as i32 != 0 {
                continue;
            }
            let hwnd = handle.to_hwnd();
            // SAFETY: a plain question and one change of the order of a
            // window that may be gone (Windows refuses it then).
            unsafe {
                if IsWindow(Some(hwnd)).as_bool()
                    && GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0
                {
                    let _ = super::super::reach::set_window_pos(
                        hwnd,
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
    }

    pub fn restore_all_window_alpha_styles(&mut self) -> usize {
        for handle in self.stand_ins.handles() {
            self.end_stand_in(handle);
        }
        self.stand_ins.sweep();
        self.solid_later.clear();
        let handles = self
            .gevrek_layered_windows
            .iter()
            .copied()
            .collect::<Vec<_>>();
        let mut restored = 0;
        for handle in handles {
            match self.restore_native_window_alpha(handle) {
                Ok(true) => restored += 1,
                Ok(false) => {}
                Err(error) => {
                    log::warn!(
                        "Failed to restore native composition for {:?}: {}",
                        handle,
                        error
                    );
                }
            }
        }
        restored
    }

    pub fn set_window_alpha(&mut self, handle: WindowHandle, alpha: u8) -> Result<()> {
        // A window that is coming in stays unseen until it is there: the
        // strength asked for is its picture's meanwhile, and its own after.
        if self.stand_ins.has(handle) {
            let part = self.seen_part(handle.to_hwnd()).unwrap_or_default();
            self.stand_ins.set_alpha(handle, alpha, part);
            self.window_alphas.insert(handle, alpha);
            return Ok(());
        }
        // One that faded out stays unseen until it is hidden.
        if let Some((later, _)) = self.solid_later.get_mut(&handle) {
            *later = alpha;
            self.window_alphas.insert(handle, alpha);
            return Ok(());
        }
        self.apply_window_alpha(handle, alpha)
    }

    /// `set_window_alpha` without regard to a stand-in.
    pub(super) fn apply_window_alpha(&mut self, handle: WindowHandle, alpha: u8) -> Result<()> {
        // Changing the layered style sends the window a message and waits.
        // Not recorded, so the next focus-effects pass retries it.
        if is_hung(handle.to_hwnd()) {
            return Ok(());
        }
        if window_alpha_action(
            alpha,
            self.gevrek_layered_windows.contains(&handle),
            self.gevrek_layered_windows.contains(&handle),
        ) == WindowAlphaAction::RestoreNative
        {
            let _ = self.restore_native_window_alpha(handle)?;
            self.window_alphas.insert(handle, alpha);
            return Ok(());
        }

        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowLongW, GWL_EXSTYLE, WS_EX_LAYERED,
            };

            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);

                let layered = (ex_style & WS_EX_LAYERED.0 as i32) != 0;
                let gevrek_owned = self.gevrek_layered_windows.contains(&handle);
                if window_alpha_action(alpha, layered, gevrek_owned)
                    == WindowAlphaAction::SkipApplicationOwnedLayered
                {
                    // `UpdateLayeredWindow` and `SetLayeredWindowAttributes` are
                    // mutually disruptive for application-owned layered
                    // windows. Keep the application's renderer intact.
                    log::warn!(
                        "Skipping opacity {} for application-owned layered window {:?}",
                        alpha,
                        handle
                    );
                    self.window_alphas.insert(handle, 255);
                    return Ok(());
                }

                if (ex_style & WS_EX_LAYERED.0 as i32) == 0 {
                    super::super::reach::set_window_long(
                        hwnd,
                        GWL_EXSTYLE,
                        ex_style | WS_EX_LAYERED.0 as i32,
                    );
                    self.gevrek_layered_windows.insert(handle);
                }

                if let Err(error) = super::super::reach::set_layered_alpha(hwnd, alpha) {
                    let _ = self.restore_native_window_alpha(handle);
                    return Err(error.into());
                }
            }
        }
        self.window_alphas.insert(handle, alpha);
        if alpha > 0 {
            super::super::hidden_journal::record_seen(handle);
        }
        Ok(())
    }

    pub fn window_alpha(&self, handle: WindowHandle) -> u8 {
        self.window_alphas.get(&handle).copied().unwrap_or(255)
    }

    /// Configure the Windows compositor's native non-client rendering policy.
    ///
    /// DWM owns the actual shadow shape and blur on Windows. Gevrek can
    /// request native rendering, disable it, or return control to the window's
    /// own style without pretending to provide compositor-only controls.
    pub fn set_window_shadow_policy(
        &mut self,
        handle: WindowHandle,
        policy: ShadowPolicy,
    ) -> Result<bool> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                self.window_shadows.remove(&handle);
                return Ok(false);
            }

            // (One cut at its display's edge goes without the system's
            // frame until it is whole again, and has this then: given to
            // it now, its title bar was drawn on the display beside.)
            let applied =
                self.plain_frame.borrow().contains(&handle) || set_frame_rendering(hwnd, policy);
            if applied {
                self.window_shadows.insert(handle, policy);
            }
            Ok(applied)
        }
    }

    pub fn window_shadow_policy(&self, handle: WindowHandle) -> ShadowPolicy {
        self.window_shadows
            .get(&handle)
            .copied()
            .unwrap_or_default()
    }

    /// Cloak a window (Windows 11 feature for seamless hiding)
    ///
    /// Unlike ShowWindow(SW_HIDE), cloaking makes the window invisible
    /// without triggering minimize animations or focus changes.
    /// Perfect for workspace switching.
    pub fn cloak_window(&self, handle: WindowHandle, cloak: bool) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            // DWMWA_CLOAK = 13
            let cloak_value: i32 = if cloak { 1 } else { 0 };
            let result = super::super::reach::dwm_set_window_attribute(
                hwnd,
                DWMWINDOWATTRIBUTE(13), // DWMWA_CLOAK
                &cloak_value as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            if result.is_ok() {
                log::trace!("Window {} cloaked: {}", handle.0, cloak);
            } else {
                // Fallback to ShowWindow if cloaking not supported
                if cloak {
                    super::super::reach::show_window_async(hwnd, SW_HIDE);
                } else {
                    super::super::reach::show_window_async(hwnd, SW_SHOWNA);
                }
            }
            if cloak {
                super::super::hidden_journal::record_hidden(handle, result.is_ok());
                self.hide_owned_windows(handle);
            } else {
                super::super::hidden_journal::record_shown(handle);
                self.show_owned_windows(handle);
            }

            // Also handle border visibility
            if cloak {
                self.hide_border(handle)?;
            } else {
                self.show_border(handle)?;
            }
        }
        Ok(())
    }

    pub fn set_window_border_rule_color(
        &mut self,
        handle: WindowHandle,
        color: RuleColor,
    ) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            // DWMWA_BORDER_COLOR = 34
            let color_value: u32 = match color {
                RuleColor::Default => 0xFFFFFFFF,
                RuleColor::Hidden => 0xFFFFFFFE,
                RuleColor::Rgb { r, g, b } => (b as u32) << 16 | (g as u32) << 8 | (r as u32),
            };

            let _ = super::super::reach::dwm_set_window_attribute(
                hwnd,
                DWMWINDOWATTRIBUTE(34), // DWMWA_BORDER_COLOR
                &color_value as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            log::trace!("Set native border color for window {}", handle.0);
        }
        self.window_border_colors.insert(handle, color);
        Ok(())
    }

    pub fn window_border_color(&self, handle: WindowHandle) -> RuleColor {
        self.window_border_colors
            .get(&handle)
            .copied()
            .unwrap_or(RuleColor::Default)
    }

    pub fn set_window_caption_rule_color(
        &mut self,
        handle: WindowHandle,
        color: RuleColor,
    ) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            // DWMWA_CAPTION_COLOR = 35
            let color_value: u32 = match color {
                RuleColor::Default => 0xFFFFFFFF,
                RuleColor::Hidden => 0xFFFFFFFE,
                RuleColor::Rgb { r, g, b } => (b as u32) << 16 | (g as u32) << 8 | (r as u32),
            };

            let _ = super::super::reach::dwm_set_window_attribute(
                hwnd,
                DWMWINDOWATTRIBUTE(35), // DWMWA_CAPTION_COLOR
                &color_value as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            log::trace!("Set caption color for window {}", handle.0);
        }
        self.window_caption_colors.insert(handle, color);
        Ok(())
    }

    pub fn window_caption_color(&self, handle: WindowHandle) -> RuleColor {
        self.window_caption_colors
            .get(&handle)
            .copied()
            .unwrap_or(RuleColor::Default)
    }

    /// Set system backdrop type (Windows 11 - Mica, Acrylic, etc.)
    ///
    /// Backdrop types:
    /// - 0: Auto (system decides)
    /// - 1: None
    /// - 2: Mica (main backdrop)
    /// - 3: Acrylic (blur)
    /// - 4: Mica Alt (tabbed variant)
    pub fn set_system_backdrop(
        &mut self,
        handle: WindowHandle,
        backdrop_type: SystemBackdrop,
    ) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            // DWMWA_SYSTEMBACKDROP_TYPE = 38
            let backdrop_value: i32 = backdrop_type as i32;
            let result = super::super::reach::dwm_set_window_attribute(
                hwnd,
                DWMWINDOWATTRIBUTE(38), // DWMWA_SYSTEMBACKDROP_TYPE
                &backdrop_value as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            if result.is_ok() {
                log::trace!(
                    "Set system backdrop {:?} for window {}",
                    backdrop_type,
                    handle.0
                );
            }
        }
        self.window_backdrops.insert(handle, backdrop_type);
        Ok(())
    }

    pub fn window_backdrop(&self, handle: WindowHandle) -> SystemBackdrop {
        self.window_backdrops
            .get(&handle)
            .copied()
            .unwrap_or(SystemBackdrop::Auto)
    }

    /// Set window corner preference (Windows 11)
    ///
    /// Corner types:
    /// - 0: Default (let system decide)
    /// - 1: Do not round
    /// - 2: Round (default Windows 11 style)
    /// - 3: Round small (tighter radius)
    pub fn set_window_corner_preference(
        &mut self,
        handle: WindowHandle,
        corner: WindowCorner,
    ) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here; the attribute's value is a
        // local of the size the call is told.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }

            // DWMWA_WINDOW_CORNER_PREFERENCE = 33
            let corner_value: i32 = corner as i32;
            // (One cut at its display's edge is given them with its shape, at
            // the next pass, and keeps them once it is whole.)
            if let Some(asked) = self.corners_kept.borrow_mut().get_mut(&handle) {
                *asked = corner_value;
            } else {
                super::out_of_sight::give_corners(hwnd, corner_value);
            }
            self.cut.borrow_mut().entry(handle).and_modify(|cut| {
                cut.0 = Place::default();
            });

            log::trace!("Set corner preference {:?} for window {}", corner, handle.0);
        }
        self.window_corners.insert(handle, corner);
        Ok(())
    }

    pub fn window_corner_preference(&self, handle: WindowHandle) -> WindowCorner {
        self.window_corners
            .get(&handle)
            .copied()
            .unwrap_or(WindowCorner::Default)
    }
}
