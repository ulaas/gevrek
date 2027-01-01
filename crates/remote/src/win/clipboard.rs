//! The clipboard's text, both ways, while somebody looks.

use crate::screen::{locked, Screen};
use crate::session::Manners;
use anyhow::Result;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

/// Text, in the system's wide letters (`CF_UNICODETEXT`).
const TEXT: u32 = 13;

/// The clipboard, open until this goes, for one thread of this program at
/// a time. (Windows keeps other programs out, and not another thread that
/// opens it without a window too: the one that closes it first frees what
/// the other reads, and the heap is spoilt.)
struct Open(#[allow(dead_code)] MutexGuard<'static, ()>);

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

impl Open {
    fn now() -> Option<Self> {
        let alone = locked(&ONE_AT_A_TIME);
        // (Another program has it for a moment: tried again.)
        for _ in 0..10 {
            // SAFETY: no window; it is closed again as this goes.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self(alone));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by this thread, once.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Tell the viewers what is copied here, for as long as the screen is there. (The count of changes is looked
/// at, which costs next to nothing, and only while somebody looks.)
pub fn start(screen: Arc<Screen>, manners: Arc<Mutex<Manners>>) -> Result<()> {
    let screen = Arc::downgrade(&screen);
    std::thread::Builder::new()
        .name("gevrek-remote-clipboard".to_string())
        .spawn(move || {
            let mut seen = None;
            loop {
                // (The system tells of the clipboard only to a window, and this has none: one number is looked at, and only while somebody is there.)
                std::thread::sleep(Duration::from_millis(300));
                let Some(screen) = screen.upgrade() else {
                    return;
                };
                if !screen.is_watched() || !locked(&manners).clipboard {
                    // What is copied meanwhile is not sent later.
                    seen = None;
                    drop(screen);
                    std::thread::sleep(Duration::from_millis(700));
                    continue;
                }
                // SAFETY: it only answers a number.
                let count = unsafe { GetClipboardSequenceNumber() };
                if seen.replace(count).is_none_or(|before| before == count) {
                    continue;
                }
                if let Some(text) = now() {
                    screen.copied(0, &text);
                }
            }
        })?;
    Ok(())
}

/// The text that is there now, but not what a password manager put there.
pub fn now() -> Option<String> {
    // SAFETY: a constant name.
    let secret =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    // SAFETY: numbers only.
    if secret != 0 && unsafe { IsClipboardFormatAvailable(secret) }.is_ok() {
        return None;
    }
    read().map(|text| text.replace("\r\n", "\n"))
}

fn read() -> Option<String> {
    // SAFETY: numbers only.
    unsafe { IsClipboardFormatAvailable(TEXT) }.ok()?;
    let _open = Open::now()?;
    // SAFETY: the clipboard is open; its memory is read while it is locked
    // and no further than it reaches.
    unsafe {
        let memory = HGLOBAL(GetClipboardData(TEXT).ok()?.0);
        let letters = GlobalLock(memory) as *const u16;
        if letters.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(letters, GlobalSize(memory) / 2);
        let end = all.iter().position(|letter| *letter == 0);
        let text = String::from_utf16_lossy(&all[..end.unwrap_or(all.len())]);
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

pub fn put(text: &str) {
    let wide: Vec<u16> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let Some(_open) = Open::now() else {
        log::debug!("a viewer's text was not put on the clipboard: it is in use");
        return;
    };
    // SAFETY: the clipboard is open; the memory is as long as what is
    // written, and the system's once it took it (freed here where not).
    unsafe {
        if EmptyClipboard().is_err() {
            return;
        }
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else {
            return;
        };
        let to = GlobalLock(memory) as *mut u16;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
            let _ = GlobalUnlock(memory);
        }
        if to.is_null() || SetClipboardData(TEXT, Some(HANDLE(memory.0))).is_err() {
            let _ = GlobalFree(Some(memory));
        }
    }
}

#[cfg(test)]
mod tests {
    /// (Without [`super::Open`]'s lock this ended the program: its heap was
    /// spoilt. Only reads, and what is read is told nowhere.)
    #[test]
    fn threads_that_read_it_at_once_wait_for_each_other() {
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    for _ in 0..150 {
                        let _ = super::read();
                    }
                });
            }
        });
    }
}
