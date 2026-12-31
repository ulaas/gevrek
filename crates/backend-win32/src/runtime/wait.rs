//! How the runtime loop waits between passes.
//!
//! The loop used to sleep one animation frame after every pass, sixty
//! passes a second with nothing to do. Now it waits for work: for the
//! signal the hooks, the input thread and the IPC server give when they
//! have queued something (`gevrek_host::wake`), for a message to one of
//! this thread's own windows, or for the time after which the next pass is
//! due anyway.
//!
//! Much of a pass still looks things up instead of being told (the
//! foreground window, the configuration file, the stop and pause flags,
//! started programs), so an idle loop passes every [`IDLE_INTERVAL`]. While
//! something moves, and for [`SETTLE`] after the last work, it passes once
//! a frame as before.
//!
//! What moves on screen is moved once for each picture the display shows,
//! at the moment the display has shown the last one ([`composition`],
//! [`until_frame`]): moved more often, a window is asked to draw itself
//! at places nobody sees, falls behind, and the motion stutters; moved at
//! moments of its own, it is one picture ahead here and one behind there.
//! Such a wait is a few milliseconds long and has to end when it says, so
//! it is timed by a timer of its own ([`for_work`]): the time a wait is
//! given otherwise ends at the system's next tick, which can be 15 ms on.

use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    CreateEventW, CreateWaitableTimerExW, SetEvent, SetWaitableTimer,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MsgWaitForMultipleObjectsEx, MWMO_INPUTAVAILABLE, QS_ALLINPUT,
};

/// The longest an idle loop waits before it looks around on its own.
pub const IDLE_INTERVAL: Duration = Duration::from_millis(250);

/// How long after the last work the loop keeps passing once a frame: what
/// follows work (a window settling into its place, a layout still to be
/// made) is often seen by looking, not announced.
pub const SETTLE: Duration = Duration::from_millis(500);

/// The state the clients read is put together at least this often,
/// whatever happened: for what changes without anything saying so.
pub const STATE_AT_THE_LATEST: Duration = Duration::from_secs(10);

/// What a pass found, as far as the next wait depends on it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Activity {
    /// Something on screen is moving and has to be advanced every frame.
    pub animating: bool,
    /// How long ago the loop last had work (a command, an event, a key).
    pub since_work: Option<Duration>,
    /// The mouse is watched for focus-follows-mouse, this often.
    pub watch_mouse_every: Option<Duration>,
}

/// How long to wait for work before the next pass.
pub fn interval(frame: Duration, activity: Activity) -> Duration {
    let frame = frame.max(Duration::from_millis(1));
    if activity.animating || activity.since_work.is_some_and(|since| since < SETTLE) {
        return frame;
    }
    match activity.watch_mouse_every {
        Some(every) => every.clamp(frame, IDLE_INTERVAL.max(frame)),
        None => IDLE_INTERVAL.max(frame),
    }
}

/// When the display is given its pictures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Composition {
    /// The time from one picture to the next.
    pub period: Duration,
    /// How long until the next one.
    pub until_next: Duration,
}

/// The pace of what moves where neither the configuration nor a display
/// says one.
const UNTOLD: Duration = Duration::from_millis(16);

/// The pace what moves is moved at: once for each picture of the display,
/// or as often as `asked` (the configuration's `fps`), in whole pictures
/// of the display and never more often than it shows them. Without a
/// display to go by: as asked.
pub fn motion_frame(asked: Option<Duration>, refresh: Option<Duration>) -> Duration {
    let refresh = refresh.filter(|period| !period.is_zero());
    let Some(asked) = asked else {
        return refresh.unwrap_or(UNTOLD);
    };
    let asked = asked.max(Duration::from_millis(1));
    match refresh {
        Some(period) => {
            let pictures = (asked.as_secs_f64() / period.as_secs_f64())
                .round()
                .max(1.0);
            period.mul_f64(pictures)
        }
        None => asked,
    }
}

/// How long to wait for the next frame of a motion whose last frame was
/// `since_last` ago, at this `pace`: until the display's picture that
/// comes nearest to when the frame is due, or, without a display to go
/// by, until it is due.
pub fn until_frame(
    pace: Duration,
    since_last: Duration,
    composition: Option<Composition>,
) -> Duration {
    let left = pace.saturating_sub(since_last);
    let Some(composition) = composition.filter(|composition| !composition.period.is_zero()) else {
        return left;
    };
    let mut wait = composition.until_next;
    while wait + composition.period / 2 < left {
        wait += composition.period;
    }
    wait
}

