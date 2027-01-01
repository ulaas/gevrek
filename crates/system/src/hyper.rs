//! Two things the keyboard can do besides its keys: a modifier pressed and
//! let go twice is a key of its own, and Caps Lock (or another key) held is
//! Ctrl, Alt, Shift and the Windows key together; pressed alone it is itself
//! still, another key, or nothing.
//!
//! Windows only. On Wayland the compositor has the keyboard (`caps:hyper`
//! among the options of the keyboard's layout does the second there), and
//! macOS wants a permission gevrek does not ask for.

use std::time::{Duration, Instant};

/// How long a tap may take, and how long after one the next may come.
const TAP: Duration = Duration::from_millis(250);
const BETWEEN: Duration = Duration::from_millis(300);

/// A key pressed and let go twice, with nothing else in between.
#[derive(Debug, Default)]
pub struct Taps {
    pressed: Option<Instant>,
    /// When the first tap ended.
    once: Option<Instant>,
}

impl Taps {
    /// The key went down or up. Says whether that was the second tap.
    pub fn key(&mut self, down: bool, now: Instant) -> bool {
        if down {
            // (A key that is held is told again and again.)
            self.pressed.get_or_insert(now);
            return false;
        }
        let Some(pressed) = self.pressed.take() else {
            return false;
        };
        let was_tap = now.duration_since(pressed) <= TAP;
        let first = self.once.take();
        if !was_tap {
            return false;
        }
        if first.is_some_and(|first| pressed.duration_since(first) <= BETWEEN) {
            return true;
        }
        self.once = Some(now);
        false
    }

    /// Something else was pressed: what was begun does not count.
    pub fn other(&mut self) {
        *self = Self::default();
    }
}

/// One key as four modifiers.
#[derive(Debug, Default)]
pub struct Hyper {
    held: bool,
    used: bool,
}

/// What is pressed in that key's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instead {
    Nothing,
    /// The four go down.
    Hold,
    /// The four come up; `alone`: nothing else was pressed meanwhile.
    Release {
        alone: bool,
    },
}

impl Hyper {
    pub fn key(&mut self, down: bool) -> Instead {
        match (down, self.held) {
            (true, false) => {
                *self = Self {
                    held: true,
                    used: false,
                };
                Instead::Hold
            }
            (false, true) => {
                self.held = false;
                Instead::Release { alone: !self.used }
            }
            _ => Instead::Nothing,
        }
    }

    /// Another key went down.
    pub fn other(&mut self) {
        self.used = true;
    }
}

/// What the held key does when it was pressed with no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alone {
    Itself,
    Nothing,
    Key(u16),
}

/// The key that is held for several, by Windows' numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub key: u16,
    /// Shift is among them.
    pub shift: bool,
    pub alone: Alone,
}

impl Held {
    /// The keys that go down for it: Ctrl, Alt, Shift and the Windows key,
    /// at the left.
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = u16> {
        const FOUR: [u16; 4] = [0xA2, 0xA4, 0xA0, 0x5B];
        let shift = self.shift;
        FOUR.into_iter().filter(move |key| shift || *key != 0xA0)
    }

    /// What is pressed after them when it was alone.
    pub fn after(&self, alone: bool) -> Option<u16> {
        match self.alone {
            _ if !alone => None,
            Alone::Itself => Some(self.key),
            Alone::Key(key) => Some(key),
            Alone::Nothing => None,
        }
    }
}

/// What is wanted of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wanted {
    /// The modifier that is tapped twice, by Windows' number for it (`0x11`
    /// Ctrl, `0x12` Alt, `0x10` Shift).
    pub twice: Option<u16>,
    pub hyper: Option<Held>,
}

#[cfg(windows)]
pub use self::windows::{listen, Listening};

