//! One viewer, once it is let in: what it asks and does is read by one
//! thread, what it is shown is written by another.
//!
//! A viewer that can (TigerVNC and what is made of it) is sent pictures as
//! they come, without asking for each ("continuous updates"). So that they
//! do not pile up on the way, each is followed by a mark the viewer sends
//! back ("fence"): only so many are on the way at once as the line's delay
//! has room for. Others ask for each picture, as the protocol was made.

use crate::clipboard;
use crate::encode::{self, Encoder, Kind, PixelFormat, Settings};
use crate::line::{Reader, Writer};
use crate::screen::{locked, Bell, Block, Layout, Move, Pointer, Rect, Screen, Shape};
use crate::{Input, Key};
use anyhow::{bail, Result};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What a viewer looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    All,
    /// The display of this place among them, from 0.
    Display(usize),
    /// One window, whose picture is all the screen has.
    Window,
}

/// What may change while it goes on.
#[derive(Debug, Clone, Copy, Default)]
pub struct Manners {
    pub view_only: bool,
    pub clipboard: bool,
    pub max_fps: u32,
}

mod number {
    pub const COPY: i32 = 1;
    pub const TIGHT: i32 = 7;
    pub const ZRLE: i32 = 16;
    pub const DESKTOP_SIZE: i32 = -223;
    pub const CURSOR: i32 = -239;
    pub const KEY_CODES: i32 = -258;
    pub const DESKTOP_NAME: i32 = -307;
    pub const SCREENS: i32 = -308;
    pub const FENCE: i32 = -312;
    pub const CONTINUOUS: i32 = -313;
    pub const CURSOR_ALPHA: i32 = -314;
    pub const MORE_BUTTONS: i32 = -316;
    pub const POINTER_PLACE: i32 = 0x574d_5666;
    pub const CLIPBOARD: i32 = 0xc0a1_e5ce_u32 as i32;
}

/// What the viewer said it can.
#[derive(Debug, Clone, Default)]
struct Can {
    kind: Option<Kind>,
    copy: bool,
    quality: Option<u8>,
    effort: Option<u32>,
    screens: bool,
    size: bool,
    name: bool,
    cursor: bool,
    cursor_alpha: bool,
    pointer_place: bool,
    fence: bool,
    continuous: bool,
    key_codes: bool,
    more_buttons: bool,
    clipboard: bool,
}

impl Can {
    fn of(numbers: &[i32]) -> Self {
        let has = |number| numbers.contains(&number);
        let step = |from: i32| {
            numbers
                .iter()
                .find(|number| (from..from + 10).contains(*number))
                .map(|number| (number - from) as u8)
        };
        Self {
            kind: numbers.iter().find_map(|number| match *number {
                number::TIGHT => Some(Kind::Tight),
                number::ZRLE => Some(Kind::Zrle),
                _ => None,
            }),
            copy: has(number::COPY),
            quality: step(-32),
            // (0 is "do not compress": the fastest, rather.)
            effort: step(-256).map(|step| u32::from(step.max(1))),
            screens: has(number::SCREENS),
            size: has(number::DESKTOP_SIZE),
            name: has(number::DESKTOP_NAME),
            cursor: has(number::CURSOR),
            cursor_alpha: has(number::CURSOR_ALPHA),
            pointer_place: has(number::POINTER_PLACE),
            fence: has(number::FENCE),
            continuous: has(number::CONTINUOUS),
            key_codes: has(number::KEY_CODES),
            more_buttons: has(number::MORE_BUTTONS),
            clipboard: has(number::CLIPBOARD),
        }
    }

    /// The viewer draws the pointer itself.
    fn draws_pointer(&self) -> bool {
        self.cursor || self.cursor_alpha
    }
}

/// What the reading thread leaves for the writing one.
struct Shared {
    can: Can,
    format: PixelFormat,
    /// It asked for a picture that has not been sent.
    asked: bool,
    continuous: bool,
    /// Messages ready to be sent.
    messages: Vec<Vec<u8>>,
    /// What it was told once: that key codes and more buttons are taken.
    announce: bool,
    /// Pictures on the way, by when they were sent.
    on_the_way: VecDeque<Instant>,
    /// The shortest way there and back that was seen.
    delay: Option<Duration>,
    /// Where it last put the pointer itself, in the whole picture.
    pointed: (i32, i32),
    layout: Layout,
    layout_changed: bool,
    again: Vec<Rect>,
}

