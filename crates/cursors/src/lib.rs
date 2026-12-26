//! gevrek's own sets of pictures for the pointer.
//!
//! A set is a style (its colours, its line, its arrow); the shapes are
//! the same in all of them but the arrow. They are drawings, made into
//! pixels at the size asked for, so a pointer is sharp on every display
//! (`picture`). The set `Pixel` is drawn in squares instead (`pixel.rs`).
//!
//! Each system wants them in a form of its own: a theme of XCursor files
//! on Linux (`xcursor`), `.cur` and `.ani` files on Windows (`windows`),
//! the plain pixels on macOS.
//!
//! No system API is used here: every form is made, and tested, anywhere.

mod drawing;
mod pixel;
pub mod windows;
pub mod xcursor;

pub use gevrek_model::cursor::CursorSet;

/// What the pointer can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Arrow,
    Menu,
    Help,
    Hand,
    Progress,
    Wait,
    Cell,
    Crosshair,
    Text,
    VerticalText,
    Alias,
    Copy,
    NoDrop,
    Move,
    NotAllowed,
    Grab,
    Grabbing,
    ResizeEw,
    ResizeNs,
    ResizeNesw,
    ResizeNwse,
    ColResize,
    RowResize,
    ZoomIn,
    ZoomOut,
    Up,
}

impl Shape {
    pub const ALL: [Shape; 26] = [
        Shape::Arrow,
        Shape::Menu,
        Shape::Help,
        Shape::Hand,
        Shape::Progress,
        Shape::Wait,
        Shape::Cell,
        Shape::Crosshair,
        Shape::Text,
        Shape::VerticalText,
        Shape::Alias,
        Shape::Copy,
        Shape::NoDrop,
        Shape::Move,
        Shape::NotAllowed,
        Shape::Grab,
        Shape::Grabbing,
        Shape::ResizeEw,
        Shape::ResizeNs,
        Shape::ResizeNesw,
        Shape::ResizeNwse,
        Shape::ColResize,
        Shape::RowResize,
        Shape::ZoomIn,
        Shape::ZoomOut,
        Shape::Up,
    ];

    /// How many pictures it has: more than one where it moves. (macOS
    /// takes no more than 24.)
    pub fn frames(self) -> usize {
        match self {
            Shape::Wait | Shape::Progress => 16,
            _ => 1,
        }
    }
}

/// How long each picture of a shape that moves is shown.
pub const FRAME_MS: u32 = 66;

/// The canvas the shapes are drawn on, in units. A pointer of the usual
/// size (24) has a canvas of so many pixels: a pointer's size is about how
/// much of it is drawn on.
pub(crate) const CANVAS: f32 = 32.0;

/// How many pixels a side the picture of a pointer of this size has.
pub fn side_of(set: CursorSet, size: u32) -> u32 {
    let side = (size.clamp(8, 384) * 4).div_ceil(3);
    if set == CursorSet::Pixel {
        // Its squares are all of one size only on a multiple of them.
        let grid = pixel::GRID as u32;
        return ((side + grid / 2) / grid).max(1) * grid;
    }
    side
}

/// One picture of a pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// How many pixels a side.
    pub side: u32,
    /// The pixel that is the pointer's place.
    pub hot: (u32, u32),
    /// Red, green, blue and alpha, the colours multiplied by the alpha.
    pub pixels: Vec<u8>,
}

/// A shape of a set for a pointer of this size (in the pixels of the
/// display), at one moment of its movement. `None` for the system's own
/// set, which gevrek does not draw.
pub fn picture(set: CursorSet, shape: Shape, size: u32, frame: usize) -> Option<Picture> {
    let side = side_of(set, size);
    let frame = frame % shape.frames();
    let (drawing, hot) = match set {
        CursorSet::System => return None,
        CursorSet::Pixel => pixel::drawing(shape, frame),
        _ => drawing::drawing(set, shape, frame),
    };
    let pixels = drawn(&drawing, side)?;
    let scale = side as f32 / CANVAS;
    let place = |at: f32| ((at * scale) as u32).min(side - 1);
    Some(Picture {
        side,
        hot: (place(hot.0), place(hot.1)),
        pixels,
    })
}

fn drawn(drawing: &str, side: u32) -> Option<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(
        drawing,
        &usvg::Options::default(),
        &usvg::Resolvers::default(),
    )
    .ok()?;
    let mut picture = tiny_skia::Pixmap::new(side, side)?;
    let scale = side as f32 / CANVAS;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut picture.as_mut(),
    );
    Some(picture.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(picture: &Picture, x: u32, y: u32) -> u8 {
        picture.pixels[((y * picture.side + x) * 4 + 3) as usize]
    }

    #[test]
    fn every_shape_of_every_set_is_drawn_whole() {
        for set in CursorSet::OWN {
            for shape in Shape::ALL {
                for frame in [0, shape.frames() - 1] {
                    let picture = picture(set, shape, 24, frame).expect("a picture");
                    assert_eq!(
                        picture.pixels.len(),
                        (picture.side * picture.side * 4) as usize
                    );
                    let seen = picture
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|pixel| pixel[3] > 128)
                        .count();
                    assert!(seen > 20, "{set:?} {shape:?}: {seen} pixels");
                    // Nothing is cut off at the edges. (The squares' line
                    // may lie on them: `pixel.rs` has its own test.)
                    if set == CursorSet::Pixel {
                        continue;
                    }
                    for at in 0..picture.side {
                        for (x, y) in [
                            (at, 0),
                            (0, at),
                            (at, picture.side - 1),
                            (picture.side - 1, at),
                        ] {
                            assert!(
                                alpha(&picture, x, y) < 128,
                                "{set:?} {shape:?} reaches the edge at {x},{y}"
                            );
                        }
                    }
                }
            }
        }
        assert!(picture(CursorSet::System, Shape::Arrow, 24, 0).is_none());
    }

    #[test]
    fn the_arrow_points_with_its_tip() {
        for set in CursorSet::OWN {
            for size in [16, 24, 32, 48, 96] {
                let picture = picture(set, Shape::Arrow, size, 0).expect("a picture");
                let (x, y) = picture.hot;
                // The hot spot is on the arrow, and the arrow is all to
                // the right of it and below, but for its line.
                assert!(alpha(&picture, x, y) > 128, "{set:?} at {size}");
                let line = picture.side / 9;
                for py in 0..picture.side {
                    for px in 0..picture.side {
                        if alpha(&picture, px, py) > 128 {
                            assert!(px + line >= x && py + line >= y, "{set:?} at {size}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn what_waits_moves() {
        for set in CursorSet::OWN {
            for shape in [Shape::Wait, Shape::Progress] {
                assert_ne!(
                    picture(set, shape, 24, 0),
                    picture(set, shape, 24, shape.frames() / 3),
                    "{set:?} {shape:?}"
                );
            }
        }
    }
}
