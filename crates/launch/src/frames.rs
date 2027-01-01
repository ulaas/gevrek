//! Where a window goes when it is told to take a half, a third or a corner
//! of its display: only the arithmetic. Sides are those of the part of the
//! display that windows may take.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A place for a window, as parts of its display: from and to, of so many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// Columns from, to, of; rows from, to, of.
    Cells(i32, i32, i32, i32, i32, i32),
    /// In the middle, so many hundredths wide and high.
    Middle(i32, i32),
    /// In the middle, as large as it is.
    Centre,
    /// As wide, or as high, as there is room.
    Width,
    Height,
    /// Larger (or smaller) on each side by so many hundredths.
    Grow(i32),
    /// Moved by so many hundredths.
    Nudge(i32, i32),
    /// To an edge: -1, 0 (as it is) or 1 for each way.
    Edge(i32, i32),
    /// To the display after this one, or before it.
    Display(i32),
}

/// Every place, by the name it is found by.
const SPOTS: &[(&str, Spot)] = &[
    ("Left half", Spot::Cells(0, 1, 2, 0, 1, 1)),
    ("Right half", Spot::Cells(1, 2, 2, 0, 1, 1)),
    ("Top half", Spot::Cells(0, 1, 1, 0, 1, 2)),
    ("Bottom half", Spot::Cells(0, 1, 1, 1, 2, 2)),
    ("Centre half", Spot::Cells(1, 3, 4, 0, 1, 1)),
    ("First third", Spot::Cells(0, 1, 3, 0, 1, 1)),
    ("Centre third", Spot::Cells(1, 2, 3, 0, 1, 1)),
    ("Last third", Spot::Cells(2, 3, 3, 0, 1, 1)),
    ("First two thirds", Spot::Cells(0, 2, 3, 0, 1, 1)),
    ("Last two thirds", Spot::Cells(1, 3, 3, 0, 1, 1)),
    ("First three fourths", Spot::Cells(0, 3, 4, 0, 1, 1)),
    ("Centre three fourths", Spot::Middle(75, 100)),
    ("Last three fourths", Spot::Cells(1, 4, 4, 0, 1, 1)),
    ("Top centre sixth", Spot::Cells(1, 2, 3, 0, 1, 2)),
    ("Top left quarter", Spot::Cells(0, 1, 2, 0, 1, 2)),
    ("Top right quarter", Spot::Cells(1, 2, 2, 0, 1, 2)),
    ("Bottom left quarter", Spot::Cells(0, 1, 2, 1, 2, 2)),
    ("Bottom right quarter", Spot::Cells(1, 2, 2, 1, 2, 2)),
    ("Fill the display", Spot::Cells(0, 1, 1, 0, 1, 1)),
    ("Almost fill the display", Spot::Middle(90, 90)),
    ("Full width", Spot::Width),
    ("Full height", Spot::Height),
    ("Centre", Spot::Centre),
    ("Reasonable size", Spot::Middle(60, 70)),
    ("Larger", Spot::Grow(5)),
    ("Smaller", Spot::Grow(-5)),
    ("Move up", Spot::Nudge(0, -5)),
    ("Move down", Spot::Nudge(0, 5)),
    ("Move left", Spot::Nudge(-5, 0)),
    ("Move right", Spot::Nudge(5, 0)),
    ("To the left edge", Spot::Edge(-1, 0)),
    ("To the right edge", Spot::Edge(1, 0)),
    ("To the top edge", Spot::Edge(0, -1)),
    ("To the bottom edge", Spot::Edge(0, 1)),
    ("To the next display", Spot::Display(1)),
    ("To the previous display", Spot::Display(-1)),
];

pub fn names() -> impl Iterator<Item = &'static str> {
    SPOTS.iter().map(|(name, _)| *name)
}

/// One way of a grid of `of` cells with a gap around and between them.
fn cells(from: i32, to: i32, of: i32, start: i32, room: i32, gap: i32) -> (i32, i32) {
    // (Each edge is worked out by itself: neighbours meet without a seam.)
    let edge = |at: i32| start + gap + (room - gap) * at / of;
    (edge(from), edge(to) - gap - edge(from))
}

fn within(mut frame: Frame, room: Frame) -> Frame {
    frame.width = frame.width.min(room.width);
    frame.height = frame.height.min(room.height);
    frame.x = frame.x.clamp(room.x, room.x + room.width - frame.width);
    frame.y = frame.y.clamp(room.y, room.y + room.height - frame.height);
    frame
}