pub struct Session {
    screen: Arc<Screen>,
    view: View,
    manners: Arc<Mutex<Manners>>,
    viewer: u64,
    bell: Arc<Bell>,
    shared: Mutex<Shared>,
    over: AtomicBool,
}

/// The displays a view shows, the first at (0, 0) where it is one.
fn seen(view: &View, mut layout: Layout) -> Layout {
    if let View::Display(place) = view {
        layout.displays = layout.displays.drain(..).skip(*place).take(1).collect();
        for display in &mut layout.displays {
            (display.x, display.y) = (0, 0);
        }
    }
    layout
}

/// Where the view's corner is in the whole picture.
fn corner(view: &View, layout: &Layout) -> (i32, i32) {
    match view {
        View::All | View::Window => (0, 0),
        View::Display(place) => layout
            .displays
            .get(*place)
            .map_or((0, 0), |display| (display.x, display.y)),
    }
}

fn size(layout: &Layout) -> (i32, i32) {
    layout.displays.iter().fold((1, 1), |(w, h), display| {
        let rect = display.rect();
        (w.max(rect.right()), h.max(rect.bottom()))
    })
}

/// How long a new viewer waits for the first picture.
const FIRST_PICTURE: Duration = Duration::from_secs(5);
/// About so many pixels an update: the next one is begun with what is new
/// then, instead of a whole wall of displays being on the way.
const MOST_PIXELS: i64 = 8 << 20;
/// What was sent roughly and did not change for once to twice as long is
/// sent exactly: a text is sharp at once when it rests, and a film beside
/// it is not sent twice.
const RIPE: Duration = Duration::from_millis(200);
const MOST_CLIPBOARD: usize = 8 << 20;

/// Serve a viewer until it goes. `input` is made for it alone.
pub fn serve(
    mut reader: Reader,
    mut writer: Writer,
    screen: Arc<Screen>,
    view: View,
    manners: Arc<Mutex<Manners>>,
    input: Box<dyn Input>,
) -> Result<()> {
    // (Shared or not: it is asked, and everybody is shared with.)
    reader.u8()?;
    let (viewer, bell) = screen.join();
    let session = Arc::new(Session {
        view,
        manners,
        viewer,
        bell,
        over: AtomicBool::new(false),
        shared: Mutex::new(Shared {
            can: Can::default(),
            format: PixelFormat::OWN,
            asked: false,
            continuous: false,
            messages: Vec::new(),
            announce: false,
            on_the_way: VecDeque::new(),
            delay: None,
            pointed: (-1, -1),
            layout: Layout::default(),
            layout_changed: false,
            again: Vec::new(),
        }),
        screen,
    });
    /// Whatever happens to the threads, the viewer is taken off the list.
    struct Leave(Arc<Session>);
    impl Drop for Leave {
        fn drop(&mut self) {
            self.0.end();
            self.0.screen.leave(self.0.viewer);
        }
    }
    let _leave = Leave(Arc::clone(&session));

    let began = Instant::now();
    let layout = loop {
        let layout = seen(&session.view, session.screen.layout());
        if !layout.displays.is_empty() {
            break layout;
        }
        if began.elapsed() > FIRST_PICTURE {
            bail!("there is no picture of the display to show");
        }
        session.bell.wait(Duration::from_millis(100));
    };
    let (width, height) = size(&layout);
    let name = session.name(&layout);
    let mut hello = Vec::new();
    hello.extend((width as u16).to_be_bytes());
    hello.extend((height as u16).to_be_bytes());
    hello.extend(PixelFormat::OWN.write());
    hello.extend((name.len() as u32).to_be_bytes());
    hello.extend(name.as_bytes());
    locked(&session.shared).layout = layout.clone();
    writer.send(&hello)?;

    let painter = {
        let session = Arc::clone(&session);
        std::thread::Builder::new()
            .name("gevrek-remote-show".to_string())
            .spawn(move || {
                let result = Painter::new(&session, layout, name).run(&mut writer);
                session.end();
                // (The other thread waits for the viewer's next word.)
                writer.close();
                result
            })?
    };
    let heard = session.listen(&mut reader, input);
    session.end();
    reader.close();
    let shown = painter
        .join()
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the showing thread fell over")));
    // (Whichever ended first says why; the other only saw the line go.)
    let gone = |error: &anyhow::Error| error.downcast_ref::<std::io::Error>().is_some();
    match (heard, shown) {
        (Err(error), _) | (_, Err(error)) if !gone(&error) => Err(error),
        _ => Ok(()),
    }
}

