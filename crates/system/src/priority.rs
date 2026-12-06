//! gevrek's share of the processor while something else takes all of it
//! (a build on every core).
//!
//! The window manager, its helper and the shell are what the person moves
//! everything else with: a key, a drag, the panel. At the ordinary
//! priority they wait their turn behind the compiler's threads, and every
//! key and movement of the mouse waits with them (the input hooks are
//! answered on the window manager's thread). They take little time, so a
//! higher priority costs the rest next to nothing and gives them the time
//! they need when they need it.
//!
//! - The process: above the ordinary class (not "high": that is the
//!   system's own, the compositor's), and not slowed by Windows' power
//!   throttling (efficiency cores, a lower clock), which it applies to
//!   programs it sees as in the background: gevrek's are, having no
//!   window of their own in front.
//! - The thread that answers the input hooks: the highest within that
//!   class.
//!
//! Elsewhere nothing is changed yet.

/// The process is one the desktop is moved with: above the ordinary
/// priority, and never throttled. Called once at the start.
pub fn for_the_desktop(who: &str) {
    #[cfg(windows)]
    windows_impl::for_the_desktop(who);
    #[cfg(not(windows))]
    let _ = who;
}

/// This thread answers the input (the keyboard and mouse hooks): the
/// highest priority in its process's class.
pub fn for_input() {
    #[cfg(windows)]
    windows_impl::for_input();
}

#[cfg(windows)]
mod windows_impl {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, ProcessPowerThrottling, SetPriorityClass,
        SetProcessInformation, SetThreadPriority, ABOVE_NORMAL_PRIORITY_CLASS,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, THREAD_PRIORITY_HIGHEST,
    };

    pub fn for_the_desktop(who: &str) {
        // SAFETY: the process's own pseudo handle, which needs no closing,
        // and a constant.
        match unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) } {
            Ok(()) => log::debug!("{who} runs above the ordinary priority"),
            Err(error) => log::warn!("{who} keeps the ordinary priority: {error}"),
        }
        // Execution speed is in the mask, and not in the state: never
        // throttled.
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        // SAFETY: the process's own pseudo handle; the state lives through
        // the call, and its size is said with it.
        if let Err(error) = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                std::ptr::from_ref(&state).cast(),
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        } {
            log::debug!("{who} may be throttled by Windows to save power: {error}");
        }
    }

    pub fn for_input() {
        // SAFETY: the thread's own pseudo handle, which needs no closing,
        // and a constant.
        let raised = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        if let Err(error) = raised {
            log::warn!("the input thread keeps its process's priority: {error}");
        }
    }
}