#[cfg(windows)]
mod windows {
    use super::{Held, Hyper, Instead, Taps, Wanted};
    use crate::every_key::OWN_MARK;
    use std::cell::RefCell;
    use std::sync::mpsc;
    use std::time::Instant;
    use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
    };

    /// A key that is none: after it Windows does not take the modifiers
    /// that come up for a press of their own (the start menu, Office).
    const NONE: u16 = 0xE8;

    struct State {
        wanted: Wanted,
        taps: Taps,
        hyper: Hyper,
        tell: mpsc::Sender<()>,
    }

    thread_local! {
        // (The hook is called on the thread that put it in.)
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    /// The keyboard does it while this is kept.
    pub struct Listening {
        thread: u32,
    }

    impl Drop for Listening {
        fn drop(&mut self) {
            // SAFETY: a message to the thread this started, which ends by it.
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Begin. `twice` is called on a thread of its own, when the modifier
    /// was tapped twice. `None` when Windows refuses.
    pub fn listen(wanted: Wanted, mut twice: impl FnMut() + Send + 'static) -> Option<Listening> {
        let (tell, told) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            for () in told {
                twice();
            }
        });
        let (ready, is_ready) = mpsc::channel::<Option<u32>>();
        std::thread::spawn(move || {
            STATE.with_borrow_mut(|state| {
                *state = Some(State {
                    wanted,
                    taps: Taps::default(),
                    hyper: Hyper::default(),
                    tell,
                });
            });
            // SAFETY: the procedure is a function of this program, called on
            // this thread while it takes messages below, and taken out by it.
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(key_heard),
                    Some(HINSTANCE::default()),
                    0,
                )
            };
            let hook = match hook {
                Ok(hook) => hook,
                Err(error) => {
                    log::warn!("the keyboard cannot be heard: {error}");
                    let _ = ready.send(None);
                    return;
                }
            };
            // SAFETY: plain calls of this thread's; the message is ours.
            unsafe {
                let mut message = MSG::default();
                let _ = ready.send(Some(GetCurrentThreadId()));
                while GetMessageW(&mut message, None, 0, 0).as_bool() {}
                let _ = UnhookWindowsHookEx(hook);
            }
            // (Not one of the four stays down when this ends.)
            let held = STATE.with_borrow_mut(|state| state.take().filter(|s| s.hyper.held));
            if let Some(held) = held.and_then(|state| state.wanted.hyper) {
                press(&released(held));
            }
        });
        let thread = is_ready.recv().ok().flatten()?;
        Some(Listening { thread })
    }

    fn released(held: Held) -> Vec<(u16, bool)> {
        let none = [(NONE, true), (NONE, false)];
        let up = held.keys().rev().map(|key| (key, false));
        none.into_iter().chain(up).collect()
    }

    /// Press these keys (true), or let them go.
    fn press(keys: &[(u16, bool)]) {
        let events: Vec<INPUT> = keys
            .iter()
            .map(|(key, down)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(*key),
                        wScan: 0,
                        dwFlags: sent_as(*key, *down),
                        time: 0,
                        dwExtraInfo: OWN_MARK,
                    },
                },
            })
            .collect();
        // SAFETY: plain key events.
        unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) };
    }

    /// How a key is told to Windows. (Those at the right, the Windows keys
    /// and Insert are told apart from others by their being extended.)
    fn sent_as(key: u16, down: bool) -> KEYBD_EVENT_FLAGS {
        let extended = match key {
            0xA3 | 0xA5 | 0x5B | 0x5C | 0x2D => KEYEVENTF_EXTENDEDKEY,
            _ => KEYBD_EVENT_FLAGS(0),
        };
        if down {
            extended
        } else {
            extended | KEYEVENTF_KEYUP
        }
    }

    /// The modifier a key is, whichever side it is on.
    fn either_side(key: u16) -> u16 {
        match key {
            0xA0 | 0xA1 => 0x10,
            0xA2 | 0xA3 => 0x11,
            0xA4 | 0xA5 => 0x12,
            key => key,
        }
    }

    /// # Safety
    /// Called by Windows alone, on the thread that put the hook in. With a
    /// code that is not negative `lparam` is the address of a
    /// `KBDLLHOOKSTRUCT`, good until this returns.
    unsafe extern "system" fn key_heard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code < 0 {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo == OWN_MARK {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let key = event.vkCode as u16;
        // (What is pressed is pressed once the state is let go of:
        // `SendInput` may call this again on this thread.)
        let instead = STATE.with_borrow_mut(|state| {
            let state = state.as_mut()?;
            if Some(either_side(key)) == state.wanted.twice {
                // (A click with the key held is no tap.)
                let clicked = GetAsyncKeyState(0x01) & 1 != 0;
                if clicked && !down {
                    state.taps.other();
                } else if state.taps.key(down, Instant::now()) {
                    let _ = state.tell.send(());
                }
            } else {
                state.taps.other();
            }
            let held = state.wanted.hyper?;
            if key == held.key {
                return Some((held, state.hyper.key(down)));
            }
            if down {
                state.hyper.other();
            }
            None
        });
        let Some((held, instead)) = instead else {
            return CallNextHookEx(None, code, wparam, lparam);
        };
        match instead {
            Instead::Nothing => {}
            Instead::Hold => press(&held.keys().map(|key| (key, true)).collect::<Vec<_>>()),
            Instead::Release { alone } => {
                let mut keys = released(held);
                if let Some(key) = held.after(alone) {
                    keys.extend([(key, true), (key, false)]);
                }
                press(&keys);
            }
        }
        LRESULT(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_taps_are_a_key_and_nothing_else_is() {
        let begun = Instant::now();
        let run = |keys: &[(bool, u64)]| {
            let mut taps = Taps::default();
            keys.iter()
                .map(|(down, at)| taps.key(*down, begun + Duration::from_millis(*at)))
                .collect::<Vec<_>>()
        };
        let twice = [(true, 0), (false, 80), (true, 200), (false, 280)];
        assert_eq!(run(&twice), [false, false, false, true]);
        // (A third tap is the first of the next two.)
        let more = [&twice[..], &[(true, 400), (false, 450)]].concat();
        assert_eq!(run(&more).iter().filter(|one| **one).count(), 1);
        // Held too long, or too far apart.
        for keys in [
            [(true, 0), (false, 80), (true, 200), (false, 700)],
            [(true, 0), (false, 80), (true, 600), (false, 650)],
            [(true, 0), (false, 400), (true, 500), (false, 550)],
        ] {
            assert!(!run(&keys).contains(&true), "{keys:?}");
        }
        // With another key in between.
        let mut taps = Taps::default();
        taps.key(true, begun);
        taps.key(false, begun);
        taps.other();
        taps.key(true, begun);
        assert!(!taps.key(false, begun));
    }

    #[test]
    fn caps_lock_is_four_keys_while_it_is_held_and_itself_alone() {
        let mut hyper = Hyper::default();
        assert_eq!(hyper.key(true), Instead::Hold);
        // (Held, it is told again and again.)
        assert_eq!(hyper.key(true), Instead::Nothing);
        hyper.other();
        assert_eq!(hyper.key(false), Instead::Release { alone: false });
        assert_eq!(hyper.key(true), Instead::Hold);
        assert_eq!(hyper.key(false), Instead::Release { alone: true });
        assert_eq!(hyper.key(false), Instead::Nothing);
    }

    #[test]
    fn another_key_without_shift_does_what_it_is_told_to_alone() {
        let held = |shift: bool, alone: Alone| Held {
            key: 0xA3,
            shift,
            alone,
        };
        let keys = |held: Held| held.keys().collect::<Vec<_>>();
        assert_eq!(keys(held(true, Alone::Itself)), [0xA2, 0xA4, 0xA0, 0x5B]);
        assert_eq!(keys(held(false, Alone::Itself)), [0xA2, 0xA4, 0x5B]);
        for (alone, then) in [
            (Alone::Itself, Some(0xA3)),
            (Alone::Key(0x1B), Some(0x1B)),
            (Alone::Nothing, None),
        ] {
            assert_eq!(held(true, alone).after(true), then);
            assert_eq!(held(true, alone).after(false), None, "another was pressed");
        }
    }
}
