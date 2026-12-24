//! The set drawn in squares: sixteen a side, as pointers were when a
//! display had few pixels. A shape is written here as its body (`#`) and
//! its signs (`o`: the ring's colour, `x`: what says no); the line around
//! it is made from it, a square wide.

use crate::{Shape, CANVAS};
use std::fmt::Write;

/// How many squares a side.
pub const GRID: usize = 16;

const BODY: &str = "#FFF6E2";
const LINE: &str = "#21110A";
const RING: &str = "#EC7A22";
const DIM: &str = "#8A4A1C";
const NO: &str = "#E0402F";

type Cells = [[u8; GRID]; GRID];

const ARROW: &[&str] = &[
    "", " #", " ##", " ###", " ####", " #####", " ######", " #######", " ####", " # ##", "    ##",
    "    ##",
];

const HAND: &[&str] = &[
    "",
    "     #",
    "     #",
    "     #",
    "     #",
    "     # # #",
    "     # # # #",
    "  #  # # # #",
    "  ## #######",
    "   #########",
    "    ########",
    "    ########",
    "     ######",
    "     ######",
];

const GRAB: &[&str] = &[
    "",
    "       #",
    "     # # #",
    "     # # #",
    "     # # # #",
    "     # # # #",
    "  #  # # # #",
    "  ## #######",
    "   #########",
    "    ########",
    "    ########",
    "     ######",
    "     ######",
];

const GRABBING: &[&str] = &[
    "",
    "",
    "",
    "",
    "",
    "     # # #",
    "     # # # #",
    "   # # # # #",
    "   #########",
    "    ########",
    "    ########",
    "     ######",
    "     ######",
];

const TEXT: &[&str] = &[
    "",
    "",
    "     ## ##",
    "       #",
    "       #",
    "       #",
    "       #",
    "       #",
    "       #",
    "       #",
    "       #",
    "       #",
    "     ## ##",
];

const CROSS: &[&str] = &[
    "",
    "",
    "       #",
    "       #",
    "       #",
    "",
    "",
    "  ###  o  ###",
    "",
    "",
    "       #",
    "       #",
    "       #",
];

const CELL: &[&str] = &[
    "",
    "",
    "",
    "      ###",
    "      ###",
    "      ###",
    "   #########",
    "   #########",
    "   #########",
    "      ###",
    "      ###",
    "      ###",
];

const EW: &[&str] = &[
    "",
    "",
    "",
    "",
    "    #     #",
    "   ##     ##",
    "  ###########",
    " #############",
    "  ###########",
    "   ##     ##",
    "    #     #",
];

const MOVE: &[&str] = &[
    "",
    "       #",
    "      ###",
    "       #",
    "       #",
    "       #",
    "  #    #    #",
    " #############",
    "  #    #    #",
    "       #",
    "       #",
    "       #",
    "      ###",
    "       #",
];

const NWSE: &[&str] = &[
    "",
    "",
    "  #####",
    "  ####",
    "  ###",
    "  ####",
    "  #  ##",
    "      ###",
    "       ##  #",
    "        ####",
    "         ###",
    "        ####",
    "       #####",
];

const SPLIT: &[&str] = &[
    "",
    "",
    "",
    "       #",
    "       #",
    "   #   #   #",
    "  ##   #   ##",
    " ####  #  ####",
    "  ##   #   ##",
    "   #   #   #",
    "       #",
    "       #",
];

const NOT: &[&str] = &[
    "",
    "",
    "     xxxxx",
    "    xx   xx",
    "   xxx    xx",
    "  xx xx    xx",
    "  xx  xx   xx",
    "  xx   xx  xx",
    "  xx    xx xx",
    "   xx    xxx",
    "    xx   xx",
    "     xxxxx",
];

const LENS: &[&str] = &[
    "",
    "",
    "    ###",
    "   #   #",
    "  #     #",
    "  #     #",
    "  #     #",
    "   #   #",
    "    ####",
    "        ##",
    "         ##",
    "          ##",
];

const UP: &[&str] = &[
    "",
    "       #",
    "      ###",
    "     #####",
    "    #######",
    "      ###",
    "      ###",
    "      ###",
    "      ###",
    "      ###",
    "      ###",
    "      ###",
];

fn cells(rows: &[&str]) -> Cells {
    let mut cells = [[b' '; GRID]; GRID];
    for (row, text) in cells.iter_mut().zip(rows) {
        for (cell, mark) in row.iter_mut().zip(text.bytes()) {
            *cell = mark;
        }
    }
    cells
}

/// The rows as columns: a shape that lies becomes one that stands.
fn crossed(from: Cells) -> Cells {
    let mut to = from;
    for (y, row) in to.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            *cell = from[x][y];
        }
    }
    to
}

/// Left and right changed, around the middle square (the eighth).
fn mirrored(from: Cells) -> Cells {
    let mut to = [[b' '; GRID]; GRID];
    for (to, from) in to.iter_mut().zip(&from) {
        for x in 0..15 {
            to[x] = from[14 - x];
        }
    }
    to
}

/// A sign put beside the arrow's tail.
fn beside(sign: &[&str]) -> Cells {
    let mut all = cells(ARROW);
    for (row, text) in all[8..].iter_mut().zip(sign) {
        for (cell, mark) in row[8..].iter_mut().zip(text.bytes()) {
            if mark != b' ' {
                *cell = mark;
            }
        }
    }
    all
}

