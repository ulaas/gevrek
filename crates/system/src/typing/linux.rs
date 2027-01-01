//! Typing for the person on Linux: with a keyboard made up for it
//! (virtual-keyboard), whose layout has the signs of the text and nothing
//! else. So any sign can be typed, whatever the person's own layout has.

use std::collections::HashMap;
use std::io::Write as _;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_keyboard, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Manager,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard,
};

/// So many signs fit into one layout (X11's programs know codes to 255).
const SIGNS: usize = 200;
/// The first key, as xkb numbers them: 8 more than Linux does.
const FIRST: u32 = 9;
/// Where Ctrl and V are on every keyboard: some programs go by the place.
const CTRL: u32 = 29 + 8;
const V: u32 = 47 + 8;
/// The bit of Ctrl among the modifiers.
const CTRL_HELD: u32 = 1 << 2;

/// What xkb calls the key that types a sign; nothing for one that types
/// nothing.
fn name_of(letter: char) -> Option<String> {
    match letter {
        '\n' => Some("Return".to_string()),
        '\t' => Some("Tab".to_string()),
        letter if letter.is_control() => None,
        letter => Some(format!("U{:04X}", letter as u32)),
    }
}

/// Every key that is pressed, one after the other, by its name.
fn strokes(erase: usize, text: &str, back: usize) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    std::iter::repeat_n("BackSpace".to_string(), erase)
        .chain(text.chars().filter_map(name_of))
        .chain(std::iter::repeat_n("Left".to_string(), back))
        .collect()
}

/// A layout: each key with what it types.
type Keys = Vec<(u32, String)>;

/// The strokes in runs, each with the keys of its layout.
fn runs(strokes: &[String]) -> Vec<(Keys, Vec<u32>)> {
    let mut all = Vec::new();
    let mut known: HashMap<&str, u32> = HashMap::new();
    let (mut keys, mut pressed) = (Vec::new(), Vec::new());
    for name in strokes {
        if !known.contains_key(name.as_str()) && known.len() == SIGNS {
            known.clear();
            all.push((std::mem::take(&mut keys), std::mem::take(&mut pressed)));
        }
        let next = FIRST + known.len() as u32;
        let code = *known.entry(name).or_insert_with(|| {
            keys.push((next, name.clone()));
            next
        });
        pressed.push(code);
    }
    if !pressed.is_empty() {
        all.push((keys, pressed));
    }
    all
}

/// A layout with these keys, as xkb reads it.
fn layout(keys: &[(u32, String)]) -> String {
    let codes: String = keys
        .iter()
        .map(|(code, _)| format!("<K{code}> = {code};\n"))
        .collect();
    let signs: String = keys
        .iter()
        .map(|(code, name)| format!("key <K{code}> {{ [ {name} ] }};\n"))
        .collect();
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes \"gevrek\" {{\nminimum = 8;\nmaximum = 255;\n{codes}}};\n\
         xkb_types \"gevrek\" {{ include \"complete\" }};\n\
         xkb_compatibility \"gevrek\" {{ include \"complete\" }};\n\
         xkb_symbols \"gevrek\" {{\n{signs}}};\n}};\n"
    )
}

