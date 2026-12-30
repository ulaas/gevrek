//! A viewer's keyboard and mouse, as devices made up for the compositor,
//! which takes them as it takes a real one's: gevrek's keys work from afar.

use super::{bind_outputs, hear_name, hear_place, pass, quiet, Told};
use crate::screen::{Layout, Rect, Screen};
use crate::{Input, Key};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::os::fd::{AsFd, FromRawFd};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};
use xkbcommon::xkb;

#[derive(Default)]
struct Heard {
    told: Vec<Told>,
    keymap: Option<String>,
}

struct Devices {
    connection: Connection,
    queue: EventQueue<Heard>,
    heard: Heard,
    outputs: Vec<wl_output::WlOutput>,
    seat: wl_seat::WlSeat,
    pointers: ZwlrVirtualPointerManagerV1,
    /// The buttons and the wheel.
    pointer: ZwlrVirtualPointerV1,
    /// One for each display it was put on.
    placed: HashMap<String, ZwlrVirtualPointerV1>,
    keyboard: ZwpVirtualKeyboardV1,
    keymap: xkb::Keymap,
    state: xkb::State,
    began: Instant,
    /// What each key of the viewer holds down here, and whether Shift was
    /// pressed for it.
    keys: HashMap<Key, (u32, bool)>,
    buttons: Vec<u32>,
    /// The displays it knows, by the layout's number.
    layout: u64,
}

pub fn input(_: Arc<Screen>) -> Result<Box<dyn Input>> {
    Ok(Box::new(Devices::new()?))
}

const SHIFT: u32 = 42;

/// A PC keyboard's scan code (the ones with a prefix having the highest
/// bit) as Linux numbers its keys.
fn linux_key(code: u8) -> Option<u32> {
    Some(match code {
        0x54 | 0xb7 => 99,
        1..=0x58 => u32::from(code),
        0x70 => 93,
        0x73 => 89,
        0x79 => 92,
        0x7b => 94,
        0x7d => 124,
        0x90 => 165,
        0x99 => 163,
        0x9c => 96,
        0x9d => 97,
        0xa0 => 113,
        0xa2 => 164,
        0xa4 => 166,
        0xae => 114,
        0xb0 => 115,
        0xb5 => 98,
        0xb8 => 100,
        0xc6 => 119,
        0xc7 => 102,
        0xc8 => 103,
        0xc9 => 104,
        0xcb => 105,
        0xcd => 106,
        0xcf => 107,
        0xd0 => 108,
        0xd1 => 109,
        0xd2 => 110,
        0xd3 => 111,
        0xdb => 125,
        0xdc => 126,
        0xdd => 127,
        _ => return None,
    })
}

/// The key that types a keysym, and whether with Shift.
fn typing(keymap: &xkb::Keymap, sym: u32) -> Option<(u32, bool)> {
    // (A letter may be meant by its number in Unicode, or its old one.)
    let letter = xkb::keysym_to_utf32(sym.into());
    let is_it = |typed: &xkb::Keysym| {
        typed.raw() == sym || (letter != 0 && xkb::keysym_to_utf32(*typed) == letter)
    };
    let (first, last) = (keymap.min_keycode().raw(), keymap.max_keycode().raw());
    (0..2).find_map(|level| {
        (first.max(8)..=last)
            .find(|code| {
                keymap
                    .key_get_syms_by_level(xkb::Keycode::new(*code), 0, level)
                    .iter()
                    .any(is_it)
            })
            // (XKB's numbers are Linux's plus 8.)
            .map(|code| (code - 8, level == 1))
    })
}

/// The key a letter is put on that has none (the one of the digit 1).
const LETTER: u32 = 2;

