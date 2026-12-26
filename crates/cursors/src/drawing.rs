//! The drawn sets: what each looks like, and the shapes.
//!
//! A shape is a list of parts. Each is drawn twice: first all of them in
//! the line's colour and wider, then each in its own: so the line goes
//! around the whole shape, and never between its parts.

use crate::{CursorSet, Shape, CANVAS};
use std::fmt::Write;

/// How a set looks.
struct Style {
    body: &'static str,
    line: &'static str,
    /// How wide the line is.
    width: f32,
    /// A second line around the first, so that the pointer is seen on
    /// every ground.
    halo: Option<(&'static str, f32)>,
    /// The ring that waits, its seeds, and small signs.
    ring: &'static str,
    seed: &'static str,
    /// What says no.
    no: &'static str,
    arrow: Arrow,
}

#[derive(Clone, Copy, PartialEq)]
enum Arrow {
    /// With a tail, as most have it.
    Tailed,
    /// A wedge.
    Wedge,
    /// With a tail, larger.
    Large,
}

fn style(set: CursorSet) -> Style {
    match set {
        CursorSet::Sesame => Style {
            body: "#FFF6E2",
            line: "#21110A",
            width: 1.3,
            halo: None,
            ring: "#D9701F",
            seed: "#FFF6E2",
            no: "#D23B2E",
            arrow: Arrow::Tailed,
        },
        CursorSet::Ember => Style {
            body: "#EC7A22",
            line: "#FFF3DC",
            width: 1.4,
            halo: Some(("#21110A", 0.7)),
            ring: "#EC7A22",
            seed: "#FFF3DC",
            no: "#D23B2E",
            arrow: Arrow::Wedge,
        },
        CursorSet::Beacon => Style {
            body: "#FFE03A",
            line: "#000000",
            width: 1.7,
            halo: Some(("#FFFFFF", 1.0)),
            ring: "#FFE03A",
            seed: "#000000",
            no: "#FF4B3A",
            arrow: Arrow::Large,
        },
        // (The first set, and what is never asked for here.)
        CursorSet::Molasses | CursorSet::Pixel | CursorSet::System => Style {
            body: "#21110A",
            line: "#FBEFD5",
            width: 1.3,
            halo: None,
            ring: "#D9701F",
            seed: "#FFF6E2",
            no: "#D23B2E",
            arrow: Arrow::Tailed,
        },
    }
}

/// The colour of a part.
#[derive(Clone, Copy)]
enum Ink {
    Body,
    Ring,
    Seed,
    No,
}

enum Part {
    /// An outline that is filled.
    Fill(Ink, String),
    /// A line so wide.
    Stroke(Ink, String, f32),
    /// Drawn over the others with no line around it, in the line's colour.
    Crease(String, f32),
    /// Drawn over the others with no line around it, in a colour.
    Dot(Ink, String),
}

use Part::{Crease, Dot, Fill, Stroke};

/// A part list, turned and moved: `transform` in SVG's words.
struct Group {
    transform: String,
    parts: Vec<Part>,
}

fn plain(parts: Vec<Part>) -> Group {
    Group {
        transform: String::new(),
        parts,
    }
}

fn turned(degrees: f32, parts: Vec<Part>) -> Group {
    Group {
        transform: format!("rotate({degrees} 16 16)"),
        parts,
    }
}

fn arrow_path(arrow: Arrow) -> &'static str {
    match arrow {
        Arrow::Tailed => "M4 3.5V20.6L8.3 16.8L11.2 23.4L14.3 22L11.5 15.6H17Z",
        Arrow::Wedge => "M4 3.5L20.2 10.4L12.8 13.2L9.8 20.6Z",
        Arrow::Large => "M4.5 4.5V25.5L9.8 20.8L13.2 28L17.4 26.1L14.2 19.2H21Z",
    }
}

const ARROW_TIP: (f32, f32) = (3.4, 3.0);
const LARGE_TIP: (f32, f32) = (3.9, 3.9);
const MIDDLE: (f32, f32) = (16.0, 16.0);

