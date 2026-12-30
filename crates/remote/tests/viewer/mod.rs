//! A VNC viewer for the tests, written from the protocol's side: it reads
//! what the server sends and keeps the picture as a viewer would.

#![allow(dead_code)]

use anyhow::{bail, ensure, Context, Result};
use flate2::{Decompress, FlushDecompress};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const RAW: i32 = 0;
pub const COPY: i32 = 1;
pub const TIGHT: i32 = 7;
pub const ZRLE: i32 = 16;
pub const QUALITY_0: i32 = -32;
pub const DESKTOP_SIZE: i32 = -223;
pub const CURSOR: i32 = -239;
pub const KEY_CODES: i32 = -258;
pub const DESKTOP_NAME: i32 = -307;
pub const SCREENS: i32 = -308;
pub const FENCE: i32 = -312;
pub const CONTINUOUS: i32 = -313;
pub const CURSOR_ALPHA: i32 = -314;
pub const POINTER_PLACE: i32 = 0x574d_5666;
pub const CLIPBOARD: i32 = 0xc0a1_e5ce_u32 as i32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    /// VeNCrypt, X509Plain: a name and a password through TLS.
    Encrypted,
    /// VeNCrypt, X509Vnc: the old check through TLS.
    EncryptedOld,
    /// The old check alone.
    Old,
}

/// A viewer's pixels: how many bits, and for red, green and blue the
/// largest value and where it is.
#[derive(Debug, Clone, Copy)]
pub struct Format {
    pub bits: u8,
    pub depth: u8,
    pub max: [u16; 3],
    pub shift: [u8; 3],
}

pub const TRUE: Format = Format {
    bits: 32,
    depth: 24,
    max: [255; 3],
    shift: [16, 8, 0],
};
pub const SIXTEEN: Format = Format {
    bits: 16,
    depth: 16,
    max: [31, 63, 31],
    shift: [11, 5, 0],
};
pub const EIGHT: Format = Format {
    bits: 8,
    depth: 8,
    max: [7, 7, 3],
    shift: [0, 3, 6],
};

impl Format {
    fn pixel(&self, bytes: &[u8]) -> u32 {
        let value = bytes
            .iter()
            .rev()
            .fold(0u32, |value, byte| value << 8 | u32::from(*byte));
        (0..3).fold(0, |pixel, part| {
            let max = u32::from(self.max[part]);
            (pixel << 8) | (((value >> self.shift[part]) & max) * 255 / max)
        })
    }
    fn bytes(&self) -> usize {
        usize::from(self.bits / 8)
    }
    /// Tight and ZRLE leave a byte out where only three are used.
    fn short(&self) -> usize {
        if self.bits == 32 {
            3
        } else {
            self.bytes()
        }
    }
    fn tight(&self, bytes: &[u8]) -> u32 {
        if self.bits == 32 {
            u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
        } else {
            self.pixel(bytes)
        }
    }
}

trait Both: Read + Write + Send {}
impl<T: Read + Write + Send> Both for T {}

/// (One socket, not copies of it: on Windows each copy has its own time to
/// wait.)
#[derive(Clone)]
struct Socket(Arc<TcpStream>);

impl Read for Socket {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        (&*self.0).read(into)
    }
}
impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        (&*self.0).write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Line {
    stream: Box<dyn Both>,
    socket: Socket,
    held: Vec<u8>,
    at: usize,
    pub received: u64,
}

impl Line {
    fn fill(&mut self) -> std::io::Result<()> {
        self.held.resize(1 << 18, 0);
        self.at = 0;
        let read = self.stream.read(&mut self.held);
        self.held.truncate(*read.as_ref().unwrap_or(&0));
        self.received += self.held.len() as u64;
        match read {
            Ok(0) => Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        }
    }
    fn take(&mut self, count: usize) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(count);
        while out.len() < count {
            if self.at == self.held.len() {
                self.fill()?;
            }
            let part = (count - out.len()).min(self.held.len() - self.at);
            out.extend_from_slice(&self.held[self.at..self.at + part]);
            self.at += part;
        }
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.stream.write_all(bytes)?;
        self.stream.flush()?;
        Ok(())
    }
}