/// A keyboard with one key, which types this. `None` where a keysym is none.
fn keymap_of(sym: u32) -> Option<xkb::Keymap> {
    if xkb::keysym_to_utf32(sym.into()) == 0 {
        return None;
    }
    let text = format!(
        "xkb_keymap {{\n\
         xkb_keycodes {{ minimum = 8; maximum = 255; <ONE> = {}; }};\n\
         xkb_types {{ virtual_modifiers NumLock;\n\
             type \"ONE_LEVEL\" {{ modifiers = none; map[none] = Level1; }}; }};\n\
         xkb_compatibility {{ interpret Any+AnyOf(all) {{ action = NoAction(); }}; }};\n\
         xkb_symbols {{ key <ONE> {{ type = \"ONE_LEVEL\", [ {sym:#x} ] }}; }};\n\
         }};",
        LETTER + 8
    );
    xkb::Keymap::new_from_string(
        &xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

fn give_keymap(keyboard: &ZwpVirtualKeyboardV1, keymap: &xkb::Keymap) -> Result<()> {
    let text = keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
    // SAFETY: a constant name; the descriptor is owned here alone.
    let mut file = unsafe {
        let raw = libc::memfd_create(c"gevrek-keymap".as_ptr(), libc::MFD_CLOEXEC);
        if raw < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        std::fs::File::from_raw_fd(raw)
    };
    file.write_all(text.as_bytes())?;
    file.write_all(&[0])?;
    keyboard.keymap(
        wl_keyboard::KeymapFormat::XkbV1 as u32,
        file.as_fd(),
        text.len() as u32 + 1,
    );
    Ok(())
}

impl Devices {
    fn new() -> Result<Self> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<Heard>(&connection)?;
        let handle = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=5, ())?;
        let pointers: ZwlrVirtualPointerManagerV1 = globals
            .bind(&handle, 2..=2, ())
            .context("no pointer can be made up")?;
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&handle, 1..=1, ())
            .context("no keyboard can be made up")?;
        let outputs = bind_outputs(&globals, &handle)?;
        let mut heard = Heard {
            told: vec![Told::default(); outputs.len()],
            keymap: None,
        };
        // The keyboard as the session has it now: its layout is ours.
        let real = seat.get_keyboard(&handle, ());
        queue.roundtrip(&mut heard)?;
        queue.roundtrip(&mut heard)?;
        real.release();
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = heard
            .keymap
            .take()
            .and_then(|text| {
                xkb::Keymap::new_from_string(
                    &context,
                    text,
                    xkb::KEYMAP_FORMAT_TEXT_V1,
                    xkb::KEYMAP_COMPILE_NO_FLAGS,
                )
            })
            // (Empty names: what the environment says, else XKB's own.)
            .or_else(|| {
                let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
                xkb::Keymap::new_from_names(&context, "", "", "", "", None, flags)
            })
            .context("the session's keymap cannot be made")?;
        let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
        give_keymap(&keyboard, &keymap)?;
        let pointer = pointers.create_virtual_pointer(Some(&seat), &handle, ());
        queue.roundtrip(&mut heard)?;
        Ok(Self {
            connection,
            queue,
            heard,
            outputs,
            seat,
            pointers,
            pointer,
            placed: HashMap::new(),
            keyboard,
            state: xkb::State::new(&keymap),
            keymap,
            began: Instant::now(),
            keys: HashMap::new(),
            buttons: Vec::new(),
            layout: 0,
        })
    }

    fn time(&self) -> u32 {
        self.began.elapsed().as_millis() as u32
    }

    fn press(&mut self, code: u32, down: bool) {
        self.keyboard.key(self.time(), code, u32::from(down));
        self.state.update_key(
            xkb::Keycode::new(code + 8),
            if down {
                xkb::KeyDirection::Down
            } else {
                xkb::KeyDirection::Up
            },
        );
        self.tell_modifiers();
    }

    fn tell_modifiers(&self) {
        self.keyboard.modifiers(
            self.state.serialize_mods(xkb::STATE_MODS_DEPRESSED),
            self.state.serialize_mods(xkb::STATE_MODS_LATCHED),
            self.state.serialize_mods(xkb::STATE_MODS_LOCKED),
            self.state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE),
        );
    }

    /// Type what no key of the layout types: the keyboard has another one
    /// for as long. (Not a second keyboard: the compositor's library keeps
    /// one layout for all that are made up.)
    fn type_letter(&mut self, sym: u32) -> Result<()> {
        let keymap = keymap_of(sym).context("no keyboard can have it")?;
        give_keymap(&self.keyboard, &keymap)?;
        self.keyboard.modifiers(0, 0, 0, 0);
        for down in [1, 0] {
            self.keyboard.key(self.time(), LETTER, down);
        }
        give_keymap(&self.keyboard, &self.keymap)?;
        self.tell_modifiers();
        Ok(())
    }

    /// Send what was done, and take in what came.
    fn done(&mut self) {
        let Self {
            connection,
            queue,
            heard,
            ..
        } = self;
        if let Err(error) = pass(connection, queue, heard, Duration::ZERO) {
            log::debug!("a viewer's input did not arrive: {error:#}");
        }
    }

    fn find(&self, key: Key) -> Option<(u32, bool)> {
        if let Some(code) = key.code.and_then(linux_key) {
            return Some((code, false));
        }
        let (code, with_shift) = typing(&self.keymap, key.sym)?;
        let held = self
            .state
            .mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE);
        Some((code, with_shift && !held))
    }
}

