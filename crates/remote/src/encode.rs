//! Pictures as VNC's encodings write them (RFC 6143 and the registry of
//! the RFB protocol): Tight, with JPEG where a block is a photograph;
//! ZRLE; and Raw, which every viewer has.
//!
//! The blocks of an update are looked at and turned into JPEG side by
//! side. What goes through zlib cannot be taken apart that way (each of
//! Tight's streams remembers what went through it before), so the blocks
//! are dealt out to Tight's four streams, and those run side by side.

use crate::screen::Rect;
use flate2::{Compress, Compression, FlushCompress};
use rayon::prelude::*;
use std::collections::HashMap;

/// How a viewer wants its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelFormat {
    pub bits: u8,
    pub depth: u8,
    pub big_endian: bool,
    pub max: [u16; 3],
    pub shift: [u8; 3],
}

impl PixelFormat {
    /// As they are here: four bytes, blue first.
    pub const OWN: Self = Self {
        bits: 32,
        depth: 24,
        big_endian: false,
        max: [255; 3],
        shift: [16, 8, 0],
    };
    /// For a viewer that asks for colours by number: the colours of
    /// [`colour_map`].
    pub const MAPPED: Self = Self {
        bits: 8,
        depth: 8,
        big_endian: false,
        max: [7, 7, 3],
        shift: [0, 3, 6],
    };

    /// The sixteen bytes of the protocol.
    pub fn read(bytes: &[u8; 16]) -> Option<Self> {
        let two = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        if bytes[3] == 0 {
            return (bytes[0] == 8).then_some(Self::MAPPED);
        }
        let format = Self {
            bits: bytes[0],
            depth: bytes[1],
            big_endian: bytes[2] != 0,
            max: [two(4), two(6), two(8)],
            shift: [bytes[10], bytes[11], bytes[12]],
        };
        let sound = matches!(format.bits, 8 | 16 | 32)
            && format.max.iter().zip(format.shift).all(|(max, shift)| {
                *max > 0
                    && (u32::from(*max) + 1).is_power_of_two()
                    && u32::from(shift) + (u32::from(*max) + 1).ilog2() <= u32::from(format.bits)
            });
        sound.then_some(format)
    }

    pub fn write(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        bytes[0] = self.bits;
        bytes[1] = self.depth;
        bytes[2] = u8::from(self.big_endian);
        bytes[3] = 1;
        for part in 0..3 {
            bytes[4 + part * 2..6 + part * 2].copy_from_slice(&self.max[part].to_be_bytes());
            bytes[10 + part] = self.shift[part];
        }
        bytes
    }

    fn value(&self, pixel: u32) -> u32 {
        let part = |from: u32, index: usize| {
            let eight = pixel >> from & 0xff;
            ((eight * u32::from(self.max[index]) + 127) / 255) << self.shift[index]
        };
        part(16, 0) | part(8, 1) | part(0, 2)
    }

    pub fn put(&self, pixel: u32, out: &mut Vec<u8>) {
        let value = self.value(pixel);
        match (self.bits, self.big_endian) {
            (8, _) => out.push(value as u8),
            (16, false) => out.extend((value as u16).to_le_bytes()),
            (16, true) => out.extend((value as u16).to_be_bytes()),
            (_, false) => out.extend(value.to_le_bytes()),
            (_, true) => out.extend(value.to_be_bytes()),
        }
    }