/// When the compositor next gives the display a picture, and how often it
/// does. `None` where it does not say (no compositor, a session without
/// a display): the motion keeps its own time then.
pub fn composition() -> Option<Composition> {
    let mut info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    let (mut now, mut frequency) = (0i64, 0i64);
    // SAFETY: the structure is ours and says how large it is; the two
    // numbers are ours; the calls only fill them in.
    unsafe {
        DwmGetCompositionTimingInfo(HWND::default(), &mut info).ok()?;
        QueryPerformanceCounter(&mut now).ok()?;
        QueryPerformanceFrequency(&mut frequency).ok()?;
    }
    // (Copied out: the structure is packed.)
    let (period, last) = (info.qpcRefreshPeriod, info.qpcVBlank);
    composition_at(period, last, now.max(0) as u64, frequency.max(0) as u64)
}

/// [`composition`] from the system's numbers, all in ticks of its clock
/// (`frequency` of them a second): the time between two pictures, the
/// moment of one of them, and now.
fn composition_at(period: u64, picture: u64, now: u64, frequency: u64) -> Option<Composition> {
    if period == 0 || frequency == 0 {
        return None;
    }
    let time = |ticks: u64| Duration::from_secs_f64(ticks as f64 / frequency as f64);
    // (A display shows between 20 and 1000 pictures a second; anything
    // else is not a display's time.)
    if !(Duration::from_millis(1)..=Duration::from_millis(50)).contains(&time(period)) {
        return None;
    }
    let until_next = if picture > now {
        match (picture - now) % period {
            0 => period,
            left => left,
        }
    } else {
        period - (now - picture) % period
    };
    Some(Composition {
        period: time(period),
        until_next: time(until_next),
    })
}

/// A wait shorter than this is timed by the timer.
const TIMED_BELOW: Duration = Duration::from_millis(100);