impl Input for Devices {
    fn key(&mut self, key: Key, down: bool) {
        if down {
            // (Held on: the compositor's programs repeat by themselves.)
            if self.keys.contains_key(&key) {
                return;
            }
            let Some((code, shift)) = self.find(key) else {
                if let Err(error) = self.type_letter(key.sym) {
                    log::debug!("{:#x} is not typed: {error:#}", key.sym);
                }
                self.done();
                return;
            };
            if shift {
                self.press(SHIFT, true);
            }
            self.press(code, true);
            self.keys.insert(key, (code, shift));
        } else {
            let held = self.keys.remove(&key).or_else(|| {
                // (Pressed as `a`, let go as `A`: Shift came in between.)
                let (code, _) = self.find(key)?;
                let same = *self.keys.iter().find(|(_, (held, _))| *held == code)?.0;
                self.keys.remove(&same)
            });
            if let Some((code, shift)) = held {
                self.press(code, false);
                if shift {
                    self.press(SHIFT, false);
                }
            }
        }
        self.done();
    }

    fn point(&mut self, layout: &Layout, x: i32, y: i32) {
        // The display there, or the nearest one.
        let away = |rect: &Rect| {
            let dx = (rect.x - x).max(x - rect.right() + 1).max(0);
            let dy = (rect.y - y).max(y - rect.bottom() + 1).max(0);
            i64::from(dx).pow(2) + i64::from(dy).pow(2)
        };
        let Some(display) = layout
            .displays
            .iter()
            .min_by_key(|display| away(&display.rect()))
        else {
            return;
        };
        let surface = &display.surface;
        let known = |devices: &Self| {
            devices
                .heard
                .told
                .iter()
                .position(|told| told.name == surface.name)
        };
        if known(self).is_none() && self.layout != layout.number {
            // Displays that came later: the devices are made again.
            self.layout = layout.number;
            self.let_go();
            match Self::new() {
                Ok(new) => {
                    let number = self.layout;
                    *self = new;
                    self.layout = number;
                }
                Err(error) => log::warn!("a viewer's devices are not made again: {error:#}"),
            }
        }
        let Some(number) = known(self) else {
            return;
        };
        let time = self.time();
        let pointer = self.placed.entry(surface.name.clone()).or_insert_with(|| {
            self.pointers.create_virtual_pointer_with_output(
                Some(&self.seat),
                Some(&self.outputs[number]),
                &self.queue.handle(),
                (),
            )
        });
        // (The middle of the pixel, in halves of one: its left edge could
        // be rounded to the one before it.)
        let half = |place: i32, size: i32| (place.clamp(0, size - 1) * 2 + 1) as u32;
        pointer.motion_absolute(
            time,
            half(x - display.x, surface.width),
            half(y - display.y, surface.height),
            surface.width as u32 * 2,
            surface.height as u32 * 2,
        );
        pointer.frame();
        self.done();
    }

