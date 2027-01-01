//! What a window is: its names, its program, whether gevrek manages it.

use super::*;

impl WindowManager {
    pub fn initial_window_title(&self, handle: WindowHandle) -> String {
        self.initial_window_metadata
            .get(&handle)
            .map(|(title, _)| title.clone())
            .unwrap_or_else(|| self.get_window_title_live(handle))
    }

    pub fn initial_window_class(&self, handle: WindowHandle) -> String {
        self.initial_window_metadata
            .get(&handle)
            .map(|(_, class)| class.clone())
            .unwrap_or_else(|| self.get_window_class(handle))
    }

    pub fn find_windows_by_initial_match(
        &self,
        pattern: &str,
        class: bool,
        strategy: &crate::dwm::MatchStrategy,
        case_sensitive: bool,
    ) -> Vec<WindowHandle> {
        self.windows
            .keys()
            .filter(|&&handle| {
                let value = if class {
                    self.initial_window_class(handle)
                } else {
                    self.initial_window_title(handle)
                };
                if matches!(strategy, crate::dwm::MatchStrategy::Regex) {
                    return regex::RegexBuilder::new(pattern)
                        .case_insensitive(!case_sensitive)
                        .build()
                        .is_ok_and(|regex| regex.is_match(&value));
                }
                let (value, pattern) = if case_sensitive {
                    (value, pattern.to_string())
                } else {
                    (value.to_lowercase(), pattern.to_lowercase())
                };
                match strategy {
                    crate::dwm::MatchStrategy::Equals => value == pattern,
                    crate::dwm::MatchStrategy::Contains => value.contains(&pattern),
                    crate::dwm::MatchStrategy::StartsWith => value.starts_with(&pattern),
                    crate::dwm::MatchStrategy::EndsWith => value.ends_with(&pattern),
                    crate::dwm::MatchStrategy::Regex => {
                        unreachable!("a pattern is held against the text above")
                    }
                }
            })
            .copied()
            .collect()
    }

    pub fn preferred_window_size(&self, handle: WindowHandle) -> Option<(i32, i32)> {
        self.preferred_window_sizes.get(&handle).copied()
    }

    /// Check if a window is minimized (iconified)
    pub fn is_window_minimized(&self, handle: WindowHandle) -> bool {
        // SAFETY: a plain question about a window that may be gone.
        unsafe { IsIconic(handle.to_hwnd()).as_bool() }
    }

    /// Check live Windows visibility rather than the periodically refreshed
    /// snapshot. Workspace switching and scratchpads can change this between
    /// metadata refreshes.
    pub fn is_window_visible(&self, handle: WindowHandle) -> bool {
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        unsafe {
            IsWindow(Some(handle.to_hwnd())).as_bool()
                && IsWindowVisible(handle.to_hwnd()).as_bool()
                && !IsIconic(handle.to_hwnd()).as_bool()
        }
    }

    /// Check if a window should be excluded from window management
    /// Returns true if the window should NOT be managed (should be ignored)
    pub fn should_ignore_window(&self, handle: WindowHandle) -> bool {
        self.ignore_reason(handle).is_some()
    }

