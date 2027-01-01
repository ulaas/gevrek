//! That the window manager is to end, asked for from any thread: by the
//! server, a signal, a fault. The loop looks at it in each of its passes
//! (and is woken for one), and whoever else waits for it is told. (It was a
//! flag behind a lock that the server looked at five times a second, for as
//! long as gevrek ran.)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

type Told = Box<dyn FnOnce() + Send>;

/// The one wish of a process to end, shared by all who may have it.
#[derive(Clone, Default)]
pub struct Stop(Arc<Inner>);

#[derive(Default)]
struct Inner {
    asked: AtomicBool,
    told: Mutex<Vec<Told>>,
}

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// It is to end. Asked twice, it is as once.
    pub fn ask(&self) {
        let told = {
            let mut told = self.0.told.lock().unwrap_or_else(PoisonError::into_inner);
            self.0.asked.store(true, Ordering::Release);
            std::mem::take(&mut *told)
        };
        for tell in told {
            tell();
        }
        crate::wake::now();
    }

    pub fn is_asked(&self) -> bool {
        self.0.asked.load(Ordering::Acquire)
    }

    /// Call this once it is asked, on the thread that asks; at once where it
    /// was asked already.
    pub fn when_asked(&self, tell: impl FnOnce() + Send + 'static) {
        let mut told = self.0.told.lock().unwrap_or_else(PoisonError::into_inner);
        if self.is_asked() {
            drop(told);
            return tell();
        }
        told.push(Box::new(tell));
    }
}

impl std::fmt::Debug for Stop {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "Stop({})", self.is_asked())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn who_waits_is_told_once_also_when_late() {
        let stop = Stop::new();
        let told = Arc::new(AtomicUsize::new(0));
        let count = |told: &Arc<AtomicUsize>| {
            let told = Arc::clone(told);
            move || {
                told.fetch_add(1, Ordering::SeqCst);
            }
        };
        stop.when_asked(count(&told));
        assert!(!stop.is_asked());
        assert_eq!(told.load(Ordering::SeqCst), 0);
        let other = stop.clone();
        std::thread::spawn(move || other.ask())
            .join()
            .expect("asked");
        assert!(stop.is_asked());
        stop.ask();
        assert_eq!(told.load(Ordering::SeqCst), 1);
        stop.when_asked(count(&told));
        assert_eq!(told.load(Ordering::SeqCst), 2);
    }
}