/// The ring that waits: gevrek's own, round, with seeds on it and a bite
/// taken out, so that its turning is seen.
fn ring(centre: (f32, f32), radius: f32, thick: f32, seeds: usize, part: f32) -> Vec<Part> {
    use std::f32::consts::TAU;
    let at = |angle: f32| {
        (
            centre.0 + radius * angle.sin(),
            centre.1 - radius * angle.cos(),
        )
    };
    let turn = part * TAU;
    let open = 0.17 * TAU;
    let (from, to) = (at(turn + open / 2.0), at(turn - open / 2.0));
    let mut parts = vec![Stroke(
        Ink::Ring,
        format!(
            "M{:.3} {:.3}A{radius} {radius} 0 1 1 {:.3} {:.3}",
            from.0, from.1, to.0, to.1
        ),
        thick,
    )];
    let room = (TAU - open) / seeds as f32;
    for seed in 0..seeds {
        let angle = turn + open / 2.0 + room * (seed as f32 + 0.5);
        let (x, y) = at(angle);
        // (A seed lies a little across the ring, one this way, one that.)
        let lean = angle + if seed % 2 == 0 { 0.5 } else { -0.5 };
        let (dx, dy) = (lean.cos() * thick * 0.2, lean.sin() * thick * 0.2);
        parts.push(Dot(
            Ink::Seed,
            format!("M{:.3} {:.3}L{:.3} {:.3}", x - dx, y - dy, x + dx, y + dy),
        ));
    }
    parts
}

/// The arrow with a small sign beside its tail.
fn beside(style: &Style, sign: Vec<Part>) -> (Vec<Group>, (f32, f32)) {
    let (arrow, tip) = arrow(style);
    // (Wide lines need room at the edge.)
    let sign = Group {
        transform: if style.arrow == Arrow::Large {
            "translate(-1.2 -0.4)".to_string()
        } else {
            String::new()
        },
        parts: sign,
    };
    (vec![plain(vec![arrow]), sign], tip)
}

fn arrow(style: &Style) -> (Part, (f32, f32)) {
    let tip = if style.arrow == Arrow::Large {
        LARGE_TIP
    } else {
        ARROW_TIP
    };
    (Fill(Ink::Body, arrow_path(style.arrow).to_string()), tip)
}

const DOUBLE: &str = "M3.6 16L9.8 10V14.4H22.2V10L28.4 16L22.2 22V17.6H9.8V22Z";
/// The same with smaller heads: two of them crossed still show four.
const SLIM: &str = "M4 16L8.4 11.9V14.6H23.6V11.9L28 16L23.6 20.1V17.4H8.4V20.1Z";

fn hand(fingers: [(f32, f32, f32); 4], thumb: &str) -> Vec<Part> {
    let mut parts = vec![
        Fill(
            Ink::Body,
            "M10.2 16H23.8V21.5C23.8 25.2 21.6 27.4 18.4 27.4H16.2C13.8 27.4 12.4 26.4 11.2 24.6L10.2 23Z"
                .to_string(),
        ),
        Stroke(Ink::Body, thumb.to_string(), 3.3),
    ];
    for (x, top, lean) in fingers {
        parts.push(Stroke(
            Ink::Body,
            format!("M{} {top}L{x} 18.5", x + lean),
            3.3,
        ));
    }
    // Between the fingers.
    for pair in fingers.windows(2) {
        let x = (pair[0].0 + pair[1].0) / 2.0;
        let top = pair[0].1.max(pair[1].1) + 0.6;
        let lean = (pair[0].2 + pair[1].2) / 2.0;
        parts.push(Crease(
            format!("M{:.2} {top}L{x} 18.6", x + lean * 0.8),
            0.8,
        ));
    }
    parts
}

