//! What the shell asks of the system.
//!
//! Each thing the shell needs from outside gevrek (which applications are
//! installed, later their icons, the sound, the battery) has one module
//! here with one face for every system, and behind it the system's own
//! way: desktop entries on Linux, the Start menu on Windows.
//!
//! So far: [`apps`] (with [`start_menu`] behind it on Windows), [`icons`],
//! [`sound`], [`session`] (its ends and the displays switched off, on
//! Windows), [`idle`] (the system's own times, on Windows), [`status`]
//! (the battery and the network), [`gpu`] (the graphics card), and
//! [`every_key`] (the keyboard for one program while a binding's keys are
//! recorded, on Windows).

// On Windows every `unsafe` block says why it holds, beside it
// (docs/ROADMAP.md, section 2: read through on 2026-12-01); one without
// is refused where warnings are. (The other systems' are not read yet.)
#![cfg_attr(windows, warn(clippy::undocumented_unsafe_blocks))]

pub mod app_colours;
pub mod apps;
#[cfg(any(windows, target_os = "macos"))]
pub mod awake;
pub mod badges;
pub mod beacon;
pub mod bluetooth;
pub mod brightness;
pub mod camera;
pub mod clipboard;
pub mod controls;
pub mod copied_pictures;
pub mod default_apps;
pub mod dictation;
#[cfg(windows)]
pub mod display_ids;
pub mod every_key;
pub mod gpu;
pub mod helper;
pub mod hyper;
pub mod icons;
pub mod idle;
pub mod installed;
pub mod look;
#[cfg(target_os = "macos")]
mod macos_cf;
pub mod pictures;
pub mod pins;
pub mod playing;
pub mod power_profile;
pub mod priority;
pub mod privacy;
pub mod processes;
pub mod read_picture;
pub mod recent;
pub mod remote_clients;
pub mod remote_pairing;
pub mod remote_secret;
pub mod remote_windows;
pub mod session;
pub mod sound;
#[cfg(target_os = "linux")]
pub mod sound_server;
pub mod start_menu;
pub mod status;
pub mod tray_host;
pub mod typing;
pub mod wifi;
pub mod workflows;
pub mod zones;

/// Windows' way of letting a thread talk to the shell's objects.
#[cfg(windows)]
pub(crate) mod com {
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };

    /// The thread may use the shell's objects while this lives. A thread
    /// that was set up already, in whichever way, stays as it is.
    /// (It stays on the thread it was made on: what it undoes as it goes
    /// is that thread's.)
    pub struct Com(bool, std::marker::PhantomData<*const ()>);

    impl Com {
        pub fn new() -> Self {
            let asked =
                // SAFETY: no pointers; where it says yes it is told once that
                // we are done, in `drop` on the same thread.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            // Every time it says yes (also "it was already"), it wants to
            // be told once that we are done.
            Self(asked.is_ok(), std::marker::PhantomData)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: the one telling for the one setting up in `new`, on
                // the same thread (this cannot leave its thread).
                unsafe { CoUninitialize() };
            }
        }
    }
}
