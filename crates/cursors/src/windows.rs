//! A shape as Windows reads one: a `.cur` file, and an `.ani` file where
//! it moves.

use crate::{picture, CursorSet, Picture, Shape, FRAME_MS};

/// The pointers of Windows' own that are given a shape, by their numbers
/// (`OCR_NORMAL` and the others of `SetSystemCursor`).
pub const SYSTEM: [(u32, Shape); 15] = [
    (32512, Shape::Arrow),
    (32513, Shape::Text),
    (32514, Shape::Wait),
    (32515, Shape::Crosshair),
    (32516, Shape::Up),
    (32642, Shape::ResizeNwse),
    (32643, Shape::ResizeNesw),
    (32644, Shape::ResizeEw),
    (32645, Shape::ResizeNs),
    (32646, Shape::Move),
    (32648, Shape::NotAllowed),
    (32649, Shape::Hand),
    (32650, Shape::Progress),
    (32651, Shape::Help),
    // (The one with a pin, for a place: Windows 10 has it.)
    (32671, Shape::Hand),
];

/// Whether the shape's file is an `.ani`.
pub fn moves(shape: Shape) -> bool {
    shape.frames() > 1
}

/// The shape's file, for a pointer of this size in the display's pixels.
pub fn file(set: CursorSet, shape: Shape, size: u32) -> Option<Vec<u8>> {
    if !moves(shape) {
        return Some(cur(&picture(set, shape, size, 0)?));
    }
    let frames: Vec<Vec<u8>> = (0..shape.frames())
        .map(|frame| Some(cur(&picture(set, shape, size, frame)?)))
        .collect::<Option<_>>()?;
    Some(ani(&frames))
}

/// One picture as a `.cur` file: 32 bits a pixel, from the bottom up, and
/// the mask of old behind it.
fn cur(picture: &Picture) -> Vec<u8> {
    let side = picture.side;
    // (A row of the mask is a whole number of four bytes.)
    let mask_row = side.div_ceil(32) * 4;
    let length = 40 + side * side * 4 + mask_row * side;
    let mut bytes = Vec::with_capacity(22 + length as usize);
    let small = |number: u32| (number as u16).to_le_bytes();
    // The folder: one picture, of a cursor. (A side of 256 is written 0.)
    for number in [0, 2, 1] {
        bytes.extend(small(number));
    }
    let side_byte = u8::try_from(side).unwrap_or(0);
    bytes.extend([side_byte, side_byte, 0, 0]);
    bytes.extend(small(picture.hot.0));
    bytes.extend(small(picture.hot.1));
    bytes.extend(length.to_le_bytes());
    bytes.extend(22u32.to_le_bytes());
    // The bitmap's head. (Its height is the picture's and the mask's.)
    for number in [40, side, side * 2] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.extend(small(1));
    bytes.extend(small(32));
    for number in [0, side * side * 4 + mask_row * side, 0, 0, 0, 0] {
        bytes.extend(number.to_le_bytes());
    }
    let row = (side * 4) as usize;
    for line in picture.pixels.chunks_exact(row).rev() {
        for [red, green, blue, alpha] in line.as_chunks::<4>().0 {
            // (The colours are not multiplied by the alpha here.)
            let whole = |part: u8| {
                if *alpha == 0 {
                    0
                } else {
                    ((u32::from(part) * 255 + u32::from(*alpha) / 2) / u32::from(*alpha)).min(255)
                        as u8
                }
            };
            bytes.extend([whole(*blue), whole(*green), whole(*red), *alpha]);
        }
    }
    for line in picture.pixels.chunks_exact(row).rev() {
        let mut mask = vec![0u8; mask_row as usize];
        for (x, pixel) in line.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }
        bytes.extend(mask);
    }
    bytes
}

/// Several `.cur` files as an `.ani` file.
fn ani(frames: &[Vec<u8>]) -> Vec<u8> {
    fn chunk(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        let mut bytes = name.to_vec();
        bytes.extend((inside.len() as u32).to_le_bytes());
        bytes.extend(inside);
        if !inside.len().is_multiple_of(2) {
            bytes.push(0);
        }
        bytes
    }
    // (A frame's time is counted in sixtieths of a second.)
    let sixtieths = (FRAME_MS * 60 + 500) / 1000;
    let count = frames.len() as u32;
    let head: Vec<u8> = [36, count, count, 0, 0, 0, 0, sixtieths, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let mut list = b"fram".to_vec();
    for frame in frames {
        list.extend(chunk(b"icon", frame));
    }
    let mut inside = b"ACON".to_vec();
    inside.extend(chunk(b"anih", &head));
    inside.extend(chunk(b"LIST", &list));
    chunk(b"RIFF", &inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
    }

    #[test]
    fn a_picture_is_written_from_the_bottom_up_with_its_hot_spot() {
        for size in [24, 36, 48] {
            let own = picture(CursorSet::Sesame, Shape::Hand, size, 0).expect("a picture");
            let bytes = file(CursorSet::Sesame, Shape::Hand, size).expect("a file");
            assert_eq!(&bytes[..6], [0, 0, 2, 0, 1, 0]);
            assert_eq!(u32::from(bytes[10]), own.hot.0);
            assert_eq!(u32::from(bytes[12]), own.hot.1);
            assert_eq!(bytes.len() as u32, 22 + number(&bytes, 14));
            assert_eq!(number(&bytes, 26), own.side);
            // The hot spot is on the finger, which is solid.
            let row = own.side - 1 - own.hot.1;
            let at = (22 + 40 + (row * own.side + own.hot.0) * 4) as usize;
            assert_eq!(bytes[at + 3], 255, "at {size}");
        }
    }

    #[test]
    fn what_moves_is_written_with_all_its_pictures() {
        let bytes = file(CursorSet::Molasses, Shape::Wait, 24).expect("a file");
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(number(&bytes, 4) as usize, bytes.len() - 8);
        assert_eq!(&bytes[8..16], b"ACONanih");
        assert_eq!(number(&bytes, 24) as usize, Shape::Wait.frames());
        let icons = bytes.windows(4).filter(|four| four == b"icon").count();
        assert_eq!(icons, Shape::Wait.frames());
    }
}
