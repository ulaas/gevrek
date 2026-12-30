//! What the other machine sends, made into pixels. (What comes is not
//! trusted: nothing is taken that is larger than what it is a part of.)

use anyhow::{bail, ensure, Context, Result};
use flate2::{Decompress, FlushDecompress};
use gevrek_remote::line::Reader;
use gevrek_remote::screen::Rect;
use image::{codecs::jpeg::JpegDecoder, ColorType, ImageDecoder};
use rayon::prelude::*;

/// More than any window has (two displays of 8K).
const MOST_PIXELS: usize = 64 << 20;
const MOST_PACKED: usize = 64 << 20;

/// A picture, and what of it is new.
#[derive(Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Row by row, 0xRRGGBB.
    pub pixels: Vec<u32>,
    pub changed: Vec<Rect>,
}

impl Picture {
    pub fn resize(&mut self, width: usize, height: usize) -> Result<()> {
        ensure!(
            width > 0 && height > 0 && width * height <= MOST_PIXELS,
            "a picture of {width} × {height}"
        );
        if (width, height) != (self.width, self.height) {
            (self.width, self.height) = (width, height);
            self.pixels.clear();
            self.pixels.resize(width * height, 0);
            self.changed = vec![Rect::new(0, 0, width as i32, height as i32)];
        }
        Ok(())
    }

    fn put(&mut self, rect: &Rect, pixels: &[u32]) {
        let (x, width) = (rect.x as usize, rect.width as usize);
        for (row, line) in pixels.chunks_exact(width).enumerate() {
            let start = (rect.y as usize + row) * self.width + x;
            self.pixels[start..start + width].copy_from_slice(line);
        }
        self.changed.push(*rect);
    }

    /// Have `to` be as this is, by what changed.
    pub fn show_in(&mut self, to: &mut Picture) {
        if (to.width, to.height) != (self.width, self.height) {
            (to.width, to.height) = (self.width, self.height);
            to.pixels.clone_from(&self.pixels);
            to.changed = vec![Rect::new(0, 0, self.width as i32, self.height as i32)];
            self.changed.clear();
            return;
        }
        for rect in self.changed.drain(..) {
            for y in rect.y as usize..rect.bottom() as usize {
                let row = y * self.width;
                let part = row + rect.x as usize..row + rect.right() as usize;
                to.pixels[part.clone()].copy_from_slice(&self.pixels[part]);
            }
            to.changed.push(rect);
        }
        // (Nobody looks for a while: the whole is as good as very many parts.)
        if to.changed.len() > 4096 {
            to.changed = vec![Rect::new(0, 0, to.width as i32, to.height as i32)];
        }
    }
}

pub struct Decoder {
    pub picture: Picture,
    zlib: [Decompress; 4],
    /// Unpacked side by side, once all of an update is there.
    jpegs: Vec<(Rect, Vec<u8>)>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            picture: Picture::default(),
            zlib: std::array::from_fn(|_| Decompress::new(true)),
            jpegs: Vec::new(),
        }
    }
}

impl Decoder {
    fn check(&self, rect: &Rect) -> Result<()> {
        ensure!(
            rect.x >= 0
                && rect.y >= 0
                && rect.right() as usize <= self.picture.width
                && rect.bottom() as usize <= self.picture.height,
            "a part outside of the picture"
        );
        Ok(())
    }