impl Session {
    fn end(&self) {
        self.over.store(true, Ordering::SeqCst);
        self.bell.ring();
    }

    fn name(&self, layout: &Layout) -> String {
        let machine = machine_name();
        let mut name = match (&self.view, layout.displays.first()) {
            (View::Display(_), Some(display)) => format!("{machine}: {}", display.surface.name),
            // (Its title as it is: it stands among the viewer's own.)
            (View::Window, Some(window)) => {
                let named = || window.surface.name.clone();
                return self.screen.title().unwrap_or_else(named);
            }
            _ => machine,
        };
        if self.screen.unseen() {
            name.push_str(" (locked: it can only be unlocked at the machine)");
        }
        name
    }

    fn say(&self, message: Vec<u8>) {
        locked(&self.shared).messages.push(message);
        self.bell.ring();
    }

    /// Read what the viewer says until it goes.
    fn listen(&self, reader: &mut Reader, mut input: Box<dyn Input>) -> Result<()> {
        let mut buttons = 0u16;
        loop {
            let kind = reader.u8()?;
            if self.over.load(Ordering::SeqCst) {
                return Ok(());
            }
            let manners = *locked(&self.manners);
            if manners.view_only && buttons != 0 {
                buttons = 0;
            }
            if manners.view_only {
                input.let_go();
            }
            match kind {
                0 => {
                    let bytes = reader.bytes::<19>()?;
                    let mut format = [0; 16];
                    format.copy_from_slice(&bytes[3..]);
                    let Some(read) = PixelFormat::read(&format) else {
                        bail!("the viewer asks for pixels in a way there is none");
                    };
                    let mut shared = locked(&self.shared);
                    if format[3] == 0 {
                        shared.messages.push(encode::colour_map());
                    }
                    shared.format = read;
                }
                2 => {
                    reader.u8()?;
                    let count = usize::from(reader.u16()?);
                    let numbers = reader
                        .block(count * 4, usize::MAX)?
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|four| i32::from_be_bytes([four[0], four[1], four[2], four[3]]))
                        .collect::<Vec<_>>();
                    self.can(Can::of(&numbers));
                }
                3 => {
                    let incremental = reader.u8()? != 0;
                    let rect = read_rect(reader)?;
                    let mut shared = locked(&self.shared);
                    shared.asked = true;
                    if !incremental {
                        shared.again.push(rect);
                    }
                    drop(shared);
                    self.bell.ring();
                }
                4 => {
                    let down = reader.u8()? != 0;
                    reader.u16()?;
                    let sym = reader.u32()?;
                    if !manners.view_only {
                        input.key(Key { sym, code: None }, down);
                    }
                }
                5 => {
                    let mut mask = u16::from(reader.u8()?);
                    let (x, y) = (i32::from(reader.u16()?), i32::from(reader.u16()?));
                    let more = locked(&self.shared).can.more_buttons;
                    if more && mask & 0x80 != 0 {
                        mask = mask & 0x7f | u16::from(reader.u8()?) << 7;
                    }
                    if manners.view_only {
                        continue;
                    }
                    let layout = self.screen.layout();
                    let (left, top) = corner(&self.view, &layout);
                    let (x, y) = (x + left, y + top);
                    locked(&self.shared).pointed = (x, y);
                    input.point(&layout, x, y);
                    for button in 0..9 {
                        let bit = 1 << button;
                        if (mask ^ buttons) & bit != 0 {
                            input.button(button, mask & bit != 0);
                        }
                    }
                    buttons = mask;
                }
                6 => {
                    reader.bytes::<3>()?;
                    let length = reader.i32()?;
                    let text = if length < 0 {
                        let message =
                            reader.block(length.unsigned_abs() as usize, MOST_CLIPBOARD)?;
                        self.clipboard_message(&message)
                    } else {
                        let bytes = reader.block(length as usize, MOST_CLIPBOARD)?;
                        // (The old way knows Latin letters alone.)
                        Some(bytes.iter().map(|byte| char::from(*byte)).collect())
                    };
                    if let Some(text) = text.filter(|_| manners.clipboard && !manners.view_only) {
                        self.screen.copied(self.viewer, &text);
                        input.copy(&text);
                    }
                }
                150 => {
                    let on = reader.u8()? != 0;
                    read_rect(reader)?;
                    let mut shared = locked(&self.shared);
                    shared.continuous = on;
                    if !on {
                        shared.messages.push(vec![150]);
                    }
                    drop(shared);
                    self.bell.ring();
                }
                248 => {
                    reader.bytes::<3>()?;
                    let flags = reader.u32()?;
                    let length = usize::from(reader.u8()?);
                    let payload = reader.block(length, 64)?;
                    const REQUEST: u32 = 1 << 31;
                    if flags & REQUEST != 0 {
                        self.say(fence(flags & 0b111, &payload));
                    } else {
                        let mut shared = locked(&self.shared);
                        if let Some(sent) = shared.on_the_way.pop_front() {
                            let took = sent.elapsed();
                            shared.delay = Some(shared.delay.map_or(took, |known| known.min(took)));
                        }
                        drop(shared);
                        self.bell.ring();
                    }
                }
                // The viewer would have the picture another size.
                251 => {
                    reader.u8()?;
                    let (width, height) = (i32::from(reader.u16()?), i32::from(reader.u16()?));
                    let count = u64::from(reader.u8()?);
                    reader.u8()?;
                    reader.skip(count * 16)?;
                    if !manners.view_only && input.resize(width, height) {
                        // (The new size is told when the picture has it.)
                        continue;
                    }
                    let mut shared = locked(&self.shared);
                    if shared.can.screens {
                        let layout = shared.layout.clone();
                        let mut message = vec![0, 0, 0, 1];
                        put_screens(&layout, 1, 1, &mut message);
                        shared.messages.push(message);
                    }
                    drop(shared);
                    self.bell.ring();
                }
                255 => {
                    if reader.u8()? != 0 {
                        bail!("the viewer says something that is not known here");
                    }
                    let down = reader.u16()? != 0;
                    let (sym, code) = (reader.u32()?, reader.u32()?);
                    if !manners.view_only {
                        let code = (code != 0).then_some(code as u8);
                        input.key(Key { sym, code }, down);
                    }
                }
                other => bail!("the viewer says something that is not known here ({other})"),
            }
        }
    }

    fn can(&self, can: Can) {
        log::debug!("a viewer can: {can:?}");
        let mut shared = locked(&self.shared);
        if can.fence && !shared.can.fence {
            shared.messages.push(fence(0, &[]));
        }
        if can.continuous && !shared.can.continuous {
            // "It can be done here too."
            shared.messages.push(vec![150]);
        }
        if can.clipboard && !shared.can.clipboard {
            shared.messages.push(clipboard::hello());
        }
        shared.announce |= (can.key_codes && !shared.can.key_codes)
            || (can.more_buttons && !shared.can.more_buttons);
        // (Told at first even if it is as it was said to be: it is how the
        // viewer hears of the single displays.)
        shared.layout_changed |= can.screens && !shared.can.screens;
        shared.can = can;
        drop(shared);
        self.bell.ring();
    }

    /// A message of the clipboard that knows every letter. The text, if it
    /// brought one.
    fn clipboard_message(&self, message: &[u8]) -> Option<String> {
        match clipboard::read(message)? {
            clipboard::Said::Text(text) => Some(text),
            clipboard::Said::Has => {
                self.say(clipboard::ask());
                None
            }
            clipboard::Said::Asks => {
                let (_, _, text) = self.screen.clipboard();
                if locked(&self.manners).clipboard {
                    self.say(clipboard::text(&text));
                }
                None
            }
        }
    }
}

