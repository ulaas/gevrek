//! How fast pictures are encoded here: a desktop's kinds of content, each
//! as a whole 4K display that changes, by all the ways there are.
//!
//! ```text
//! cargo run --release -p gevrek-remote --example measure
//! ```

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {}

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    use gevrek_remote::encode::{Encoder, Kind, PixelFormat, Settings};
    use gevrek_remote::screen::{Rect, Screen, Surface};
    use std::sync::Arc;
    use std::time::Instant;

    const WIDTH: usize = 3840;
    const HEIGHT: usize = 2160;
    /// Letters on a ground, with the soft edges letters have.
    fn text(x: usize, y: usize, frame: usize) -> u32 {
        let y = y + frame * 7;
        let (column, line) = (x / 9, y / 20);
        let seed = (column * 7919 + line * 104_729) % 97;
        let inside = y % 20 > 4 && y % 20 < 16 && seed > 15 && column % 60 > line % 7;
        if !inside {
            return 0x001e_1e2e;
        }
        let edge = (x % 9 * 5 + y % 20 * 3 + seed) % 11;
        [
            0x00cd_d6f4,
            0x00cd_d6f4,
            0x001e_1e2e,
            0x0076_7a91,
            0x001e_1e2e,
        ][edge % 5]
    }
    fn photograph(x: usize, y: usize, frame: usize) -> u32 {
        let (x, y) = (x + frame * 5, y + frame * 3);
        let wave = |a: usize, b: usize, c: usize| {
            let at = (x * a + y * b) as f32 / c as f32;
            (at.sin() * 90.0 + 128.0) as u32 + ((x * 31 + y * 17 + x * y) % 9) as u32
        };
        wave(3, 1, 400) << 16 | wave(1, 2, 300) << 8 | wave(2, 3, 500)
    }
    println!(
        "{} threads",
        std::thread::available_parallelism().map_or(1, usize::from)
    );
    for (name, pixel) in [
        ("text", text as fn(usize, usize, usize) -> u32),
        ("photograph", photograph),
    ] {
        let frames: Vec<Vec<u8>> = (0..4)
            .map(|frame| {
                (0..WIDTH * HEIGHT)
                    .flat_map(|at| pixel(at % WIDTH, at / WIDTH, frame).to_le_bytes())
                    .collect()
            })
            .collect();
        for (way, kind, quality) in [
            ("tight, quality 8", Kind::Tight, Some(8)),
            ("tight, quality 6", Kind::Tight, Some(6)),
            ("tight, exact", Kind::Tight, None),
            ("zrle", Kind::Zrle, None),
            ("raw", Kind::Raw, None),
        ] {
            let screen = Screen::default();
            let surface = Arc::new(Surface::new("measured", WIDTH as i32, HEIGHT as i32));
            screen.set_displays(vec![gevrek_remote::screen::Placed {
                x: 0,
                y: 0,
                surface: Arc::clone(&surface),
            }]);
            let (viewer, _bell) = screen.join();
            let settings = Settings {
                kind,
                format: PixelFormat::OWN,
                quality,
                effort: 1,
            };
            let mut encoder = Encoder::default();
            let (mut compared, mut encoded, mut bytes) = (0.0, 0.0, 0);
            const ROUNDS: usize = 16;
            for round in 0..ROUNDS {
                let began = Instant::now();
                surface.show(&frames[round % 4], WIDTH * 4, &[], &[surface.whole()]);
                compared += began.elapsed().as_secs_f64();
                let began = Instant::now();
                let taken = surface.take(viewer, true, i64::MAX);
                let blocks: Vec<(Rect, Vec<u32>)> = taken
                    .blocks
                    .into_iter()
                    .map(|block| (block.rect, block.pixels))
                    .collect();
                let done = encoder.encode(blocks, &settings);
                bytes += done.iter().map(|block| block.bytes.len()).sum::<usize>();
                encoded += began.elapsed().as_secs_f64();
            }
            let each = 1000.0 / ROUNDS as f64;
            println!(
                "{name:>10}, {way:<17} compared in {:5.1} ms, encoded in {:6.1} ms, {:6.2} MB",
                compared * each,
                encoded * each,
                bytes as f64 / ROUNDS as f64 / 1e6
            );
        }
    }
}
