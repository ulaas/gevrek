//! The pointer's picture as Windows hands it over, in its three kinds,
//! made into one with see-through pixels.

use crate::screen::Shape;

/// Two bits a pixel: a mask, and what is laid over.
const MONOCHROME: u32 = 1;
const COLOUR: u32 = 2;
/// Colours that replace what is under them, or turn it round.
const MASKED: u32 = 4;

/// Black where what is under the pointer would be turned round (the bar
/// over a text): with white beside it, it is seen on any ground.
const TURNED: [u8; 4] = [0, 0, 0, 255];
const NOTHING: [u8; 4] = [0; 4];

pub fn shape(
    kind: u32,
    width: usize,
    height: usize,
    pitch: usize,
    hot: (i32, i32),
    bytes: &[u8],
) -> Option<Shape> {
    let height = if kind == MONOCHROME {
        height / 2
    } else {
        height
    };
    let rows = if kind == MONOCHROME {
        height * 2
    } else {
        height
    };
    let row = if kind == MONOCHROME {
        width.div_ceil(8)
    } else {
        width * 4
    };
    if width == 0 || height == 0 || pitch < row || bytes.len() < pitch * rows {
        return None;
    }
    let mut pixels = vec![NOTHING; width * height];
    let mut turned = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            let at = y * width + x;
            if kind == MONOCHROME {
                let bit = |row: usize| bytes[row * pitch + x / 8] >> (7 - x % 8) & 1 == 1;
                match (bit(y), bit(y + height)) {
                    (false, false) => pixels[at] = [0, 0, 0, 255],
                    (false, true) => pixels[at] = [255; 4],
                    (true, false) => {}
                    (true, true) => turned[at] = true,
                }
                continue;
            }
            let start = y * pitch + x * 4;
            let [blue, green, red, alpha] = [0, 1, 2, 3].map(|part| bytes[start + part]);
            if kind == COLOUR {
                let part = |value: u8| (u16::from(value) * u16::from(alpha) / 255) as u8;
                pixels[at] = [part(red), part(green), part(blue), alpha];
            } else if kind == MASKED && alpha == 0 {
                pixels[at] = [red, green, blue, 255];
            } else if (red, green, blue) != (0, 0, 0) {
                turned[at] = true;
            }
        }
    }
    for at in (0..turned.len()).filter(|at| turned[*at]) {
        pixels[at] = TURNED;
        let (x, y) = ((at % width) as i32, (at / width) as i32);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (x + dx, y + dy);
            if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                continue;
            }
            let beside = y as usize * width + x as usize;
            if !turned[beside] && pixels[beside] == NOTHING {
                pixels[beside] = [255; 4];
            }
        }
    }
    Some(Shape {
        width: width as i32,
        height: height as i32,
        hot_x: hot.0,
        hot_y: hot.1,
        pixels: pixels.concat(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_bar_is_black_with_white_beside_it() {
        // Three wide, one high: the mask lets all through, the middle is
        // turned round.
        let shape = shape(MONOCHROME, 3, 2, 1, (1, 0), &[0b1110_0000, 0b0100_0000]).unwrap();
        assert_eq!((shape.width, shape.height), (3, 1));
        assert_eq!(shape.pixels, [[255; 4], [0, 0, 0, 255], [255; 4]].concat());
    }

    #[test]
    fn colours_are_multiplied_by_how_solid_they_are() {
        let shape = shape(COLOUR, 1, 1, 4, (0, 0), &[0, 100, 255, 128]).unwrap();
        assert_eq!(shape.pixels, [128, 50, 0, 128]);
        assert!(super::shape(COLOUR, 2, 2, 8, (0, 0), &[0; 15]).is_none());
    }
}