fn read_rect(reader: &mut Reader) -> Result<Rect> {
    let mut part = || reader.u16().map(i32::from);
    Ok(Rect::new(part()?, part()?, part()?, part()?))
}

fn fence(flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut message = vec![248, 0, 0, 0];
    message.extend(flags.to_be_bytes());
    message.push(payload.len() as u8);
    message.extend(payload);
    message
}

fn put_rect(rect: &Rect, encoding: i32, out: &mut Vec<u8>) {
    for part in [rect.x, rect.y, rect.width, rect.height] {
        out.extend((part as u16).to_be_bytes());
    }
    out.extend(encoding.to_be_bytes());
}

/// The displays, one by one: a viewer can put each on a display of its
/// own.
fn put_screens(layout: &Layout, reason: i32, status: i32, out: &mut Vec<u8>) {
    let (width, height) = size(layout);
    put_rect(
        &Rect::new(reason, status, width, height),
        number::SCREENS,
        out,
    );
    out.extend([layout.displays.len() as u8, 0, 0, 0]);
    for (place, display) in layout.displays.iter().enumerate() {
        out.extend((place as u32 + 1).to_be_bytes());
        let rect = display.rect();
        for part in [rect.x, rect.y, rect.width, rect.height] {
            out.extend((part as u16).to_be_bytes());
        }
        out.extend([0; 4]);
    }
}

