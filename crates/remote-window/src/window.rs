//! The window here. Its picture is the other machine's, a pixel for a pixel:
//! the window there is asked to be as large as this one.

use crate::keys;
use crate::machines::Machine;
use crate::picture::Picture;
use crate::viewer::{self, Clipboard, News, Out};
use crate::{carry, notes};
use anyhow::{anyhow, Result};
use gevrek_remote::screen::{locked, Rect};
use gevrek_system::remote_windows::{Shown, LOOK};
use softbuffer::{Context, Surface};
use std::cell::Cell;
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle,
};
use winit::keyboard::PhysicalKey;
use winit::window::{CustomCursor, Window, WindowId};

/// What its windows call themselves, for rules.
pub const APP_ID: &str = "gevrek-remote-window";
/// Between two sizes the window there is asked for, while an edge is dragged.
const SIZES: Duration = Duration::from_millis(80);
/// After which a picture of another size is not one that is on its way.
const SETTLED: Duration = Duration::from_millis(700);
const BEHIND: u32 = 0x20_2020;

/// A window that was resized, and what of it was asked for there.
#[derive(Default)]
struct Sizes {
    wanted: Option<(u32, u32)>,
    asked: Option<Instant>,
    changed: Option<Instant>,
}

struct Opened {
    window: Arc<Window>,
    surface: Surface<OwnedDisplayHandle, Arc<Window>>,
}

struct App {
    machine: String,
    shown: Option<Opened>,
    context: Context<OwnedDisplayHandle>,
    picture: Arc<Mutex<Picture>>,
    clipboard: Arc<Clipboard>,
    out: Option<Out>,
    title: String,
    /// What is said behind its title: a slow line, files on their way.
    delay: Option<Duration>,
    carried: Option<u8>,
    titled: String,
    /// Files that are being dropped, until the last of them is told of.
    dropped: Vec<PathBuf>,
    proxy: EventLoopProxy<News>,
    sizes: Sizes,
    /// All of it is drawn at the next chance.
    whole: bool,
    /// It is drawn again because this program asked for it. (Else the
    /// system did, which has lost what the window showed.)
    asked: Cell<bool>,
    /// How much smaller it is drawn than it is.
    scale: f64,
    focused: bool,
    hidden: bool,
    held: HashMap<PhysicalKey, (u32, u32)>,
    pointer: (u16, u16),
    buttons: u16,
    wheel: (f64, f64),
    error: Option<anyhow::Error>,
    /// For a test: not shown yet, and of a kind gevrek leaves alone.
    #[cfg(windows)]
    unseen: bool,
}

/// Show a window of another machine until it is closed, here or there, or
/// hidden from elsewhere (`here`).
pub fn show(name: &str, machine: Machine, window: u64, here: Shown) -> Result<()> {
    let event_loop = EventLoop::<News>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let clipboard = {
        let proxy = proxy.clone();
        Clipboard::start(move |news| {
            let _ = proxy.send_event(news);
        })?
    };
    let picture = Arc::new(Mutex::new(Picture::default()));
    {
        let (picture, clipboard) = (Arc::clone(&picture), Arc::clone(&clipboard));
        std::thread::Builder::new()
            .name("gevrek-remote-hear".to_string())
            .spawn(move || {
                viewer::run(&machine, window, &picture, &clipboard, |news| {
                    let _ = proxy.send_event(news);
                });
            })?;
    }
    {
        let name = name.to_string();
        std::thread::Builder::new()
            .name("gevrek-remote-notes".to_string())
            .spawn(move || notes::follow(&name))?;
    }
    let here = Arc::new(here);
    {
        let (here, proxy) = (Arc::clone(&here), event_loop.create_proxy());
        std::thread::Builder::new()
            .name("gevrek-remote-hidden".to_string())
            .spawn(move || {
                while here.stays() {
                    std::thread::sleep(LOOK);
                }
                let _ = proxy.send_event(News::Over(None));
            })?;
    }
    let mut app = App::new(name, &event_loop, picture, clipboard)?;
    event_loop.run_app(&mut app)?;
    here.end();
    app.error.map_or(Ok(()), Err)
}

