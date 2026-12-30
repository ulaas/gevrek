//! A viewer's keyboard and mouse, as if they were this machine's. gevrek's
//! own keys work from afar too: the window manager hears these as it hears
//! any others.

use crate::screen::{Layout, Screen};
use crate::{Input, Key};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, SendInput, VkKeyScanExW, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
    MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_SWAPBUTTON,
};

pub fn input(_: Arc<Screen>) -> Result<Box<dyn Input>> {
    Ok(Box::new(Sent::default()))
}

fn send(inputs: &[INPUT]) {
    // SAFETY: a list of whole structures, with the size of one.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if (sent as usize) < inputs.len() {
        log::debug!("Windows did not take a viewer's input (a locked desktop does not)");
    }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// A move by nothing: displays that are off go on.
pub fn wake_displays() {
    send(&[mouse(0, 0, 0, MOUSEEVENTF_MOVE)]);
}

/// How a key was pressed, to let go of the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pressed {
    /// By its place on the keyboard.
    Scan(u8),
    /// By what Windows calls it; whether it is one of the added keys.
    Named(u16, bool),
    /// A letter no key of the layout types: it is typed, not held.
    Letter(char),
}

impl Pressed {
    fn inputs(self, down: bool) -> Vec<INPUT> {
        let up = if down {
            KEYBD_EVENT_FLAGS(0)
        } else {
            KEYEVENTF_KEYUP
        };
        let added = |added| {
            if added {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            }
        };
        match self {
            Self::Scan(code) => vec![key(
                0,
                u16::from(code & 0x7f),
                KEYEVENTF_SCANCODE | up | added(code & 0x80 != 0),
            )],
            Self::Named(vk, is_added) => vec![key(vk, 0, up | added(is_added))],
            Self::Letter(letter) => letter
                .encode_utf16(&mut [0; 2])
                .iter()
                .map(|unit| key(0, *unit, KEYEVENTF_UNICODE | up))
                .collect(),
        }
    }
}

/// The keys that type nothing, by their keysyms: what Windows calls them,
/// and whether they are among the added ones.
fn named(sym: u32) -> Option<(u16, bool)> {
    Some(match sym {
        0xff08 => (0x08, false),
        0xff09 | 0xfe20 => (0x09, false),
        0xff0d => (0x0d, false),
        0xff13 => (0x13, false),
        0xff14 => (0x91, false),
        0xff1b => (0x1b, false),
        0xff50 => (0x24, true),
        0xff51 => (0x25, true),
        0xff52 => (0x26, true),
        0xff53 => (0x27, true),
        0xff54 => (0x28, true),
        0xff55 => (0x21, true),
        0xff56 => (0x22, true),
        0xff57 => (0x23, true),
        0xff61 => (0x2c, true),
        0xff63 => (0x2d, true),
        0xff67 => (0x5d, true),
        0xff7f => (0x90, true),
        0xff8d => (0x0d, true),
        0xffaa => (0x6a, false),
        0xffab => (0x6b, false),
        0xffac | 0xffae => (0x6e, false),
        0xffad => (0x6d, false),
        0xffaf => (0x6f, true),
        // The number pad's digits, and what they are without Num Lock.
        0xffb0..=0xffb9 => ((sym - 0xffb0) as u16 + 0x60, false),
        0xff95 => (0x24, false),
        0xff96 => (0x25, false),
        0xff97 => (0x26, false),
        0xff98 => (0x27, false),
        0xff99 => (0x28, false),
        0xff9a => (0x21, false),
        0xff9b => (0x22, false),
        0xff9c => (0x23, false),
        0xff9d => (0x0c, false),
        0xff9e => (0x2d, false),
        0xff9f => (0x2e, false),
        0xffbe..=0xffd5 => ((sym - 0xffbe) as u16 + 0x70, false),
        0xffe1 => (0xa0, false),
        0xffe2 => (0xa1, false),
        0xffe3 => (0xa2, false),
        0xffe4 => (0xa3, true),
        0xffe5 => (0x14, false),
        // (Meta is what a Mac calls Alt or Command.)
        0xffe7 | 0xffe9 => (0xa4, false),
        0xffe8 | 0xffea | 0xfe03 => (0xa5, true),
        0xffeb => (0x5b, true),
        0xffec => (0x5c, true),
        0xffff => (0x2e, true),
        0x1008_ff11 => (0xae, true),
        0x1008_ff12 => (0xad, true),
        0x1008_ff13 => (0xaf, true),
        0x1008_ff14 => (0xb3, true),
        0x1008_ff15 => (0xb2, true),
        0x1008_ff16 => (0xb1, true),
        0x1008_ff17 => (0xb0, true),
        _ => return None,
    })
}