pub fn machine_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "gevrek".to_string())
    })
    .clone()
}

/// The thread that shows.
struct Painter<'a> {
    session: &'a Session,
    encoder: Encoder,
    layout: Layout,
    name: String,
    shape_sent: u64,
    place_sent: (i32, i32),
    /// Where the pointer was drawn into the picture, for a viewer that
    /// does not draw it itself.
    drawn: Option<(Rect, u64)>,
    clipboard_sent: u64,
    last_sent: Instant,
    last_ripened: Instant,
}

/// What the painter goes by for one update.
struct Now {
    can: Can,
    format: PixelFormat,
    announce: bool,
    layout_changed: bool,
    fence: bool,
}

impl<'a> Painter<'a> {
    fn new(session: &'a Session, layout: Layout, name: String) -> Self {
        let now = Instant::now();
        Self {
            session,
            encoder: Encoder::default(),
            layout,
            name,
            shape_sent: 0,
            place_sent: (-1, -1),
            drawn: None,
            // (What was copied before it came is not its business.)
            clipboard_sent: session.screen.clipboard().0,
            last_sent: now.checked_sub(Duration::from_secs(1)).unwrap_or(now),
            last_ripened: now,
        }
    }

    fn run(&mut self, writer: &mut Writer) -> Result<()> {
        let session = self.session;
        while !session.over.load(Ordering::SeqCst) {
            self.clipboard();
            let messages = std::mem::take(&mut locked(&session.shared).messages);
            for message in messages {
                writer.send(&message)?;
            }
            let frame = Duration::from_secs(1) / locked(&session.manners).max_fps.max(1);
            let next = self.last_sent + frame;
            if !self.may_send(frame) {
                session.bell.wait(Duration::from_secs(1));
                continue;
            }
            if let Some(early) = next.checked_duration_since(Instant::now()) {
                // (Until the next picture is due; short, as a key answered goes first.)
                std::thread::sleep(early.min(Duration::from_millis(5)));
                continue;
            }
            let now = self.now();
            match self.update(&now)? {
                Some(update) => {
                    let mut shared = locked(&session.shared);
                    shared.asked = false;
                    shared.announce &= !now.announce;
                    if now.fence {
                        shared.on_the_way.push_back(Instant::now());
                    }
                    drop(shared);
                    self.last_sent = Instant::now();
                    writer.send(&update)?;
                    if now.fence {
                        // "Send this back when you have shown it."
                        writer.send(&fence(1 << 31 | 1, &[]))?;
                    }
                }
                None => {
                    let rough = now.can.quality.is_some()
                        && self
                            .layout
                            .displays
                            .iter()
                            .any(|display| display.surface.is_rough(session.viewer));
                    session.bell.wait(if rough {
                        RIPE / 4
                    } else {
                        Duration::from_secs(1)
                    });
                }
            }
        }
        Ok(())
    }