    pub fn raw(&mut self, reader: &mut Reader, rect: &Rect) -> Result<()> {
        self.check(rect)?;
        let bytes = reader.block(area(rect) * 4, MOST_PIXELS * 4)?;
        let pixels: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|four| u32::from_le_bytes(*four) & 0xff_ffff)
            .collect();
        if !pixels.is_empty() {
            self.picture.put(rect, &pixels);
        }
        Ok(())
    }

    pub fn copy(&mut self, reader: &mut Reader, rect: &Rect) -> Result<()> {
        let from = Rect::new(
            i32::from(reader.u16()?),
            i32::from(reader.u16()?),
            rect.width,
            rect.height,
        );
        self.check(rect)?;
        self.check(&from)?;
        self.finish()?;
        let mut part = Vec::with_capacity(area(rect));
        for y in from.y..from.bottom() {
            let start = y as usize * self.picture.width + from.x as usize;
            part.extend_from_slice(&self.picture.pixels[start..start + from.width as usize]);
        }
        if !part.is_empty() {
            self.picture.put(rect, &part);
        }
        Ok(())
    }

    pub fn tight(&mut self, reader: &mut Reader, rect: &Rect) -> Result<()> {
        self.check(rect)?;
        ensure!(!rect.is_empty(), "a part of no size");
        let (width, height) = (rect.width as usize, rect.height as usize);
        let control = reader.u8()?;
        for (number, zlib) in self.zlib.iter_mut().enumerate() {
            if control >> number & 1 != 0 {
                zlib.reset(true);
            }
        }
        match control >> 4 {
            8 => {
                let colour = rgb(&reader.bytes::<3>()?);
                self.picture.put(rect, &vec![colour; width * height]);
                return Ok(());
            }
            9 => {
                let length = length(reader)?;
                self.jpegs.push((*rect, reader.block(length, MOST_PACKED)?));
                return Ok(());
            }
            10.. => bail!("a way of Tight that there is not"),
            _ => {}
        }
        let filter = if control & 0x40 != 0 { reader.u8()? } else { 0 };
        let mut palette = Vec::new();
        let size = match filter {
            0 => width * height * 3,
            1 => {
                let count = usize::from(reader.u8()?) + 1;
                palette = colours(&reader.block(count * 3, 768)?);
                if count <= 2 {
                    width.div_ceil(8) * height
                } else {
                    width * height
                }
            }
            other => bail!("a filter that is not used: {other}"),
        };
        let data = if size < 12 {
            reader.block(size, 12)?
        } else {
            let length = length(reader)?;
            let packed = reader.block(length, MOST_PACKED)?;
            inflate(&mut self.zlib[usize::from(control >> 4 & 3)], &packed, size)?
        };
        let pixels = match palette.len() {
            0 => colours(&data),
            count => {
                // (A number that no colour has is black.)
                let colour = |number: u8| palette.get(usize::from(number)).copied().unwrap_or(0);
                if count <= 2 {
                    data.chunks_exact(width.div_ceil(8))
                        .flat_map(|row| {
                            (0..width).map(move |x| colour(row[x / 8] >> (7 - x % 8) & 1))
                        })
                        .collect()
                } else {
                    data.iter().map(|number| colour(*number)).collect()
                }
            }
        };
        self.picture.put(rect, &pixels);
        Ok(())
    }

    /// Everything that came is in the picture after this.
    pub fn finish(&mut self) -> Result<()> {
        let jpegs = std::mem::take(&mut self.jpegs);
        let unpacked: Vec<(Rect, Result<Vec<u32>>)> = jpegs
            .into_par_iter()
            .map(|(rect, bytes)| (rect, jpeg(&bytes, &rect)))
            .collect();
        for (rect, pixels) in unpacked {
            self.picture.put(&rect, &pixels?);
        }
        Ok(())
    }
}

fn area(rect: &Rect) -> usize {
    rect.width as usize * rect.height as usize
}

fn rgb(bytes: &[u8; 3]) -> u32 {
    u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])
}

fn colours(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<3>().0.iter().map(rgb).collect()
}

fn length(reader: &mut Reader) -> Result<usize> {
    let mut length = 0;
    for part in 0..3 {
        let byte = usize::from(reader.u8()?);
        if part == 2 {
            length |= byte << 14;
        } else {
            length |= (byte & 0x7f) << (7 * part);
            if byte & 0x80 == 0 {
                break;
            }
        }
    }
    Ok(length)
}

