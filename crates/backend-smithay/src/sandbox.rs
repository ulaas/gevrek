//! Programs in a sandbox, kept from what they need not have
//! (`wp_security_context_v1`).
//!
//! What starts a program in a sandbox (Flatpak) opens a socket of its own
//! for it and says here whose it is. Every program that comes through that
//! socket is known to be in the sandbox from then on, whatever it says
//! itself. It has windows, a keyboard and a clipboard like any other, and is
//! not offered what reaches beyond its own windows: pictures of the screen,
//! made-up keys and pointers, what others copied, the windows of others,
//! panels, the lock screen, the set-up of the displays. What it needs of
//! that it asks the portal for, which asks the person.
//!
//! `desktop.platform.wayland.trusted_sandboxes` names applications that are
//! offered everything all the same.

use crate::state::{ClientState, State};
use smithay::reexports::wayland_server::{Client, DisplayHandle};
use smithay::wayland::security_context::{
    SecurityContext, SecurityContextHandler, SecurityContextListenerSource, SecurityContextState,
};
use std::sync::Arc;

/// The sandbox a program is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sandbox {
    /// The application, as what started the sandbox names it
    /// (`org.mozilla.firefox`); empty where it does not say.
    pub app: String,
    /// It is offered everything (`trusted_sandboxes`).
    pub trusted: bool,
}

/// The client may be offered what reaches beyond its own windows.
pub(crate) fn is_free(client: &Client) -> bool {
    client
        .get_data::<ClientState>()
        .and_then(|state| state.sandbox.as_ref())
        .is_none_or(|sandbox| sandbox.trusted)
}

/// The client is in no sandbox at all: only such a one may say that others
/// are in one (one in a sandbox would open itself a way out).
fn is_outside(client: &Client) -> bool {
    client
        .get_data::<ClientState>()
        .is_none_or(|state| state.sandbox.is_none())
}

pub fn init(display: &DisplayHandle) -> SecurityContextState {
    SecurityContextState::new::<State, _>(display, is_outside)
}

impl SecurityContextHandler for State {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        let app = context.app_id.unwrap_or_default();
        let engine = context.sandbox_engine.unwrap_or_default();
        log::debug!("a sandbox of {engine:?} for {app:?} has a way in of its own");
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let added = handle.insert_source(source, move |stream, _, state| {
            let trusted = !app.is_empty()
                && state
                    .config
                    .desktop
                    .platform
                    .wayland
                    .trusted_sandboxes
                    .contains(&app);
            let client = ClientState {
                sandbox: Some(Sandbox {
                    app: app.clone(),
                    trusted,
                }),
                ..ClientState::of(&stream)
            };
            if let Err(error) = state.display.insert_client(stream, Arc::new(client)) {
                log::warn!("a client in a sandbox is refused: {error}");
            }
        });
        if let Err(error) = added {
            log::warn!("a sandbox has no way in: {error}");
        }
    }
}

smithay::delegate_security_context!(State);