    /// Whether a picture may be sent now.
    fn may_send(&self, frame: Duration) -> bool {
        let mut shared = locked(&self.session.shared);
        // (One that never sends its marks back does not stop it for good.)
        if shared
            .on_the_way
            .front()
            .is_some_and(|sent| sent.elapsed() > Duration::from_secs(10))
        {
            shared.on_the_way.clear();
        }
        let room = shared.delay.map_or(2, |delay| {
            2 + (delay.as_micros() / frame.as_micros().max(1)).min(18) as usize
        });
        shared.asked || (shared.continuous && shared.on_the_way.len() < room)
    }

    /// What the next picture goes by.
    fn now(&self) -> Now {
        let mut shared = locked(&self.session.shared);
        for rect in std::mem::take(&mut shared.again) {
            for display in &self.layout.displays {
                let part = rect.and(&display.rect()).moved(-display.x, -display.y);
                display.surface.ask_again(self.session.viewer, &part);
            }
        }
        Now {
            can: shared.can.clone(),
            format: shared.format,
            announce: shared.announce,
            layout_changed: std::mem::take(&mut shared.layout_changed),
            fence: shared.can.fence && shared.continuous,
        }
    }

    fn clipboard(&mut self) {
        let session = self.session;
        let (number, from, text) = session.screen.clipboard();
        if number == self.clipboard_sent {
            return;
        }
        self.clipboard_sent = number;
        if from == session.viewer || !locked(&session.manners).clipboard {
            return;
        }
        let mut shared = locked(&session.shared);
        let message = if shared.can.clipboard {
            clipboard::has()
        } else {
            let latin: Vec<u8> = text
                .chars()
                .map(|letter| u8::try_from(letter).unwrap_or(b'?'))
                .collect();
            let mut message = vec![3, 0, 0, 0];
            message.extend((latin.len() as u32).to_be_bytes());
            message.extend(latin);
            message
        };
        shared.messages.push(message);
    }