impl App {
    fn new(
        name: &str,
        event_loop: &EventLoop<News>,
        picture: Arc<Mutex<Picture>>,
        clipboard: Arc<Clipboard>,
    ) -> Result<Self> {
        let context = Context::new(event_loop.owned_display_handle())
            .map_err(|error| anyhow!("nothing can be drawn here: {error}"))?;
        Ok(Self {
            machine: name.to_string(),
            shown: None,
            context,
            picture,
            clipboard,
            out: None,
            title: String::new(),
            delay: None,
            carried: None,
            titled: String::new(),
            dropped: Vec::new(),
            proxy: event_loop.create_proxy(),
            sizes: Sizes::default(),
            whole: true,
            asked: Cell::new(false),
            scale: 1.0,
            focused: false,
            hidden: false,
            held: HashMap::new(),
            pointer: (0, 0),
            buttons: 0,
            wheel: (0.0, 0.0),
            error: None,
            #[cfg(windows)]
            unseen: false,
        })
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let size = {
            let picture = locked(&self.picture);
            PhysicalSize::new(picture.width as u32, picture.height as u32)
        };
        let attributes = Window::default_attributes()
            .with_title(self.full_title())
            .with_inner_size(size);
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            let icon = winit::window::Icon::from_resource(1, None).ok();
            attributes
                .with_class_name(APP_ID)
                .with_window_icon(icon.clone())
                .with_taskbar_icon(icon)
        };
        #[cfg(windows)]
        let attributes = if self.unseen {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes
                .with_class_name("Gevrek_WindowRemoteTest")
                .with_skip_taskbar(true)
                .with_active(false)
                .with_decorations(false)
                .with_visible(false)
        } else {
            attributes
        };
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::{wayland, x11};
            let attributes =
                wayland::WindowAttributesExtWayland::with_name(attributes, APP_ID, APP_ID);
            x11::WindowAttributesExtX11::with_name(attributes, APP_ID, APP_ID)
        };
        let window = Arc::new(event_loop.create_window(attributes)?);
        #[cfg(all(windows, not(test)))]
        crate::taskbar::keep_from_winit(&window);
        let surface = Surface::new(&self.context, Arc::clone(&window))
            .map_err(|error| anyhow!("the window cannot be drawn in: {error}"))?;
        self.shown = Some(Opened { window, surface });
        Ok(())
    }

    fn full_title(&self) -> String {
        if self.out.is_some() {
            let mut behind = self.machine.clone();
            if let Some(delay) = self.delay.and_then(slow) {
                behind.push_str(&format!(", {delay} ms"));
            }
            if let Some(percent) = self.carried {
                behind.push_str(&format!(", sending {percent} %"));
            }
            format!("{} ({behind})", self.title)
        } else {
            format!(
                "{} ({}: not reached, trying again)",
                self.title, self.machine
            )
        }
    }

    fn retitle(&mut self) {
        let title = self.full_title();
        if let Some(shown) = self.shown.as_ref().filter(|_| title != self.titled) {
            shown.window.set_title(&title);
            self.titled = title;
        }
    }

    /// Send what was dropped here to the other machine, beside the window.
    fn carry(&mut self, paths: Vec<PathBuf>) {
        let (name, proxy) = (self.machine.clone(), self.proxy.clone());
        let started = std::thread::Builder::new()
            .name("gevrek-remote-carry".to_string())
            .spawn(move || {
                let whole: u64 = paths.iter().map(|path| carry::size(path)).sum();
                let say = |percent| {
                    let _ = proxy.send_event(News::Carried(percent));
                };
                say(Some(0));
                let (mut went, mut said) = (0, 0);
                let sent = carry::send(&name, &paths, &mut |count| {
                    went += count;
                    let now = (went * 100).checked_div(whole).unwrap_or(100).min(100) as u8;
                    if now != said {
                        said = now;
                        say(Some(now));
                    }
                });
                say(None);
                match sent {
                    Ok(places) => notes::show(&name, "", "Files arrived", &places.join("\n")),
                    Err(error) => {
                        log::warn!("files were not sent to {name}: {error:#}");
                        notes::show(&name, "", "Files were not sent", &format!("{error:#}"));
                    }
                }
            });
        if let Err(error) = started {
            log::error!("files are not sent: {error}");
        }
    }

    fn redraw(&self) {
        if let Some(shown) = &self.shown {
            self.asked.set(true);
            shown.window.request_redraw();
        }
    }

    fn resized(&mut self, size: PhysicalSize<u32>) {
        self.whole = true;
        if size.width == 0 || size.height == 0 {
            return;
        }
        let now = Instant::now();
        self.sizes.changed = Some(now);
        self.sizes.wanted = Some((size.width, size.height));
        self.ask_size(now);
        self.redraw();
    }

    /// Ask for the size that is wanted, but not at every step of a drag.
    fn ask_size(&mut self, now: Instant) {
        let (Some((width, height)), Some(out)) = (self.sizes.wanted, &self.out) else {
            return;
        };
        if self.sizes.asked.is_some_and(|asked| now < asked + SIZES) {
            return;
        }
        self.sizes.wanted = None;
        let has = {
            let picture = locked(&self.picture);
            (picture.width as u32, picture.height as u32)
        };
        // (The one asked for before may still be on its way.)
        if has != (width, height) || self.sizes.asked.is_some() {
            self.sizes.asked = Some(now);
            let most = |size: u32| size.min(u32::from(u16::MAX)) as u16;
            out.resize(most(width), most(height));
        }
    }

    /// When something is to be looked at again without news.
    fn next_look(&self) -> Option<Instant> {
        let size = self.sizes.wanted.and(self.sizes.asked);
        let settled = self.sizes.changed.map(|changed| changed + SETTLED);
        [size.map(|asked| asked + SIZES), settled]
            .into_iter()
            .flatten()
            .min()
    }

    fn draw(&mut self) -> Result<()> {
        let Some(shown) = &mut self.shown else {
            return Ok(());
        };
        // (Windows keeps no picture of a window that was hidden: shown again
        // it is white, until all of it is drawn and not what changed alone.)
        self.whole |= !self.asked.take() || has_lost_some(&shown.window);
        let size = shown.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let failed = |error| anyhow!("the window cannot be drawn in: {error}");
        shown.surface.resize(width, height).map_err(failed)?;
        let mut buffer = shown.surface.buffer_mut().map_err(failed)?;
        let mut picture = locked(&self.picture);
        let settled = self.sizes.changed.is_none();
        let scale = fit((picture.width, picture.height), size.into(), settled);
        self.whole |= scale != self.scale || scale != 1.0 || buffer.age() != 1;
        self.scale = scale;
        let changed = std::mem::take(&mut picture.changed);
        let window = Rect::new(0, 0, size.width as i32, size.height as i32);
        let parts = if std::mem::take(&mut self.whole) {
            draw_whole(&picture, &mut buffer, window, scale);
            vec![window]
        } else {
            let across = size.width as usize;
            let parts: Vec<Rect> = changed
                .iter()
                .map(|rect| rect.and(&window))
                .filter(|rect| !rect.is_empty())
                .collect();
            for rect in &parts {
                for y in rect.y as usize..rect.bottom() as usize {
                    let (from, to) = (rect.x as usize, rect.right() as usize);
                    buffer[y * across + from..y * across + to].copy_from_slice(
                        &picture.pixels[y * picture.width + from..y * picture.width + to],
                    );
                }
            }
            parts
        };
        drop(picture);
        let parts: Vec<softbuffer::Rect> = parts
            .iter()
            .filter_map(|rect| {
                Some(softbuffer::Rect {
                    x: rect.x as u32,
                    y: rect.y as u32,
                    width: NonZeroU32::new(rect.width as u32)?,
                    height: NonZeroU32::new(rect.height as u32)?,
                })
            })
            .collect();
        if !parts.is_empty() {
            shown.window.pre_present_notify();
            buffer.present_with_damage(&parts).map_err(failed)?;
        }
        Ok(())
    }

    fn key(&mut self, key: PhysicalKey, sym: u32, down: bool) {
        let Some(out) = &self.out else { return };
        if down {
            // (Let go as it was pressed, whatever Shift does meanwhile.)
            let (sym, code) = *self.held.entry(key).or_insert((sym, keys::code(key)));
            if (sym, code) != (0, 0) {
                out.key(sym, code, true);
            }
        } else if let Some((sym, code)) = self.held.remove(&key) {
            if (sym, code) != (0, 0) {
                out.key(sym, code, false);
            }
        }
    }

    fn point(&self) {
        if let Some(out) = &self.out {
            out.point(self.pointer.0, self.pointer.1, self.buttons);
        }
    }

    fn let_go(&mut self) {
        for key in self.held.keys().copied().collect::<Vec<_>>() {
            self.key(key, 0, false);
        }
        if std::mem::take(&mut self.buttons) != 0 {
            self.point();
        }
    }

    fn turn(&mut self, across: f64, down: f64) {
        self.wheel.0 += across;
        self.wheel.1 += down;
        // (Up and left are how winit counts; each notch is a press.)
        for (amount, plus, minus) in [(self.wheel.1, 3, 4), (self.wheel.0, 5, 6)] {
            let button = 1 << if amount > 0.0 { plus } else { minus };
            for _ in 0..(amount.abs() as u32).min(50) {
                self.buttons |= button;
                self.point();
                self.buttons &= !button;
                self.point();
            }
        }
        self.wheel = (self.wheel.0.fract(), self.wheel.1.fract());
    }

    fn hide(&mut self, hidden: bool) {
        if std::mem::replace(&mut self.hidden, hidden) != hidden {
            if let Some(out) = &self.out {
                out.show(!hidden);
            }
            self.redraw();
        }
    }
}

