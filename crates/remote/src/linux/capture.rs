//! The displays' pictures and the pointer's, as the compositor gives them.
//!
//! Each display has a session: a buffer is handed over, and comes back
//! filled when something changed. The compositor names the whole display
//! as changed; what truly is, is found by comparing (`Surface::show`).

use super::{bind_outputs, hear_name, hear_place, in_order, pass, quiet, Told};
use crate::screen::{locked, Placed, Rect, Screen, Shape, Surface};
use crate::session::Manners;
use anyhow::{anyhow, bail, Context, Result};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::image_capture_source::v1::client::{
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
    ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
};

/// Memory shared with the compositor, with one picture in it.
pub(super) struct Buffer {
    pub(super) buffer: wl_buffer::WlBuffer,
    memory: *mut libc::c_void,
    pub(super) size: (i32, i32),
}

impl Buffer {
    pub(super) fn new<S>(
        shm: &wl_shm::WlShm,
        size: (i32, i32),
        format: wl_shm::Format,
        handle: &QueueHandle<S>,
    ) -> Result<Self>
    where
        S: Dispatch<wl_shm_pool::WlShmPool, ()> + Dispatch<wl_buffer::WlBuffer, ()> + 'static,
    {
        let length = size.0 as usize * size.1 as usize * 4;
        // SAFETY: a constant name; the descriptor is owned here alone, and
        // the memory is as long as the file was made. It is unmapped when
        // this goes.
        let (file, memory) = unsafe {
            let raw = libc::memfd_create(c"gevrek-remote".as_ptr(), libc::MFD_CLOEXEC);
            if raw < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let file = OwnedFd::from_raw_fd(raw);
            if libc::ftruncate(file.as_raw_fd(), length as libc::off_t) != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let memory = libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            );
            if memory == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error().into());
            }
            (file, memory)
        };
        let pool = shm.create_pool(file.as_fd(), length as i32, handle, ());
        let buffer = pool.create_buffer(0, size.0, size.1, size.0 * 4, format, handle, ());
        pool.destroy();
        Ok(Self {
            buffer,
            memory,
            size,
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: mapped so long until this goes. It is read between
        // "ready" and the next capture, when the compositor does not write.
        unsafe {
            std::slice::from_raw_parts(
                self.memory.cast(),
                self.size.0 as usize * self.size.1 as usize * 4,
            )
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.buffer.destroy();
        // SAFETY: mapped by `new` with this length, once.
        unsafe { libc::munmap(self.memory, self.size.0 as usize * self.size.1 as usize * 4) };
    }
}

/// Which session something belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Display(usize),
    Pointer(usize),
}

/// A session of pictures of one thing.
struct Stream {
    session: ExtImageCopyCaptureSessionV1,
    format: wl_shm::Format,
    /// How large its pictures are, as the compositor last said.
    size: Option<(i32, i32)>,
    buffer: Option<Buffer>,
    /// A picture is waited for.
    waits: bool,
    /// Not before then is the next one asked for.
    next: Instant,
}

impl Stream {
    fn new(session: ExtImageCopyCaptureSessionV1, format: wl_shm::Format) -> Self {
        Self {
            session,
            format,
            size: None,
            buffer: None,
            waits: false,
            next: Instant::now(),
        }
    }

    fn ask(&mut self, of: Of, shm: &wl_shm::WlShm, handle: &QueueHandle<State>) -> Result<()> {
        let Some(size) = self.size else {
            return Ok(());
        };
        if self.waits || Instant::now() < self.next {
            return Ok(());
        }
        if self
            .buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size != size)
        {
            self.buffer = Some(Buffer::new(shm, size, self.format, handle)?);
        }
        if let Some(buffer) = &self.buffer {
            let frame = self.session.create_frame(handle, of);
            frame.attach_buffer(&buffer.buffer);
            frame.damage_buffer(0, 0, size.0, size.1);
            frame.capture();
            self.waits = true;
        }
        Ok(())
    }
}

#[derive(Default)]
struct PointerOver {
    inside: bool,
    at: (i32, i32),
    hot: (i32, i32),
}

struct State {
    screen: Arc<Screen>,
    told: Vec<Told>,
    displays: Vec<Stream>,
    pointers: Vec<Stream>,
    over: Vec<PointerOver>,
    placed: Vec<Option<Placed>>,
    frame: Duration,
    /// The displays are others: all of it is begun again.
    changed: bool,
    running: bool,
}