/// Where the window goes. `rooms` are the displays', `on` the one it is
/// on. None: no such place, or no such display.
pub fn placed(name: &str, window: Frame, rooms: &[Frame], on: usize, gap: i32) -> Option<Frame> {
    let (_, spot) = SPOTS.iter().find(|(known, _)| *known == name)?;
    put_in(*spot, window, rooms, on, gap)
}

fn put_in(spot: Spot, window: Frame, rooms: &[Frame], on: usize, gap: i32) -> Option<Frame> {
    let room = *rooms
        .get(on)
        .filter(|room| room.width > 0 && room.height > 0)?;
    // (No gap where it would leave no window.)
    let gap = if gap * 8 > room.width.min(room.height) {
        0
    } else {
        gap.max(0)
    };
    let middle = |width: i32, height: i32| Frame {
        x: room.x + (room.width - width) / 2,
        y: room.y + (room.height - height) / 2,
        width,
        height,
    };
    Some(match spot {
        Spot::Cells(from, to, of, top, bottom, rows) => {
            let (x, width) = cells(from, to, of, room.x, room.width, gap);
            let (y, height) = cells(top, bottom, rows, room.y, room.height, gap);
            Frame {
                x,
                y,
                width,
                height,
            }
        }
        Spot::Middle(wide, high) => middle(
            (room.width * wide / 100).min(room.width - 2 * gap),
            (room.height * high / 100).min(room.height - 2 * gap),
        ),
        Spot::Centre => within(middle(window.width, window.height), room),
        Spot::Width => Frame {
            x: room.x + gap,
            width: room.width - 2 * gap,
            ..window
        },
        Spot::Height => Frame {
            y: room.y + gap,
            height: room.height - 2 * gap,
            ..window
        },
        Spot::Grow(by) => {
            // (A window is not made smaller than a quarter of its display.)
            let to = |size: i32, room: i32| (size + 2 * room * by / 100).max((room / 4).min(size));
            let (width, height) = (to(window.width, room.width), to(window.height, room.height));
            within(
                Frame {
                    x: window.x + (window.width - width) / 2,
                    y: window.y + (window.height - height) / 2,
                    width,
                    height,
                },
                room,
            )
        }
        Spot::Nudge(x, y) => within(
            Frame {
                x: window.x + room.width * x / 100,
                y: window.y + room.height * y / 100,
                ..window
            },
            room,
        ),
        Spot::Edge(x, y) => {
            let to = |way: i32, now: i32, size: i32, start: i32, room: i32| match way {
                -1 => start + gap,
                1 => start + room - gap - size,
                _ => now,
            };
            within(
                Frame {
                    x: to(x, window.x, window.width, room.x, room.width),
                    y: to(y, window.y, window.height, room.y, room.height),
                    ..window
                },
                room,
            )
        }
        Spot::Display(by) => {
            let count = rooms.len() as i32;
            if count < 2 {
                return None;
            }
            let there = rooms[(on as i32 + by).rem_euclid(count) as usize];
            // As large a part of that display, at the same place in it.
            let scaled = |value: i32, from: i32, to: i32| {
                (i64::from(value) * i64::from(to) / i64::from(from)) as i32
            };
            within(
                Frame {
                    x: there.x + scaled(window.x - room.x, room.width, there.width),
                    y: there.y + scaled(window.y - room.y, room.height, there.height),
                    width: scaled(window.width, room.width, there.width),
                    height: scaled(window.height, room.height, there.height),
                },
                there,
            )
        }
    })
}

/// The halves, each with what it becomes when it is asked for again: two
/// thirds, then a third, then the half.
const AGAIN: &[(&str, [Spot; 2])] = &[
    (
        "Left half",
        [Spot::Cells(0, 2, 3, 0, 1, 1), Spot::Cells(0, 1, 3, 0, 1, 1)],
    ),
    (
        "Right half",
        [Spot::Cells(1, 3, 3, 0, 1, 1), Spot::Cells(2, 3, 3, 0, 1, 1)],
    ),
    (
        "Top half",
        [Spot::Cells(0, 1, 1, 0, 2, 3), Spot::Cells(0, 1, 1, 0, 1, 3)],
    ),
    (
        "Bottom half",
        [Spot::Cells(0, 1, 1, 1, 3, 3), Spot::Cells(0, 1, 1, 2, 3, 3)],
    ),
];

/// How far a side may be off for a window to stand in a place (terminals
/// are as wide as their letters).
const NEAR: i32 = 12;

