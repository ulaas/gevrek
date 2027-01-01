//! Windows minimized, over a whole display, and without their title bar.

use super::*;

impl WindowManager {
    /// Minimise a window as gevrek does it: it fades where it stands (as
    /// a window that is closed does, where windows have a way out), and is
    /// minimised when it is gone. Windows' own way, the window flying to
    /// its button on the taskbar, is switched off (`opening`).
    pub fn minimize_window(&mut self, handle: WindowHandle) -> Result<()> {
        if !self.window_exists(handle) {
            anyhow::bail!("Window {:?} no longer exists", handle);
        }
        if self.animation_scheduler.is_close_pending(handle) {
            return Ok(());
        }
        self.end_stand_in(handle);
        let fades = self
            .animation_scheduler
            .scope_enabled(TransitionScope::Explicit)
            && self.animation_scheduler.profile().window_exit_style != WindowTransitionStyle::None;
        if fades {
            let alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
            if self
                .animation_scheduler
                .schedule_exit_opacity(handle, alpha, Instant::now())
            {
                if let Ok(rect) = self.get_window_rect(handle) {
                    self.exit_restore
                        .insert(handle, ExitRestore { rect, alpha });
                }
                self.minimise_after_exit.insert(handle);
                let _ = self.hide_border(handle);
                return Ok(());
            }
        }
        self.minimize_window_at_once(handle);
        Ok(())
    }

