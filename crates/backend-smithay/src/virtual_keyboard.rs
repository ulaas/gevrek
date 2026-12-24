//! A keyboard a program makes up (virtual-keyboard): remote desktops,
//! on-screen keyboards and `wtype` type with it.
//!
//! The library carries the keys to the window that has the keyboard, past
//! the way a real keyboard's go. So what it does not know is said here:
//! that a key is input, and whoever sends it is using the session, which
//! does not lock meanwhile (`State::activity`).

use crate::state::State;
use smithay::reexports::wayland_protocols_misc::zwp_virtual_keyboard_v1::server::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1},
};
use smithay::reexports::wayland_server::backend::ClientId;
use smithay::reexports::wayland_server::{
    delegate_dispatch, delegate_global_dispatch, Client, DataInit, Dispatch, DisplayHandle,
};
use smithay::wayland::virtual_keyboard::{
    VirtualKeyboardManagerGlobalData, VirtualKeyboardManagerState, VirtualKeyboardUserData,
};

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
        if matches!(request, zwp_virtual_keyboard_v1::Request::Key { .. }) {
            state.activity();
        }
        <VirtualKeyboardManagerState as Dispatch<ZwpVirtualKeyboardV1, Data, Self>>::request(
            state, client, keyboard, request, data, display, init,
        );
    }

    fn destroyed(state: &mut Self, client: ClientId, keyboard: &ZwpVirtualKeyboardV1, data: &Data) {
        <VirtualKeyboardManagerState as Dispatch<ZwpVirtualKeyboardV1, Data, Self>>::destroyed(
            state, client, keyboard, data,
        );
    }
}