/// The letter a keysym types.
fn letter(sym: u32) -> Option<char> {
    match sym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(sym),
        // (Letters from before keysyms knew Unicode.)
        0x1aa => Some('Ş'),
        0x1ba => Some('ş'),
        0x2a9 => Some('İ'),
        0x2ab => Some('Ğ'),
        0x2b9 => Some('ı'),
        0x2bb => Some('ğ'),
        0x20ac => Some('€'),
        0x100_0100..=0x110_ffff => char::from_u32(sym - 0x100_0000),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Sent {
    keys: HashMap<Key, Pressed>,
    /// Which of the left, middle, right, back and forward buttons are down.
    buttons: Vec<u8>,
}

impl Sent {
    fn is_held(&self, names: &[u16]) -> bool {
        self.keys
            .values()
            .any(|key| matches!(key, Pressed::Named(vk, _) if names.contains(vk)))
    }

    /// The key that types what a viewer says was typed.
    fn by_name(&self, sym: u32) -> Option<Pressed> {
        if let Some((vk, added)) = named(sym) {
            return Some(Pressed::Named(vk, added));
        }
        let letter = letter(sym)?;
        let mut units = [0; 2];
        let [unit] = letter.encode_utf16(&mut units) else {
            return Some(Pressed::Letter(letter));
        };
        // SAFETY: no pointers but one that may be none; the layout is that
        // of the window that will get the key.
        let found = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
            VkKeyScanExW(*unit, GetKeyboardLayout(thread))
        };
        if found == -1 {
            return Some(Pressed::Letter(letter));
        }
        let [vk, with] = found.to_le_bytes();
        let shift = self.is_held(&[0xa0, 0xa1]);
        let ctrl = self.is_held(&[0xa2, 0xa3]);
        let alt = self.is_held(&[0xa4, 0xa5]);
        let logo = self.is_held(&[0x5b, 0x5c]);
        // The key alone where it types that with what is held, or is part
        // of a shortcut; else the letter itself.
        let types_it = (with & 1 != 0) == shift && (with & 6 == 0 || alt);
        Some(if types_it || ctrl || alt || logo {
            Pressed::Named(u16::from(vk), false)
        } else {
            Pressed::Letter(letter)
        })
    }
}

impl Input for Sent {
    fn key(&mut self, key: Key, down: bool) {
        if !down {
            if let Some(pressed) = self.keys.remove(&key) {
                send(&pressed.inputs(false));
            } else if key.code.is_none() {
                // (Pressed as `a`, let go as `A`: Shift came in between.)
                let same = self.by_name(key.sym).and_then(|named| {
                    self.keys
                        .iter()
                        .find(|(_, held)| **held == named)
                        .map(|(key, held)| (*key, *held))
                });
                if let Some((key, held)) = same {
                    self.keys.remove(&key);
                    send(&held.inputs(false));
                }
            }
            return;
        }
        let pressed = match (self.keys.get(&key), key.code) {
            // Held on: it repeats.
            (Some(pressed), _) => *pressed,
            // (Pause has no place of its own on a keyboard.)
            (None, Some(0xc6 | 0x46)) if key.sym == 0xff13 => Pressed::Named(0x13, false),
            (None, Some(code)) => Pressed::Scan(code),
            (None, None) => match self.by_name(key.sym) {
                Some(pressed) => pressed,
                None => {
                    log::debug!("no key here is {:#x}", key.sym);
                    return;
                }
            },
        };
        self.keys.insert(key, pressed);
        send(&pressed.inputs(true));
    }

    fn point(&mut self, _: &Layout, x: i32, y: i32) {
        // SAFETY: constants.
        let (width, height) = unsafe {
            (
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
        send(&[mouse(part_of(x, width), part_of(y, height), 0, flags)]);
    }

    fn button(&mut self, button: u8, down: bool) {
        // SAFETY: a constant.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        // (Windows swaps what is sent too: it is swapped back before.)
        let place = match button {
            0 if swapped => 2,
            2 if swapped => 0,
            button => button,
        };
        let (flags, data) = match (place, down) {
            (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (0, false) => (MOUSEEVENTF_LEFTUP, 0),
            (1, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (1, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (2, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (2, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (3, true) => (MOUSEEVENTF_WHEEL, 120),
            (4, true) => (MOUSEEVENTF_WHEEL, -120),
            (5, true) => (MOUSEEVENTF_HWHEEL, -120),
            (6, true) => (MOUSEEVENTF_HWHEEL, 120),
            (7 | 8, true) => (MOUSEEVENTF_XDOWN, i32::from(place) - 6),
            (7 | 8, false) => (MOUSEEVENTF_XUP, i32::from(place) - 6),
            _ => return,
        };
        if !(3..=6).contains(&button) {
            self.buttons.retain(|held| *held != button);
            if down {
                self.buttons.push(button);
            }
        }
        send(&[mouse(0, 0, data, flags)]);
    }

    fn copy(&mut self, text: &str) {
        super::clipboard::put(text);
    }

    fn let_go(&mut self) {
        for (_, pressed) in std::mem::take(&mut self.keys) {
            send(&pressed.inputs(false));
        }
        for button in std::mem::take(&mut self.buttons) {
            self.button(button, false);
        }
    }
}

impl Drop for Sent {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// A place on all displays together as Windows counts it: 65536 parts,
/// rounded so that it comes out at the very pixel.
fn part_of(place: i32, size: i32) -> i32 {
    let (place, size) = (i64::from(place), i64::from(size.max(1)));
    ((place.clamp(0, size - 1) * 65536 + size - 1) / size) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_comes_out_at_its_pixel() {
        for size in [1366, 1920, 5760, 7680, 11520] {
            for place in 0..size {
                assert_eq!(
                    i64::from(part_of(place, size)) * i64::from(size) / 65536,
                    i64::from(place)
                );
            }
        }
        assert_eq!(part_of(-5, 1920), 0);
    }

    #[test]
    fn letters_and_keys_are_told_apart() {
        assert_eq!(letter(0x61), Some('a'));
        assert_eq!(letter(0x100_011f), Some('ğ'));
        assert_eq!(letter(0x2bb), Some('ğ'));
        assert_eq!(letter(0xff0d), None);
        assert_eq!(named(0xffbe), Some((0x70, false)));
        assert_eq!(named(0xffeb), Some((0x5b, true)));
        assert_eq!(named(0x61), None);
    }
}