    fn put_all(&self, pixels: &[u32], out: &mut Vec<u8>) {
        if *self == Self::OWN {
            out.reserve(pixels.len() * 4);
            out.extend(pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
        } else {
            for pixel in pixels {
                self.put(*pixel, out);
            }
        }
    }

    /// Tight writes a pixel of eight bits a colour as three bytes, red
    /// first, whatever the format's order.
    fn is_three_bytes(&self) -> bool {
        self.bits == 32 && self.depth == 24 && self.max == [255; 3]
    }

    fn put_tight(&self, pixels: &[u32], out: &mut Vec<u8>) {
        if self.is_three_bytes() {
            out.reserve(pixels.len() * 3);
            for pixel in pixels {
                let [blue, green, red, _] = pixel.to_le_bytes();
                out.extend([red, green, blue]);
            }
        } else {
            self.put_all(pixels, out);
        }
    }

    /// ZRLE leaves out the byte of four that is never used.
    fn put_zrle(&self, pixel: u32, out: &mut Vec<u8>) {
        if self.bits == 32 && self.depth <= 24 {
            let used: u32 = (0..3)
                .map(|part| u32::from(self.max[part]) << self.shift[part])
                .fold(0, |all, part| all | part);
            let value = self.value(pixel);
            let low = used & 0xff00_0000 == 0;
            if low || used & 0xff == 0 {
                let three = if low { value } else { value >> 8 };
                let [a, b, c, _] = three.to_le_bytes();
                out.extend(if self.big_endian {
                    [c, b, a]
                } else {
                    [a, b, c]
                });
                return;
            }
        }
        self.put(pixel, out);
    }
}

/// The message that says what the colours by number are.
pub fn colour_map() -> Vec<u8> {
    let mut message = vec![1, 0, 0, 0, 1, 0];
    for number in 0u32..256 {
        for (part, max) in [(number & 7, 7), (number >> 3 & 7, 7), (number >> 6, 3)] {
            message.extend(((part * 65535 / max) as u16).to_be_bytes());
        }
    }
    message
}

/// An encoding that carries pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Raw,
    Tight,
    Zrle,
}

impl Kind {
    pub fn number(self) -> i32 {
        match self {
            Kind::Raw => 0,
            Kind::Tight => 7,
            Kind::Zrle => 16,
        }
    }
}

/// How a viewer is written to.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub kind: Kind,
    pub format: PixelFormat,
    /// 0 the smallest, 9 the best; `None`: nothing but the exact picture.
    pub quality: Option<u8>,
    /// zlib's: 1 the fastest, 9 the smallest.
    pub effort: u32,
}

/// JPEG's quality and how coarse its colours are, for each of the
/// protocol's ten steps (as TigerVNC and TurboVNC have them).
const QUALITY: [(u8, jpeg_encoder::SamplingFactor); 10] = {
    use jpeg_encoder::SamplingFactor::{F_1_1, F_2_1, F_2_2};
    [
        (15, F_2_2),
        (29, F_2_2),
        (41, F_2_2),
        (42, F_2_1),
        (62, F_2_1),
        (77, F_2_1),
        (79, F_1_1),
        (86, F_1_1),
        (92, F_1_1),
        (100, F_1_1),
    ]
};

/// A zlib stream that lasts as long as its viewer.
struct Stream {
    zlib: Compress,
    effort: u32,
}

impl Stream {
    fn new() -> Self {
        Self {
            zlib: Compress::new(Compression::new(1), true),
            effort: 1,
        }
    }

    fn write(&mut self, data: &[u8], effort: u32, out: &mut Vec<u8>) {
        if effort != self.effort {
            // (It changes with the next data; the stream goes on.)
            if self.zlib.set_level(Compression::new(effort)).is_ok() {
                self.effort = effort;
            }
        }
        let before = self.zlib.total_in();
        loop {
            out.reserve(data.len() / 2 + 64);
            let done = (self.zlib.total_in() - before) as usize;
            // (It fails only when it is called wrongly.)
            if self
                .zlib
                .compress_vec(&data[done..], out, FlushCompress::Sync)
                .is_err()
            {
                return;
            }
            // Room left over: everything was written out.
            if out.len() < out.capacity() {
                return;
            }
        }
    }
}

/// One block, encoded.
pub struct Encoded {
    pub rect: Rect,
    pub bytes: Vec<u8>,
    /// Not exactly what was there.
    pub rough: bool,
}

/// What is known of a block once it was looked at.
enum Looked {
    Done {
        bytes: Vec<u8>,
        rough: bool,
    },
    /// For zlib: Tight's filter with what belongs to it, and the data.
    Packed {
        filter: Vec<u8>,
        data: Vec<u8>,
    },
}

/// The writer of one viewer's pictures.
pub struct Encoder {
    tight: [Stream; 4],
    zrle: Stream,
}

impl Default for Encoder {
    fn default() -> Self {
        Self {
            tight: std::array::from_fn(|_| Stream::new()),
            zrle: Stream::new(),
        }
    }
}