/// A delay that is felt, in milliseconds; not to the last of them, which are
/// others each time.
fn slow(delay: Duration) -> Option<u128> {
    (delay >= Duration::from_millis(30)).then(|| (delay.as_millis() + 5) / 10 * 10)
}

/// How large a picture is drawn: as it is, or smaller where it does not fit
/// and will not become so.
fn fit(picture: (usize, usize), window: (u32, u32), settled: bool) -> f64 {
    let part = |window: u32, picture: usize| f64::from(window) / picture.max(1) as f64;
    if !settled {
        return 1.0;
    }
    part(window.0, picture.0)
        .min(part(window.1, picture.1))
        .min(1.0)
}

/// Whether the system waits for a part of the window that it has lost, too.
#[cfg(windows)]
fn has_lost_some(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetUpdateRect(window: isize, rect: *mut i32, erase: i32) -> i32;
    }
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|handle| handle.as_raw())
    else {
        return false;
    };
    // SAFETY: a plain question about this thread's own window; no rectangle
    // is asked for.
    unsafe { GetUpdateRect(handle.hwnd.get(), std::ptr::null_mut(), 0) != 0 }
}

#[cfg(not(windows))]
fn has_lost_some(_: &Window) -> bool {
    false
}

fn draw_whole(picture: &Picture, buffer: &mut [u32], window: Rect, scale: f64) {
    let across = window.width as usize;
    let drawn = |size: usize| (size as f64 * scale).round() as usize;
    let (width, height) = (
        drawn(picture.width).min(across),
        drawn(picture.height).min(window.height as usize),
    );
    for (y, row) in buffer.chunks_exact_mut(across).enumerate() {
        if y >= height {
            row.fill(BEHIND);
            continue;
        }
        let (row, rest) = row.split_at_mut(width);
        rest.fill(BEHIND);
        if scale == 1.0 {
            let start = y * picture.width;
            row.copy_from_slice(&picture.pixels[start..start + width]);
            continue;
        }
        let from = |place: usize, most: usize| {
            let place = ((place as f64 + 0.5) / scale - 0.5).max(0.0);
            let first = (place as usize).min(most - 1);
            (
                first,
                (first + 1).min(most - 1),
                (place.fract() * 256.0) as u32,
            )
        };
        let (above, below, down) = from(y, picture.height);
        for (x, pixel) in row.iter_mut().enumerate() {
            let (left, right, along) = from(x, picture.width);
            let at = |x: usize, y: usize| picture.pixels[y * picture.width + x];
            *pixel = between(
                between(at(left, above), at(right, above), along),
                between(at(left, below), at(right, below), along),
                down,
            );
        }
    }
}