#[derive(Debug)]
struct Anybody(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for Anybody {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, cert, dss, known)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, cert, dss, known)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A picture: the encodings of its rectangles.
    Update(Vec<i32>),
    /// The clipboard, the old way.
    Text(String),
    /// A message of the clipboard that knows every letter.
    Clipboard(Vec<u8>),
    ContinuousEnds,
    Fence(u32),
    Bell,
}

pub struct Viewer {
    line: Line,
    pub width: usize,
    pub height: usize,
    pub name: String,
    pub pixels: Vec<u32>,
    pub format: Format,
    pub screens: Vec<(u32, u16, u16, u16, u16)>,
    /// The pointer: width, height, hot spot, pixels (red first).
    pub cursor: Option<(u16, u16, u16, u16, Vec<u8>)>,
    pub pointer: Option<(u16, u16)>,
    pub key_codes: bool,
    pub updates: usize,
    pub drawn: u64,
    pub decoding: Duration,
    tight: [Decompress; 4],
    zrle: Decompress,
}

impl Viewer {
    pub fn connect(address: &str, password: &str, how: SignIn) -> Result<Self> {
        Self::greet(Self::sign_in(address, "name", password, how)?)
    }

    /// Signed in by a name that asks for something else than the displays.
    pub fn connect_as(address: &str, name: &str, password: &str) -> Result<Self> {
        Self::greet(Self::sign_in(address, name, password, SignIn::Encrypted)?)
    }