/// Capture until nobody looks or the displays are others.
pub fn run(screen: &Arc<Screen>, manners: &Arc<Mutex<Manners>>) -> Result<()> {
    let connection = Connection::connect_to_env().context("no compositor")?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let handle = queue.handle();
    let shm: wl_shm::WlShm = globals.bind(&handle, 1..=1, ())?;
    let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=5, ())?;
    let sources: ExtOutputImageCaptureSourceManagerV1 = globals
        .bind(&handle, 1..=1, ())
        .context("the compositor gives no pictures of displays")?;
    let captures: ExtImageCopyCaptureManagerV1 = globals
        .bind(&handle, 1..=1, ())
        .context("the compositor gives no pictures")?;
    let outputs = bind_outputs(&globals, &handle)?;
    if outputs.is_empty() {
        bail!("there is no display");
    }
    let pointer = seat.get_pointer(&handle, ());
    let mut state = State {
        screen: Arc::clone(screen),
        told: vec![Told::default(); outputs.len()],
        displays: Vec::new(),
        pointers: Vec::new(),
        over: Vec::new(),
        placed: vec![None; outputs.len()],
        frame: Duration::ZERO,
        changed: false,
        running: false,
    };
    for (number, output) in outputs.iter().enumerate() {
        let source = sources.create_source(output, &handle, ());
        let session =
            captures.create_session(&source, Options::empty(), &handle, Of::Display(number));
        state
            .displays
            .push(Stream::new(session, wl_shm::Format::Xrgb8888));
        let over = captures.create_pointer_cursor_session(&source, &pointer, &handle, number);
        let session = over.get_capture_session(&handle, Of::Pointer(number));
        state
            .pointers
            .push(Stream::new(session, wl_shm::Format::Argb8888));
        state.over.push(PointerOver::default());
    }
    queue.roundtrip(&mut state)?;
    queue.roundtrip(&mut state)?;
    state.place()?;
    state.running = true;
    while screen.is_watched() && !state.changed {
        state.frame = Duration::from_secs(1) / locked(manners).max_fps.max(1);
        let mut wait = Duration::from_millis(250);
        for (kind, streams) in [
            (Of::Display as fn(usize) -> Of, &mut state.displays),
            (Of::Pointer, &mut state.pointers),
        ] {
            for (number, stream) in streams.iter_mut().enumerate() {
                stream.ask(kind(number), &shm, &handle)?;
                if !stream.waits {
                    wait = wait.min(stream.next.saturating_duration_since(Instant::now()));
                }
            }
        }
        // (Something without a size yet is not asked for again and again.)
        pass(
            &connection,
            &mut queue,
            &mut state,
            wait.max(Duration::from_millis(1)),
        )?;
    }
    Ok(())
}

impl State {
    /// Where each display's picture stands in the whole. On the desktop
    /// they are placed in points, and each may have a scale of its own:
    /// the finest one's is taken for the places, so that none lies over
    /// another.
    fn place(&mut self) -> Result<()> {
        let mut scale = 1.0f64;
        for (told, stream) in self.told.iter().zip(&self.displays) {
            let (width, _) = stream
                .size
                .ok_or_else(|| anyhow!("the size of {} is not known", told.name))?;
            scale = scale.max(f64::from(width) / f64::from(told.width.max(1)));
        }
        let left = self.told.iter().map(|told| told.x).min().unwrap_or(0);
        let top = self.told.iter().map(|told| told.y).min().unwrap_or(0);
        let before = self.screen.layout().displays;
        let mut placed = Vec::new();
        for number in in_order(&self.told) {
            let told = &self.told[number];
            let (width, height) = self.displays[number].size.unwrap_or_default();
            let at = |place: i32, from: i32| (f64::from(place - from) * scale).round() as i32;
            let one = Placed {
                x: at(told.x, left),
                y: at(told.y, top),
                surface: before
                    .iter()
                    .map(|known| &known.surface)
                    .find(|known| {
                        (known.name.as_str(), known.width, known.height)
                            == (told.name.as_str(), width, height)
                    })
                    .map_or_else(
                        || Arc::new(Surface::new(&told.name, width, height)),
                        Arc::clone,
                    ),
            };
            self.placed[number] = Some(one.clone());
            placed.push(one);
        }
        // (Begun again for a new viewer, with nothing else than before:
        // no other layout.)
        let same = before.len() == placed.len()
            && before.iter().zip(&placed).all(|(one, other)| {
                (one.x, one.y) == (other.x, other.y) && Arc::ptr_eq(&one.surface, &other.surface)
            });
        if !same {
            log::info!("{} displays are captured", placed.len());
            self.screen.set_displays(placed);
        }
        Ok(())
    }

    fn stream(&mut self, of: Of) -> &mut Stream {
        match of {
            Of::Display(number) => &mut self.displays[number],
            Of::Pointer(number) => &mut self.pointers[number],
        }
    }

    fn picture_came(&mut self, of: Of) {
        let frame = self.frame;
        let stream = self.stream(of);
        stream.waits = false;
        stream.next = Instant::now() + frame;
        match of {
            Of::Display(number) => {
                let (Some(buffer), Some(placed)) =
                    (&self.displays[number].buffer, &self.placed[number])
                else {
                    return;
                };
                let surface = &placed.surface;
                if buffer.size == (surface.width, surface.height)
                    && surface.show(
                        buffer.bytes(),
                        surface.width as usize * 4,
                        &[],
                        &[surface.whole()],
                    )
                {
                    self.screen.ring();
                }
            }
            Of::Pointer(number) => self.pointer_looks(number),
        }
    }

