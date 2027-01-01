//! Linux, in a session of gevrek's own compositor: the displays and the
//! pointer through ext-image-copy-capture, the keyboard and mouse as
//! devices made up (virtual-keyboard, wlr-virtual-pointer), the clipboard
//! through wlr-data-control. gevrek's lock screen is a surface like any
//! other here: it is seen, and can be unlocked, from afar.

mod capture;
pub mod clipboard;
mod input;
mod window;

pub use input::input;
pub use window::{ask_to_close, open_windows, show_window};

use crate::screen::Screen;
use crate::session::Manners;
use anyhow::Result;
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wayland_client::backend::WaylandError;
use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
};

/// Capture whenever somebody looks, on a thread of its own.
pub fn start(screen: Arc<Screen>, manners: Arc<Mutex<Manners>>) -> Result<()> {
    clipboard::start(Arc::clone(&screen), Arc::clone(&manners))?;
    std::thread::Builder::new()
        .name("gevrek-remote-displays".to_string())
        .spawn(move || loop {
            if !screen.is_watched() {
                screen.watched.wait(Duration::from_secs(3600));
                continue;
            }
            // (It ends when nobody looks, and when the displays are
            // others: then it is begun again.)
            if let Err(error) = capture::run(&screen, &manners) {
                log::warn!("the displays cannot be captured now: {error:#}");
                // (Not again and again at once.)
                std::thread::sleep(Duration::from_millis(500));
            }
        })?;
    Ok(())
}

/// A display as the compositor tells it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Told {
    name: String,
    /// On the desktop, in points.
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// Bind every display there is; their facts come to `state` by their
/// numbers. From left to right they are put in order by who asks.
fn bind_outputs<S>(
    globals: &GlobalList,
    handle: &QueueHandle<S>,
) -> Result<Vec<wl_output::WlOutput>>
where
    S: Dispatch<wl_registry::WlRegistry, GlobalListContents>
        + Dispatch<wl_output::WlOutput, usize>
        + Dispatch<zxdg_output_v1::ZxdgOutputV1, usize>
        + Dispatch<ZxdgOutputManagerV1, ()>
        + 'static,
{
    let manager: ZxdgOutputManagerV1 = globals.bind(handle, 1..=3, ())?;
    let mut outputs = Vec::new();
    for global in globals.contents().clone_list() {
        if global.interface == wl_output::WlOutput::interface().name && global.version >= 4 {
            let number = outputs.len();
            let output: wl_output::WlOutput =
                globals.registry().bind(global.name, 4, handle, number);
            manager.get_xdg_output(&output, handle, number);
            outputs.push(output);
        }
    }
    Ok(outputs)
}

fn hear_name(told: &mut Told, event: wl_output::Event) {
    if let wl_output::Event::Name { name } = event {
        told.name = name;
    }
}

fn hear_place(told: &mut Told, event: zxdg_output_v1::Event) {
    match event {
        zxdg_output_v1::Event::LogicalPosition { x, y } => (told.x, told.y) = (x, y),
        zxdg_output_v1::Event::LogicalSize { width, height } => {
            (told.width, told.height) = (width, height)
        }
        _ => {}
    }
}

/// The places in a list of displays, from left to right and top to bottom.
fn in_order(told: &[Told]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..told.len()).collect();
    order.sort_by_key(|number| (told[*number].x, told[*number].y));
    order
}

#[derive(Default)]
struct Names(Vec<Told>);

impl Dispatch<wl_output::WlOutput, usize> for Names {
    fn event(
        names: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        hear_name(&mut names.0[*number], event);
    }
}
impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for Names {
    fn event(
        names: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        hear_place(&mut names.0[*number], event);
    }
}

/// Objects whose events mean nothing here.
macro_rules! quiet {
    ($state:ty: $($interface:ty, $data:ty;)*) => {$(
        impl wayland_client::Dispatch<$interface, $data> for $state {
            fn event(
                _: &mut Self,
                _: &$interface,
                _: <$interface as wayland_client::Proxy>::Event,
                _: &$data,
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
use quiet;
quiet!(Names:
    wl_registry::WlRegistry, GlobalListContents;
    ZxdgOutputManagerV1, ();
);

pub fn display_names() -> Vec<String> {
    let names = || -> Result<Vec<String>> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<Names>(&connection)?;
        let outputs = bind_outputs(&globals, &queue.handle())?;
        let mut names = Names(vec![Told::default(); outputs.len()]);
        queue.roundtrip(&mut names)?;
        queue.roundtrip(&mut names)?;
        Ok(in_order(&names.0)
            .into_iter()
            .map(|number| names.0[number].name.clone())
            .collect())
    };
    names()
        .inspect_err(|error| log::warn!("the displays are not known: {error:#}"))
        .unwrap_or_default()
}

/// Send what is to be sent, and take in what comes within so long.
fn pass<S>(
    connection: &Connection,
    queue: &mut EventQueue<S>,
    state: &mut S,
    most: Duration,
) -> Result<()> {
    queue.dispatch_pending(state)?;
    connection.flush()?;
    if let Some(guard) = queue.prepare_read() {
        let mut fd = libc::pollfd {
            fd: guard.connection_fd().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // (Rounded up: a wait of less than a millisecond is still one.)
        let most = most.as_micros().div_ceil(1000).min(60_000) as i32;
        // SAFETY: one descriptor, which the guard keeps open.
        if unsafe { libc::poll(&mut fd, 1, most) } > 0 {
            match guard.read() {
                // (Half a message: the rest comes.)
                Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
                read => {
                    read?;
                }
            }
        }
    }
    queue.dispatch_pending(state)?;
    Ok(())
}
