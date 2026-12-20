//! The windows that ask for attention: a program flashes its window's
//! taskbar button (`FlashWindow`, `FlashWindowEx`), as a chat does for a
//! new message, or a program that is not in front asks for the focus.
//!
//! The system tells it to the windows that asked to hear the shell's own
//! news (`RegisterShellHookWindow`): a window of no size, never shown, on
//! a thread of its own here, hears that a window flashes, that a window
//! was activated (it has the person's attention, then) and that a window
//! went. The window manager asks what changed ([`changed`]) as it asks
//! for the modifiers held: the thread wakes it.

use std::collections::BTreeSet;
use std::sync::Mutex;

/// The windows that ask for attention now, and those whose asking began
/// or ended since the window manager last asked.
struct Asking {
    now: BTreeSet<isize>,
    changed: Vec<(isize, bool)>,
}

static ASKING: Mutex<Asking> = Mutex::new(Asking {
    now: BTreeSet::new(),
    changed: Vec::new(),
});

/// What the shell's news say of a window (by the news' number).
const WINDOW_DESTROYED: usize = 2;
const WINDOW_ACTIVATED: usize = 4;
const RUDE_APP_ACTIVATED: usize = 0x8004;
const FLASH: usize = 0x8006;

/// What a piece of the shell's news does to the windows that ask: the
/// window, and whether it asks from now on (None: it changes nothing).
fn news(what: usize, window: isize) -> Option<bool> {
    match what {
        FLASH => Some(true),
        WINDOW_ACTIVATED | RUDE_APP_ACTIVATED | WINDOW_DESTROYED => Some(false),
        _ => None,
    }
    .filter(|_| window != 0)
}

/// Note what the news said; whether anything changed.
fn note(window: isize, asks: bool) -> bool {
    let Ok(mut asking) = ASKING.lock() else {
        return false;
    };
    let changed = if asks {
        asking.now.insert(window)
    } else {
        asking.now.remove(&window)
    };
    if changed {
        asking.changed.push((window, asks));
    }
    changed
}

/// Whether the window asks for attention now.
pub fn asks(window: isize) -> bool {
    ASKING
        .lock()
        .map(|asking| asking.now.contains(&window))
        .unwrap_or(false)
}

/// The windows whose asking began (`true`) or ended since this was last
/// asked, in the order they did.
pub fn changed() -> Vec<(isize, bool)> {
    ASKING
        .lock()
        .map(|mut asking| std::mem::take(&mut asking.changed))
        .unwrap_or_default()
}

/// A window the window manager itself gave the keyboard asks no longer
/// (the system does not always say so: a window activated by another
/// program's call is not news).
pub fn focused(window: isize) {
    note(window, false);
}

/// Start hearing the shell's news, once for the program.
pub fn start() {
    use std::sync::Once;
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let started = std::thread::Builder::new()
            .name("gevrek-attention".to_string())
            .spawn(serve);
        if let Err(error) = started {
            log::warn!("which windows ask for attention is not heard: {error}");
        }
    });
}

static NEWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// # Safety
/// Called by Windows alone, on the thread that made the window, with the
/// window and what belongs to the message.
unsafe extern "system" fn procedure(
    window: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;
    let news_message = NEWS.load(std::sync::atomic::Ordering::Relaxed);
    if news_message != 0 && message == news_message {
        // (The low word is what happened; the high bit is a variant of it.)
        let what = wparam.0 & 0xFFFF;
        if let Some(asks) = news(what, lparam.0) {
            if note(lparam.0, asks) {
                gevrek_host::wake::now();
            }
        }
        return windows::Win32::Foundation::LRESULT(0);
    }
    DefWindowProcW(window, message, wparam, lparam)
}

/// The thread: its window, and the messages for it.
fn serve() {
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, RegisterClassW, RegisterShellHookWindow,
        RegisterWindowMessageW, MSG, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    // SAFETY: the class and the window are this thread's own; the loop
    // ends when the program does.
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: w!("gevrek attention"),
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        NEWS.store(
            RegisterWindowMessageW(w!("SHELLHOOK")),
            std::sync::atomic::Ordering::Relaxed,
        );
        let window = match CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("gevrek attention"),
            w!("gevrek attention"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        ) {
            Ok(window) => window,
            Err(error) => {
                log::warn!("which windows ask for attention is not heard: {error}");
                return;
            }
        };
        if !RegisterShellHookWindow(window).as_bool() {
            log::warn!("which windows ask for attention is not heard: the system refused");
            return;
        }
        log::debug!("the windows that ask for attention are heard");
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that flashes asks; one that was activated, or went, asks
    /// no longer; each change is told once.
    #[test]
    fn a_flashing_window_asks_until_it_is_activated_or_gone() {
        assert_eq!(news(FLASH, 7), Some(true));
        assert_eq!(news(WINDOW_ACTIVATED, 7), Some(false));
        assert_eq!(news(RUDE_APP_ACTIVATED, 7), Some(false));
        assert_eq!(news(WINDOW_DESTROYED, 7), Some(false));
        assert_eq!(news(1, 7), None);
        assert_eq!(news(FLASH, 0), None);
        let window = 0x7_0001;
        changed();
        assert!(note(window, true));
        assert!(!note(window, true));
        assert!(asks(window));
        focused(window);
        assert!(!asks(window));
        let told: Vec<_> = changed()
            .into_iter()
            .filter(|(one, _)| *one == window)
            .collect();
        assert_eq!(told, [(window, true), (window, false)]);
    }
}