    /// Why a window is not managed, or `None` where it is. Asked again and
    /// again (for each event of a window): nothing is said here; the
    /// runtime says it once, when the window opens.
    pub fn ignore_reason(&self, handle: WindowHandle) -> Option<IgnoreReason> {
        gevrek_engine::counts::count(gevrek_engine::counts::Counted::IgnoreAsked);

        // CRITICAL: Always check for Gevrek internal windows FIRST, before any other logic
        // This ensures our own windows are NEVER managed, even if rules haven't been set up yet
        let class = class_of(handle.to_hwnd());
        if crate::window_kind::is_own_class(&class) {
            return Some(IgnoreReason::Own(class));
        }

        // A window on a display the configuration switches off is not ours.
        if crate::dwm::monitor::is_on_unmanaged_display(handle.to_hwnd()) {
            return Some(IgnoreReason::UnmanagedDisplay);
        }

        // (The window as Windows has it: gevrek's own number for a window
        // is another once a handle's value has been given out again.)
        let native = handle.to_hwnd().0 as isize;

        // Nor is what only passes by (a notification a program draws
        // itself, a display of the volume), nor what belongs to another
        // window (a dialog, a menu): `window_kind.rs`.
        let kind = crate::window_kind::of_window(native);
        if !kind.is_managed() {
            return Some(IgnoreReason::Kind(kind));
        }

        // Nor is one of a program with an administrator's rights, where
        // gevrek has none: Windows lets it be neither moved nor resized,
        // and a tile kept for it would stay empty (`elevated.rs`).
        // (With the helper that runs so too it is a window as any other:
        // `elevated_helper`.)
        if crate::elevated::window_is_beyond_reach(native)
            && !crate::elevated_helper::client::connected()
        {
            return Some(IgnoreReason::Elevated);
        }

        // If we have a RuleEngine, use it for filtering
        if let Some(rule_engine_arc) = &self.rule_engine {
            if let Ok(engine) = rule_engine_arc.lock() {
                // Build WindowInfo for rule checking
                // (A window that is gone meanwhile is nobody's to manage.)
                return match self.rule_window_info(handle) {
                    Some(rule_window_info) => {
                        let cloaked = rule_window_info.is_cloaked;
                        engine.ignored_by(&rule_window_info).map(|rule| {
                            if cloaked {
                                IgnoreReason::Cloaked(rule)
                            } else {
                                IgnoreReason::Rule(rule)
                            }
                        })
                    }
                    None => Some(IgnoreReason::Gone),
                };
            }
        }

        // Fallback: Basic hardcoded checks if no RuleEngine
        if let Some(window_info) = self.windows.get(&handle) {
            let title = window_info.title.to_lowercase();

            // Always ignore Gevrek's own windows (config editor, etc.)
            if title.contains("gevrek") {
                return Some(IgnoreReason::Fallback("its title says it is gevrek's"));
            }

            // Ignore common dialog/popup windows
            if title.contains("dialog") || title.contains("popup") {
                return Some(IgnoreReason::Fallback("its title says it is a dialog"));
            }
        }

        None
    }

    /// Whether a window floats: as a rule of the person's says; where none
    /// speaks of it, as the window itself is made (a dialog, a window of
    /// one size, one kept above the others: `window_kind::floats`); and
    /// else as the rules gevrek comes with say.
    pub fn should_float_window(&self, handle: WindowHandle) -> bool {
        let facts = self.rule_window_info(handle);
        let engine = self
            .rule_engine
            .as_ref()
            .and_then(|rule_engine| rule_engine.lock().ok());
        if let (Some(engine), Some(facts)) = (engine.as_ref(), facts.as_ref()) {
            if let Some(floating) = engine.floating_from_rules(facts) {
                return floating;
            }
        }
        if crate::window_kind::window_floats(handle.to_hwnd().0 as isize) {
            return true;
        }
        match (engine, facts) {
            (Some(engine), Some(facts)) => engine.should_float(&facts),
            _ => false,
        }
    }