    fn pointer_looks(&self, number: usize) {
        let over = &self.over[number];
        if !over.inside {
            return;
        }
        if let Some(buffer) = &self.pointers[number].buffer {
            if let Some(shape) = cut(buffer.bytes(), buffer.size, over.hot) {
                self.screen.pointer_looks(shape);
            }
        }
    }

    fn pointer_moved(&self, number: usize) {
        let over = &self.over[number];
        if let Some(placed) = self.placed[number].as_ref().filter(|_| over.inside) {
            self.screen
                .pointer_at(placed.x + over.at.0, placed.y + over.at.1, true);
        }
    }
}

/// The pointer's picture without the empty room around it. (Its pixels are
/// blue first, and multiplied by how solid they are already.)
fn cut(bytes: &[u8], (width, height): (i32, i32), hot: (i32, i32)) -> Option<Shape> {
    let row = width as usize * 4;
    let mut part: Option<(i32, i32, i32, i32)> = None;
    for y in 0..height {
        for x in 0..width {
            if bytes[y as usize * row + x as usize * 4 + 3] != 0 {
                let (l, t, r, b) = part.unwrap_or((x, y, x, y));
                part = Some((l.min(x), t.min(y), r.max(x), b.max(y)));
            }
        }
    }
    let (left, top, right, bottom) = part?;
    let part = Rect::new(left, top, right - left + 1, bottom - top + 1);
    let mut pixels = Vec::with_capacity((part.width * part.height * 4) as usize);
    for y in part.y..part.bottom() {
        let start = y as usize * row + part.x as usize * 4;
        for pixel in bytes[start..start + part.width as usize * 4]
            .as_chunks::<4>()
            .0
        {
            pixels.extend([pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    Some(Shape {
        width: part.width,
        height: part.height,
        hot_x: (hot.0 - left).clamp(0, part.width - 1),
        hot_y: (hot.1 - top).clamp(0, part.height - 1),
        pixels,
    })
}

impl Dispatch<ExtImageCopyCaptureSessionV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;
        match event {
            Event::BufferSize { width, height } => {
                let size = Some((width as i32, height as i32));
                let running = state.running;
                let stream = state.stream(*of);
                // Another mode: the places are others too.
                let other = running && stream.size != size && matches!(of, Of::Display(_));
                stream.size = size;
                state.changed |= other;
            }
            Event::Stopped => state.changed |= matches!(of, Of::Display(_)),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Of> for State {
    fn event(
        state: &mut Self,
        frame: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::{Event, FailureReason};
        match event {
            Event::Ready => {
                frame.destroy();
                state.picture_came(*of);
            }
            Event::Failed { reason } => {
                frame.destroy();
                let stream = state.stream(*of);
                stream.waits = false;
                stream.next = Instant::now() + Duration::from_millis(100);
                let stopped = reason == WEnum::Value(FailureReason::Stopped);
                state.changed |= stopped && matches!(of, Of::Display(_));
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureCursorSessionV1,
        event: ext_image_copy_capture_cursor_session_v1::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_cursor_session_v1::Event;
        match event {
            Event::Enter => {
                state.over[*number].inside = true;
                state.pointer_looks(*number);
            }
            Event::Leave => state.over[*number].inside = false,
            Event::Position { x, y } => {
                state.over[*number].at = (x, y);
                state.pointer_moved(*number);
            }
            Event::Hotspot { x, y } => {
                state.over[*number].hot = (x, y);
                state.pointer_looks(*number);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { interface, .. }
                if interface == wl_output::WlOutput::interface().name =>
            {
                state.changed = true;
            }
            // (Whichever it was: a display that is gone stops its session
            // as well, and beginning again costs little.)
            wl_registry::Event::GlobalRemove { .. } => state.changed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        hear_name(&mut state.told[*number], event);
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        number: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let before = state.told[*number].clone();
        hear_place(&mut state.told[*number], event);
        state.changed |= state.running && before != state.told[*number];
    }
}

quiet!(State:
    wl_shm::WlShm, ();
    wl_shm_pool::WlShmPool, ();
    wl_buffer::WlBuffer, ();
    wl_seat::WlSeat, ();
    wl_pointer::WlPointer, ();
    ZxdgOutputManagerV1, ();
    ExtImageCaptureSourceV1, ();
    ExtOutputImageCaptureSourceManagerV1, ();
    ExtImageCopyCaptureManagerV1, ();
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_cut_out_of_its_room() {
        let mut bytes = vec![0u8; 8 * 8 * 4];
        for (x, y) in [(2, 3), (4, 5)] {
            bytes[(y * 8 + x) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
        }
        let shape = cut(&bytes, (8, 8), (2, 3)).unwrap();
        assert_eq!((shape.width, shape.height), (3, 3));
        assert_eq!((shape.hot_x, shape.hot_y), (0, 0));
        assert_eq!(shape.pixels[..4], [3, 2, 1, 255]);
        assert!(cut(&[0; 64], (4, 4), (0, 0)).is_none());
    }
}