/// So many 256ths of the way from one colour to the other.
fn between(one: u32, other: u32, way: u32) -> u32 {
    let mix = |mask: u32| {
        let (one, other) = (u64::from(one & mask), u64::from(other & mask));
        ((one * u64::from(256 - way) + other * u64::from(way)) >> 8) as u32 & mask
    };
    mix(0xff_00ff) | mix(0x00_ff00)
}

impl ApplicationHandler<News> for App {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if !matches!(cause, StartCause::ResumeTimeReached { .. }) {
            return;
        }
        let now = Instant::now();
        self.ask_size(now);
        if self
            .sizes
            .changed
            .is_some_and(|changed| now >= changed + SETTLED)
        {
            self.sizes.changed = None;
            self.whole = true;
            self.redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.dropped.is_empty() {
            let paths = std::mem::take(&mut self.dropped);
            self.carry(paths);
        }
        event_loop.set_control_flow(match self.next_look() {
            Some(time) => ControlFlow::WaitUntil(time),
            None => ControlFlow::Wait,
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, news: News) {
        match news {
            News::Connected(out) => {
                self.held.clear();
                self.buttons = 0;
                if self.hidden {
                    out.show(false);
                }
                if self.focused {
                    self.clipboard.offer(&out);
                }
                self.out = Some(out);
                if self.shown.is_none() {
                    if let Err(error) = self.open(event_loop) {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                } else if let Some(shown) = &self.shown {
                    // (The window there has the size it had without us.)
                    let size = shown.window.inner_size();
                    self.sizes.asked = None;
                    self.resized(size);
                    self.retitle();
                }
            }
            News::Picture => self.redraw(),
            News::Title(title) => {
                self.title = title;
                self.retitle();
            }
            News::Cursor(cursor) => {
                let Some(shown) = &self.shown else { return };
                shown.window.set_cursor_visible(cursor.is_some());
                let Some(cursor) = cursor else { return };
                let (width, height) = cursor.size;
                let (x, y) = cursor.spot;
                match CustomCursor::from_rgba(cursor.rgba, width, height, x, y) {
                    Ok(source) => shown
                        .window
                        .set_cursor(event_loop.create_custom_cursor(source)),
                    Err(error) => log::debug!("a pointer cannot be shown: {error}"),
                }
            }
            News::Delay(delay) => {
                // (One that is slow for once is not a slow line.)
                self.delay = Some(self.delay.map_or(delay, |known| (known * 2 + delay) / 3));
                self.retitle();
            }
            News::Carried(percent) => {
                self.carried = percent;
                self.retitle();
            }
            News::Lost => {
                self.out = None;
                self.delay = None;
                self.retitle();
            }
            News::Over(why) => {
                self.error = why.map(|why| anyhow!(why));
                event_loop.exit();
            }
            News::Copied => {
                if let (true, Some(out)) = (self.focused, &self.out) {
                    self.clipboard.offer(out);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            // Hidden, not closed: the program goes on there.
            WindowEvent::CloseRequested => {
                self.let_go();
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                self.hide(size.width == 0 || size.height == 0);
                self.resized(size);
            }
            WindowEvent::DroppedFile(path) => self.dropped.push(path),
            WindowEvent::Occluded(hidden) => self.hide(hidden),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.let_go();
                } else if let Some(out) = &self.out {
                    self.clipboard.offer(out);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let down = event.state == ElementState::Pressed;
                // (Keys that were down before it had the keyboard are not
                // meant for it.)
                if !(down && is_synthetic) {
                    self.key(event.physical_key, keys::sym(&event.logical_key), down);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let place = |at: f64| (at / self.scale).clamp(0.0, 65535.0) as u16;
                self.pointer = (place(position.x), place(position.y));
                self.point();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = 1
                    << match button {
                        MouseButton::Left => 0,
                        MouseButton::Middle => 1,
                        MouseButton::Right => 2,
                        MouseButton::Back => 7,
                        MouseButton::Forward => 8,
                        MouseButton::Other(_) => return,
                    };
                if state == ElementState::Pressed {
                    self.buttons |= button;
                } else {
                    self.buttons &= !button;
                }
                self.point();
            }
            WindowEvent::MouseWheel { delta, .. } => match delta {
                MouseScrollDelta::LineDelta(across, down) => {
                    self.turn(across.into(), down.into());
                }
                // (A notch is about so many pixels to most programs.)
                MouseScrollDelta::PixelDelta(by) => self.turn(by.x / 40.0, by.y / 40.0),
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[link(name = "user32")]
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetDC(window: isize) -> isize;
        fn ReleaseDC(window: isize, dc: isize) -> i32;
        fn GetPixel(dc: isize, x: i32, y: i32) -> u32;
        fn PatBlt(dc: isize, x: i32, y: i32, width: i32, height: i32, how: u32) -> i32;
        fn InvalidateRect(window: isize, rect: *const i32, erase: i32) -> i32;
    }
    #[cfg(windows)]
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(window: isize, what: u32, value: *const i32, size: u32) -> i32;
    }

    #[cfg(windows)]
    fn number(window: &Window) -> isize {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match window.window_handle().unwrap().as_raw() {
            RawWindowHandle::Win32(handle) => handle.hwnd.get(),
            _ => unreachable!(),
        }
    }

    /// Looks at the window after each time it was drawn.
    #[cfg(windows)]
    struct Looks {
        app: App,
        drawn: u32,
        /// The system loses what the window shows.
        lost: bool,
    }

    #[cfg(windows)]
    impl ApplicationHandler<News> for Looks {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
        }
        fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
            self.app.new_events(event_loop, cause);
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.app.about_to_wait(event_loop);
            if !std::mem::take(&mut self.lost) {
                return;
            }
            // As after it was hidden: white, and to be drawn again.
            let window = number(&self.app.shown.as_ref().unwrap().window);
            // SAFETY: a window of this thread, and its own device given back.
            unsafe {
                const WHITENESS: u32 = 0x00FF_0062;
                let dc = GetDC(window);
                PatBlt(dc, 0, 0, 320, 200, WHITENESS);
                ReleaseDC(window, dc);
                InvalidateRect(window, std::ptr::null(), 0);
            }
            if self.drawn == 3 {
                // And a part of it changes there at the same time.
                let mut picture = locked(&self.app.picture);
                picture.pixels[320 * 10 + 20..][..5].fill(0x65_4321);
                picture.changed.push(Rect::new(20, 10, 5, 1));
                drop(picture);
                self.app.redraw();
            }
        }
        fn user_event(&mut self, event_loop: &ActiveEventLoop, news: News) {
            self.app.user_event(event_loop, news);
            if let Some(shown) = &self.app.shown {
                // Cloaked first, so nobody sees it; then it can be drawn in.
                const CLOAK: u32 = 13;
                // SAFETY: a window of this thread and a number that is copied.
                let cloaked = unsafe { DwmSetWindowAttribute(number(&shown.window), CLOAK, &1, 4) };
                assert_eq!(cloaked, 0);
                shown.window.set_visible(true);
            }
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            let drawn = matches!(event, WindowEvent::RedrawRequested);
            self.app.window_event(event_loop, id, event);
            if !drawn {
                return;
            }
            let shown = self.app.shown.as_ref().unwrap();
            assert_eq!(shown.window.inner_size(), PhysicalSize::new(320, 200));
            // (What it has, not what was drawn: read back from the window.)
            let window = number(&shown.window);
            let mut picture = locked(&self.app.picture);
            // SAFETY: a window of this thread, and its own device given back.
            unsafe {
                let dc = GetDC(window);
                for (x, y) in [(0, 0), (19, 10), (20, 10), (24, 10), (25, 10), (319, 199)] {
                    // (Windows has red last.)
                    let has = GetPixel(dc, x, y).swap_bytes() >> 8;
                    let wanted = picture.pixels[(y * 320 + x) as usize];
                    assert_eq!(has, wanted, "at {x}, {y} after {} times", self.drawn + 1);
                }
                ReleaseDC(window, dc);
            }
            self.drawn += 1;
            if self.drawn == 1 {
                // Only a part changes after the first.
                picture.pixels[320 * 10 + 20..][..5].fill(0x12_3456);
                picture.changed.push(Rect::new(20, 10, 5, 1));
                drop(picture);
                self.app.redraw();
            } else if self.drawn < 4 {
                self.lost = true;
            } else {
                event_loop.exit();
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_window_has_the_picture_and_then_what_changed_of_it() {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        let (done, is_done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let event_loop = EventLoop::with_user_event()
                .with_any_thread(true)
                .build()
                .unwrap();
            let picture = Arc::new(Mutex::new(Picture::default()));
            {
                let mut picture = locked(&picture);
                picture.resize(320, 200).unwrap();
                for (number, pixel) in picture.pixels.iter_mut().enumerate() {
                    *pixel = (number as u32 * 977) & 0xff_ffff;
                }
            }
            let clipboard = Clipboard::start(|_| {}).unwrap();
            let mut app = App::new("desk", &event_loop, picture, clipboard).unwrap();
            app.unseen = true;
            let proxy = event_loop.create_proxy();
            let (out, _said) = Out::to_nobody();
            let _ = proxy.send_event(News::Title("A window".to_string()));
            let _ = proxy.send_event(News::Connected(out));
            let mut looks = Looks {
                app,
                drawn: 0,
                lost: false,
            };
            event_loop.run_app(&mut looks).unwrap();
            assert!(looks.app.error.is_none(), "{:?}", looks.app.error);
            done.send(looks.drawn).unwrap();
        });
        let drawn = is_done.recv_timeout(Duration::from_secs(10));
        assert_eq!(drawn.expect("it is drawn"), 4);
    }

    #[test]
    fn a_delay_is_told_of_where_it_is_felt() {
        let said = |ms| slow(Duration::from_millis(ms));
        assert_eq!((said(3), said(29)), (None, None));
        assert_eq!(
            (said(30), said(44), said(147)),
            (Some(30), Some(40), Some(150))
        );
    }

    #[test]
    fn a_picture_is_made_smaller_only_where_it_does_not_fit_and_stays_so() {
        assert_eq!(fit((800, 600), (400, 600), false), 1.0);
        assert_eq!(fit((800, 600), (400, 600), true), 0.5);
        assert_eq!(fit((800, 600), (1000, 1000), true), 1.0);
    }

    #[test]
    fn what_the_picture_does_not_reach_is_filled() {
        let mut picture = Picture::default();
        picture.resize(4, 2).unwrap();
        picture.pixels.fill(0xff_ffff);
        let mut buffer = [0; 5 * 3];
        draw_whole(&picture, &mut buffer, Rect::new(0, 0, 5, 3), 1.0);
        assert_eq!(
            buffer[..5],
            [0xff_ffff, 0xff_ffff, 0xff_ffff, 0xff_ffff, BEHIND]
        );
        assert_eq!(buffer[10..], [BEHIND; 5]);
        // Half as large, and white stays white.
        let mut buffer = [0; 2 * 2];
        draw_whole(&picture, &mut buffer, Rect::new(0, 0, 2, 2), 0.5);
        assert_eq!(buffer, [0xff_ffff, 0xff_ffff, BEHIND, BEHIND]);
    }
}