/// The parts of a shape, and its hot spot.
fn shape_of(style: &Style, shape: Shape, frame: usize) -> (Vec<Group>, (f32, f32)) {
    let part = frame as f32 / shape.frames() as f32;
    let body = |path: &str, width: f32| Stroke(Ink::Body, path.to_string(), width);
    let text = || {
        vec![body(
            "M12 5.8C14.2 5.8 16 6.8 16 8.6V23.4C16 25.2 14.2 26.2 12 26.2M20 5.8C17.8 5.8 16 6.8 16 8.6M16 23.4C16 25.2 17.8 26.2 20 26.2",
            1.9,
        )]
    };
    let lens = |sign: &str| {
        vec![plain(vec![
            body("M19.4 19.4L26 26", 3.4),
            body("M13.5 6.4A7.1 7.1 0 1 1 13.49 6.4Z", 2.3),
            body(sign, 2.0),
        ])]
    };
    match shape {
        Shape::Arrow => {
            let (arrow, tip) = arrow(style);
            (vec![plain(vec![arrow])], tip)
        }
        Shape::Menu => beside(
            style,
            vec![
                Fill(
                    Ink::Body,
                    "M18.6 17.6H27.6V28H18.6Z".to_string(),
                ),
                Crease("M20.4 20.4H25.8M20.4 22.8H25.8M20.4 25.2H25.8".to_string(), 1.1),
            ],
        ),
        Shape::Help => beside(
            style,
            vec![
                Stroke(
                    Ink::Ring,
                    "M20.2 18.6C20.4 16.6 21.8 15.6 23.6 15.6C25.6 15.6 27 16.8 27 18.6C27 21.2 23.6 21.2 23.6 23.6"
                        .to_string(),
                    2.2,
                ),
                Stroke(Ink::Ring, "M23.6 27.4V27.41".to_string(), 2.6),
            ],
        ),
        Shape::Copy => beside(
            style,
            vec![Stroke(
                Ink::Ring,
                "M23.4 18.4V27.4M18.9 22.9H27.9".to_string(),
                2.6,
            )],
        ),
        Shape::Alias => beside(
            style,
            vec![Stroke(
                Ink::Ring,
                "M19.2 27.2C19.2 23.4 21.4 21.4 26.6 21.4M23.6 17.8L27.4 21.4L23.6 25".to_string(),
                2.3,
            )],
        ),
        Shape::NoDrop => beside(
            style,
            vec![Stroke(
                Ink::No,
                "M23.2 18.6A4.4 4.4 0 1 1 23.19 18.6ZM20.2 20L26.2 26".to_string(),
                2.2,
            )],
        ),
        Shape::Progress => beside(style, ring((22.4, 22.4), 4.1, 3.1, 5, part)),
        Shape::Wait => (vec![plain(ring(MIDDLE, 8.6, 5.4, 9, part))], MIDDLE),
        Shape::Hand => (
            vec![plain(hand(
                [
                    (11.9, 6.2, 0.0),
                    (15.5, 13.0, 0.0),
                    (19.0, 13.6, 0.0),
                    (22.2, 14.8, 0.0),
                ],
                "M11.6 22.6L7.4 17.6",
            ))],
            (11.9, 4.6),
        ),
        Shape::Grab => (
            vec![plain(hand(
                [
                    (11.9, 8.6, -1.6),
                    (15.5, 6.6, -0.4),
                    (19.0, 7.4, 0.8),
                    (22.2, 10.4, 2.2),
                ],
                "M11.8 22.8L6.6 17.4",
            ))],
            MIDDLE,
        ),
        Shape::Grabbing => (
            vec![plain(hand(
                [
                    (11.9, 14.4, 0.0),
                    (15.5, 13.0, 0.0),
                    (19.0, 13.2, 0.0),
                    (22.2, 14.4, 0.0),
                ],
                "M11.8 22.4L9.4 19.4",
            ))],
            MIDDLE,
        ),
        Shape::Text => (vec![plain(text())], MIDDLE),
        Shape::VerticalText => (vec![turned(90.0, text())], MIDDLE),
        Shape::Crosshair => (
            vec![plain(vec![
                body("M16 4.6V12.4M16 19.6V27.4M4.6 16H12.4M19.6 16H27.4", 1.9),
                Stroke(Ink::Ring, "M16 16V16.01".to_string(), 2.2),
            ])],
            MIDDLE,
        ),
        Shape::Cell => (
            vec![plain(vec![Fill(
                Ink::Body,
                "M13.6 6H18.4V13.6H26V18.4H18.4V26H13.6V18.4H6V13.6H13.6Z".to_string(),
            )])],
            MIDDLE,
        ),
        Shape::Move => (
            vec![
                plain(vec![Fill(Ink::Body, SLIM.to_string())]),
                turned(90.0, vec![Fill(Ink::Body, SLIM.to_string())]),
            ],
            MIDDLE,
        ),
        Shape::NotAllowed => (
            vec![plain(vec![Stroke(
                Ink::No,
                "M16 7.4A8.6 8.6 0 1 1 15.99 7.4ZM10 10L22 22".to_string(),
                3.3,
            )])],
            MIDDLE,
        ),
        Shape::ResizeEw => (
            vec![plain(vec![Fill(Ink::Body, DOUBLE.to_string())])],
            MIDDLE,
        ),
        Shape::ResizeNs => (
            vec![turned(90.0, vec![Fill(Ink::Body, DOUBLE.to_string())])],
            MIDDLE,
        ),
        Shape::ResizeNesw => (
            vec![turned(-45.0, vec![Fill(Ink::Body, DOUBLE.to_string())])],
            MIDDLE,
        ),
        Shape::ResizeNwse => (
            vec![turned(45.0, vec![Fill(Ink::Body, DOUBLE.to_string())])],
            MIDDLE,
        ),
        Shape::ColResize => (vec![plain(split())], MIDDLE),
        Shape::RowResize => (vec![turned(90.0, split())], MIDDLE),
        Shape::ZoomIn => (lens("M13.5 10.6V16.4M10.6 13.5H16.4"), (13.5, 13.5)),
        Shape::ZoomOut => (lens("M10.6 13.5H16.4"), (13.5, 13.5)),
        Shape::Up => (
            vec![plain(vec![Fill(
                Ink::Body,
                "M16 4L23 12H18.2V27H13.8V12H9Z".to_string(),
            )])],
            (16.0, 3.6),
        ),
    }
}

