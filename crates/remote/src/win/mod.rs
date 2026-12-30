//! Windows: the displays through desktop duplication (the system says what
//! changed and keeps the picture on the graphics card), the keyboard and
//! mouse through `SendInput`.
//!
//! What Windows keeps for itself is out of reach of any program that is
//! not a part of it: the lock screen and its question for an
//! administrator cannot be seen or answered from afar, and the windows of
//! programs that run as an administrator take no input from here unless
//! gevrek does too.

mod capture;
pub mod clipboard;
mod input;
mod pointer;
mod window;

pub use input::input;
pub use window::{ask_to_close, open_windows, show_window};

use crate::screen::{Placed, Rect, Screen, Surface};
use crate::session::Manners;
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Monitor {
    /// `\\.\DISPLAY1`
    device: String,
    rect: Rect,
}

/// The displays, from left to right and top to bottom.
fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn one(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list below, which outlives the
        // enumeration; the information is asked for with its size.
        unsafe {
            let found = &mut *(found.0 as *mut Vec<Monitor>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let end = info.szDevice.iter().position(|letter| *letter == 0);
                found.push(Monitor {
                    device: String::from_utf16_lossy(
                        &info.szDevice[..end.unwrap_or(info.szDevice.len())],
                    ),
                    rect: Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top),
                });
            }
        }
        BOOL(1)
    }
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: the list lives through the call, and only the callback above
    // writes to it, on this thread.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut found as isize)) };
    found.retain(|monitor| !monitor.rect.is_empty());
    found.sort_by_key(|monitor| (monitor.rect.x, monitor.rect.y));
    found
}

/// `\\.\DISPLAY1` as it is said to a person.
fn plain(device: &str) -> String {
    device.trim_start_matches(r"\\.\").to_string()
}

pub fn display_names() -> Vec<String> {
    monitors()
        .iter()
        .map(|monitor| plain(&monitor.device))
        .collect()
}

/// Whether the desktop is out of reach: the lock screen, or Windows asks
/// for an administrator.
fn out_of_reach() -> bool {
    // SAFETY: no pointers; the desktop that is opened is closed again.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(desktop) => {
                let _ = CloseDesktop(desktop);
                false
            }
            Err(_) => true,
        }
    }
}

/// A display that is being captured, until this goes.
struct Capture {
    monitor: Monitor,
    placed: Placed,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Capture whenever somebody looks, on threads of their own.
pub fn start(screen: Arc<Screen>, manners: Arc<Mutex<Manners>>) -> Result<()> {
    // SAFETY: a constant. (It fails where it is so already.)
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    clipboard::start(Arc::clone(&screen), Arc::clone(&manners))?;
    std::thread::Builder::new()
        .name("gevrek-remote-displays".to_string())
        .spawn(move || {
            let mut captures: Vec<Capture> = Vec::new();
            loop {
                if !screen.is_watched() {
                    if !captures.is_empty() {
                        captures.clear();
                        // SAFETY: a constant: the displays may go off again.
                        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
                    }
                    screen.watched.wait(Duration::from_secs(3600));
                    continue;
                }
                let monitors = monitors();
                let known = captures.iter().map(|capture| &capture.monitor);
                if !monitors.is_empty() && !known.eq(monitors.iter()) {
                    // SAFETY: constants: the displays stay on meanwhile.
                    unsafe {
                        SetThreadExecutionState(
                            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED,
                        )
                    };
                    input::wake_displays();
                    captures = begin(&screen, &manners, monitors, captures);
                }
                screen.watched.wait(Duration::from_millis(500));
            }
        })?;
    Ok(())
}

fn begin(
    screen: &Arc<Screen>,
    manners: &Arc<Mutex<Manners>>,
    monitors: Vec<Monitor>,
    before: Vec<Capture>,
) -> Vec<Capture> {
    let left = monitors.iter().map(|m| m.rect.x).min().unwrap_or(0);
    let top = monitors.iter().map(|m| m.rect.y).min().unwrap_or(0);
    let kept: Vec<(String, Placed)> = before
        .iter()
        .map(|capture| (capture.monitor.device.clone(), capture.placed.clone()))
        .collect();
    // (Their threads end here: a display is duplicated once at a time.)
    drop(before);
    let placed: Vec<Placed> = monitors
        .iter()
        .map(|monitor| Placed {
            x: monitor.rect.x - left,
            y: monitor.rect.y - top,
            surface: kept
                .iter()
                .find(|(device, placed)| {
                    *device == monitor.device
                        && placed.surface.width == monitor.rect.width
                        && placed.surface.height == monitor.rect.height
                })
                .map_or_else(
                    || {
                        Arc::new(Surface::new(
                            &plain(&monitor.device),
                            monitor.rect.width,
                            monitor.rect.height,
                        ))
                    },
                    |(_, placed)| Arc::clone(&placed.surface),
                ),
        })
        .collect();
    log::info!("{} displays are captured", placed.len());
    screen.set_displays(placed.clone());
    monitors
        .into_iter()
        .zip(placed)
        .map(|(monitor, placed)| {
            let stop = Arc::new(AtomicBool::new(false));
            let of = capture::Of {
                screen: Arc::clone(screen),
                manners: Arc::clone(manners),
                device: monitor.device.clone(),
                placed: placed.clone(),
                stop: Arc::clone(&stop),
            };
            let thread = std::thread::Builder::new()
                .name("gevrek-remote-capture".to_string())
                .spawn(move || capture::run(&of))
                .inspect_err(|error| log::error!("a display is not captured: {error}"))
                .ok();
            Capture {
                monitor,
                placed,
                stop,
                thread,
            }
        })
        .collect()
}
