//! Sleeping by itself: on battery, when nobody uses the session
//! (`desktop.session.sleep_after_minutes_on_battery`).
//!
//! Beside the lock and the displays (`lock.rs`), with every tick of the
//! host, and held off by the same things: a program that keeps the screen
//! awake, a window that fills the display. The time is counted from the
//! last moment there was a reason to be awake, the mains among them: a
//! machine unplugged after hours alone does not sleep in the hand that
//! unplugged it. Who sleeps the machine is logind, asked by `systemctl`;
//! the shell locks the screen before it does.

use crate::state::State;
use std::path::Path;
use std::time::{Duration, Instant};

/// How often it is looked whether the machine is on battery.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// Set in the environment, the machine is not put to sleep: it is logged.
const DRY_RUN: &str = "GEVREK_POWER_DRY_RUN";

/// When the machine is to sleep by itself.
#[derive(Debug)]
pub(crate) struct IdleSleep {
    /// When there last was a reason other than input to be awake.
    awake: Instant,
    /// When it was last looked whether the machine is on battery.
    looked: Option<Instant>,
}

impl IdleSleep {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            awake: now,
            looked: None,
        }
    }

    /// Whether the machine is to be put to sleep `now`, nobody having used
    /// the session since `input`. Once: after it the time counts anew, so
    /// that a machine that wakes up and is left alone sleeps again, and
    /// one that refuses is not asked with every tick.
    fn due(
        &mut self,
        now: Instant,
        input: Instant,
        after: Duration,
        kept_awake: bool,
        on_battery: impl FnOnce() -> bool,
    ) -> bool {
        if kept_awake {
            self.awake = now;
            return false;
        }
        let due = now.saturating_duration_since(input.max(self.awake)) >= after;
        let lately = self
            .looked
            .is_some_and(|looked| now.saturating_duration_since(looked) < LOOK_EVERY);
        if !due && lately {
            return false;
        }
        self.looked = Some(now);
        if !on_battery() {
            self.awake = now;
            return false;
        }
        if due {
            self.awake = now;
        }
        due
    }
}