/// Eight squares in a ring, the lit ones going round (`o`), the others
/// dim (`.`).
fn turning(all: &mut Cells, places: &[(usize, usize)], part: f32) {
    let first = (part * places.len() as f32) as usize;
    for (index, (x, y)) in places.iter().enumerate() {
        let behind = (first + places.len() - index) % places.len();
        all[*y][*x] = if behind * 2 < places.len() {
            b'o'
        } else {
            b'.'
        };
    }
}

fn shape_of(shape: Shape, frame: usize) -> (Cells, (usize, usize)) {
    const MIDDLE: (usize, usize) = (7, 7);
    const TIP: (usize, usize) = (1, 1);
    let part = frame as f32 / shape.frames() as f32;
    match shape {
        Shape::Arrow => (cells(ARROW), TIP),
        Shape::Menu => (
            beside(&["", " #####", " #ooo#", " #####", " #ooo#", " #####"]),
            TIP,
        ),
        Shape::Help => (beside(&[" ooo", "    o", "   o", "  o", "", "  o"]), TIP),
        Shape::Copy => (beside(&["", "   o", "   o", " ooooo", "   o", "   o"]), TIP),
        Shape::Alias => (beside(&["", "   o", " oooo", " o o", " o", " o"]), TIP),
        Shape::NoDrop => (
            beside(&["", "  xxx", " xx  x", " x x x", " x  xx", "  xxx"]),
            TIP,
        ),
        Shape::Progress => {
            let mut all = cells(ARROW);
            let around = [
                (10, 9),
                (11, 9),
                (12, 10),
                (12, 11),
                (11, 12),
                (10, 12),
                (9, 11),
                (9, 10),
            ];
            turning(&mut all, &around, part);
            (all, TIP)
        }
        Shape::Wait => {
            let mut all = cells(&[]);
            let around = [
                (7, 2),
                (8, 2),
                (9, 3),
                (10, 3),
                (11, 4),
                (11, 5),
                (12, 6),
                (12, 7),
                (12, 8),
                (11, 9),
                (11, 10),
                (10, 11),
                (9, 11),
                (8, 12),
                (7, 12),
                (6, 12),
                (5, 11),
                (4, 11),
                (3, 10),
                (3, 9),
                (2, 8),
                (2, 7),
                (2, 6),
                (3, 5),
                (3, 4),
                (4, 3),
                (5, 3),
                (6, 2),
            ];
            turning(&mut all, &around, part);
            (all, MIDDLE)
        }
        Shape::Hand => (cells(HAND), (5, 1)),
        Shape::Grab => (cells(GRAB), MIDDLE),
        Shape::Grabbing => (cells(GRABBING), MIDDLE),
        Shape::Text => (cells(TEXT), MIDDLE),
        Shape::VerticalText => (crossed(cells(TEXT)), MIDDLE),
        Shape::Crosshair => (cells(CROSS), MIDDLE),
        Shape::Cell => (cells(CELL), MIDDLE),
        Shape::Move => (cells(MOVE), MIDDLE),
        Shape::NotAllowed => (cells(NOT), MIDDLE),
        Shape::ResizeEw => (cells(EW), MIDDLE),
        Shape::ResizeNs => (crossed(cells(EW)), MIDDLE),
        Shape::ResizeNwse => (cells(NWSE), MIDDLE),
        Shape::ResizeNesw => (mirrored(cells(NWSE)), MIDDLE),
        Shape::ColResize => (cells(SPLIT), MIDDLE),
        Shape::RowResize => (crossed(cells(SPLIT)), MIDDLE),
        Shape::ZoomIn | Shape::ZoomOut => {
            let mut all = cells(LENS);
            all[5][4..=6].fill(b'o');
            if shape == Shape::ZoomIn {
                all[4][5] = b'o';
                all[6][5] = b'o';
            }
            (all, (5, 5))
        }
        Shape::Up => (cells(UP), (7, 1)),
    }
}

/// A shape as a drawing (SVG), and its hot spot (the middle of a square).
pub fn drawing(shape: Shape, frame: usize) -> (String, (f32, f32)) {
    let (cells, hot) = shape_of(shape, frame);
    let square = CANVAS / GRID as f32;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {CANVAS} {CANVAS}" shape-rendering="crispEdges">"#
    );
    let set = |x: i32, y: i32| {
        let at = |at: i32| usize::try_from(at).ok().filter(|at| *at < GRID);
        at(x).zip(at(y)).is_some_and(|(x, y)| cells[y][x] != b' ')
    };
    for (y, row) in cells.iter().enumerate() {
        for (x, cell) in row.iter().enumerate() {
            let (cx, cy) = (x as i32, y as i32);
            let colour = match cell {
                b'#' => BODY,
                b'o' => RING,
                b'.' => DIM,
                b'x' => NO,
                _ if [(-1, 0), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .any(|(dx, dy)| set(cx + dx, cy + dy)) =>
                {
                    LINE
                }
                _ => continue,
            };
            let _ = write!(
                svg,
                r#"<rect x="{}" y="{}" width="{square}" height="{square}" fill="{colour}"/>"#,
                x as f32 * square,
                y as f32 * square,
            );
        }
    }
    svg.push_str("</svg>");
    let place = |at: usize| (at as f32 + 0.5) * square;
    (svg, (place(hot.0), place(hot.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_has_room_for_its_line() {
        for shape in Shape::ALL {
            for frame in 0..shape.frames() {
                let (cells, hot) = shape_of(shape, frame);
                for at in 0..GRID {
                    let edge = [
                        cells[0][at],
                        cells[GRID - 1][at],
                        cells[at][0],
                        cells[at][GRID - 1],
                    ];
                    assert_eq!(edge, [b' '; 4], "{shape:?} at {at}");
                }
                assert!(hot.0 < GRID && hot.1 < GRID);
            }
        }
    }
}