    /// The window's identity, resolved once per window. The cached entry is
    /// revalidated against the owning pid, so a reused HWND is resolved again.
    pub fn window_identity(&self, handle: WindowHandle) -> WindowIdentity {
        let hwnd = handle.to_hwnd();
        // SAFETY: a plain question about a window that may be gone.
        let pid = unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            pid
        };
        if let Some(identity) = self.identities.borrow().get(&handle) {
            if pid != 0 && identity.pid == pid {
                return identity.clone();
            }
        }
        let class = class_of(hwnd);
        // A UWP frame belongs to ApplicationFrameHost.exe; the app itself is
        // the process of its CoreWindow child. Rules match the app. Until the
        // child exists (app still starting) the identity is not cached, so it
        // is resolved again on the next lookup.
        let (app_pid, cacheable) = if class == UWP_FRAME_CLASS {
            match uwp_app_pid(hwnd) {
                Some(app_pid) => (app_pid, true),
                None => (pid, false),
            }
        } else {
            (pid, true)
        };
        let identity = WindowIdentity {
            pid,
            class,
            path: if app_pid == 0 {
                String::new()
            } else {
                process_image_path(app_pid)
            },
        };
        if pid != 0 && cacheable {
            self.identities
                .borrow_mut()
                .insert(handle, identity.clone());
        }
        identity
    }

    /// Query the window class name for a given handle.
    pub fn get_window_class(&self, handle: WindowHandle) -> String {
        self.window_identity(handle).class
    }

    /// Query the executable name (e.g. "notepad.exe") for a given window handle.
    pub fn get_window_exe(&self, handle: WindowHandle) -> String {
        self.get_window_path(handle)
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The smallest size a window's program lets it have (what it
    /// answers to `WM_GETMINMAXINFO`, as when its edge is dragged), in
    /// pixels; `None` where it names none or does not answer in time.
    /// Asked once for each window and kept.
    pub fn smallest_window_size(&self, handle: WindowHandle) -> Option<(i32, i32)> {
        if let Some(known) = self.smallest_window_sizes.borrow().get(&handle) {
            return *known;
        }
        let mut limits = MINMAXINFO::default();
        // SAFETY: the message carries a pointer to `limits`, which lives
        // until the call returns; the system carries the structure to
        // the window's program and back. A program that hangs is not
        // waited for.
        let answered = unsafe {
            SendMessageTimeoutW(
                handle.to_hwnd(),
                WM_GETMINMAXINFO,
                WPARAM(0),
                LPARAM(&mut limits as *mut MINMAXINFO as isize),
                SMTO_ABORTIFHUNG,
                40,
                None,
            )
        };
        let least = (limits.ptMinTrackSize.x, limits.ptMinTrackSize.y);
        let named = (answered.0 != 0 && (least.0 > 0 || least.1 > 0))
            .then_some((least.0.max(0), least.1.max(0)));
        self.smallest_window_sizes
            .borrow_mut()
            .insert(handle, named);
        named
    }

    /// Query the process ID that owns a window.
    pub fn get_window_pid(&self, handle: WindowHandle) -> Option<u32> {
        // SAFETY: a plain question about a window that may be gone.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(handle.to_hwnd(), Some(&mut pid));
            (pid != 0).then_some(pid)
        }
    }

    /// Query the full executable path for a given window handle.
    pub fn get_window_path(&self, handle: WindowHandle) -> String {
        self.window_identity(handle).path
    }

    /// Get the current title of a window (live query, not cached).
    pub fn get_window_title_live(&self, handle: WindowHandle) -> String {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
        // SAFETY: the buffer is ours and the call is told how long it is; the
        // caption Windows keeps is read, the program is not asked.
        unsafe {
            let hwnd = handle.to_hwnd();
            let mut buf: [u16; 256] = [0; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                String::from_utf16_lossy(&buf[0..len as usize])
            } else {
                String::new()
            }
        }
    }

    pub fn find_windows_by_match(
        &self,
        pattern: &str,
        match_kind: &crate::dwm::MatchKind,
        match_strategy: &crate::dwm::MatchStrategy,
        case_sensitive: bool,
    ) -> Vec<WindowHandle> {
        self.windows
            .keys()
            .filter(|&&handle| {
                self.window_matches(handle, pattern, match_kind, match_strategy, case_sensitive)
            })
            .copied()
            .collect()
    }

    pub fn window_matches(
        &self,
        handle: WindowHandle,
        pattern: &str,
        match_kind: &crate::dwm::MatchKind,
        match_strategy: &crate::dwm::MatchStrategy,
        case_sensitive: bool,
    ) -> bool {
        let value = match match_kind {
            crate::dwm::MatchKind::Title => self.get_window_title_live(handle),
            crate::dwm::MatchKind::Class => self.get_window_class(handle),
            crate::dwm::MatchKind::Exe => self.get_window_exe(handle),
            crate::dwm::MatchKind::Path => self.get_window_path(handle),
            crate::dwm::MatchKind::AppId => {
                gevrek_engine::contract::app_id_of_exe(&self.get_window_exe(handle))
            }
            _ => return false,
        };
        if matches!(match_strategy, crate::dwm::MatchStrategy::Regex) {
            return regex::RegexBuilder::new(pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map(|regex| regex.is_match(&value))
                .unwrap_or(false);
        }
        let (value, pattern) = if case_sensitive {
            (value, pattern.to_string())
        } else {
            (value.to_lowercase(), pattern.to_lowercase())
        };
        match match_strategy {
            crate::dwm::MatchStrategy::Equals => value == pattern,
            crate::dwm::MatchStrategy::Contains => value.contains(&pattern),
            crate::dwm::MatchStrategy::StartsWith => value.starts_with(&pattern),
            crate::dwm::MatchStrategy::EndsWith => value.ends_with(&pattern),
            crate::dwm::MatchStrategy::Regex => {
                unreachable!("a pattern is held against the text above")
            }
        }
    }
}