fn near(one: &Frame, window: &Frame) -> bool {
    [
        one.x - window.x,
        one.y - window.y,
        one.width - window.width,
        one.height - window.height,
    ]
    .iter()
    .all(|off| off.abs() <= NEAR)
}

/// Where the window goes when a place is asked for: a half it is in
/// already becomes two thirds, then a third.
pub fn placed_again(
    name: &str,
    window: Frame,
    rooms: &[Frame],
    on: usize,
    gap: i32,
) -> Option<Frame> {
    let usual = placed(name, window, rooms, on, gap)?;
    let Some((_, again)) = AGAIN.iter().find(|(known, _)| *known == name) else {
        return Some(usual);
    };
    let mut all = vec![usual];
    all.extend(
        again
            .iter()
            .filter_map(|spot| put_in(*spot, window, rooms, on, gap)),
    );
    let at = all
        .iter()
        .position(|one| near(one, &window))
        .map_or(0, |at| at + 1);
    Some(all[at % all.len()])
}

/// As [`placed_again`], for who has the windows go on: a half a window is
/// in already becomes the other half of the display on that side, where
/// there is one. With a single display it goes through the sizes.
pub fn placed_on(name: &str, window: Frame, rooms: &[Frame], on: usize, gap: i32) -> Option<Frame> {
    let usual = placed(name, window, rooms, on, gap)?;
    let (way, other) = match name {
        "Left half" => ((-1, 0), "Right half"),
        "Right half" => ((1, 0), "Left half"),
        "Top half" => ((0, -1), "Bottom half"),
        "Bottom half" => ((0, 1), "Top half"),
        _ => return Some(usual),
    };
    if rooms.len() < 2 {
        return placed_again(name, window, rooms, on, gap);
    }
    if !near(&usual, &window) {
        return Some(usual);
    }
    let Some(next) = beside(rooms, on, way) else {
        return Some(usual);
    };
    placed(other, window, rooms, next, gap)
}

/// The display next to another on one side: one that lies there and has a
/// part of its edge across from it, the nearest of them.
fn beside(rooms: &[Frame], on: usize, way: (i32, i32)) -> Option<usize> {
    let from = rooms.get(on)?;
    let far = |room: &Frame| match way {
        (-1, _) => from.x - (room.x + room.width),
        (1, _) => room.x - (from.x + from.width),
        (_, -1) => from.y - (room.y + room.height),
        _ => room.y - (from.y + from.height),
    };
    let across = |room: &Frame| {
        if way.0 != 0 {
            room.y < from.y + from.height && from.y < room.y + room.height
        } else {
            room.x < from.x + from.width && from.x < room.x + room.width
        }
    };
    (0..rooms.len())
        .filter(|at| *at != on && far(&rooms[*at]) >= 0 && across(&rooms[*at]))
        .min_by_key(|at| far(&rooms[*at]))
}