impl Encoder {
    /// Encode the blocks (their places are the viewer's already), in their
    /// order.
    pub fn encode(&mut self, blocks: Vec<(Rect, Vec<u32>)>, settings: &Settings) -> Vec<Encoded> {
        match settings.kind {
            Kind::Raw => blocks
                .into_par_iter()
                .map(|(rect, pixels)| {
                    let mut bytes = Vec::new();
                    settings.format.put_all(&pixels, &mut bytes);
                    Encoded {
                        rect,
                        bytes,
                        rough: false,
                    }
                })
                .collect(),
            Kind::Tight => self.tight(blocks, settings),
            Kind::Zrle => {
                let zrle = &mut self.zrle;
                let planes: Vec<(Rect, Vec<u8>)> = blocks
                    .into_par_iter()
                    .map(|(rect, pixels)| (rect, zrle_tiles(&rect, &pixels, &settings.format)))
                    .collect();
                planes
                    .into_iter()
                    .map(|(rect, plain)| {
                        let mut bytes = vec![0; 4];
                        zrle.write(&plain, settings.effort, &mut bytes);
                        let length = (bytes.len() - 4) as u32;
                        bytes[..4].copy_from_slice(&length.to_be_bytes());
                        Encoded {
                            rect,
                            bytes,
                            rough: false,
                        }
                    })
                    .collect()
            }
        }
    }

    fn tight(&mut self, blocks: Vec<(Rect, Vec<u32>)>, settings: &Settings) -> Vec<Encoded> {
        let mut looked: Vec<(Rect, Looked)> = blocks
            .into_par_iter()
            .map(|(rect, pixels)| (rect, look(&rect, &pixels, settings)))
            .collect();
        // Dealt out to the streams in turn; within a stream they stay in
        // the order they are sent in.
        let mut dealt: [Vec<&mut Looked>; 4] = Default::default();
        for (turn, (_, packed)) in looked
            .iter_mut()
            .filter(|(_, looked)| matches!(looked, Looked::Packed { .. }))
            .enumerate()
        {
            dealt[turn % 4].push(packed);
        }
        self.tight
            .par_iter_mut()
            .zip(dealt)
            .enumerate()
            .for_each(|(number, (stream, blocks))| {
                for block in blocks {
                    let Looked::Packed { filter, data } = &*block else {
                        continue;
                    };
                    // The stream's number, and "a filter is named".
                    let mut bytes = vec![(number as u8) << 4 | 0x40];
                    bytes.extend(filter);
                    // (So little is written as it is, without its length.)
                    if data.len() < 12 {
                        bytes.extend(data);
                    } else {
                        let mut packed = Vec::with_capacity(data.len() / 2 + 64);
                        stream.write(data, settings.effort, &mut packed);
                        put_length(packed.len(), &mut bytes);
                        bytes.extend(packed);
                    }
                    *block = Looked::Done {
                        bytes,
                        rough: false,
                    };
                }
            });
        looked
            .into_iter()
            .filter_map(|(rect, looked)| match looked {
                Looked::Done { bytes, rough } => Some(Encoded { rect, bytes, rough }),
                Looked::Packed { .. } => None,
            })
            .collect()
    }
}

/// Tight's way to write a length: seven bits a byte.
fn put_length(length: usize, out: &mut Vec<u8>) {
    if length < 0x80 {
        out.push(length as u8);
    } else if length < 0x4000 {
        out.extend([length as u8 & 0x7f | 0x80, (length >> 7) as u8]);
    } else {
        out.extend([
            length as u8 & 0x7f | 0x80,
            (length >> 7) as u8 & 0x7f | 0x80,
            (length >> 14) as u8,
        ]);
    }
}

/// The colours of a block in the order they come, and each pixel's number
/// among them; `None` where there are more than `most`.
fn colours(pixels: &[u32], most: usize) -> Option<(Vec<u32>, Vec<u8>)> {
    let mut palette: Vec<u32> = Vec::new();
    let mut known: HashMap<u32, u8> = HashMap::new();
    let mut numbers = Vec::with_capacity(pixels.len());
    let mut last = (pixels.first().map_or(0, |pixel| !pixel), 0u8);
    for pixel in pixels {
        if *pixel != last.0 {
            let number = match known.get(pixel) {
                Some(number) => *number,
                None => {
                    if palette.len() == most {
                        return None;
                    }
                    let number = palette.len() as u8;
                    palette.push(*pixel);
                    known.insert(*pixel, number);
                    number
                }
            };
            last = (*pixel, number);
        }
        numbers.push(last.1);
    }
    Some((palette, numbers))
}

