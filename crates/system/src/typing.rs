//! What is typed in any program, and typing for the person: what a
//! snippet's word needs to be replaced by its text wherever it is typed.
//!
//! Only while [`Typing`] is kept. Every letter is handed on and nothing of
//! it is kept or written here. Nothing is heard of this program's own
//! windows, nor of what gevrek itself typed.
//!
//! What is typed is heard on Windows only: on Linux the compositor hears it
//! itself (`typed.rs`) and hands none of it on, and macOS wants a permission
//! gevrek does not ask for. Typing for the person is there on Linux too.

/// What was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    Letter(char),
    /// Backspace.
    Back,
    /// Something after which what was typed before no longer counts: an
    /// arrow, Enter, a click, another window.
    Else,
}

#[cfg(windows)]
pub use self::windows::{in_password, listen, put, Typing};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::{paste, put};

#[cfg(windows)]
mod windows {
    use super::Typed;
    use crate::every_key::OWN_MARK;
    use std::sync::{mpsc, LazyLock, Mutex};
    use std::time::Duration;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, GetKeyboardLayout, SendInput, ToUnicodeEx, INPUT, INPUT_0,
        INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
        GetWindowLongW, GetWindowThreadProcessId, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, ES_PASSWORD, GUITHREADINFO, GWL_STYLE, KBDLLHOOKSTRUCT, MSG,
        WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
    };

    struct Key {
        key: u16,
        scan: u32,
        shift: bool,
        ctrl: bool,
        alt: bool,
        win: bool,
        caps: bool,
        clicked: bool,
        window: isize,
    }

    /// Where the hook hands the keys to: it has to be done at once, for
    /// every key of the machine waits for it.
    static HEARD: Mutex<Option<mpsc::Sender<Key>>> = Mutex::new(None);

    /// What is typed is heard while this is kept.
    pub struct Typing {
        thread: u32,
    }

    impl Drop for Typing {
        fn drop(&mut self) {
            // SAFETY: a message to the thread this started, which ends by it.
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Hear what is typed. `heard` is called on a thread of its own.
    /// `None` when Windows refuses, or it is listened to already.
    pub fn listen(mut heard: impl FnMut(Typed) + Send + 'static) -> Option<Typing> {
        let (tell, keys) = mpsc::channel::<Key>();
        {
            let mut to = HEARD.lock().unwrap_or_else(|error| error.into_inner());
            if to.is_some() {
                return None;
            }
            *to = Some(tell);
        }
        std::thread::spawn(move || {
            let mut window = 0;
            for key in keys {
                if key.clicked || key.window != window {
                    window = key.window;
                    heard(Typed::Else);
                }
                if let Some(typed) = read(&key) {
                    heard(typed);
                }
            }
        });
        let (ready, is_ready) = mpsc::channel::<Option<u32>>();
        std::thread::spawn(move || {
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
                    log::warn!("what is typed cannot be heard: {error}");
                    *HEARD.lock().unwrap_or_else(|error| error.into_inner()) = None;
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
            *HEARD.lock().unwrap_or_else(|error| error.into_inner()) = None;
        });
        let thread = is_ready.recv().ok().flatten()?;
        Some(Typing { thread })
    }

    /// # Safety
    /// Called by Windows alone, on the thread that put the hook in. With a
    /// code that is not negative `lparam` is the address of a
    /// `KBDLLHOOKSTRUCT`, good until this returns.
    unsafe extern "system" fn key_heard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if code >= 0 && down {
            let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if event.dwExtraInfo != OWN_MARK {
                let held = |key: i32| GetAsyncKeyState(key) < 0;
                let key = Key {
                    key: event.vkCode as u16,
                    scan: event.scanCode,
                    shift: held(0x10),
                    ctrl: held(0x11),
                    alt: held(0x12),
                    win: held(0x5B) || held(0x5C),
                    caps: GetKeyState(0x14) & 1 != 0,
                    // (Pressed since this was last asked.)
                    clicked: GetAsyncKeyState(0x01) & 1 != 0,
                    window: GetForegroundWindow().0 as isize,
                };
                if let Ok(heard) = HEARD.try_lock() {
                    if let Some(heard) = &*heard {
                        let _ = heard.send(key);
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    /// What a key types with what is held; `None` for one that types
    /// nothing and changes nothing (Shift, a dead accent).
    fn read(key: &Key) -> Option<Typed> {
        let mut process = 0;
        // SAFETY: plain questions; the number is ours.
        let thread =
            unsafe { GetWindowThreadProcessId(HWND(key.window as *mut _), Some(&mut process)) };
        // SAFETY: a plain question.
        if process == unsafe { GetCurrentProcessId() } {
            return Some(Typed::Else);
        }
        match key.key {
            // Shift, Ctrl, Alt, Caps Lock and the Windows keys.
            0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5 => return None,
            0x08 if !key.ctrl && !key.alt => return Some(Typed::Back),
            _ => {}
        }
        // (Ctrl and Alt together are AltGr: `@` on many keyboards.)
        if key.win || key.ctrl != key.alt {
            return Some(Typed::Else);
        }
        let mut state = [0u8; 256];
        let mut hold = |at: usize, held: bool| state[at] = if held { 0x80 } else { 0 };
        hold(0x10, key.shift);
        hold(0x11, key.ctrl);
        hold(0x12, key.alt);
        state[0x14] = u8::from(key.caps);
        let mut letters = [0u16; 8];
        // SAFETY: the state and the letters are ours, with their lengths.
        // (4: an accent that waits for its letter goes on waiting.)
        let count = unsafe {
            let layout = GetKeyboardLayout(thread);
            ToUnicodeEx(
                key.key as u32,
                key.scan,
                &state,
                &mut letters,
                4,
                Some(layout),
            )
        };
        match count {
            count if count < 0 => None,
            1 | 2 => char::decode_utf16(letters[..count as usize].iter().copied())
                .next()
                .and_then(Result::ok)
                .filter(|letter| !letter.is_control())
                .map(Typed::Letter)
                .or(Some(Typed::Else)),
            _ => Some(Typed::Else),
        }
    }

    /// Whether what is typed goes into a password's field, as far as the
    /// program says so: a terminal does not, for one. One that does not
    /// answer soon counts as no.
    pub fn in_password() -> bool {
        in_password_edit(focused()) || said_password()
    }

    /// The part of a window the keys go to, where it is a window itself.
    fn focused() -> HWND {
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: plain questions; the structure is ours and says its size.
        unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
            if thread == 0 || GetGUIThreadInfo(thread, &mut info).is_err() {
                return HWND::default();
            }
        }
        info.hwndFocus
    }

    /// A field of Windows' own kind that shows dots.
    fn in_password_edit(field: HWND) -> bool {
        if field.is_invalid() {
            return false;
        }
        let mut name = [0u16; 64];
        // SAFETY: a window that is gone answers with nothing; the name is
        // ours, with its length.
        let (length, style) = unsafe {
            (
                GetClassNameW(field, &mut name),
                GetWindowLongW(field, GWL_STYLE),
            )
        };
        let name = String::from_utf16_lossy(&name[..length.max(0) as usize]).to_lowercase();
        // (Other kinds of windows mean something else by the same bit.)
        name.contains("edit") && style & ES_PASSWORD != 0
    }

    /// What the program tells screen readers of the field. Asked on one
    /// thread that is kept for it: a program that hangs holds up only that.
    fn said_password() -> bool {
        static ASK: LazyLock<Mutex<mpsc::Sender<mpsc::Sender<bool>>>> = LazyLock::new(|| {
            let (ask, asked) = mpsc::channel::<mpsc::Sender<bool>>();
            std::thread::spawn(move || {
                // SAFETY: COM stays begun on this thread, which ends with
                // the program; what is asked of a field that is gone is an
                // error.
                let uia = unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                };
                let uia = match uia {
                    Ok(uia) => uia,
                    Err(error) => {
                        log::warn!("passwords' fields cannot be told apart: {error}");
                        return;
                    }
                };
                for answer in asked {
                    // SAFETY: as above.
                    let is = unsafe {
                        uia.GetFocusedElement()
                            .and_then(|field| field.CurrentIsPassword())
                    };
                    let _ = answer.send(is.is_ok_and(|is| is.as_bool()));
                }
            });
            Mutex::new(ask)
        });
        let (answer, answered) = mpsc::channel();
        let asked = ASK
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .send(answer);
        asked.is_ok() && answered.recv_timeout(Duration::from_millis(250)) == Ok(true)
    }

    /// Take `erase` letters away, type a text, and go `back` letters.
    pub fn put(erase: usize, text: &str, back: usize) {
        let event = |key: u16, scan: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: OWN_MARK,
                },
            },
        };
        let mut events = Vec::new();
        let mut key = |key: u16, scan: u16, flags: KEYBD_EVENT_FLAGS| {
            events.push(event(key, scan, flags));
            events.push(event(key, scan, flags | KEYEVENTF_KEYUP));
        };
        for _ in 0..erase {
            key(0x08, 0, KEYBD_EVENT_FLAGS(0));
        }
        for unit in text.replace("\r\n", "\n").encode_utf16() {
            match unit {
                0x0A => key(0x0D, 0, KEYBD_EVENT_FLAGS(0)),
                unit => key(0, unit, KEYEVENTF_UNICODE),
            }
        }
        for _ in 0..back {
            key(0x25, 0, KEYBD_EVENT_FLAGS(0));
        }
        // SAFETY: plain key events.
        unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) };
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_POPUP,
        };

        #[test]
        fn a_field_that_shows_dots_is_told_apart() {
            let is = |class: PCWSTR, style: i32| {
                // SAFETY: a window of this test's own, never shown.
                unsafe {
                    let style = WS_POPUP | WINDOW_STYLE(style as u32);
                    let field = CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class,
                        None,
                        style,
                        0,
                        0,
                        50,
                        20,
                        None,
                        None,
                        None,
                        None,
                    )
                    .unwrap();
                    let is = in_password_edit(field);
                    DestroyWindow(field).unwrap();
                    is
                }
            };
            assert!(is(w!("Edit"), ES_PASSWORD));
            assert!(!is(w!("Edit"), 0));
            assert!(!is(w!("Static"), ES_PASSWORD), "not a field");
            assert!(!in_password_edit(HWND::default()));
        }

        #[test]
        fn asking_the_program_in_front_does_not_take_long() {
            said_password(); // (The first time COM is begun.)
            let begun = std::time::Instant::now();
            said_password();
            let took = begun.elapsed();
            println!("asked in {took:?}");
            assert!(took < Duration::from_millis(400));
        }
    }
}