/// The display a window is on: the one with the most of it, else the
/// nearest.
pub fn display_of(window: Frame, rooms: &[Frame]) -> usize {
    let shared = |room: &Frame| {
        let wide = (window.x + window.width).min(room.x + room.width) - window.x.max(room.x);
        let high = (window.y + window.height).min(room.y + room.height) - window.y.max(room.y);
        i64::from(wide.max(0)) * i64::from(high.max(0))
    };
    let far = |room: &Frame| {
        let x = i64::from(window.x + window.width / 2 - room.x - room.width / 2);
        let y = i64::from(window.y + window.height / 2 - room.y - room.height / 2);
        x * x + y * y
    };
    (0..rooms.len())
        .max_by_key(|at| (shared(&rooms[*at]), -far(&rooms[*at])))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_asked_for_again_becomes_two_thirds_and_then_a_third() {
        let room = Frame {
            x: 0,
            y: 0,
            width: 1200,
            height: 600,
        };
        for name in AGAIN.iter().map(|(name, _)| *name) {
            let mut window = Frame {
                x: 50,
                y: 50,
                width: 100,
                height: 100,
            };
            let mut parts = Vec::new();
            for _ in 0..4 {
                window = placed_again(name, window, &[room], 0, 0).unwrap();
                parts.push(6 * window.width / 1200 * window.height / 600);
            }
            assert_eq!(parts, [3, 4, 2, 3], "{name}");
        }
        let corner = placed("Centre", room, &[room], 0, 0);
        assert_eq!(placed_again("Centre", room, &[room], 0, 0), corner);
    }

    #[test]
    fn a_half_asked_for_again_goes_on_across_the_displays() {
        let room = |x: i32, y: i32, width: i32, height: i32| Frame {
            x,
            y,
            width,
            height,
        };
        // A wide one left, a lower one right of it, and one above.
        let rooms = [
            room(0, 0, 2000, 1000),
            room(2000, 200, 1000, 800),
            room(0, -600, 800, 600),
        ];
        let go = |name: &str, window: Frame| {
            let on = display_of(window, &rooms);
            placed_on(name, window, &rooms, on, 0).unwrap()
        };
        let first = go("Right half", room(100, 100, 300, 300));
        assert_eq!(first, room(1000, 0, 1000, 1000));
        let second = go("Right half", first);
        assert_eq!(second, room(2000, 200, 500, 800));
        let third = go("Right half", second);
        assert_eq!(third, room(2500, 200, 500, 800));
        // Nothing lies further on: it stays.
        assert_eq!(go("Right half", third), third);
        // And back the same way.
        assert_eq!(go("Left half", third), second);
        assert_eq!(go("Left half", second), first);
        let top = go("Top half", first);
        assert_eq!(top, room(0, 0, 2000, 500));
        assert_eq!(go("Top half", top), room(0, -300, 800, 300));
        // With one display it goes through the sizes.
        let one = [rooms[0]];
        let half = placed_on("Left half", rooms[1], &one, 0, 0).unwrap();
        assert_eq!(
            placed_on("Left half", half, &one, 0, 0).unwrap().width,
            1333
        );
    }

    const ROOM: Frame = Frame {
        x: 0,
        y: 40,
        width: 1920,
        height: 1040,
    };
    const WINDOW: Frame = Frame {
        x: 100,
        y: 100,
        width: 800,
        height: 600,
    };

    fn at(name: &str, gap: i32) -> Frame {
        placed(name, WINDOW, &[ROOM], 0, gap).unwrap()
    }

    #[test]
    fn neighbours_meet_with_one_gap_between_them() {
        for gap in [0, 7, 12] {
            for row in [
                ["First third", "Centre third", "Last third"].as_slice(),
                &["Left half", "Right half"],
                &["First two thirds", "Last third"],
                &["First third", "Last two thirds"],
            ] {
                let frames: Vec<Frame> = row.iter().map(|name| at(name, gap)).collect();
                assert_eq!(frames[0].x, ROOM.x + gap);
                for pair in frames.windows(2) {
                    assert_eq!(pair[0].x + pair[0].width + gap, pair[1].x, "{row:?} {gap}");
                }
                let last = frames.last().unwrap();
                assert_eq!(last.x + last.width + gap, ROOM.x + ROOM.width);
            }
        }
    }

    #[test]
    fn every_place_is_on_the_display() {
        let rooms = [
            ROOM,
            Frame {
                x: 1920,
                y: 0,
                width: 1280,
                height: 700,
            },
        ];
        for name in names() {
            for (on, room) in rooms.iter().enumerate() {
                let window = Frame {
                    x: room.x + 5,
                    ..WINDOW
                };
                let frame = placed(name, window, &rooms, on, 8).unwrap();
                let there = rooms[display_of(frame, &rooms)];
                assert!(frame.width > 0 && frame.height > 0, "{name}");
                assert!(
                    frame.x >= there.x && frame.x + frame.width <= there.x + there.width,
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_window_keeps_its_part_of_another_display() {
        let rooms = [
            ROOM,
            Frame {
                x: 1920,
                y: 0,
                width: 960,
                height: 520,
            },
        ];
        let half = Frame {
            x: 0,
            y: 40,
            width: 960,
            height: 1040,
        };
        assert_eq!(
            placed("To the next display", half, &rooms, 0, 0).unwrap(),
            Frame {
                x: 1920,
                y: 0,
                width: 480,
                height: 520
            }
        );
        assert_eq!(placed("To the next display", half, &rooms[..1], 0, 0), None);
    }

    #[test]
    fn a_window_off_every_display_belongs_to_the_nearest() {
        let rooms = [
            ROOM,
            Frame {
                x: 1920,
                y: 0,
                width: 960,
                height: 520,
            },
        ];
        assert_eq!(
            display_of(
                Frame {
                    x: 4000,
                    y: 0,
                    width: 10,
                    height: 10
                },
                &rooms
            ),
            1
        );
        assert_eq!(display_of(WINDOW, &rooms), 0);
    }
}
