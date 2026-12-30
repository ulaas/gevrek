//! One window, as the compositor gives its picture (ext-image-copy-capture
//! of an entry of the window list), and which windows there are.
//!
//! The compositor names a window by a text that is its own for as long as it
//! is open; the number it has here is made of that, so that it is the same on
//! every connection.

use super::capture::Buffer;
use super::{pass, quiet};
use crate::screen::{locked, Layout, Placed, Screen, Surface};
use crate::session::Manners;
use crate::windows::Shown;
use crate::{Input, Key};
use anyhow::{bail, Context, Result};
use gevrek_model::remote::RemoteWindow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_buffer, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
    ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
};

/// The number of a window by the compositor's name for it (FNV-1a).
fn number(identifier: &str) -> u64 {
    identifier.bytes().fold(0xcbf2_9ce4_8422_2325, |sum, byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

struct Entry {
    handle: ExtForeignToplevelHandleV1,
    window: RemoteWindow,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    /// Of the window that is shown, where one is.
    size: Option<(i32, i32)>,
    picture: Picture,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Picture {
    #[default]
    None,
    Waited,
    Came,
    Failed,
    /// The window is gone.
    Stopped,
}

struct Line {
    connection: Connection,
    globals: GlobalList,
    queue: EventQueue<State>,
    state: State,
}

impl Line {
    fn new() -> Result<Self> {
        let connection = Connection::connect_to_env().context("no compositor")?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let _: ExtForeignToplevelListV1 = globals
            .bind(&queue.handle(), 1..=1, ())
            .context("the compositor does not say which windows there are")?;
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        Ok(Self {
            connection,
            globals,
            queue,
            state,
        })
    }
}

/// The windows there are, in an order that stays.
pub fn open_windows() -> Vec<RemoteWindow> {
    thread_local! {
        /// (Asked again and again by one thread, which ends with its line.)
        static LINE: RefCell<Option<Line>> = const { RefCell::new(None) };
    }
    let look = |kept: &mut Option<Line>| -> Result<Vec<RemoteWindow>> {
        let line = match kept {
            Some(line) => line,
            None => kept.insert(Line::new()?),
        };
        line.queue.roundtrip(&mut line.state)?;
        let mut windows: Vec<RemoteWindow> = line
            .state
            .entries
            .iter()
            .map(|entry| entry.window.clone())
            .filter(|window| window.window != 0 && !window.title.is_empty())
            .collect();
        windows.sort_by_key(|window| window.window);
        Ok(windows)
    };
    LINE.with_borrow_mut(|kept| {
        look(kept).unwrap_or_else(|error| {
            log::warn!("the windows are not known: {error:#}");
            *kept = None;
            Vec::new()
        })
    })
}

pub fn ask_to_close(_: u64) -> Result<()> {
    bail!("Closing a window from another machine is not there yet on Linux")
}

/// The thread that captures, until this goes.
struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Show a window on a screen of its own. `gone` is called when the window
/// is, or its pictures end.
pub fn show_window(
    window: u64,
    manners: Arc<Mutex<Manners>>,
    gone: impl Fn() + Send + 'static,
) -> Result<Shown> {
    let line = Line::new()?;
    let Some(entry) = line
        .state
        .entries
        .iter()
        .find(|entry| entry.window.window == window)
    else {
        bail!("that window is gone");
    };
    let (handle, title) = (entry.handle.clone(), entry.window.title.clone());
    let screen = Arc::new(Screen::default());
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (screen, stop) = (Arc::clone(&screen), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("gevrek-remote-window".to_string())
            .spawn(move || {
                if let Err(error) = capture(line, &handle, &title, &screen, &manners, &stop) {
                    log::warn!("a window is no longer shown: {error:#}");
                }
                gone();
            })?
    };
    Ok(Shown {
        screen,
        input: Box::new(NotYet),
        capture: Box::new(Capture {
            stop,
            thread: Some(thread),
        }),
    })
}

/// `Ok` when it was told to stop, or the window is gone.
fn capture(
    mut line: Line,
    window: &ExtForeignToplevelHandleV1,
    title: &str,
    screen: &Screen,
    manners: &Mutex<Manners>,
    stop: &AtomicBool,
) -> Result<()> {
    let handle = line.queue.handle();
    let shm: wl_shm::WlShm = line.globals.bind(&handle, 1..=1, ())?;
    let sources: ExtForeignToplevelImageCaptureSourceManagerV1 = line
        .globals
        .bind(&handle, 1..=1, ())
        .context("the compositor gives no pictures of windows")?;
    let captures: ExtImageCopyCaptureManagerV1 = line.globals.bind(&handle, 1..=1, ())?;
    let source = sources.create_source(window, &handle, ());
    let session = captures.create_session(&source, Options::empty(), &handle, ());
    let state = &mut line.state;
    let mut buffer: Option<Buffer> = None;
    let mut surface: Option<Arc<Surface>> = None;
    let mut next = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        match state.picture {
            Picture::Stopped => return Ok(()),
            Picture::Failed => {
                state.picture = Picture::None;
                next = Instant::now() + Duration::from_millis(100);
            }
            Picture::Came => {
                state.picture = Picture::None;
                next = Instant::now() + Duration::from_secs(1) / locked(manners).max_fps.max(1);
                if let Some(buffer) = &buffer {
                    let (width, height) = buffer.size;
                    let shown = match &surface {
                        Some(known) if (known.width, known.height) == buffer.size => {
                            Arc::clone(known)
                        }
                        _ => {
                            let new = Arc::new(Surface::new(title, width, height));
                            surface = Some(Arc::clone(&new));
                            screen.set_displays(vec![Placed {
                                x: 0,
                                y: 0,
                                surface: Arc::clone(&new),
                            }]);
                            new
                        }
                    };
                    let whole = [shown.whole()];
                    if shown.show(buffer.bytes(), width as usize * 4, &[], &whole) {
                        screen.ring();
                    }
                }
            }
            Picture::None | Picture::Waited => {}
        }
        let mut wait = Duration::from_millis(100);
        if let (Picture::None, Some(size)) = (state.picture, state.size) {
            let early = next.saturating_duration_since(Instant::now());
            if early.is_zero() {
                if buffer.as_ref().is_none_or(|buffer| buffer.size != size) {
                    let format = wl_shm::Format::Xrgb8888;
                    buffer = Some(Buffer::new(&shm, size, format, &handle)?);
                }
                if let Some(buffer) = &buffer {
                    let frame = session.create_frame(&handle, ());
                    frame.attach_buffer(&buffer.buffer);
                    frame.damage_buffer(0, 0, size.0, size.1);
                    frame.capture();
                    state.picture = Picture::Waited;
                }
            } else {
                wait = wait.min(early);
            }
        }
        pass(&line.connection, &mut line.queue, state, wait)?;
        // (It changes as it goes on: a browser's with each page.)
        if let Some(entry) = state.entries.iter().find(|entry| entry.handle == *window) {
            screen.set_title(&entry.window.title);
        }
    }
    Ok(())
}

/// Until the compositor takes input for a window that is not in front.
struct NotYet;

impl Input for NotYet {
    fn key(&mut self, _: Key, _: bool) {}
    fn point(&mut self, _: &Layout, _: i32, _: i32) {}
    fn button(&mut self, _: u8, _: bool) {}
    fn copy(&mut self, _: &str) {}
    fn let_go(&mut self) {}
}

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            state.entries.push(Entry {
                handle: toplevel,
                window: RemoteWindow::default(),
            });
        }
    }
    event_created_child!(State, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_foreign_toplevel_handle_v1::Event;
        if matches!(event, Event::Closed) {
            state.entries.retain(|entry| entry.handle != *handle);
            handle.destroy();
            return;
        }
        let Some(entry) = state
            .entries
            .iter_mut()
            .find(|entry| entry.handle == *handle)
        else {
            return;
        };
        match event {
            Event::Identifier { identifier } => entry.window.window = number(&identifier),
            Event::Title { title } => entry.window.title = title,
            Event::AppId { app_id } => entry.window.app = app_id,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        match event {
            Event::BufferSize { width, height } => state.size = Some((width as i32, height as i32)),
            Event::Stopped => state.picture = Picture::Stopped,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        frame: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::Event;
        let picture = match event {
            Event::Ready => Picture::Came,
            Event::Failed { .. } => Picture::Failed,
            _ => return,
        };
        frame.destroy();
        if state.picture != Picture::Stopped {
            state.picture = picture;
        }
    }
}

quiet!(State:
    wl_registry::WlRegistry, GlobalListContents;
    wl_shm::WlShm, ();
    wl_shm_pool::WlShmPool, ();
    wl_buffer::WlBuffer, ();
    ExtImageCaptureSourceV1, ();
    ExtForeignToplevelImageCaptureSourceManagerV1, ();
    ExtImageCopyCaptureManagerV1, ();
);