    fn sign_in(address: &str, name: &str, password: &str, how: SignIn) -> Result<Line> {
        let socket = TcpStream::connect(address)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(20)))?;
        let socket = Socket(Arc::new(socket));
        let mut line = Line {
            stream: Box::new(socket.clone()),
            socket,
            held: Vec::new(),
            at: 0,
            received: 0,
        };
        ensure!(line.take(12)? == b"RFB 003.008\n", "another version");
        line.send(b"RFB 003.008\n")?;
        let count = usize::from(line.u8()?);
        if count == 0 {
            let length = line.u32()? as usize;
            bail!("{}", String::from_utf8_lossy(&line.take(length)?));
        }
        let kinds = line.take(count)?;
        let wanted = if how == SignIn::Old { 2 } else { 19 };
        ensure!(kinds.contains(&wanted), "only {kinds:?} are offered");
        line.send(&[wanted])?;
        if how != SignIn::Old {
            ensure!(line.take(2)? == [0, 2]);
            line.send(&[0, 2])?;
            ensure!(line.u8()? == 0);
            let count = line.u8()?;
            let kinds: Vec<u32> = (0..count).map(|_| line.u32()).collect::<Result<_>>()?;
            let wanted = if how == SignIn::Encrypted { 262 } else { 261 };
            ensure!(kinds.contains(&wanted), "only {kinds:?} are offered");
            line.send(&u32::to_be_bytes(wanted))?;
            ensure!(line.u8()? == 1);
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
                .with_safe_default_protocol_versions()?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(Anybody(provider)))
                .with_no_client_auth();
            let tls = rustls::ClientConnection::new(Arc::new(config), "gevrek".try_into()?)?;
            line.stream = Box::new(rustls::StreamOwned::new(tls, line.socket.clone()));
        }
        if how == SignIn::Encrypted {
            let mut message = Vec::new();
            message.extend((name.len() as u32).to_be_bytes());
            message.extend((password.len() as u32).to_be_bytes());
            message.extend(name.as_bytes());
            message.extend(password.as_bytes());
            line.send(&message)?;
        } else {
            let challenge = line.take(16)?.try_into().unwrap();
            let answer = gevrek_remote::security::vnc_answer(password.as_bytes(), &challenge);
            line.send(&answer)?;
        }
        if line.u32()? != 0 {
            let length = line.u32()? as usize;
            bail!("{}", String::from_utf8(line.take(length)?)?);
        }
        Ok(line)
    }

    fn greet(mut line: Line) -> Result<Self> {
        line.send(&[1])?;
        let (width, height) = (line.u16()? as usize, line.u16()? as usize);
        line.take(16)?;
        let length = line.u32()? as usize;
        let name = String::from_utf8(line.take(length)?)?;
        Ok(Self {
            line,
            width,
            height,
            name,
            pixels: vec![0; width * height],
            format: TRUE,
            screens: Vec::new(),
            cursor: None,
            pointer: None,
            key_codes: false,
            updates: 0,
            drawn: 0,
            decoding: Duration::ZERO,
            tight: std::array::from_fn(|_| Decompress::new(true)),
            zrle: Decompress::new(true),
        })
    }

    /// Ask for another size of what is seen.
    pub fn ask_size(&mut self, width: u16, height: u16) -> Result<()> {
        let mut message = vec![251, 0];
        message.extend(width.to_be_bytes());
        message.extend(height.to_be_bytes());
        message.extend([1, 0]);
        message.extend([0; 8]);
        message.extend(width.to_be_bytes());
        message.extend(height.to_be_bytes());
        message.extend([0; 4]);
        self.line.send(&message)
    }

    pub fn received(&self) -> u64 {
        self.line.received
    }

    pub fn set_format(&mut self, format: Format) -> Result<()> {
        let mut message = vec![0, 0, 0, 0, format.bits, format.depth, 0, 1];
        message.extend(format.max.iter().flat_map(|max| max.to_be_bytes()));
        message.extend(format.shift);
        message.extend([0; 3]);
        self.format = format;
        self.line.send(&message)
    }

    pub fn can(&mut self, encodings: &[i32]) -> Result<()> {
        let mut message = vec![2, 0];
        message.extend((encodings.len() as u16).to_be_bytes());
        message.extend(encodings.iter().flat_map(|number| number.to_be_bytes()));
        self.line.send(&message)
    }

    fn whole(&self) -> [u8; 8] {
        let mut out = [0; 8];
        out[4..6].copy_from_slice(&(self.width as u16).to_be_bytes());
        out[6..].copy_from_slice(&(self.height as u16).to_be_bytes());
        out
    }

    pub fn ask(&mut self, incremental: bool) -> Result<()> {
        let message = [&[3, u8::from(incremental)], &self.whole()[..]].concat();
        self.line.send(&message)
    }

    pub fn continuous(&mut self, on: bool) -> Result<()> {
        let message = [&[150, u8::from(on)], &self.whole()[..]].concat();
        self.line.send(&message)
    }

    pub fn key(&mut self, sym: u32, down: bool) -> Result<()> {
        let mut message = vec![4, u8::from(down), 0, 0];
        message.extend(sym.to_be_bytes());
        self.line.send(&message)
    }

    pub fn key_code(&mut self, sym: u32, code: u32, down: bool) -> Result<()> {
        let mut message = vec![255, 0, 0, u8::from(down)];
        message.extend(sym.to_be_bytes());
        message.extend(code.to_be_bytes());
        self.line.send(&message)
    }

    pub fn point(&mut self, x: u16, y: u16, buttons: u8) -> Result<()> {
        let mut message = vec![5, buttons];
        message.extend(x.to_be_bytes());
        message.extend(y.to_be_bytes());
        self.line.send(&message)
    }

    pub fn copy(&mut self, text: &str) -> Result<()> {
        let mut message = vec![6, 0, 0, 0];
        message.extend((text.len() as u32).to_be_bytes());
        message.extend(text.as_bytes());
        self.line.send(&message)
    }

    /// A message of the clipboard that knows every letter.
    pub fn clipboard(&mut self, message: &[u8]) -> Result<()> {
        // (As the server sends them, but for the message's number.)
        let mut message = message.to_vec();
        message[0] = 6;
        self.line.send(&message)
    }

    /// The next message, if one begins within so long.
    pub fn next(&mut self, most: Duration) -> Result<Option<Event>> {
        if self.line.at == self.line.held.len() {
            let most = most.max(Duration::from_millis(1));
            self.line.socket.0.set_read_timeout(Some(most))?;
            let filled = self.line.fill();
            let long = Duration::from_secs(20);
            self.line.socket.0.set_read_timeout(Some(long))?;
            use std::io::ErrorKind::{TimedOut, WouldBlock};
            match filled {
                Err(error) if matches!(error.kind(), WouldBlock | TimedOut) => return Ok(None),
                filled => filled?,
            }
        }
        Ok(Some(match self.line.u8()? {
            0 => {
                self.line.u8()?;
                let count = self.line.u16()?;
                let mut kinds = Vec::new();
                for _ in 0..count {
                    kinds.push(self.rectangle()?);
                }
                self.updates += 1;
                Event::Update(kinds)
            }
            2 => Event::Bell,
            3 => {
                let head = self.line.take(3)?;
                let length = self.line.u32()? as i32;
                let body = self.line.take(length.unsigned_abs() as usize)?;
                if length < 0 {
                    let mut whole = vec![3];
                    whole.extend(head);
                    whole.extend(length.to_be_bytes());
                    whole.extend(body);
                    Event::Clipboard(whole)
                } else {
                    Event::Text(body.iter().map(|byte| char::from(*byte)).collect())
                }
            }
            150 => Event::ContinuousEnds,
            248 => {
                self.line.take(3)?;
                let flags = self.line.u32()?;
                let length = self.line.u8()?;
                let payload = self.line.take(usize::from(length))?;
                if flags >> 31 != 0 {
                    let mut message = vec![248, 0, 0, 0];
                    message.extend((flags & 7).to_be_bytes());
                    message.push(length);
                    message.extend(payload);
                    self.line.send(&message)?;
                }
                Event::Fence(flags)
            }
            other => bail!("a message that is not known: {other}"),
        }))
    }

    /// Read on for so long.
    pub fn watch(&mut self, time: Duration) -> Result<Vec<Event>> {
        let until = Instant::now() + time;
        let mut events = Vec::new();
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            events.extend(self.next(left)?);
        }
        Ok(events)
    }

    /// Read on until something is so.
    pub fn until(&mut self, what: &str, mut so: impl FnMut(&Self, &Event) -> bool) -> Result<()> {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(15) {
            if let Some(event) = self.next(Duration::from_secs(1))? {
                if so(self, &event) {
                    return Ok(());
                }
            }
        }
        bail!("it never came: {what}")
    }

    fn put(&mut self, x: usize, y: usize, width: usize, pixels: &[u32]) -> Result<()> {
        ensure!(x + width <= self.width, "outside the picture");
        for (row, line) in pixels.chunks(width.max(1)).enumerate() {
            let start = (y + row) * self.width + x;
            self.pixels
                .get_mut(start..start + width)
                .context("outside the picture")?
                .copy_from_slice(line);
        }
        self.drawn += pixels.len() as u64;
        Ok(())
    }

    fn resize(&mut self, width: usize, height: usize) {
        if (width, height) != (self.width, self.height) {
            (self.width, self.height) = (width, height);
            self.pixels = vec![0; width * height];
        }
    }

    fn rectangle(&mut self) -> Result<i32> {
        let (left, top) = (self.line.u16()?, self.line.u16()?);
        let (across, down) = (self.line.u16()?, self.line.u16()?);
        let kind = self.line.u32()? as i32;
        let (x, y) = (usize::from(left), usize::from(top));
        let (width, height) = (usize::from(across), usize::from(down));
        let format = self.format;
        match kind {
            RAW => {
                let bytes = self.line.take(width * height * format.bytes())?;
                let pixels: Vec<u32> = bytes
                    .chunks(format.bytes())
                    .map(|pixel| format.pixel(pixel))
                    .collect();
                self.put(x, y, width, &pixels)?;
            }
            COPY => {
                let (from_x, from_y) = (self.line.u16()? as usize, self.line.u16()? as usize);
                let mut part = Vec::with_capacity(width * height);
                for row in from_y..from_y + height {
                    let start = row * self.width + from_x;
                    part.extend_from_slice(&self.pixels[start..start + width]);
                }
                self.put(x, y, width, &part)?;
            }
            TIGHT => {
                let pixels = self.tight(width, height)?;
                self.put(x, y, width, &pixels)?;
            }
            ZRLE => {
                let length = self.line.u32()? as usize;
                let packed = self.line.take(length)?;
                let began = Instant::now();
                let plain = inflate(&mut self.zrle, &packed, None)?;
                self.zrle_tiles(x, y, width, height, &plain)?;
                self.decoding += began.elapsed();
            }
            DESKTOP_SIZE => self.resize(width, height),
            SCREENS => {
                let count = self.line.take(4)?[0];
                self.screens.clear();
                for _ in 0..count {
                    let id = self.line.u32()?;
                    let place = [0; 4].map(|_| self.line.u16());
                    let [x, y, w, h] = place;
                    self.screens.push((id, x?, y?, w?, h?));
                    self.line.u32()?;
                }
                ensure!(top == 0, "another size was refused");
                self.resize(width, height);
            }
            DESKTOP_NAME => {
                let length = self.line.u32()? as usize;
                self.name = String::from_utf8(self.line.take(length)?)?;
            }
            CURSOR_ALPHA => {
                ensure!(self.line.u32()? == 0, "a pointer that is not raw");
                let pixels = self.line.take(width * height * 4)?;
                self.cursor = Some((across, down, left, top, pixels));
            }
            CURSOR => {
                let pixels = self.line.take(width * height * format.bytes())?;
                self.line.take(width.div_ceil(8) * height)?;
                self.cursor = Some((across, down, left, top, pixels));
            }
            POINTER_PLACE => self.pointer = Some((left, top)),
            KEY_CODES => self.key_codes = true,
            -316 => {}
            other => bail!("an encoding that was not asked for: {other}"),
        }
        Ok(kind)
    }

    fn length(&mut self) -> Result<usize> {
        let mut length = 0;
        for part in 0..3 {
            let byte = usize::from(self.line.u8()?);
            if part == 2 {
                return Ok(length | byte << 14);
            }
            length |= (byte & 0x7f) << (7 * part);
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(length)
    }

    fn tight(&mut self, width: usize, height: usize) -> Result<Vec<u32>> {
        ensure!(width <= 2048, "wider than Tight may be");
        let format = self.format;
        let control = self.line.u8()?;
        for (number, tight) in self.tight.iter_mut().enumerate() {
            if control >> number & 1 != 0 {
                *tight = Decompress::new(true);
            }
        }
        match control >> 4 {
            8 => {
                let colour = self.line.take(format.short())?;
                return Ok(vec![format.tight(&colour); width * height]);
            }
            9 => {
                let length = self.length()?;
                let bytes = self.line.take(length)?;
                let began = Instant::now();
                let picture = image::load_from_memory(&bytes)?.to_rgb8();
                ensure!(picture.dimensions() == (width as u32, height as u32));
                self.decoding += began.elapsed();
                return Ok(picture
                    .pixels()
                    .map(|pixel| u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]))
                    .collect());
            }
            10.. => bail!("a way of Tight that there is not"),
            _ => {}
        }
        let stream = usize::from(control >> 4 & 3);
        let filter = if control & 0x40 != 0 {
            self.line.u8()?
        } else {
            0
        };
        let mut palette = Vec::new();
        let size = match filter {
            0 => width * height * format.short(),
            1 => {
                let count = usize::from(self.line.u8()?) + 1;
                let bytes = self.line.take(count * format.short())?;
                palette = bytes
                    .chunks(format.short())
                    .map(|colour| format.tight(colour))
                    .collect();
                if count == 2 {
                    width.div_ceil(8) * height
                } else {
                    width * height
                }
            }
            other => bail!("a filter that is not used: {other}"),
        };
        let data = if size < 12 {
            self.line.take(size)?
        } else {
            let length = self.length()?;
            let packed = self.line.take(length)?;
            let began = Instant::now();
            let data = inflate(&mut self.tight[stream], &packed, Some(size))?;
            self.decoding += began.elapsed();
            data
        };
        Ok(match palette.len() {
            0 => data
                .chunks(format.short())
                .map(|pixel| format.tight(pixel))
                .collect(),
            2 => unpack(&data, width, 1, &palette)?,
            _ => unpack(&data, width, 8, &palette)?,
        })
    }

    fn zrle_tiles(
        &mut self,
        left: usize,
        top: usize,
        width: usize,
        height: usize,
        mut plain: &[u8],
    ) -> Result<()> {
        let format = self.format;
        for y in (0..height).step_by(64) {
            for x in (0..width).step_by(64) {
                let (across, down) = ((width - x).min(64), (height - y).min(64));
                let mut take = |count: usize| -> Result<&[u8]> {
                    let (part, rest) = plain.split_at_checked(count).context("too short")?;
                    plain = rest;
                    Ok(part)
                };
                // (The byte of four that is left out is the highest: 0.)
                let short = format.short();
                let colours = usize::from(take(1)?[0]);
                let pixels: Vec<u32> = match colours {
                    0 => take(across * down * short)?
                        .chunks(short)
                        .map(|pixel| format.pixel(pixel))
                        .collect(),
                    1 => vec![format.pixel(take(short)?); across * down],
                    2..=16 => {
                        let palette: Vec<u32> = take(colours * short)?
                            .chunks(short)
                            .map(|pixel| format.pixel(pixel))
                            .collect();
                        let bits = [1, 2, 4][usize::from(colours > 2) + usize::from(colours > 4)];
                        let packed = take((across * bits).div_ceil(8) * down)?;
                        unpack(packed, across, bits, &palette)?
                    }
                    other => bail!("a tile that is not used: {other}"),
                };
                self.put(left + x, top + y, across, &pixels)?;
            }
        }
        ensure!(plain.is_empty(), "{} bytes too many", plain.len());
        Ok(())
    }
}