/// Whether the machine runs on its battery, from the kernel's power
/// supplies in `folder`: it has a battery, and nothing feeds it.
fn on_battery(folder: &Path) -> bool {
    let Ok(supplies) = std::fs::read_dir(folder) else {
        return false;
    };
    let mut battery = false;
    for supply in supplies.flatten() {
        let read = |name: &str| {
            std::fs::read_to_string(supply.path().join(name))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        // A mouse or a headset has a battery too: not the machine's.
        if read("scope") == "Device" {
            continue;
        }
        if read("type") == "Battery" {
            battery = true;
        } else if !matches!(read("online").as_str(), "" | "0") {
            return false;
        }
    }
    battery
}

impl State {
    /// Put the machine to sleep when it is on battery and nobody has used
    /// the session for as long as
    /// `desktop.session.sleep_after_minutes_on_battery` says.
    pub(crate) fn tick_idle_sleep(&mut self) {
        // (The checks do not wait minutes: they say seconds.)
        let Some(after) = crate::lock::idle_time(
            "GEVREK_IDLE_SLEEP_SECONDS",
            self.config.desktop.session.sleep_after_minutes_on_battery,
        ) else {
            return;
        };
        let kept_awake = !self.idle_inhibitors.is_empty() || self.kept_awake_by_fullscreen();
        if !self.idle_sleep.due(
            Instant::now(),
            self.last_activity,
            after,
            kept_awake,
            || on_battery(Path::new("/sys/class/power_supply")),
        ) {
            return;
        }
        log::info!(
            "On battery, and nobody has used the session for {:.0} seconds: the machine sleeps",
            after.as_secs_f64()
        );
        // It wakes up with the lock screen shown, not dark.
        self.idled_off = true;
        if std::env::var_os(DRY_RUN).is_some_and(|value| !value.is_empty()) {
            log::info!("{DRY_RUN} is set: the machine is not put to sleep");
            return;
        }
        let launch = gevrek_model::settings::LaunchProfile {
            program: "systemctl".to_string(),
            args: vec!["--no-ask-password".to_string(), "suspend".to_string()],
            ..Default::default()
        };
        if let Err(error) = crate::launch::spawn(&launch) {
            log::warn!("The machine was not put to sleep: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFTER: Duration = Duration::from_secs(1800);

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn it_sleeps_once_on_battery_when_the_time_is_over() {
        let start = Instant::now();
        let mut sleep = IdleSleep::new(start);
        assert!(!sleep.due(start + seconds(1799), start, AFTER, false, || true));
        assert!(sleep.due(start + seconds(1800), start, AFTER, false, || true));
        // Awake again and nobody there: another whole time.
        assert!(!sleep.due(start + seconds(1801), start, AFTER, false, || true));
        assert!(!sleep.due(start + seconds(3599), start, AFTER, false, || true));
        assert!(sleep.due(start + seconds(3600), start, AFTER, false, || true));
    }

    #[test]
    fn input_begins_the_time_anew() {
        let start = Instant::now();
        let mut sleep = IdleSleep::new(start);
        let input = start + seconds(1000);
        assert!(!sleep.due(start + seconds(1800), input, AFTER, false, || true));
        assert!(sleep.due(start + seconds(2800), input, AFTER, false, || true));
    }

    #[test]
    fn on_the_mains_it_never_sleeps_and_unplugged_it_waits_the_whole_time() {
        let start = Instant::now();
        let mut sleep = IdleSleep::new(start);
        for second in (0..=7200).step_by(5) {
            assert!(!sleep.due(start + seconds(second), start, AFTER, false, || false));
        }
        assert!(!sleep.due(start + seconds(7210), start, AFTER, false, || true));
        assert!(!sleep.due(start + seconds(8990), start, AFTER, false, || true));
        assert!(sleep.due(start + seconds(9000), start, AFTER, false, || true));
    }

    #[test]
    fn what_keeps_the_screen_awake_holds_it_off_and_then_the_time_is_whole() {
        let start = Instant::now();
        let mut sleep = IdleSleep::new(start);
        assert!(!sleep.due(start + seconds(5000), start, AFTER, true, || true));
        assert!(!sleep.due(start + seconds(6799), start, AFTER, false, || true));
        assert!(sleep.due(start + seconds(6800), start, AFTER, false, || true));
    }

    #[test]
    fn the_supplies_are_not_read_with_every_tick() {
        let start = Instant::now();
        let mut sleep = IdleSleep::new(start);
        let mut looks = 0;
        for tick in 0..1000 {
            sleep.due(
                start + Duration::from_millis(tick * 100),
                start,
                AFTER,
                false,
                || {
                    looks += 1;
                    true
                },
            );
        }
        assert_eq!(looks, 10);
    }

    #[test]
    fn it_is_on_battery_when_there_is_one_and_nothing_feeds_it() {
        let folder = std::env::temp_dir().join(format!("gevrek-supplies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let supply = |name: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            for (file, text) in files {
                std::fs::write(folder.join(name).join(file), format!("{text}\n")).unwrap();
            }
        };
        assert!(!on_battery(&folder), "no such folder");
        // A desktop machine: the mains, and a mouse with a battery.
        supply("ac", &[("type", "Mains"), ("online", "0")]);
        supply("mouse", &[("type", "Battery"), ("scope", "Device")]);
        assert!(!on_battery(&folder));
        supply("battery", &[("type", "Battery"), ("status", "Discharging")]);
        supply("usb", &[("type", "USB"), ("online", "0")]);
        assert!(on_battery(&folder));
        // Fed through any of them, though the battery may still empty.
        supply("usb", &[("online", "1")]);
        assert!(!on_battery(&folder));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