    /// The next update as it is sent; `None` where there is nothing new.
    fn update(&mut self, now: &Now) -> Result<Option<Vec<u8>>> {
        let session = self.session;
        let viewer = session.viewer;
        let can = &now.can;
        let mut count = 0u16;
        let mut out = vec![0, 0, 0, 0];

        let whole = session.screen.layout();
        let mut resized = false;
        if whole.number != self.layout.number {
            let layout = seen(&session.view, whole.clone());
            if layout.displays.is_empty() {
                bail!("the display it looks at is gone");
            }
            resized = size(&layout) != size(&self.layout);
            self.layout = layout.clone();
            self.drawn = None;
            locked(&session.shared).layout = layout;
            if can.screens {
                put_screens(&self.layout, 0, 0, &mut out);
                count += 1;
            } else if resized && can.size {
                let (width, height) = size(&self.layout);
                put_rect(
                    &Rect::new(0, 0, width, height),
                    number::DESKTOP_SIZE,
                    &mut out,
                );
                count += 1;
            } else if resized {
                bail!("the displays changed, and the viewer cannot follow");
            }
        } else if now.layout_changed {
            put_screens(&self.layout, 0, 0, &mut out);
            count += 1;
        }
        let name = session.name(&self.layout);
        if name != self.name && can.name {
            put_rect(&Rect::default(), number::DESKTOP_NAME, &mut out);
            out.extend((name.len() as u32).to_be_bytes());
            out.extend(name.as_bytes());
            count += 1;
            self.name = name;
        }
        if now.announce {
            for (on, number) in [
                (can.key_codes, number::KEY_CODES),
                (can.more_buttons, number::MORE_BUTTONS),
            ] {
                if on {
                    put_rect(&Rect::default(), number, &mut out);
                    count += 1;
                }
            }
        }

        let mut pointer = session.screen.pointer();
        let (left, top) = corner(&session.view, &whole);
        let at_whole = (pointer.x, pointer.y);
        (pointer.x, pointer.y) = (pointer.x - left, pointer.y - top);
        if can.draws_pointer() {
            let shown = pointer.shape_number << 1 | u64::from(pointer.visible);
            if shown != self.shape_sent {
                self.shape_sent = shown;
                put_shape(&pointer, can.cursor_alpha, &now.format, &mut out);
                count += 1;
            }
            // Moved by somebody else than this viewer: gevrek (the focus
            // takes the pointer along), or the person at the machine.
            if can.pointer_place && at_whole != self.place_sent {
                self.place_sent = at_whole;
                let pointed = locked(&session.shared).pointed;
                let near = |a: i32, b: i32| (a - b).abs() <= 2;
                let own = near(pointed.0, at_whole.0) && near(pointed.1, at_whole.1);
                let (width, height) = size(&self.layout);
                if !own && Rect::new(0, 0, width, height).contains(pointer.x, pointer.y) {
                    put_rect(
                        &Rect::new(pointer.x, pointer.y, 0, 0),
                        number::POINTER_PLACE,
                        &mut out,
                    );
                    count += 1;
                }
            }
        } else {
            self.redraw_pointer(&pointer);
        }

        let settings = Settings {
            kind: can.kind.unwrap_or(Kind::Raw),
            format: now.format,
            quality: can.quality,
            effort: can.effort.unwrap_or(1).clamp(1, 9),
        };
        let mut left_over = MOST_PIXELS;
        let mut taken: Vec<(usize, Block)> = Vec::new();
        for (index, display) in self.layout.displays.iter().enumerate() {
            // (A viewer the pointer is drawn for would move it along.)
            let can_move = can.copy && can.draws_pointer() && !resized;
            let part = display.surface.take(viewer, can_move, left_over);
            for Move { from_x, from_y, to } in part.moves {
                put_rect(&to.moved(display.x, display.y), number::COPY, &mut out);
                for from in [from_x + display.x, from_y + display.y] {
                    out.extend((from as u16).to_be_bytes());
                }
                count += 1;
            }
            for block in part.blocks {
                left_over -= i64::from(block.rect.width) * i64::from(block.rect.height);
                taken.push((index, block));
            }
        }
        // Behind what is new, a little at a time (it is large): what the
        // viewer has only roughly.
        if self.last_ripened.elapsed() >= RIPE {
            self.last_ripened = Instant::now();
            for display in &self.layout.displays {
                display.surface.ripen(viewer);
            }
        }
        let mut exact_left = if taken.is_empty() {
            MOST_PIXELS >> 3
        } else {
            MOST_PIXELS >> 5
        };
        let new = taken.len();
        for (index, display) in self.layout.displays.iter().enumerate() {
            if exact_left > 0 {
                for block in display.surface.take_rough(viewer, exact_left) {
                    exact_left -= i64::from(block.rect.width) * i64::from(block.rect.height);
                    taken.push((index, block));
                }
            }
        }
        if count == 0 && taken.is_empty() {
            return Ok(None);
        }

        let mut owners = Vec::with_capacity(taken.len());
        let mut blocks: Vec<(Rect, Vec<u32>)> = taken
            .into_iter()
            .map(|(index, mut block)| {
                let display = &self.layout.displays[index];
                owners.push((index, block.rect));
                let rect = block.rect.moved(display.x, display.y);
                if let Some((_, _)) = self.drawn {
                    draw_pointer(&pointer, &rect, &mut block.pixels);
                }
                (rect, block.pixels)
            })
            .collect();
        let exact = blocks.split_off(new);
        let mut encoded = self.encoder.encode(blocks, &settings);
        if !exact.is_empty() {
            let settings = Settings {
                quality: None,
                ..settings
            };
            encoded.extend(self.encoder.encode(exact, &settings));
        }
        let mut rough: Vec<Vec<Rect>> = vec![Vec::new(); self.layout.displays.len()];
        out.reserve(encoded.iter().map(|block| block.bytes.len() + 12).sum());
        for (block, (index, own)) in encoded.iter().zip(owners) {
            put_rect(&block.rect, settings.kind.number(), &mut out);
            out.extend(&block.bytes);
            count += 1;
            if block.rough {
                rough[index].push(own);
            }
        }
        for (display, rough) in self.layout.displays.iter().zip(rough) {
            if !rough.is_empty() {
                display.surface.sent_roughly(viewer, &rough);
            }
        }
        out[2..4].copy_from_slice(&count.to_be_bytes());
        Ok(Some(out))
    }