fn unpack(data: &[u8], width: usize, bits: usize, palette: &[u32]) -> Result<Vec<u32>> {
    let mut out = Vec::new();
    for row in data.chunks((width * bits).div_ceil(8)) {
        for x in 0..width {
            let byte = usize::from(row[x * bits / 8]);
            let number = byte >> (8 - bits - x * bits % 8) & ((1 << bits) - 1);
            out.push(*palette.get(number).context("no such colour")?);
        }
    }
    Ok(out)
}

fn inflate(stream: &mut Decompress, packed: &[u8], size: Option<usize>) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(size.unwrap_or(packed.len() * 4) + 64);
    let before = stream.total_in();
    loop {
        let done = (stream.total_in() - before) as usize;
        stream.decompress_vec(&packed[done..], &mut out, FlushDecompress::Sync)?;
        if out.len() < out.capacity() {
            break;
        }
        out.reserve(out.capacity());
    }
    ensure!(stream.total_in() - before == packed.len() as u64);
    if let Some(size) = size {
        ensure!(out.len() == size, "{} bytes for {size}", out.len());
    }
    Ok(out)
}

/// gevrek's own line about the windows: JSON, a line each.
pub struct Windows(Line);

impl Windows {
    pub fn connect(address: &str, password: &str) -> Result<Self> {
        Viewer::sign_in(address, "gevrek-windows", password, SignIn::Encrypted).map(Self)
    }
    pub fn hear(&mut self) -> Result<gevrek_model::remote::RemoteTell> {
        let mut line = Vec::new();
        loop {
            match self.0.u8()? {
                b'\n' => return Ok(serde_json::from_slice(&line)?),
                byte => line.push(byte),
            }
        }
    }
    pub fn ask(&mut self, ask: &gevrek_model::remote::RemoteAsk) -> Result<()> {
        let mut line = serde_json::to_vec(ask)?;
        line.push(b'\n');
        self.0.send(&line)
    }
}
