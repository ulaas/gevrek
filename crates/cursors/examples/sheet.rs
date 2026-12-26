//! Every shape of every set on one picture, to be looked at while they are
//! drawn: `cargo run -p gevrek-cursors --example sheet -- 48 > sheet.ppm`

use gevrek_cursors::{picture, side_of, CursorSet, Shape};
use std::io::Write;

fn main() -> std::io::Result<()> {
    let size = std::env::args()
        .nth(1)
        .and_then(|size| size.parse().ok())
        .unwrap_or(48);
    let cell = side_of(CursorSet::Pixel, size).max(side_of(CursorSet::Beacon, size)) as usize + 4;
    // Each set on a light ground, on a dark one and on one between.
    let grounds = [[250u32, 248, 244], [28, 28, 32], [120, 140, 150]];
    let columns = Shape::ALL.len();
    let (width, height) = (columns * cell, CursorSet::OWN.len() * grounds.len() * cell);
    let mut sheet = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let row = y / cell;
            let (set, ground) = (CursorSet::OWN[row / grounds.len()], row % grounds.len());
            let _ = set;
            for part in 0..3 {
                sheet[(y * width + x) * 3 + part] = grounds[ground][part] as u8;
            }
        }
    }
    for (row, (set, ground)) in CursorSet::OWN
        .iter()
        .flat_map(|set| grounds.iter().map(move |ground| (*set, ground)))
        .enumerate()
    {
        for (column, shape) in Shape::ALL.into_iter().enumerate() {
            let Some(one) = picture(set, shape, size, 2) else {
                continue;
            };
            for y in 0..one.side as usize {
                for x in 0..one.side as usize {
                    let from = (y * one.side as usize + x) * 4;
                    let to = ((row * cell + y) * width + column * cell + x) * 3;
                    let rest = 255 - u32::from(one.pixels[from + 3]);
                    for part in 0..3 {
                        sheet[to + part] =
                            (u32::from(one.pixels[from + part]) + ground[part] * rest / 255) as u8;
                    }
                }
            }
        }
    }
    let mut out = std::io::stdout().lock();
    write!(out, "P6\n{width} {height}\n255\n")?;
    out.write_all(&sheet)
}
