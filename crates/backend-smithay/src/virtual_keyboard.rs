//! A keyboard a program makes up (virtual-keyboard): remote desktops,
//! on-screen keyboards and `wtype` type with it.
//!
//! The library carries the keys to the window that has the keyboard, past
//! the way a real keyboard's go. So what it does not know is said here:
//! that a key is input, and whoever sends it is using the session, which
//! does not lock meanwhile (`State::activity`); and that a key may be a
//! binding's, by the same rules as a real one (`State::key_decided`).
//!
//! An input method's keyboard is left out: it hands back keys of the real
//! one that bindings have seen already (`input_method.rs`), and one that
//! lets its key through would run twice.
//!
//! Such a keyboard has a layout and modifiers of its own, which the library
//! keeps to itself. They are followed here a second time, to know what a
//! key is called; the window is still told the program's own layout, so
//! what is typed is what was meant.

use crate::state::State;
use gevrek_model::settings::BindingTrigger;
use smithay::input::keyboard::{xkb, FilterResult, Keycode, ModifiersState};
use smithay::reexports::wayland_protocols_misc::zwp_virtual_keyboard_v1::server::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1},
};
use smithay::reexports::wayland_server::backend::{ClientId, ObjectId};
use smithay::reexports::wayland_server::protocol::wl_keyboard::KeymapFormat;
use smithay::reexports::wayland_server::{
    delegate_dispatch, delegate_global_dispatch, Client, DataInit, Dispatch, DisplayHandle,
    Resource,
};
use smithay::wayland::virtual_keyboard::{
    VirtualKeyboardManagerGlobalData, VirtualKeyboardManagerState, VirtualKeyboardUserData,
};
use std::collections::HashMap;
use std::os::fd::OwnedFd;

/// The keyboards programs made up that have a layout.
pub(crate) type VirtualKeyboards = HashMap<ObjectId, VirtualKeys>;

/// One of them.
pub(crate) struct VirtualKeys {
    /// Tells its keys from those of every other keyboard: the same key may
    /// be down on several. (A real keyboard's are number 0.)
    number: u32,
    layout: xkb::State,
    modifiers: ModifiersState,
    /// The keys that are down, by the name they went down with: the layout
    /// may be another by the time they come up.
    down: HashMap<u32, Option<String>>,
}

impl VirtualKeys {
    /// What the bookkeeping of held keys knows this keyboard's key by.
    fn code(&self, key: u32) -> u32 {
        self.number << 16 | (key + 8)
    }
}

/// Codes from here on are not looked at: they are no key's, and would be
/// taken for one of another keyboard.
const KEYS: u32 = 0xfff0;