/// The numbers of a row's pixels packed, so many bits each, the first
/// pixel highest; each row begins with a byte of its own.
fn pack(numbers: &[u8], width: usize, bits: usize, out: &mut Vec<u8>) {
    for row in numbers.chunks(width) {
        for group in row.chunks(8 / bits) {
            let mut byte = 0u8;
            for (place, number) in group.iter().enumerate() {
                byte |= number << (8 - bits * (place + 1));
            }
            out.push(byte);
        }
    }
}

fn look(rect: &Rect, pixels: &[u32], settings: &Settings) -> Looked {
    let format = &settings.format;
    let width = rect.width as usize;
    // (JPEG is for formats with room for its colours, and not worth its
    // header for a few pixels.)
    let quality = settings
        .quality
        .filter(|_| format.bits >= 16 && pixels.len() >= 256);
    // With few pixels a palette of many colours is longer than they are.
    let most = (pixels.len() / 8).clamp(2, if quality.is_some() { 128 } else { 256 });
    let Some((palette, numbers)) = colours(pixels, most) else {
        if let Some(bytes) = quality.and_then(|quality| jpeg(rect, pixels, quality)) {
            return Looked::Done { bytes, rough: true };
        }
        let mut data = Vec::new();
        format.put_tight(pixels, &mut data);
        return Looked::Packed {
            filter: vec![0],
            data,
        };
    };
    if palette.len() == 1 {
        let mut bytes = vec![0x80];
        format.put_tight(&palette, &mut bytes);
        return Looked::Done {
            bytes,
            rough: false,
        };
    }
    let mut filter = vec![1, (palette.len() - 1) as u8];
    format.put_tight(&palette, &mut filter);
    let data = if palette.len() == 2 {
        let mut data = Vec::new();
        pack(&numbers, width, 1, &mut data);
        data
    } else {
        numbers
    };
    Looked::Packed { filter, data }
}

fn jpeg(rect: &Rect, pixels: &[u32], quality: u8) -> Option<Vec<u8>> {
    let (quality, sampling) = QUALITY[usize::from(quality.min(9))];
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| pixel.to_le_bytes())
        .collect();
    let mut picture = Vec::with_capacity(pixels.len() / 4);
    let mut encoder = jpeg_encoder::Encoder::new(&mut picture, quality);
    encoder.set_sampling_factor(sampling);
    encoder
        .encode(
            &bytes,
            rect.width as u16,
            rect.height as u16,
            jpeg_encoder::ColorType::Bgra,
        )
        .ok()?;
    let mut out = Vec::with_capacity(picture.len() + 4);
    out.push(0x90);
    put_length(picture.len(), &mut out);
    out.extend(picture);
    Some(out)
}

/// ZRLE's tiles of a block, before they go through zlib.
fn zrle_tiles(rect: &Rect, pixels: &[u32], format: &PixelFormat) -> Vec<u8> {
    let mut out = Vec::new();
    let width = rect.width as usize;
    let mut tile = Vec::with_capacity(64 * 64);
    for top in (0..rect.height as usize).step_by(64) {
        for left in (0..width).step_by(64) {
            let across = (width - left).min(64);
            tile.clear();
            for row in top..(top + 64).min(rect.height as usize) {
                tile.extend_from_slice(&pixels[row * width + left..][..across]);
            }
            match colours(&tile, 16) {
                Some((palette, numbers)) => {
                    out.push(palette.len() as u8);
                    for colour in &palette {
                        format.put_zrle(*colour, &mut out);
                    }
                    let bits = match palette.len() {
                        1 => continue,
                        2 => 1,
                        3 | 4 => 2,
                        _ => 4,
                    };
                    pack(&numbers, across, bits, &mut out);
                }
                None => {
                    out.push(0);
                    for pixel in &tile {
                        format.put_zrle(*pixel, &mut out);
                    }
                }
            }
        }
    }
    out
}
