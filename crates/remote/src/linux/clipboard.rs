//! The clipboard's text, both ways, while somebody looks.

use super::{pass, quiet};
use crate::screen::{locked, Screen};
use crate::session::Manners;
use anyhow::Result;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

const TEXT: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
];
/// A kind only what is put there from here has: how it is known again.
const OWN: &str = "application/x-gevrek-remote";
/// What password managers put on what is not to be kept.
const SECRET: &str = "x-kde-passwordManagerHint";
const LONGEST: u64 = 8 << 20;

/// What a viewer copied and is not on the clipboard yet.
static PUT: Mutex<Option<String>> = Mutex::new(None);

pub fn put(text: &str) {
    *locked(&PUT) = Some(text.to_string());
}

/// (What is there when somebody begins to look is told as it is heard.)
pub fn now() -> Option<String> {
    None
}

pub fn start(screen: Arc<Screen>, manners: Arc<Mutex<Manners>>) -> Result<()> {
    // (For as long as the screen is there: a window's goes with its viewer.)
    let screen = Arc::downgrade(&screen);
    std::thread::Builder::new()
        .name("gevrek-remote-clipboard".to_string())
        .spawn(move || loop {
            let Some(screen) = screen.upgrade() else {
                return;
            };
            if screen.is_watched() && locked(&manners).clipboard {
                if let Err(error) = run(&screen, &manners) {
                    log::warn!("the clipboard is not shared: {error:#}");
                    std::thread::sleep(Duration::from_secs(10));
                }
            }
            drop(screen);
            // (Whether somebody came, or the clipboard is shared now.)
            std::thread::sleep(Duration::from_millis(500));
        })?;
    Ok(())
}

#[derive(Default)]
struct Kinds(Mutex<Vec<String>>);

struct State {
    screen: Arc<Screen>,
    /// What a viewer copied, while it is what is on the clipboard.
    own: Option<(ZwlrDataControlSourceV1, String)>,
    /// What was there before is not sent.
    told: bool,
}

fn run(screen: &Arc<Screen>, manners: &Arc<Mutex<Manners>>) -> Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let handle = queue.handle();
    let manager: ZwlrDataControlManagerV1 = globals.bind(&handle, 1..=2, ())?;
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=5, ())?;
    let device = manager.get_data_device(&seat, &handle, ());
    let mut state = State {
        screen: Arc::clone(screen),
        own: None,
        told: false,
    };
    queue.roundtrip(&mut state)?;
    state.told = true;
    // (What a viewer copied stays to be pasted when it has gone, until
    // something else is copied.)
    while (screen.is_watched() && locked(manners).clipboard) || state.own.is_some() {
        if let Some(text) = locked(&PUT).take() {
            let source = manager.create_data_source(&handle, ());
            for kind in TEXT.iter().chain([&OWN]) {
                source.offer(kind.to_string());
            }
            device.set_selection(Some(&source));
            if let Some((old, _)) = state.own.replace((source, text)) {
                old.destroy();
            }
        }
        pass(
            &connection,
            &mut queue,
            &mut state,
            Duration::from_millis(100),
        )?;
    }
    Ok(())
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_data_control_device_v1::Event;
        let offer = match event {
            Event::Selection { id: Some(offer) } => offer,
            Event::PrimarySelection { id: Some(offer) } => {
                offer.destroy();
                return;
            }
            _ => return,
        };
        let kinds = offer
            .data::<Kinds>()
            .map(|kinds| locked(&kinds.0).clone())
            .unwrap_or_default();
        let has = |wanted: &str| kinds.iter().any(|kind| kind == wanted);
        let kind = TEXT.into_iter().find(|kind| has(kind));
        if let Some(kind) = kind.filter(|_| state.told && !has(OWN) && !has(SECRET)) {
            if let Ok((reader, writer)) = std::io::pipe() {
                offer.receive(kind.to_string(), writer.as_fd());
                drop(writer);
                let _ = connection.flush();
                let screen = Arc::clone(&state.screen);
                // (The other program writes when it gets to it.)
                let _ = std::thread::Builder::new()
                    .name("gevrek-remote-paste".to_string())
                    .spawn(move || {
                        let mut bytes = Vec::new();
                        if reader.take(LONGEST).read_to_end(&mut bytes).is_ok() {
                            screen.copied(0, &String::from_utf8_lossy(&bytes));
                        }
                    });
            }
        }
        offer.destroy();
    }

    event_created_child!(State, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, Kinds::default()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, Kinds> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        kinds: &Kinds,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            locked(&kinds.0).push(mime_type);
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        source: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_data_control_source_v1::Event;
        match event {
            Event::Send { fd, .. } => {
                let text = state
                    .own
                    .as_ref()
                    .filter(|(own, _)| own == source)
                    .map(|(_, text)| text.clone());
                if let Some(text) = text {
                    // (It is read when the other program gets to it.)
                    let _ = std::thread::Builder::new()
                        .name("gevrek-remote-copy".to_string())
                        .spawn(move || {
                            let _ = std::fs::File::from(fd).write_all(text.as_bytes());
                        });
                }
            }
            Event::Cancelled => {
                if state.own.as_ref().is_some_and(|(own, _)| own == source) {
                    state.own = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

quiet!(State:
    wl_registry::WlRegistry, GlobalListContents;
    wl_seat::WlSeat, ();
    ZwlrDataControlManagerV1, ();
);
