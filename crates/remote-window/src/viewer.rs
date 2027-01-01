//! One window of another machine: the messages that come, on a thread of its
//! own, and those that go, on another. The window here waits for neither.

use crate::line::{sign_in, NotLetIn, PATIENCE};
use crate::machines::Machine;
use crate::picture::{Decoder, Picture};
use anyhow::{bail, ensure, Context, Result};
use gevrek_model::remote::WINDOW_NAME;
use gevrek_remote::clipboard::{self, Said};
use gevrek_remote::line::{Reader, Writer};
use gevrek_remote::screen::{locked, Rect, Screen};
use gevrek_remote::session::Manners;
use gevrek_remote::system;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod number {
    pub const RAW: i32 = 0;
    pub const COPY: i32 = 1;
    pub const TIGHT: i32 = 7;
    /// (Of 0 to 9. What stands still is sent again without loss.)
    pub const QUALITY: i32 = -32 + 8;
    pub const EFFORT: i32 = -256 + 1;
    pub const KEY_CODES: i32 = -258;
    pub const DESKTOP_NAME: i32 = -307;
    pub const SCREENS: i32 = -308;
    pub const FENCE: i32 = -312;
    pub const CONTINUOUS: i32 = -313;
    pub const CURSOR_ALPHA: i32 = -314;
    pub const MORE_BUTTONS: i32 = -316;
    pub const CLIPBOARD: i32 = 0xc0a1_e5ce_u32 as i32;
}

/// How often the other side is asked whether it is still there.
const THERE: Duration = Duration::from_secs(5);
/// How long a line that went is tried again.
const TRIED: Duration = Duration::from_secs(10 * 60);

pub struct Cursor {
    /// Red, green, blue, alpha; not multiplied by it.
    pub rgba: Vec<u8>,
    pub size: (u16, u16),
    pub spot: (u16, u16),
}

/// What the window here is told.
pub enum News {
    /// The line is there (again).
    Connected(Out),
    /// There is something new in the picture.
    Picture,
    Title(String),
    /// `None`: it is not to be seen there.
    Cursor(Option<Cursor>),
    /// The line went, and is tried again.
    Lost,
    /// So long it takes there and back.
    Delay(Duration),
    /// How far files are on their way there, in percent. `None`: they are
    /// there.
    Carried(Option<u8>),
    /// It ends: the window there is gone, or why it cannot be shown.
    Over(Option<String>),
    /// Something was copied here.
    Copied,
}

enum Say {
    Bytes(Vec<u8>),
    Point { x: u16, y: u16, buttons: u16 },
}

/// What is said to the other side; never waits.
#[derive(Clone)]
pub struct Out(Sender<Say>);

impl Out {
    #[cfg(all(test, windows))]
    pub(crate) fn to_nobody() -> (Self, impl Sized) {
        let (say, said) = std::sync::mpsc::channel();
        (Self(say), said)
    }

    fn bytes(&self, bytes: Vec<u8>) {
        let _ = self.0.send(Say::Bytes(bytes));
    }

    pub fn point(&self, x: u16, y: u16, buttons: u16) {
        let _ = self.0.send(Say::Point { x, y, buttons });
    }

    pub fn key(&self, sym: u32, code: u32, down: bool) {
        let mut message = if code == 0 {
            vec![4, u8::from(down), 0, 0]
        } else {
            vec![255, 0, 0, u8::from(down)]
        };
        message.extend(sym.to_be_bytes());
        if code != 0 {
            message.extend(code.to_be_bytes());
        }
        self.bytes(message);
    }

    /// Have the window there be this large.
    pub fn resize(&self, width: u16, height: u16) {
        let mut message = vec![251, 0];
        message.extend(width.to_be_bytes());
        message.extend(height.to_be_bytes());
        message.extend([1, 0]);
        // (One display that is all of it.)
        message.extend([0; 8]);
        message.extend(width.to_be_bytes());
        message.extend(height.to_be_bytes());
        message.extend([0; 4]);
        self.bytes(message);
    }

    /// Whether pictures are wanted at all.
    pub fn show(&self, on: bool) {
        self.bytes([&[150, u8::from(on)][..], &[0; 8]].concat());
    }

    fn clipboard(&self, mut message: Vec<u8>) {
        // (The same from both sides but for its number.)
        message[0] = 6;
        self.bytes(message);
    }
}

fn point(x: u16, y: u16, buttons: u16) -> Vec<u8> {
    let more = (buttons >> 7) as u8;
    let mut message = vec![5, (buttons & 0x7f) as u8 | u8::from(more != 0) << 7];
    message.extend(x.to_be_bytes());
    message.extend(y.to_be_bytes());
    if more != 0 {
        message.push(more);
    }
    message
}

