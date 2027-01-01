//! What a program of gevrek's costs, written into its log: how big its
//! file is, and every five minutes how much of the processor and of the
//! memory it took. On a desktop left alone both window manager and shell
//! should say next to nothing of the processor.

use std::time::{Duration, Instant};

/// How long each stretch is that is summed up.
const EVERY: Duration = Duration::from_secs(300);

/// What this process has used so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Used {
    /// The processor's time, of all its threads.
    pub processor: Duration,
    /// The memory it has in the machine, in bytes.
    pub memory: u64,
}

/// What it took between two looks this far apart, in words.
fn in_words(before: Used, now: Used, apart: Duration) -> String {
    let took = now.processor.saturating_sub(before.processor).as_secs_f64();
    format!(
        "{:.0} minutes: {took:.2} s of the processor ({:.2} % of one core), {} MB of memory",
        apart.as_secs_f64() / 60.0,
        100.0 * took / apart.as_secs_f64().max(0.001),
        now.memory / (1024 * 1024)
    )
}

/// Write the numbers of this program into its log, for as long as it runs,
/// beside it. (One look every five minutes: what is counted is not the
/// counting.)
pub fn keep() {
    let size = std::env::current_exe()
        .and_then(std::fs::metadata)
        .map_or(0, |file| file.len());
    log::info!("the program's file is {:.1} MB", size as f64 / 1e6);
    let started = std::thread::Builder::new()
        .name("gevrek-numbers".to_string())
        .spawn(|| {
            let (Some(mut before), mut looked) = (used(), Instant::now()) else {
                return log::debug!("the system does not say what a program uses");
            };
            loop {
                std::thread::sleep(EVERY);
                let Some(now) = used() else { return };
                log::info!("the last {}", in_words(before, now, looked.elapsed()));
                (before, looked) = (now, Instant::now());
            }
        });
    if let Err(error) = started {
        log::debug!("what gevrek uses is not written down: {error}");
    }
}

#[cfg(target_os = "linux")]
pub fn used() -> Option<Used> {
    // (Resident pages are the second number.)
    let pages: u64 = std::fs::read_to_string("/proc/self/statm")
        .ok()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    // SAFETY: asks for a number.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    Some(Used {
        processor: processor()?,
        memory: pages * u64::try_from(page).ok()?,
    })
}

#[cfg(target_os = "macos")]
pub fn used() -> Option<Used> {
    // (The most it ever had: what it has now is not told so simply.)
    Some(Used {
        processor: processor()?,
        memory: u64::try_from(usage()?.ru_maxrss).ok()?,
    })
}

#[cfg(unix)]
fn usage() -> Option<libc::rusage> {
    // SAFETY: nothing but numbers: all noughts are a valid one.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is there to be written for the call.
    let said = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    (said == 0).then_some(usage)
}

#[cfg(unix)]
fn processor() -> Option<Duration> {
    let usage = usage()?;
    let of = |time: libc::timeval| {
        Duration::from_secs(time.tv_sec as u64) + Duration::from_micros(time.tv_usec as u64)
    };
    Some(of(usage.ru_utime) + of(usage.ru_stime))
}

#[cfg(windows)]
pub fn used() -> Option<Used> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut ended, mut kernel, mut user) = Default::default();
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: all of them are there to be written for the calls, and the
    // size is that of the structure.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut ended,
            &mut kernel,
            &mut user,
        )
        .ok()?;
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut memory,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
        .ok()?;
    }
    // (In tenths of a microsecond.)
    let of = |time: FILETIME| {
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) * 100
    };
    Some(Used {
        processor: Duration::from_nanos(of(kernel) + of(user)),
        memory: memory.WorkingSetSize as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_stretch_took_is_said_in_words() {
        let used = |ms, memory: u64| Used {
            processor: Duration::from_millis(ms),
            memory: memory * 1024 * 1024,
        };
        assert_eq!(
            in_words(used(1000, 40), used(1600, 42), EVERY),
            "5 minutes: 0.60 s of the processor (0.20 % of one core), 42 MB of memory"
        );
    }

    #[test]
    fn this_program_uses_something() {
        let before = used().expect("the system says");
        assert!(before.memory > 100_000, "{before:?}");
        let until = Instant::now() + Duration::from_millis(60);
        while Instant::now() < until {
            std::hint::black_box(0);
        }
        let now = used().expect("the system says");
        assert!(now.processor > before.processor, "{before:?} {now:?}");
    }
}