/// Two arrows away from a line between them.
fn split() -> Vec<Part> {
    vec![
        Stroke(Ink::Body, "M16 6.6V25.4".to_string(), 2.4),
        Fill(
            Ink::Body,
            "M3.6 16L9.4 10.6V14.5H12.6V17.5H9.4V21.4Z".to_string(),
        ),
        Fill(
            Ink::Body,
            "M28.4 16L22.6 10.6V14.5H19.4V17.5H22.6V21.4Z".to_string(),
        ),
    ]
}

/// A shape as a drawing (SVG), and its hot spot.
pub fn drawing(set: CursorSet, shape: Shape, frame: usize) -> (String, (f32, f32)) {
    let style = style(set);
    let (groups, hot) = shape_of(&style, shape, frame);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {CANVAS} {CANVAS}" fill="none" stroke-linecap="round" stroke-linejoin="round">"#
    );
    // (A corner is a little round where the body itself has a thin line
    // of its own colour.)
    const ROUND: f32 = 0.7;
    let mut around = Vec::new();
    if let Some((colour, width)) = style.halo {
        around.push((colour, style.width + width));
    }
    around.push((style.line, style.width));
    // A group is whole before the next one is drawn over it, so a sign
    // beside the arrow has its line towards the arrow too; but the
    // turned halves of one shape have one line around both.
    let apart = groups.len() > 1
        && !groups
            .iter()
            .any(|group| group.transform.starts_with("rotate"));
    let layers: Vec<&[Group]> = if apart {
        groups.chunks(1).collect()
    } else {
        vec![&groups]
    };
    let ink = |ink: Ink| match ink {
        Ink::Body => style.body,
        Ink::Ring => style.ring,
        Ink::Seed => style.seed,
        Ink::No => style.no,
    };
    for layer in layers {
        for (colour, out) in &around {
            for group in layer {
                open(&mut svg, group);
                for part in &group.parts {
                    let (path, width, fill) = match part {
                        Fill(_, path) => (path, ROUND + 2.0 * out, *colour),
                        Stroke(_, path, width) => (path, width + 2.0 * out, "none"),
                        Crease(..) | Dot(..) => continue,
                    };
                    let _ = write!(
                        svg,
                        r#"<path d="{path}" fill="{fill}" stroke="{colour}" stroke-width="{width}"/>"#
                    );
                }
                svg.push_str("</g>");
            }
        }
        for group in layer {
            open(&mut svg, group);
            for part in &group.parts {
                let (path, width, fill, colour) = match part {
                    Fill(of, path) => (path, ROUND, ink(*of), ink(*of)),
                    Stroke(of, path, width) => (path, *width, "none", ink(*of)),
                    Crease(path, width) => (path, *width, "none", style.line),
                    Dot(of, path) => (path, 1.1, "none", ink(*of)),
                };
                let _ = write!(
                    svg,
                    r#"<path d="{path}" fill="{fill}" stroke="{colour}" stroke-width="{width}"/>"#
                );
            }
            svg.push_str("</g>");
        }
    }
    svg.push_str("</svg>");
    (svg, hot)
}

fn open(svg: &mut String, group: &Group) {
    if group.transform.is_empty() {
        svg.push_str("<g>");
    } else {
        let _ = write!(svg, r#"<g transform="{}">"#, group.transform);
    }
}