/// The layout a program sent. `None` where the library takes none either.
fn layout_of(format: u32, file: OwnedFd, size: u32) -> Option<xkb::State> {
    if format != KeymapFormat::XkbV1 as u32 {
        return None;
    }
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    // SAFETY: the file is only mapped to be read, as the library does.
    let keymap = unsafe {
        xkb::Keymap::new_from_fd(
            &context,
            file,
            size as usize,
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
    };
    keymap.ok().flatten().map(|keymap| xkb::State::new(&keymap))
}

/// What bindings call a key: by its place, as `State::key_event` has it
/// for a real keyboard. Where the active layout has no Latin letter on it,
/// the one another layout has there.
fn name_of(layout: &xkb::State, code: Keycode) -> Option<String> {
    let keymap = layout.get_keymap();
    let active = layout.key_get_layout(code);
    let own = *keymap.key_get_syms_by_level(code, active, 0).first()?;
    let latin = |sym: &xkb::Keysym| {
        sym.key_char()
            .is_some_and(|character| character.is_ascii() && !character.is_ascii_control())
    };
    let sym = if own.key_char().is_none_or(|character| character.is_ascii()) {
        own
    } else {
        (0..keymap.num_layouts_for_key(code))
            .filter(|other| *other != active)
            .filter_map(|other| {
                keymap
                    .key_get_syms_by_level(code, other, 0)
                    .first()
                    .copied()
            })
            .find(latin)
            .unwrap_or(own)
    };
    crate::keys::key_name(sym.raw())
}

impl State {
    /// The modifiers held on each made-up keyboard.
    pub(crate) fn virtual_modifiers(&self) -> impl Iterator<Item = &ModifiersState> {
        self.virtual_keys.values().map(|keys| &keys.modifiers)
    }

    fn virtual_layout(&mut self, id: ObjectId, layout: xkb::State) {
        if let Some(keys) = self.virtual_keys.get_mut(&id) {
            // (The modifiers stay until the program says others, as the
            // library has it.)
            keys.layout = layout;
            return;
        }
        let Some(number) = (1..=0xffff).find(|number| {
            self.virtual_keys
                .values()
                .all(|keys| keys.number != *number)
        }) else {
            return;
        };
        self.virtual_keys.insert(
            id,
            VirtualKeys {
                number,
                layout,
                modifiers: ModifiersState::default(),
                down: HashMap::new(),
            },
        );
    }

    /// Whether a made-up key is gevrek's or the focused client's.
    fn virtual_key(
        &mut self,
        id: &ObjectId,
        key: u32,
        pressed: bool,
    ) -> FilterResult<crate::input::KeyHit> {
        let Some(keys) = self.virtual_keys.get_mut(id).filter(|_| key < KEYS) else {
            return FilterResult::Forward;
        };
        let code = keys.code(key);
        let place = Keycode::new(key + 8);
        let name = if pressed {
            if keys.down.contains_key(&key) {
                // Down already: a program that repeats a held key by
                // itself. A binding ran at the first press.
                return if self.suppressed_keys.contains(&code) {
                    FilterResult::Intercept((
                        Vec::new(),
                        String::new(),
                        keys.modifiers,
                        BindingTrigger::Press,
                    ))
                } else {
                    FilterResult::Forward
                };
            }
            let name = name_of(&keys.layout, place);
            keys.down.insert(key, name.clone());
            name
        } else {
            match keys.down.remove(&key) {
                Some(name) => name,
                None => name_of(&keys.layout, place),
            }
        };
        let switch = keys.layout.key_get_one_sym(place).raw();
        let modifiers = keys.modifiers;
        let rest = self.bindings_rest();
        self.key_decided(code, pressed, switch, name, &modifiers, rest)
    }

    /// A made-up keyboard is gone, and nothing is held on it any more
    /// (a remote desktop whose connection broke in the middle of a key).
    fn virtual_keyboard_gone(&mut self, id: &ObjectId) {
        let Some(keys) = self.virtual_keys.remove(id) else {
            return;
        };
        for key in keys.down.keys() {
            let code = keys.code(*key);
            self.release_held(code);
            self.suppressed_keys.remove(&code);
            self.pressed_with.remove(&code);
            self.window_overview.held.remove(&code);
            self.pick_escape.take_if(|held| *held == code);
            self.overview_escape.take_if(|held| *held == code);
        }
        self.drag_keys_changed();
        self.keys_held_changed();
    }
}

// (What `delegate_virtual_keyboard_manager!` says, but for the keyboard
// itself, which is below.)
delegate_global_dispatch!(State: [ZwpVirtualKeyboardManagerV1: VirtualKeyboardManagerGlobalData] => VirtualKeyboardManagerState);
delegate_dispatch!(State: [ZwpVirtualKeyboardManagerV1: ()] => VirtualKeyboardManagerState);

type Data = VirtualKeyboardUserData<State>;

impl Dispatch<ZwpVirtualKeyboardV1, Data> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        keyboard: &ZwpVirtualKeyboardV1,
        request: zwp_virtual_keyboard_v1::Request,
        data: &Data,
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let is_key = matches!(request, zwp_virtual_keyboard_v1::Request::Key { .. });
        let seen_already = state.input_method_of == Some(client.id());
        match &request {
            zwp_virtual_keyboard_v1::Request::Keymap { format, fd, size } => {
                // (The library takes the file itself.)
                let layout = fd
                    .try_clone()
                    .ok()
                    .and_then(|file| layout_of(*format, file, *size));
                if let Some(layout) = layout {
                    state.virtual_layout(keyboard.id(), layout);
                }
            }
            zwp_virtual_keyboard_v1::Request::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            } if !seen_already => {
                // (An input method's are the real keyboard's, handed back.)
                if let Some(keys) = state.virtual_keys.get_mut(&keyboard.id()) {
                    keys.layout.update_mask(
                        *mods_depressed,
                        *mods_latched,
                        *mods_locked,
                        0,
                        0,
                        *group,
                    );
                    keys.modifiers.update_with(&keys.layout);
                }
                // (They come after the key that changed them.)
                state.drag_keys_changed();
                state.keys_held_changed();
            }
            zwp_virtual_keyboard_v1::Request::Key {
                key, state: down, ..
            } => {
                state.activity();
                state.typing.goes_on();
                if !seen_already {
                    if let FilterResult::Intercept(kept) =
                        state.virtual_key(&keyboard.id(), *key, *down == 1)
                    {
                        state.key_followed(Some(kept));
                        return;
                    }
                }
            }
            _ => {}
        }
        <VirtualKeyboardManagerState as Dispatch<ZwpVirtualKeyboardV1, Data, Self>>::request(
            state, client, keyboard, request, data, display, init,
        );
        // The client has the key; now what a binding that lets it through
        // does.
        if is_key && !seen_already {
            state.key_followed(None);
        }
    }

    fn destroyed(state: &mut Self, client: ClientId, keyboard: &ZwpVirtualKeyboardV1, data: &Data) {
        state.virtual_keyboard_gone(&keyboard.id());
        <VirtualKeyboardManagerState as Dispatch<ZwpVirtualKeyboardV1, Data, Self>>::destroyed(
            state, client, keyboard, data,
        );
        // (The shell makes one up for each text, and lets go of it then.)
        state.text_came();
    }
}
