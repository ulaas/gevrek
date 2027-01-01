//! The pictures that were copied lately, for the launcher to offer again
//! beside the texts (`clipboard`). Kept while the shell runs, and not
//! written down.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// How many are remembered, and how large they may be together (in bytes).
const MOST: usize = 12;
const LARGEST: usize = 96 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub id: u64,
    /// A PNG file's bytes.
    pub png: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    /// The text that had been copied last when it was: it stands before it
    /// in the list.
    pub before: String,
}

static KNOWN: Mutex<Vec<Picture>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

fn known() -> MutexGuard<'static, Vec<Picture>> {
    KNOWN.lock().unwrap_or_else(|error| error.into_inner())
}

/// How large a PNG says it is.
fn size(png: &[u8]) -> Option<(u32, u32)> {
    let rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let side = |at: usize| Some(u32::from_be_bytes(*rest.get(at..)?.first_chunk()?));
    (rest.get(4..8)? == b"IHDR").then_some(())?;
    Some((side(8)?, side(12)?)).filter(|(width, height)| *width > 0 && *height > 0)
}

fn take_in(all: &mut Vec<Picture>, id: u64, png: Vec<u8>, before: String) {
    let Some((width, height)) = size(&png).filter(|_| png.len() <= LARGEST) else {
        return;
    };
    // (The same one again: it goes to the front, and is the one it was.)
    let same = all.iter().position(|one| *one.png == png);
    let picture = match same {
        Some(at) => Picture {
            before,
            ..all.remove(at)
        },
        None => Picture {
            id,
            png: Arc::new(png),
            width,
            height,
            before,
        },
    };
    all.insert(0, picture);
    let mut room = LARGEST;
    let fits = all.iter().take_while(|one| {
        let fits = one.png.len() <= room;
        room = room.saturating_sub(one.png.len());
        fits
    });
    let count = fits.count().min(MOST);
    all.truncate(count);
}

/// A picture was copied (a PNG file's bytes).
pub fn remember(png: Vec<u8>) {
    let before = crate::clipboard::newest();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    take_in(&mut known(), id, png, before);
}

/// Those that are known, the newest first.
pub fn all() -> Vec<Picture> {
    known().clone()
}

pub fn of(id: u64) -> Option<Picture> {
    known().iter().find(|one| one.id == id).cloned()
}

/// Know one no longer, or (none named) none at all.
pub fn forget(id: Option<u64>) {
    known().retain(|one| id.is_some_and(|id| id != one.id));
}

/// A picture as a PNG, from the bytes Windows puts on the clipboard (a
/// bitmap without a file's heading).
#[cfg(windows)]
pub(crate) fn png_of_bitmap(bitmap: &[u8]) -> Option<Vec<u8>> {
    use image::codecs::bmp::BmpDecoder;
    let from = std::io::Cursor::new(bitmap);
    let decoder = BmpDecoder::new_without_file_header(from).ok()?;
    let picture = image::DynamicImage::from_decoder(decoder).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The other way round: four bytes for each dot, the lowest row first.
#[cfg(windows)]
pub(crate) fn bitmap_of_png(png: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(png).ok()?.to_rgba8();
    let (width, height) = picture.dimensions();
    let dots = width as usize * height as usize * 4;
    let mut out = Vec::with_capacity(40 + dots);
    out.extend(40u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0; 24]);
    for row in picture.rows().rev() {
        for dot in row {
            // (On white: most programs do not look at what shines through.)
            let [red, green, blue, all] = dot.0;
            let on = |one: u8| ((one as u32 * all as u32 + 255 * (255 - all as u32)) / 255) as u8;
            out.extend([on(blue), on(green), on(red), 255]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, shade: u8) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([shade, 1, 2, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn the_newest_is_first_and_each_is_there_once() {
        let mut all = Vec::new();
        take_in(&mut all, 1, png(3, 2, 10), "a text".to_string());
        take_in(&mut all, 2, png(4, 4, 20), String::new());
        assert_eq!((all[1].width, all[1].height), (3, 2));
        take_in(&mut all, 3, png(3, 2, 10), "another".to_string());
        assert_eq!(all.iter().map(|one| one.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(all[0].before, "another");
        take_in(&mut all, 4, b"no picture".to_vec(), String::new());
        assert_eq!(all.len(), 2);
        for id in 0..20u8 {
            take_in(&mut all, 10 + id as u64, png(1, 1, id), String::new());
        }
        assert_eq!(all.len(), MOST);
        assert_eq!(all[0].id, 29);
    }

    #[cfg(windows)]
    #[test]
    fn a_picture_goes_to_windows_and_back() {
        let there = bitmap_of_png(&png(3, 2, 200)).unwrap();
        let back = png_of_bitmap(&there).unwrap();
        let back = image::load_from_memory(&back).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (3, 2));
        assert_eq!(back.get_pixel(2, 1).0, [200, 1, 2]);
        assert_eq!(png_of_bitmap(b"nothing"), None);
    }
}
