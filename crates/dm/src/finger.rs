//! A password that was typed already is checked at once, and not after a
//! finger was waited for.
//!
//! Where a system takes fingers, its shared PAM stack (Fedora's
//! `system-auth`, Debian's `common-auth`) asks the reader before it asks
//! for a password. gevrek takes a finger beside the password, by a service
//! of its own, and has the password when it goes to that stack: the wait
//! there (half a minute and more) only kept the person from their desktop.
//!
//! `pam_fprintd` gives up, as "not available", when its thread has a SIGINT
//! waiting (it is how Ctrl+C at a `sudo` goes on to the password). So the
//! thread that checks is given one that nobody else gets: it is blocked
//! there, so it does nothing but wait to be read.

/// Run `check`, a talk with PAM whose password is known, without a wait for
/// a finger in it. SIGINT is as it was for the thread afterwards.
pub fn passed_over<T>(check: impl FnOnce() -> T) -> T {
    // SAFETY: the sets are made empty before they are used, every pointer
    // is to a local that outlives its call, and the signal is raised only
    // once this thread blocks it, so it is never delivered: what is left
    // of it is taken back before the mask is.
    unsafe {
        let mut interrupt: libc::sigset_t = std::mem::zeroed();
        let mut before: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut interrupt);
        libc::sigaddset(&mut interrupt, libc::SIGINT);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &interrupt, &mut before) != 0 {
            return check();
        }
        libc::pthread_kill(libc::pthread_self(), libc::SIGINT);
        // (Put back however the check ends.)
        let _restored = Restored { interrupt, before };
        check()
    }
}

struct Restored {
    interrupt: libc::sigset_t,
    before: libc::sigset_t,
}

impl Drop for Restored {
    fn drop(&mut self) {
        let now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: both sets were filled by `passed_over`; a null place for
        // the signal's details is allowed.
        unsafe {
            while libc::sigtimedwait(&self.interrupt, std::ptr::null_mut(), &now) > 0 {}
            libc::pthread_sigmask(libc::SIG_SETMASK, &self.before, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::passed_over;

    fn state() -> (bool, bool) {
        // SAFETY: the sets are filled by the calls they are given to.
        unsafe {
            let mut blocked: libc::sigset_t = std::mem::zeroed();
            let mut waiting: libc::sigset_t = std::mem::zeroed();
            libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut blocked);
            libc::sigpending(&mut waiting);
            (
                libc::sigismember(&blocked, libc::SIGINT) == 1,
                libc::sigismember(&waiting, libc::SIGINT) == 1,
            )
        }
    }

    #[test]
    fn the_signal_waits_for_the_check_alone() {
        assert_eq!(state(), (false, false));
        assert_eq!(passed_over(state), (true, true));
        // (Not read by anybody: taken back, and nothing was ended by it.)
        assert_eq!(state(), (false, false));
    }
}