/// A file in memory with this text in it, and how long it is.
fn in_memory(text: &str) -> std::io::Result<(OwnedFd, u32)> {
    // SAFETY: a constant name; the descriptor is owned by nothing else.
    let raw = unsafe { libc::memfd_create(c"gevrek-layout".as_ptr(), libc::MFD_CLOEXEC) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: just made, valid, and owned here alone.
    let file = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut writer = std::fs::File::from(file.try_clone()?);
    writer.write_all(text.as_bytes())?;
    writer.write_all(&[0])?;
    Ok((file, text.len() as u32 + 1))
}

struct Nothing;

struct Made {
    queue: EventQueue<Nothing>,
    keyboard: Keyboard,
    time: u32,
}

type Done = Result<(), Box<dyn std::error::Error + Send + Sync>>;

impl Made {
    fn new() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let connection = Connection::connect_to_env()?;
        let (globals, queue) = registry_queue_init::<Nothing>(&connection)?;
        let handle = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=5, ())?;
        let manager: Manager = globals.bind(&handle, 1..=1, ())?;
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
        Ok(Self {
            queue,
            keyboard,
            time: 0,
        })
    }

    fn lay_out(&mut self, keys: &[(u32, String)]) -> Done {
        let (file, size) = in_memory(&layout(keys))?;
        let format = wl_keyboard::KeymapFormat::XkbV1 as u32;
        self.keyboard.keymap(format, file.as_fd(), size);
        self.keyboard.modifiers(0, 0, 0, 0);
        self.queue.roundtrip(&mut Nothing)?;
        Ok(())
    }

    fn key(&mut self, code: u32, down: bool) {
        self.time += 1;
        self.keyboard.key(self.time, code - 8, u32::from(down));
    }

    fn put(&mut self, strokes: &[String]) -> Done {
        for (keys, pressed) in runs(strokes) {
            self.lay_out(&keys)?;
            for code in pressed {
                self.key(code, true);
                self.key(code, false);
                // (One after the other: a program that is slow to read
                // does not have its connection filled up.)
                self.queue.roundtrip(&mut Nothing)?;
            }
        }
        Ok(())
    }

    fn paste(&mut self) -> Done {
        self.lay_out(&[(CTRL, "Control_L".to_string()), (V, "v".to_string())])?;
        self.key(CTRL, true);
        self.keyboard.modifiers(CTRL_HELD, 0, 0, 0);
        self.key(V, true);
        self.key(V, false);
        self.key(CTRL, false);
        self.keyboard.modifiers(0, 0, 0, 0);
        self.queue.roundtrip(&mut Nothing)?;
        Ok(())
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        self.keyboard.destroy();
        let _ = self.queue.roundtrip(&mut Nothing);
    }
}

fn told(done: Done) -> bool {
    if let Err(error) = &done {
        log::warn!("nothing can be typed into the window in use: {error}");
    }
    done.is_ok()
}

/// Take `erase` letters away, type a text, and go `back` letters. `false`:
/// that cannot be done here.
pub fn put(erase: usize, text: &str, back: usize) -> bool {
    told(Made::new().and_then(|mut made| made.put(&strokes(erase, text, back))))
}

/// Ctrl+V in the window in use.
pub fn paste() -> bool {
    told(Made::new().and_then(|mut made| made.paste()))
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(Nothing: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(Nothing: Manager);
wayland_client::delegate_noop!(Nothing: Keyboard);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_typed_by_keys_of_its_own() {
        let all = strokes(2, "a\r\nğa\u{7}", 1);
        let names = [
            "BackSpace",
            "BackSpace",
            "U0061",
            "Return",
            "U011F",
            "U0061",
            "Left",
        ];
        assert_eq!(all, names);
        let [(keys, pressed)] = &runs(&all)[..] else {
            panic!("more than one layout");
        };
        assert_eq!(pressed, &[9, 9, 10, 11, 12, 10, 13]);
        assert_eq!(keys.len(), 5);
        let layout = layout(keys);
        assert!(layout.contains("<K12> = 12;"), "{layout}");
        assert!(layout.contains("key <K12> { [ U011F ] };"), "{layout}");
    }

    #[test]
    fn more_signs_than_fit_take_another_layout() {
        let text: String = ('\u{4e00}'..).take(SIGNS + 3).collect();
        let all = runs(&strokes(0, &text, 0));
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].1.len(), SIGNS);
        assert_eq!(all[1].1, [9, 10, 11]);
        assert!(all
            .iter()
            .flat_map(|(keys, _)| keys)
            .all(|(code, _)| *code < 256));
        assert!(runs(&[]).is_empty());
    }
}