/// When the other side was asked what it has not answered yet.
type Asked = Arc<Mutex<Option<Instant>>>;

fn write(mut writer: Writer, said: &Receiver<Say>, waits: &Asked) {
    let mut bytes = Vec::new();
    let now = Instant::now();
    // (For the first time soon: how long it takes is shown.)
    let mut asked = now.checked_sub(THERE * 4 / 5).unwrap_or(now);
    loop {
        bytes.clear();
        match said.recv_timeout(THERE.saturating_sub(asked.elapsed())) {
            Ok(first) => together(std::iter::once(first).chain(said.try_iter()), &mut bytes),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // (Also while much is said: a pointer that moves over a picture that
        // stands still is answered with nothing.)
        if asked.elapsed() >= THERE {
            asked = Instant::now();
            locked(waits).get_or_insert(asked);
            // "Send this back."
            bytes.extend([248, 0, 0, 0, 0x80, 0, 0, 0, 0]);
        }
        if writer.send(&bytes).is_err() {
            break;
        }
    }
    writer.close();
}

/// Of a pointer that moves on, only where it came to.
fn together(said: impl Iterator<Item = Say>, bytes: &mut Vec<u8>) {
    let mut moved: Option<(u16, u16, u16)> = None;
    for say in said {
        match say {
            Say::Point { x, y, buttons } => {
                if let Some((x, y, before)) = moved.filter(|moved| moved.2 != buttons) {
                    bytes.extend(point(x, y, before));
                }
                moved = Some((x, y, buttons));
            }
            Say::Bytes(message) => {
                if let Some((x, y, buttons)) = moved.take() {
                    bytes.extend(point(x, y, buttons));
                }
                bytes.extend(message);
            }
        }
    }
    if let Some((x, y, buttons)) = moved {
        bytes.extend(point(x, y, buttons));
    }
}

/// The clipboard here. Its text is offered to the other machine while the
/// window has the keyboard, and given when it asks for what was offered.
pub struct Clipboard {
    screen: Arc<Screen>,
    offered: AtomicU64,
}

/// What came from the other machine, for [`Screen::copied`].
const THEIRS: u64 = 1;

impl Clipboard {
    pub fn start(tell: impl Fn(News) + Send + 'static) -> Result<Arc<Self>> {
        let screen = Arc::new(Screen::default());
        if let Some(text) = system::clipboard::now() {
            screen.copied(0, &text);
        }
        let (_, bell) = screen.join();
        let manners = Manners {
            view_only: false,
            clipboard: true,
            max_fps: 1,
        };
        system::clipboard::start(Arc::clone(&screen), Arc::new(Mutex::new(manners)))?;
        let watched = Arc::clone(&screen);
        std::thread::Builder::new()
            .name("gevrek-copied".to_string())
            .spawn(move || {
                let mut seen = 0;
                loop {
                    bell.wait(Duration::from_secs(5));
                    let (number, from, _) = watched.clipboard();
                    if number != seen && from == 0 {
                        tell(News::Copied);
                    }
                    seen = number;
                }
            })?;
        Ok(Arc::new(Self {
            screen,
            offered: AtomicU64::new(0),
        }))
    }

    /// Say that there is a text, where the other side does not know it.
    pub fn offer(&self, out: &Out) {
        let (number, from, _) = self.screen.clipboard();
        if number != 0 && from == 0 && self.offered.swap(number, Ordering::SeqCst) != number {
            out.clipboard(clipboard::has());
        }
    }

    fn heard(&self, message: &[u8], out: &Out) {
        match clipboard::read(message) {
            Some(Said::Has) => out.clipboard(clipboard::ask()),
            Some(Said::Asks) => {
                let (number, _, text) = self.screen.clipboard();
                if number == self.offered.load(Ordering::SeqCst) {
                    out.clipboard(clipboard::text(&text));
                }
            }
            // (What was copied here comes back by way of another window of
            // that machine. Put there again it would be without its fonts
            // and pictures.)
            Some(Said::Text(text)) if *self.screen.clipboard().2 == *text => {}
            Some(Said::Text(text)) => {
                self.screen.copied(THEIRS, &text);
                system::clipboard::put(&text);
            }
            None => {}
        }
    }
}

/// Show a window until it is gone, over every loss of the line.
pub fn run(
    machine: &Machine,
    window: u64,
    shown: &Mutex<Picture>,
    clipboard: &Clipboard,
    tell: impl Fn(News),
) {
    let mut lost: Option<Instant> = None;
    loop {
        let mut connected = false;
        let error = match one(machine, window, shown, clipboard, &tell, &mut connected) {
            Ok(()) => return tell(News::Over(None)),
            Err(error) => error,
        };
        log::info!("the line to {} went: {error:#}", machine.address);
        // (With a password that is no longer right it would only be made to
        // wait there, and everybody else at this machine with it.)
        let refused = error.downcast_ref::<NotLetIn>();
        if connected {
            lost = None;
        } else if refused.is_some_and(|refused| lost.is_none() || !refused.passes()) {
            return tell(News::Over(Some(format!("{error:#}"))));
        }
        let since = *lost.get_or_insert_with(Instant::now);
        if since.elapsed() > TRIED {
            return tell(News::Over(Some(format!("{error:#}"))));
        }
        tell(News::Lost);
        std::thread::sleep(if connected {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(2)
        });
    }
}

/// `Ok`: the window there is gone.
fn one(
    machine: &Machine,
    window: u64,
    shown: &Mutex<Picture>,
    clipboard: &Clipboard,
    tell: &impl Fn(News),
    connected: &mut bool,
) -> Result<()> {
    let (mut reader, mut writer) = sign_in(machine, &format!("{WINDOW_NAME}{window}"))?;
    writer.send(&[1])?;
    let (width, height) = (usize::from(reader.u16()?), usize::from(reader.u16()?));
    // (`gevrek_remote::windows::tell_gone`)
    if (width, height) == (0, 0) {
        reader.close();
        return Ok(());
    }
    reader.bytes::<16>()?;
    let title = text(&mut reader)?;
    let mut decoder = Decoder::default();
    decoder.picture.resize(width, height)?;

    let mut hello = vec![0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0];
    hello.extend([0; 3]);
    let can = [
        number::TIGHT,
        number::COPY,
        number::RAW,
        number::QUALITY,
        number::EFFORT,
        number::KEY_CODES,
        number::DESKTOP_NAME,
        number::SCREENS,
        number::FENCE,
        number::CONTINUOUS,
        number::CURSOR_ALPHA,
        number::MORE_BUTTONS,
        number::CLIPBOARD,
    ];
    hello.extend([2, 0]);
    hello.extend((can.len() as u16).to_be_bytes());
    hello.extend(can.iter().flat_map(|number| number.to_be_bytes()));
    // The whole of it, and from then on what changes.
    let whole = [
        &[0; 4][..],
        &(width as u16).to_be_bytes(),
        &(height as u16).to_be_bytes(),
    ]
    .concat();
    hello.extend([&[3, 0][..], &whole, &[150, 1], &whole].concat());
    writer.send(&hello)?;

    let (say, said) = std::sync::mpsc::channel();
    let out = Out(say);
    let waits = Asked::default();
    std::thread::Builder::new()
        .name("gevrek-remote-say".to_string())
        .spawn({
            let waits = Arc::clone(&waits);
            move || write(writer, &said, &waits)
        })?;
    *connected = true;
    // (What it was offered before the line went, it is offered again.)
    clipboard.offered.store(0, Ordering::SeqCst);
    decoder.picture.show_in(&mut locked(shown));
    tell(News::Title(title));
    tell(News::Connected(out.clone()));
    let result = listen(&mut reader, &mut decoder, &out, shown, clipboard, |news| {
        // (The answer to what was asked is a delay once it is known since when.)
        match news {
            News::Delay(_) => {
                if let Some(asked) = locked(&waits).take() {
                    tell(News::Delay(asked.elapsed()));
                }
            }
            news => tell(news),
        }
    });
    reader.close();
    result
}

fn text(reader: &mut Reader) -> Result<String> {
    let length = reader.u32()? as usize;
    Ok(String::from_utf8_lossy(&reader.block(length, 64 << 10)?).into_owned())
}

fn listen(
    reader: &mut Reader,
    decoder: &mut Decoder,
    out: &Out,
    shown: &Mutex<Picture>,
    clipboard: &Clipboard,
    tell: impl Fn(News),
) -> Result<()> {
    reader.patience(Some(PATIENCE))?;
    loop {
        match reader.u8()? {
            0 => {
                reader.u8()?;
                for _ in 0..reader.u16()? {
                    part(reader, decoder, &tell)?;
                }
                decoder.finish()?;
                if !decoder.picture.changed.is_empty() {
                    decoder.picture.show_in(&mut locked(shown));
                    tell(News::Picture);
                }
            }
            2 => {}
            3 => {
                reader.bytes::<3>()?;
                let length = reader.i32()?;
                let most = 16 << 20;
                let message = reader.block(length.unsigned_abs() as usize, most)?;
                if length < 0 {
                    clipboard.heard(&message, out);
                }
            }
            150 => {}
            248 => {
                reader.bytes::<3>()?;
                let flags = reader.u32()?;
                let length = reader.u8()?;
                let payload = reader.block(usize::from(length), 64)?;
                if flags >> 31 != 0 {
                    let mut answer = vec![248, 0, 0, 0];
                    answer.extend((flags & 7).to_be_bytes());
                    answer.push(length);
                    answer.extend(payload);
                    out.bytes(answer);
                } else {
                    tell(News::Delay(Duration::ZERO));
                }
            }
            other => bail!("the other machine says something that is not known here: {other}"),
        }
    }
}

fn part(reader: &mut Reader, decoder: &mut Decoder, tell: &impl Fn(News)) -> Result<()> {
    let [x, y, width, height] = [reader.u16()?, reader.u16()?, reader.u16()?, reader.u16()?];
    let rect = Rect::new(x.into(), y.into(), width.into(), height.into());
    match reader.i32()? {
        number::RAW => decoder.raw(reader, &rect)?,
        number::COPY => decoder.copy(reader, &rect)?,
        number::TIGHT => decoder.tight(reader, &rect)?,
        number::SCREENS => {
            let count = u64::from(reader.u8()?);
            reader.skip(3 + count * 16)?;
            // (Another size may be refused: `y` says so.)
            if y == 0 {
                decoder.finish()?;
                decoder.picture.resize(width.into(), height.into())?;
            }
        }
        number::DESKTOP_NAME => tell(News::Title(text(reader)?)),
        number::CURSOR_ALPHA => {
            ensure!(reader.u32()? == 0, "a pointer in a way there is none");
            let mut rgba = reader.block(usize::from(width) * usize::from(height) * 4, 4 << 20)?;
            for pixel in rgba.as_chunks_mut::<4>().0 {
                let alpha = u32::from(pixel[3]);
                for part in &mut pixel[..3] {
                    let whole = (u32::from(*part) * 255).checked_div(alpha);
                    *part = whole.unwrap_or(0).min(255) as u8;
                }
            }
            let cursor = (!rgba.is_empty()).then_some(Cursor {
                rgba,
                size: (width, height),
                spot: (x, y),
            });
            tell(News::Cursor(cursor));
        }
        number::KEY_CODES | number::MORE_BUTTONS => {}
        other => {
            return Err(anyhow::anyhow!(
                "an encoding that was not asked for: {other}"
            ))
            .context("the picture is not understood")
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_that_moves_on_is_told_of_once_and_every_press_is() {
        let at = |x, buttons| Say::Point { x, y: 0, buttons };
        let mut bytes = Vec::new();
        let said = [at(1, 0), at(2, 0), at(2, 1), at(3, 1), at(3, 0)];
        together(said.into_iter(), &mut bytes);
        assert_eq!(
            bytes,
            [point(2, 0, 0), point(3, 0, 1), point(3, 0, 0)].concat()
        );

        bytes.clear();
        let said = [at(1, 0), Say::Bytes(vec![9]), at(2, 0)];
        together(said.into_iter(), &mut bytes);
        assert_eq!(bytes, [point(1, 0, 0), vec![9], point(2, 0, 0)].concat());
    }

    /// A pointer that never rests does not keep it from asking whether the
    /// other side is there.
    #[test]
    fn it_asks_while_the_pointer_moves() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let line = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (_, writer) = gevrek_remote::line::halves(line).unwrap();
        let (mut reader, _) = gevrek_remote::line::halves(listener.accept().unwrap().0).unwrap();
        let (say, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || write(writer, &said, &Asked::default()));
        let out = Out(say);
        let began = Instant::now();
        std::thread::spawn(move || {
            while began.elapsed() < THERE * 2 {
                out.point(1, 1, 0);
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        loop {
            match reader.u8().expect("it asks") {
                5 => drop(reader.bytes::<5>().unwrap()),
                kind => break assert_eq!(kind, 248),
            }
        }
        assert!(began.elapsed() < THERE + Duration::from_secs(2));
    }

    #[test]
    fn the_buttons_beyond_seven_have_a_byte_of_their_own() {
        assert_eq!(point(1, 2, 1), [5, 1, 0, 1, 0, 2]);
        assert_eq!(point(1, 2, 1 << 7), [5, 0x80, 0, 1, 0, 2, 1]);
        assert_eq!(point(1, 2, 1 << 8 | 1), [5, 0x81, 0, 1, 0, 2, 2]);
    }
}