    /// For a viewer that does not draw the pointer: where it was and where
    /// it is are sent again, with it in the picture.
    fn redraw_pointer(&mut self, pointer: &Pointer) {
        let shape = &pointer.shape;
        let place = pointer.visible.then(|| {
            (
                Rect::new(
                    pointer.x - shape.hot_x,
                    pointer.y - shape.hot_y,
                    shape.width,
                    shape.height,
                ),
                pointer.shape_number,
            )
        });
        if place == self.drawn {
            return;
        }
        for (rect, _) in self.drawn.iter().chain(&place) {
            for display in &self.layout.displays {
                let part = rect.and(&display.rect()).moved(-display.x, -display.y);
                display.surface.ask_again(self.session.viewer, &part);
            }
        }
        self.drawn = place;
    }
}

/// The pointer's picture for a viewer that draws it.
fn put_shape(pointer: &Pointer, alpha: bool, format: &PixelFormat, out: &mut Vec<u8>) {
    let hidden = Shape::default();
    let shape: &Shape = if pointer.visible {
        &pointer.shape
    } else {
        &hidden
    };
    let rect = Rect::new(shape.hot_x, shape.hot_y, shape.width, shape.height);
    if alpha {
        put_rect(&rect, number::CURSOR_ALPHA, out);
        out.extend(0i32.to_be_bytes());
        out.extend(&shape.pixels);
        return;
    }
    put_rect(&rect, number::CURSOR, out);
    for pixel in shape.pixels.as_chunks::<4>().0 {
        format.put(solid(pixel), out);
    }
    for row in shape.pixels.chunks_exact((shape.width as usize * 4).max(1)) {
        for eight in row.chunks(32) {
            let mut byte = 0u8;
            for (place, pixel) in eight.as_chunks::<4>().0.iter().enumerate() {
                byte |= u8::from(pixel[3] >= 128) << (7 - place);
            }
            out.push(byte);
        }
    }
}

/// A pixel of the pointer as if it were solid.
fn solid(pixel: &[u8]) -> u32 {
    let alpha = u32::from(pixel[3]).max(1);
    let part = |value: u8| (u32::from(value) * 255 / alpha).min(255);
    part(pixel[0]) << 16 | part(pixel[1]) << 8 | part(pixel[2])
}

fn draw_pointer(pointer: &Pointer, rect: &Rect, pixels: &mut [u32]) {
    if !pointer.visible {
        return;
    }
    let shape = &pointer.shape;
    let (left, top) = (pointer.x - shape.hot_x, pointer.y - shape.hot_y);
    let part = Rect::new(left, top, shape.width, shape.height).and(rect);
    for y in part.y..part.bottom() {
        for x in part.x..part.right() {
            let at = (((y - top) * shape.width + x - left) * 4) as usize;
            let [red, green, blue, alpha] = shape.pixels[at..at + 4] else {
                continue;
            };
            let under = &mut pixels[((y - rect.y) * rect.width + x - rect.x) as usize];
            let mix = |over: u8, shift: u32| {
                let below = (*under >> shift & 0xff) * (255 - u32::from(alpha)) / 255;
                (u32::from(over) + below).min(255) << shift
            };
            *under = mix(red, 16) | mix(green, 8) | mix(blue, 0);
        }
    }
}