    fn button(&mut self, button: u8, down: bool) {
        let time = self.time();
        let wheel = match button {
            3 => Some((wl_pointer::Axis::VerticalScroll, -1)),
            4 => Some((wl_pointer::Axis::VerticalScroll, 1)),
            5 => Some((wl_pointer::Axis::HorizontalScroll, -1)),
            6 => Some((wl_pointer::Axis::HorizontalScroll, 1)),
            _ => None,
        };
        if let Some((axis, step)) = wheel {
            if down {
                self.pointer.axis_source(wl_pointer::AxisSource::Wheel);
                // (A notch of a wheel is fifteen of the pointer's units.)
                self.pointer
                    .axis_discrete(time, axis, f64::from(step) * 15.0, step);
                self.pointer.frame();
                self.done();
            }
            return;
        }
        let number = match button {
            0 => 0x110,
            1 => 0x112,
            2 => 0x111,
            7 => 0x113,
            8 => 0x114,
            _ => return,
        };
        self.buttons.retain(|held| *held != number);
        if down {
            self.buttons.push(number);
        }
        self.pointer.button(
            time,
            number,
            if down {
                wl_pointer::ButtonState::Pressed
            } else {
                wl_pointer::ButtonState::Released
            },
        );
        self.pointer.frame();
        self.done();
    }

    fn copy(&mut self, text: &str) {
        super::clipboard::put(text);
    }

    fn let_go(&mut self) {
        if self.keys.is_empty() && self.buttons.is_empty() {
            return;
        }
        for (_, (code, shift)) in std::mem::take(&mut self.keys) {
            self.press(code, false);
            if shift {
                self.press(SHIFT, false);
            }
        }
        let time = self.time();
        for button in std::mem::take(&mut self.buttons) {
            self.pointer
                .button(time, button, wl_pointer::ButtonState::Released);
            self.pointer.frame();
        }
        self.done();
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Keymap {
            format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
            fd,
            size,
        } = event
        {
            // (Read, not mapped: the file may be shared, and its place in
            // it too.)
            let mut file = std::fs::File::from(fd);
            let mut bytes = Vec::new();
            let read = file
                .rewind()
                .and_then(|()| file.take(u64::from(size)).read_to_end(&mut bytes));
            if read.is_ok() {
                let end = bytes.iter().position(|byte| *byte == 0);
                bytes.truncate(end.unwrap_or(bytes.len()));
                heard.keymap = String::from_utf8(bytes).ok();
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, usize> for Heard {
    fn event(
        heard: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        hear_name(&mut heard.told[*number], event);
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for Heard {
    fn event(
        heard: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        hear_place(&mut heard.told[*number], event);
    }
}

quiet!(Heard:
    wl_registry::WlRegistry, GlobalListContents;
    wl_seat::WlSeat, ();
    ZxdgOutputManagerV1, ();
    ZwlrVirtualPointerManagerV1, ();
    ZwlrVirtualPointerV1, ();
    ZwpVirtualKeyboardManagerV1, ();
    ZwpVirtualKeyboardV1, ();
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_found_on_the_keyboard_that_has_it() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let layout = |name: &str| {
            let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
            xkb::Keymap::new_from_names(&context, "", "", name, "", None, flags)
        };
        // (No XKB data on this machine: nothing to look in.)
        let (Some(us), Some(tr)) = (layout("us"), layout("tr")) else {
            return;
        };
        assert_eq!(typing(&us, 0x61), Some((30, false)));
        assert_eq!(typing(&us, 0x41), Some((30, true)));
        assert_eq!(typing(&us, 0x100_011f), None);
        // ğ by its number in Unicode and by its old one.
        assert_eq!(typing(&tr, 0x100_011f), Some((26, false)));
        assert_eq!(typing(&tr, 0x2bb), Some((26, false)));
    }

    #[test]
    fn a_letter_without_a_key_gets_one() {
        for sym in [0xf6, 0x100_011f, 0x20ac, 0x101_f600] {
            let keymap = keymap_of(sym).expect("a keymap");
            assert_eq!(typing(&keymap, sym), Some((LETTER, false)), "{sym:#x}");
        }
        assert!(keymap_of(0xffe1).is_none());
    }

    #[test]
    fn a_key_is_the_same_key_here() {
        assert_eq!(linux_key(0x1e), Some(30));
        assert_eq!(linux_key(0xc8), Some(103));
        assert_eq!(linux_key(0xdb), Some(125));
        assert_eq!(linux_key(0), None);
    }
}