/// The timer short waits are timed by: one that ends when it says, not at
/// the system's next tick. `None` where the system has none such (before
/// Windows 10 1803). Each thread that waits has its own (the loop's, in
/// the window manager): a timer set by one would end another's wait.
fn timer() -> Option<HANDLE> {
    thread_local! {
        static TIMER: OnceLock<Option<isize>> = const { OnceLock::new() };
    }
    TIMER.with(|timer| {
        *timer.get_or_init(|| {
            // SAFETY: an unnamed timer with default security; the handle
            // is never closed.
            match unsafe {
                CreateWaitableTimerExW(
                    None,
                    windows::core::PCWSTR::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
            } {
                Ok(handle) => Some(handle.0 as isize),
                Err(error) => {
                    log::debug!(
                        "No precise timer for the runtime loop ({error}); short waits end at the system's tick"
                    );
                    None
                }
            }
        })
    })
    .map(|raw| HANDLE(raw as *mut _))
}

/// The event the producers set. Auto-reset: one wait takes it, and a
/// signal given while the loop is busy is kept for its next wait.
fn signal() -> Option<HANDLE> {
    static SIGNAL: OnceLock<Option<isize>> = OnceLock::new();
    SIGNAL
        .get_or_init(|| {
            // SAFETY: an unnamed event with default security; the handle
            // lives as long as the process.
            match unsafe { CreateEventW(None, false, false, None) } {
                Ok(handle) => {
                    let raw = handle.0 as isize;
                    gevrek_host::wake::install(move || {
                        // SAFETY: the handle is never closed.
                        let _ = unsafe { SetEvent(HANDLE(raw as *mut _)) };
                    });
                    Some(raw)
                }
                Err(error) => {
                    log::warn!(
                        "No wake signal for the runtime loop ({error}); it passes once a frame"
                    );
                    None
                }
            }
        })
        .map(|raw| HANDLE(raw as *mut _))
}

/// Make the signal before anything can want to give it.
pub fn prepare() -> bool {
    signal().is_some()
}

/// Wait until there is work, a message for this thread, or `timeout` has
/// passed. Without the signal (it could not be made) the wait is never
/// longer than `frame`.
pub fn for_work(timeout: Duration, frame: Duration) {
    let Some(signal) = signal() else {
        std::thread::sleep(timeout.min(frame));
        return;
    };
    let milliseconds = timeout.as_millis().clamp(1, 60_000) as u32;
    if timeout < TIMED_BELOW {
        if let Some(timer) = timer() {
            // (From now, in tenths of a microsecond. Set anew for each
            // wait: one that ended for work leaves nothing behind.)
            let due = -((timeout.as_nanos() / 100).max(1) as i64);
            // SAFETY: two valid handles of this process's; the calls only
            // set the timer and wait. (The time given besides is for a
            // timer that does not fire.)
            unsafe {
                if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                    MsgWaitForMultipleObjectsEx(
                        Some(&[signal, timer]),
                        milliseconds + 20,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                    return;
                }
            }
        }
    }
    // SAFETY: one valid handle; the call only waits.
    unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&[signal]),
            milliseconds,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn an_idle_loop_waits_long_and_a_busy_one_a_frame() {
        assert_eq!(interval(FRAME, Activity::default()), IDLE_INTERVAL);
        let animating = Activity {
            animating: true,
            ..Activity::default()
        };
        assert_eq!(interval(FRAME, animating), FRAME);
        let just_worked = Activity {
            since_work: Some(Duration::from_millis(120)),
            ..Activity::default()
        };
        assert_eq!(interval(FRAME, just_worked), FRAME);
        let settled = Activity {
            since_work: Some(SETTLE),
            ..Activity::default()
        };
        assert_eq!(interval(FRAME, settled), IDLE_INTERVAL);
    }

    #[test]
    fn the_mouse_is_looked_at_as_often_as_focus_follows_mouse_asks() {
        let watching = |every: u64| Activity {
            watch_mouse_every: Some(Duration::from_millis(every)),
            ..Activity::default()
        };
        assert_eq!(interval(FRAME, watching(40)), Duration::from_millis(40));
        // Never more often than a frame, never more rarely than idle.
        assert_eq!(interval(FRAME, watching(0)), FRAME);
        assert_eq!(interval(FRAME, watching(900)), IDLE_INTERVAL);
    }

    #[test]
    fn a_frame_longer_than_the_idle_interval_is_kept() {
        let slow = Duration::from_millis(250);
        assert_eq!(interval(slow, Activity::default()), slow);
        assert_eq!(
            interval(
                Duration::ZERO,
                Activity {
                    animating: true,
                    ..Activity::default()
                }
            ),
            Duration::from_millis(1)
        );
    }

    fn ms(count: f64) -> Duration {
        Duration::from_secs_f64(count / 1000.0)
    }

    fn near(one: Duration, other: Duration) -> bool {
        one.abs_diff(other) < Duration::from_micros(20)
    }

    #[test]
    fn what_moves_is_moved_in_whole_pictures_of_the_display() {
        let picture = ms(1000.0 / 120.0);
        let display = Some(picture);
        // Nothing asked for: every picture, whatever the display's rate.
        assert_eq!(motion_frame(None, display), picture);
        assert_eq!(motion_frame(None, Some(ms(4.0))), ms(4.0));
        assert_eq!(motion_frame(None, None), UNTOLD);
        // Asked for more often than the display shows: once a picture.
        assert!(near(motion_frame(Some(ms(4.0)), display), ms(8.333)));
        assert!(near(motion_frame(Some(ms(8.0)), display), ms(8.333)));
        // Half as often: every second picture.
        assert!(near(motion_frame(Some(ms(16.0)), display), ms(16.667)));
        assert!(near(motion_frame(Some(ms(33.0)), display), ms(33.333)));
        // No display to go by: as asked, and never no time at all.
        assert_eq!(motion_frame(Some(ms(16.0)), None), ms(16.0));
        assert_eq!(motion_frame(Some(Duration::ZERO), None), ms(1.0));
        assert_eq!(motion_frame(Some(ms(16.0)), Some(Duration::ZERO)), ms(16.0));
    }

    #[test]
    fn a_frame_waits_for_the_picture_nearest_to_when_it_is_due() {
        let period = ms(8.0);
        let next_in = |until_next: f64| {
            Some(Composition {
                period,
                until_next: ms(until_next),
            })
        };
        let waits = |pace: f64, since_last: f64, until_next: f64, wanted: f64| {
            let wait = until_frame(ms(pace), ms(since_last), next_in(until_next));
            assert!(near(wait, ms(wanted)), "{wait:?}, not {wanted} ms");
        };
        // Once a picture, the last frame just made: the next picture.
        waits(8.0, 0.5, 7.4, 7.4);
        // Woken in between (an event came): still the next picture.
        waits(8.0, 5.0, 2.9, 2.9);
        // Woken a moment before the picture, and the frame made then: not
        // that picture again, the one after.
        waits(8.0, 0.1, 0.2, 8.2);
        // A pass that took longer than a picture: the next one, at once.
        waits(8.0, 13.0, 3.0, 3.0);
        // Every second picture: the first is let pass.
        waits(16.0, 0.5, 7.4, 15.4);
        waits(16.0, 8.5, 7.4, 7.4);
        // No display to go by: what is left of the frame.
        assert_eq!(until_frame(ms(16.0), ms(6.0), None), ms(10.0));
        assert_eq!(until_frame(ms(16.0), ms(40.0), None), Duration::ZERO);
    }

    #[test]
    fn the_next_picture_is_reckoned_from_the_systems_numbers() {
        // A clock of 10 000 ticks a second; a picture every 100 (10 ms).
        let at = |picture, now| composition_at(100, picture, now, 10_000).expect("a display");
        assert_eq!(at(1_000, 1_030).period, ms(10.0));
        // 30 ticks after a picture: 70 to the next.
        assert_eq!(at(1_000, 1_030).until_next, ms(7.0));
        // Many pictures later.
        assert_eq!(at(1_000, 5_030).until_next, ms(7.0));
        // The picture named is still to come.
        assert_eq!(at(1_000, 960).until_next, ms(4.0));
        assert_eq!(at(1_000, 760).until_next, ms(4.0));
        // At the very moment of one: a whole period.
        assert_eq!(at(1_000, 1_000).until_next, ms(10.0));
        assert_eq!(at(1_000, 900).until_next, ms(10.0));
        // Numbers that are no display's.
        assert_eq!(composition_at(0, 1_000, 1_030, 10_000), None);
        assert_eq!(composition_at(100, 1_000, 1_030, 0), None);
        assert_eq!(composition_at(5, 1_000, 1_030, 10_000), None);
        assert_eq!(composition_at(9_000, 1_000, 1_030, 10_000), None);
    }

    /// A short wait ends when it says. (Asked from the test below, after
    /// its own waits: a wait takes the signal, which that test gives.)
    fn a_short_wait_ends_when_it_says() {
        // (Another test of this process may give the signal meanwhile, and
        // the machine may be busy: most of them will do.)
        let waits: Vec<Duration> = (0..40)
            .map(|_| {
                let started = Instant::now();
                for_work(Duration::from_millis(4), Duration::from_millis(4));
                started.elapsed()
            })
            .collect();
        let in_time = waits
            .iter()
            .filter(|took| (ms(3.0)..ms(7.0)).contains(*took))
            .count();
        if timer().is_some() {
            assert!(in_time >= 30, "{in_time} of 40 in time: {waits:?}");
        }
    }

    #[test]
    fn a_wake_ends_the_wait_and_is_kept_for_the_next_one() {
        assert!(prepare());
        // Given before the wait: the wait returns at once.
        gevrek_host::wake::now();
        let started = Instant::now();
        for_work(Duration::from_secs(5), Duration::from_secs(5));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );

        // Given during the wait, from another thread.
        let waker = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            gevrek_host::wake::now();
        });
        let started = Instant::now();
        for_work(Duration::from_secs(5), Duration::from_secs(5));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        waker.join().unwrap();

        // Nothing given: the wait lasts its time. (Another test of this
        // process may give the signal meanwhile, so one of a few will do.)
        let lasted = (0..5).any(|_| {
            let started = Instant::now();
            for_work(Duration::from_millis(60), Duration::from_secs(5));
            started.elapsed() >= Duration::from_millis(40)
        });
        assert!(lasted);

        a_short_wait_ends_when_it_says();
    }
}