    pub(super) fn minimize_window_at_once(&self, handle: WindowHandle) {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                show_window_nonblocking(hwnd, SW_MINIMIZE);
            }
        }
    }

    /// Windows' own movement of a window (flying to the taskbar when it is
    /// minimised and back, growing when it is maximised) switched off for
    /// it, or on again. Off for every window gevrek manages or hides:
    /// it moves them, and both at once were seen (`opening`).
    pub fn set_system_transitions(&self, handle: WindowHandle, off: bool) {
        // SAFETY: a plain attribute of a window; one that is gone has none.
        unsafe {
            super::super::opening::set_transitions_off(handle.to_hwnd(), off);
        }
    }

    /// Whether a window that opens comes in with a movement of gevrek's.
    pub fn brings_windows_in(&self) -> bool {
        self.animation_scheduler
            .scope_enabled(TransitionScope::Explicit)
            && self.animation_scheduler.profile().window_enter_style != WindowTransitionStyle::None
    }

    /// Every window gevrek knows does without Windows' own movements
    /// (until `opening::give_all_back`).
    pub fn still_all_windows(&self) {
        for handle in self.windows.keys() {
            self.set_system_transitions(*handle, true);
        }
    }

    pub fn is_window_pinned(&self, handle: WindowHandle) -> bool {
        // SAFETY: a plain question about a window that may be gone.
        unsafe {
            let ex_style = GetWindowLongW(handle.to_hwnd(), GWL_EXSTYLE);
            (ex_style & WS_EX_TOPMOST.0 as i32) != 0
        }
    }

    pub fn is_window_fullscreen(&self, handle: WindowHandle) -> bool {
        self.fullscreen_windows.contains_key(&handle)
    }

    /// A window got the keyboard: a window gevrek made fullscreen is above
    /// everything (the panel too) while it is the one, and among the
    /// other windows while another window of its display is, which would
    /// lie under it and not be seen. With the keyboard on another display
    /// it stays as it is: a film goes on filling its display while one
    /// works beside it.
    pub(super) fn fullscreen_follows_keyboard(&self, focused: WindowHandle) {
        for (window, restore) in &self.fullscreen_windows {
            // (One that was kept above everything before stays so.)
            if restore.ex_style & WS_EX_TOPMOST.0 as i32 != 0 {
                continue;
            }
            let hwnd = window.to_hwnd();
            let has_keyboard = *window == focused;
            // SAFETY: plain questions about windows that may be gone.
            unsafe {
                if !has_keyboard
                    && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
                        != MonitorFromWindow(focused.to_hwnd(), MONITOR_DEFAULTTONEAREST)
                {
                    continue;
                }
                let above = GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0;
                if above == has_keyboard {
                    continue;
                }
                let level = if has_keyboard {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                let _ = super::super::reach::set_window_pos(
                    hwnd,
                    Some(level),
                    0,
                    0,
                    0,
                    0,
                    nonblocking_swp(
                        hwnd,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    ),
                );
            }
        }
    }

    /// Toggle a borderless, monitor-sized fullscreen state while preserving the
    /// window's previous style, bounds, and maximized state. The window
    /// fills the whole display, over the panel.
    pub fn toggle_fullscreen(&mut self, handle: WindowHandle) -> Result<bool> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                self.fullscreen_windows.remove(&handle);
                anyhow::bail!("Window {:?} no longer exists", handle);
            }
            // A style is changed by a message the window answers: one
            // that does not answer would hold the whole loop up (and,
            // as gevrek stops, everything it still has to give back).
            if is_hung(hwnd) {
                anyhow::bail!("Window {:?} does not answer", handle);
            }

            if let Some(restore) = self.fullscreen_windows.remove(&handle) {
                super::super::reach::set_window_long(hwnd, GWL_STYLE, restore.style);
                super::super::reach::set_window_long(hwnd, GWL_EXSTYLE, restore.ex_style);
                // (No longer above the panel, unless it was kept above
                // everything before.)
                let level = if restore.ex_style & WS_EX_TOPMOST.0 as i32 != 0 {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                };
                super::super::reach::set_window_pos(
                    hwnd,
                    Some(level),
                    restore.rect.left,
                    restore.rect.top,
                    restore.rect.right - restore.rect.left,
                    restore.rect.bottom - restore.rect.top,
                    nonblocking_swp(hwnd, SWP_NOOWNERZORDER | SWP_FRAMECHANGED),
                )?;
                if restore.was_maximized {
                    show_window_nonblocking(hwnd, SW_MAXIMIZE);
                }
                self.show_border(handle)?;
                return Ok(false);
            }

            let was_maximized = IsZoomed(hwnd).as_bool();
            if was_maximized {
                show_window_nonblocking(hwnd, SW_RESTORE);
            }

            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect)?;
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);

            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut monitor_info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut monitor_info).as_bool() {
                anyhow::bail!("Failed to query monitor for window {:?}", handle);
            }

            self.fullscreen_windows.insert(
                handle,
                FullscreenRestore {
                    rect,
                    style,
                    ex_style,
                    was_maximized,
                },
            );

            let borderless = style
                & !(WS_CAPTION.0 as i32
                    | WS_THICKFRAME.0 as i32
                    | WS_MINIMIZEBOX.0 as i32
                    | WS_MAXIMIZEBOX.0 as i32);
            super::super::reach::set_window_long(hwnd, GWL_STYLE, borderless);
            let bounds = monitor_info.rcMonitor;
            // Above the panel while it has the keyboard: the panel is
            // above every window and asks Windows for no room, so a
            // window that fills the display lay under it. (With the
            // keyboard elsewhere it is among the other windows:
            // `fullscreen_follows_keyboard`.)
            let level = if GetForegroundWindow() == hwnd {
                HWND_TOPMOST
            } else {
                HWND_TOP
            };
            super::super::reach::set_window_pos(
                hwnd,
                Some(level),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                nonblocking_swp(hwnd, SWP_NOOWNERZORDER | SWP_FRAMECHANGED),
            )?;
            self.hide_border(handle)?;
            Ok(true)
        }
    }

    /// Whether Gevrek removed this window's title bar.
    pub fn is_title_bar_hidden(&self, handle: WindowHandle) -> bool {
        self.title_bar_hidden.contains_key(&handle)
    }

    /// Show or hide the window title bar (`WS_CAPTION`) while preserving the
    /// original style so it can be restored exactly. This generalizes the
    /// style-stripping mechanism used by the borderless fullscreen path.
    pub fn set_title_bar_visible(&mut self, handle: WindowHandle, visible: bool) -> Result<()> {
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if !IsWindow(Some(hwnd)).as_bool() {
                self.title_bar_hidden.remove(&handle);
                anyhow::bail!("Window {:?} no longer exists", handle);
            }
            // (As for fullscreen: not asked of a window that does not
            // answer.)
            if is_hung(hwnd) {
                anyhow::bail!("Window {:?} does not answer", handle);
            }

            if visible {
                let Some(style) = self.title_bar_hidden.remove(&handle) else {
                    return Ok(());
                };
                super::super::reach::set_window_long(hwnd, GWL_STYLE, style);
            } else {
                if self.title_bar_hidden.contains_key(&handle) {
                    return Ok(());
                }
                let style = GetWindowLongW(hwnd, GWL_STYLE);
                self.title_bar_hidden.insert(handle, style);
                super::super::reach::set_window_long(
                    hwnd,
                    GWL_STYLE,
                    style & !(WS_CAPTION.0 as i32),
                );
            }
            super::super::reach::set_window_pos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                nonblocking_swp(
                    hwnd,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                ),
            )?;
        }
        Ok(())
    }

    /// Show of the tiles what the engine asks for while a tiled window is
    /// dragged (nothing: they go).
    pub fn show_swap_hints(&mut self, hints: &gevrek_engine::contract::SwapHints) {
        self.swap_marks.show(hints);
    }

    /// Toggle the window title bar, returning `true` when it is now visible.
    pub fn toggle_title_bar(&mut self, handle: WindowHandle) -> Result<bool> {
        let hidden = self.is_title_bar_hidden(handle);
        self.set_title_bar_visible(handle, hidden)?;
        Ok(hidden)
    }
}