fn jpeg(bytes: &[u8], rect: &Rect) -> Result<Vec<u32>> {
    let decoder = JpegDecoder::new(std::io::Cursor::new(bytes))?;
    ensure!(
        decoder.dimensions() == (rect.width as u32, rect.height as u32)
            && decoder.color_type() == ColorType::Rgb8,
        "a picture that is not the part it is for"
    );
    let mut plain = vec![0; area(rect) * 3];
    decoder.read_image(&mut plain)?;
    Ok(colours(&plain))
}

/// Exactly so many bytes, or it is an error.
fn inflate(stream: &mut Decompress, packed: &[u8], size: usize) -> Result<Vec<u8>> {
    // (One more than there may be: room to come to the end of what is packed.)
    let mut out = vec![0; size + 1];
    let (from_in, from_out) = (stream.total_in(), stream.total_out());
    loop {
        let used = (stream.total_in() - from_in) as usize;
        let made = (stream.total_out() - from_out) as usize;
        if used == packed.len() && made == size {
            out.truncate(size);
            return Ok(out);
        }
        ensure!(made <= size, "more is packed than there is room for");
        stream
            .decompress(&packed[used..], &mut out[made..], FlushDecompress::Sync)
            .context("what is packed is broken")?;
        ensure!(
            stream.total_in() - from_in > used as u64
                || stream.total_out() - from_out > made as u64,
            "less is packed than was said"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};

    fn reads(bytes: &[u8]) -> Reader {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut from = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        from.write_all(bytes).unwrap();
        gevrek_remote::line::halves(listener.accept().unwrap().0)
            .unwrap()
            .0
    }

    fn decoder() -> Decoder {
        let mut decoder = Decoder::default();
        decoder.picture.resize(8, 4).unwrap();
        decoder
    }

    #[test]
    fn a_part_outside_the_picture_is_refused() {
        for rect in [Rect::new(7, 0, 2, 1), Rect::new(0, 4, 1, 1)] {
            assert!(decoder().raw(&mut reads(&[0; 8]), &rect).is_err());
            assert!(decoder().tight(&mut reads(&[0x80; 8]), &rect).is_err());
            assert!(decoder().copy(&mut reads(&[0; 4]), &rect).is_err());
        }
        // From outside into it.
        let inside = Rect::new(0, 0, 2, 1);
        assert!(decoder().copy(&mut reads(&[0, 7, 0, 0]), &inside).is_err());
        assert!(Decoder::default().picture.resize(65535, 65535).is_err());
    }

    #[test]
    fn two_colours_are_a_bit_each() {
        let mut decoder = decoder();
        let bytes = [0x40, 1, 1, 0, 0, 0, 255, 255, 255, 0b1010_0000];
        let rect = Rect::new(1, 1, 3, 1);
        decoder.tight(&mut reads(&bytes), &rect).unwrap();
        assert_eq!(decoder.picture.pixels[9..12], [0xff_ffff, 0, 0xff_ffff]);
    }

    #[test]
    fn what_is_packed_wrongly_is_an_error_and_no_end() {
        let mut packed = Vec::new();
        flate2::Compress::new(flate2::Compression::fast(), true)
            .compress_vec(&[7; 100], &mut packed, flate2::FlushCompress::Sync)
            .unwrap_or(flate2::Status::BufError);
        packed.reserve(256);
        let mut zlib = flate2::Compress::new(flate2::Compression::fast(), true);
        packed.clear();
        zlib.compress_vec(&[7; 100], &mut packed, flate2::FlushCompress::Sync)
            .unwrap();
        let unpack = |size| inflate(&mut Decompress::new(true), &packed, size);
        assert_eq!(unpack(100).unwrap(), [7; 100]);
        assert!(unpack(99).is_err());
        assert!(unpack(101).is_err());
        assert!(inflate(&mut Decompress::new(true), b"nonsense", 10).is_err());
    }
}
