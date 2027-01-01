//! The space: the windows stand on a canvas larger than the display, each
//! at a place and a size of its own, and the display shows a part of it.
//!
//! - A place is counted in the display's pixels from the canvas' own
//!   origin, which is nowhere in particular: the canvas goes on both ways.
//!   It holds the gaps around the window, as a tile does.
//! - A window that opens is put beside the one with the keyboard, in the
//!   nearest room that is free (`free_place`). No other window moves.
//! - The view (the camera: the point of the canvas at the top left corner
//!   of the room the windows have) follows the keyboard, no further than it
//!   has to (`followed`).
//! - What is wholly out of view is marked (`Container::offscreen`) and the
//!   window manager hides it, as on the strip (`layouts::scrolling`). Where
//!   the desktop cannot cut a window off at a display's edge, what is
//!   partly out of view is hidden too, and waits at the edge it will come
//!   in by.
//!
//! The places are kept by the workspace, by window (`Workspace::canvas`):
//! a window that was minimised, floated or taken to another workspace, and
//! a workspace that had another layout meanwhile, has them again.

use super::SMALLEST_TILE;
use crate::container::Rect;

/// As far as a place may be from the canvas' origin, either way.
pub const FURTHEST: i32 = 1_000_000;

/// A place kept to what a canvas and a display can hold: no smaller than a
/// tile is made, no larger than the room (so that it can be wholly in
/// view), no further away than the canvas goes.
pub fn kept_to(place: Rect, room: (i32, i32)) -> Rect {
    let size = |wanted: i32, room: i32| wanted.min(room).max(SMALLEST_TILE.min(room)).max(1);
    Rect::new(
        place.x.clamp(-FURTHEST, FURTHEST),
        place.y.clamp(-FURTHEST, FURTHEST),
        size(place.width, room.0),
        size(place.height, room.1),
    )
}

/// Whether two places have room in common.
pub fn overlap(one: &Rect, other: &Rect) -> bool {
    one.x < other.x + other.width
        && other.x < one.x + one.width
        && one.y < other.y + other.height
        && other.y < one.y + one.height
}

/// Where a window of this size goes: the free room nearest to `beside`
/// (centre to centre) among those that touch a window already there; to
/// the right of it where two are as near, then below, to the left, above.
pub fn free_place(beside: Rect, size: (i32, i32), taken: &[Rect]) -> Rect {
    let (width, height) = size;
    let mut candidates = Vec::with_capacity(8 * (taken.len() + 1));
    for by in std::iter::once(&beside).chain(taken) {
        let (right, below) = (by.x + by.width, by.y + by.height);
        for (x, y) in [
            (right, by.y),
            (by.x, below),
            (by.x - width, by.y),
            (by.x, by.y - height),
            // (In line with the window it is to be beside.)
            (right, beside.y),
            (beside.x, below),
            (by.x - width, beside.y),
            (beside.x, by.y - height),
        ] {
            candidates.push(Rect::new(x, y, width, height));
        }
    }
    let middle = |place: &Rect| {
        (
            i64::from(place.x) * 2 + i64::from(place.width),
            i64::from(place.y) * 2 + i64::from(place.height),
        )
    };
    let from = middle(&beside);
    candidates
        .into_iter()
        .filter(|place| !overlap(place, &beside))
        .filter(|place| !taken.iter().any(|other| overlap(place, other)))
        // (The first of the nearest.)
        .min_by_key(|place| {
            let at = middle(place);
            (at.0 - from.0).pow(2) + (at.1 - from.1).pow(2)
        })
        // (Right of the one furthest right nothing is ever taken.)
        .unwrap_or_else(|| Rect::new(beside.x + beside.width, beside.y, width, height))
}

/// Where the view is after the keyboard went to the window at `place`:
/// where it was while that is wholly in it, else just as far on as brings
/// it in.
pub fn followed(camera: (i32, i32), place: &Rect, room: (i32, i32)) -> (i32, i32) {
    let along = |view: i32, start: i32, length: i32, room: i32| {
        if start < view || length >= room {
            start
        } else {
            view.max(start + length - room)
        }
    };
    (
        along(camera.0, place.x, place.width, room.0),
        along(camera.1, place.y, place.height, room.1),
    )
}

/// The view moved by itself: no further than the windows go.
pub fn panned(camera: (i32, i32), by: (i32, i32), places: &[Rect], room: (i32, i32)) -> (i32, i32) {
    let along = |view: i32, by: i32, room: i32, ends: &dyn Fn(&Rect) -> (i32, i32)| {
        let start = places.iter().map(|place| ends(place).0).min();
        let end = places.iter().map(|place| ends(place).1).max();
        let (Some(start), Some(end)) = (start, end) else {
            return view;
        };
        // (Windows that take less than the view may stand anywhere in it.)
        let (least, most) = (start.min(end - room), start.max(end - room));
        // (A view that is further out already is not pulled back.)
        view.saturating_add(by)
            .clamp(least.min(view), most.max(view))
    };
    (
        along(camera.0, by.0, room.0, &|place| {
            (place.x, place.x + place.width)
        }),
        along(camera.1, by.1, room.1, &|place| {
            (place.y, place.y + place.height)
        }),
    )
}

/// Where a place is seen on the display, and whether it is out of view.
/// `area` is the display's work area and `room` what the gaps around leave
/// of it; `whole`: only what is wholly in view is shown.
pub fn seen(
    place: &Rect,
    camera: (i32, i32),
    area: &Rect,
    room: &Rect,
    whole: bool,
) -> (Rect, bool) {
    let mut at = Rect::new(
        room.x.saturating_add(place.x.saturating_sub(camera.0)),
        room.y.saturating_add(place.y.saturating_sub(camera.1)),
        place.width.min(room.width),
        place.height.min(room.height),
    );
    if !whole {
        return (at, !overlap(&at, area));
    }
    let inside = Rect::new(
        at.x.clamp(room.x, room.x + room.width - at.width),
        at.y.clamp(room.y, room.y + room.height - at.height),
        at.width,
        at.height,
    );
    let out = inside != at;
    at = inside;
    (at, out)
}

/// Where the pictures of windows at these places go when all of them are
/// seen at once in `area`: where the windows are to each other, all smaller
/// by the same measure, the whole in the middle. Each leaves room for its
/// title at its foot, and keeps its shape.
pub fn zoomed_out(places: &[Rect], area: Rect) -> Vec<Rect> {
    use crate::expose::{PICTURE_LARGEST, PICTURE_TITLE};
    let (Some(left), Some(top), Some(right), Some(bottom)) = (
        places.iter().map(|place| place.x).min(),
        places.iter().map(|place| place.y).min(),
        places.iter().map(|place| place.x + place.width).max(),
        places.iter().map(|place| place.y + place.height).max(),
    ) else {
        return Vec::new();
    };
    let margin = ((area.width / 14).max(24), (area.height / 14).max(24));
    let room = (
        f64::from((area.width - 2 * margin.0).max(1)),
        f64::from((area.height - 2 * margin.1).max(1)),
    );
    let whole = (
        f64::from((right - left).max(1)),
        f64::from((bottom - top).max(1)),
    );
    let measure = (room.0 / whole.0)
        .min(room.1 / whole.1)
        .min(PICTURE_LARGEST);
    let from = (
        f64::from(area.x) + (f64::from(area.width) - whole.0 * measure) / 2.0,
        f64::from(area.y) + (f64::from(area.height) - whole.1 * measure) / 2.0,
    );
    places
        .iter()
        .map(|place| {
            let x = from.0 + f64::from(place.x - left) * measure;
            let y = from.1 + f64::from(place.y - top) * measure;
            let wide = f64::from(place.width) * measure;
            let high = f64::from(place.height) * measure;
            // (One too small for a title has none.)
            let title = f64::from(PICTURE_TITLE);
            let title = if high >= 4.0 * title { title } else { 0.0 };
            let shown = (high - title) / high.max(1.0);
            Rect::new(
                (x + wide * (1.0 - shown) / 2.0).round() as i32,
                y.round() as i32,
                ((wide * shown).round() as i32).max(1),
                ((high * shown).round() as i32).max(1),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::Padding;
    use crate::layouts::{EdgeDirection, LayoutType};
    use crate::workspace::Workspace;
    use crate::WindowHandle;
    use gevrek_model::layout::LayoutAxis;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 2000,
        height: 1000,
    };

    fn empty(whole: bool) -> Workspace {
        let mut workspace = Workspace::new(1, "space".to_string());
        workspace.set_layout(LayoutType::Space);
        workspace.padding = Padding::uniform(0);
        workspace.container_padding = Padding::uniform(0);
        workspace.scroll_whole_columns = whole;
        workspace
    }

    /// A space where so many windows opened one after the other, each with
    /// the keyboard on the one before.
    fn space(windows: isize, whole: bool) -> Workspace {
        let mut workspace = empty(whole);
        for window in 1..=windows {
            open(&mut workspace, window);
        }
        workspace
    }

    fn open(workspace: &mut Workspace, window: isize) {
        workspace.add_window(WindowHandle(window), true);
        workspace.apply_layout(AREA);
        go_to(workspace, window);
    }

    fn go_to(workspace: &mut Workspace, window: isize) {
        assert!(workspace.focus_window(WindowHandle(window)));
        workspace.apply_layout(AREA);
    }

    fn place(workspace: &Workspace, window: isize) -> Rect {
        workspace.canvas[&WindowHandle(window)]
    }

    fn rect(workspace: &Workspace, window: isize) -> Rect {
        let index = workspace.find_container(WindowHandle(window)).unwrap();
        workspace.containers.get(index).unwrap().rect
    }

    fn in_view(workspace: &Workspace) -> Vec<isize> {
        let mut shown: Vec<isize> = workspace
            .containers
            .iter()
            .filter(|container| !container.offscreen)
            .filter_map(|container| container.focused_window())
            .map(|window| window.0)
            .collect();
        shown.sort_unstable();
        shown
    }

    #[test]
    fn a_window_opens_beside_the_one_with_the_keyboard_and_no_other_moves() {
        let mut workspace = space(3, false);
        assert_eq!(place(&workspace, 1), Rect::new(0, 0, 1000, 1000));
        assert_eq!(place(&workspace, 2), Rect::new(1000, 0, 1000, 1000));
        assert_eq!(place(&workspace, 3), Rect::new(2000, 0, 1000, 1000));
        assert_eq!(in_view(&workspace), [2, 3]);
        // The room right of the second is taken: below it is as near as
        // any other.
        go_to(&mut workspace, 2);
        open(&mut workspace, 4);
        assert_eq!(place(&workspace, 4), Rect::new(1000, 1000, 1000, 1000));
        assert_eq!(place(&workspace, 2), Rect::new(1000, 0, 1000, 1000));
        // The view went down to it and not along.
        assert_eq!(workspace.camera, (1000, 1000));
        assert_eq!(rect(&workspace, 4), Rect::new(0, 0, 1000, 1000));
        assert_eq!(in_view(&workspace), [4]);
        assert!(workspace.out_of_view(WindowHandle(2)));
    }

    #[test]
    fn the_windows_stay_where_they_are_when_the_space_is_chosen() {
        let mut workspace = empty(false);
        workspace.set_layout(LayoutType::Columns);
        workspace.padding = Padding::uniform(20);
        workspace.container_padding = Padding::uniform(10);
        for window in 1..=4 {
            workspace.add_window(WindowHandle(window), true);
        }
        workspace.apply_layout(AREA);
        let before: Vec<Rect> = (1..=4).map(|window| rect(&workspace, window)).collect();
        workspace.layout = LayoutType::Space;
        workspace.apply_layout(AREA);
        let after: Vec<Rect> = (1..=4).map(|window| rect(&workspace, window)).collect();
        assert_eq!(before, after);

        // Where they all lie on one another they are laid out beside each
        // other instead.
        let mut stacked = empty(false);
        stacked.layout = LayoutType::Monocle;
        for window in 1..=3 {
            stacked.add_window(WindowHandle(window), true);
        }
        stacked.apply_layout(AREA);
        stacked.layout = LayoutType::Space;
        stacked.apply_layout(AREA);
        let places: Vec<Rect> = (1..=3).map(|window| place(&stacked, window)).collect();
        for (index, one) in places.iter().enumerate() {
            assert!(!places[..index].iter().any(|other| overlap(one, other)));
        }
    }

    #[test]
    fn a_window_has_its_place_again_when_it_comes_back() {
        let mut workspace = space(3, false);
        let was = place(&workspace, 2);
        workspace.remove_window(WindowHandle(2));
        workspace.apply_layout(AREA);
        // What opens meanwhile is not put in its room.
        go_to(&mut workspace, 1);
        open(&mut workspace, 4);
        assert!(!overlap(&place(&workspace, 4), &was));
        open(&mut workspace, 2);
        assert_eq!(place(&workspace, 2), was);
        // And after another layout.
        let places = workspace.canvas.clone();
        workspace.layout = LayoutType::Grid;
        workspace.apply_layout(AREA);
        assert!(in_view(&workspace).len() == 4);
        workspace.layout = LayoutType::Space;
        workspace.apply_layout(AREA);
        assert_eq!(workspace.canvas, places);
    }

    #[test]
    fn where_windows_cannot_be_cut_off_only_whole_ones_are_shown() {
        let mut workspace = space(3, true);
        assert_eq!(in_view(&workspace), [2, 3]);
        // The first made narrower, and the view on it: the second is
        // wholly in view beside it, the third only in part and hidden,
        // waiting inside the display at the edge it comes in by.
        go_to(&mut workspace, 1);
        let first = workspace.find_container(WindowHandle(1)).unwrap();
        assert!(workspace.resize_container_edge(first, EdgeDirection::Right, -400, AREA));
        workspace.moved_on_canvas(
            WindowHandle(2),
            Rect::new(1000, 0, 1000, 1000),
            Rect::new(600, 0, 1000, 1000),
            AREA,
        );
        workspace.moved_on_canvas(
            WindowHandle(3),
            Rect::new(0, 0, 1000, 1000),
            Rect::new(-400, 0, 1000, 1000),
            AREA,
        );
        workspace.apply_layout(AREA);
        assert_eq!(in_view(&workspace), [1, 2]);
        assert_eq!(place(&workspace, 3).x, 1600);
        assert_eq!(rect(&workspace, 3), Rect::new(1000, 0, 1000, 1000));
        // Where they can be cut off it is shown in part.
        workspace.scroll_whole_columns = false;
        workspace.apply_layout(AREA);
        assert_eq!(in_view(&workspace), [1, 2, 3]);
        assert_eq!(rect(&workspace, 3), Rect::new(1600, 0, 1000, 1000));
    }

    #[test]
    fn an_edge_moves_alone_and_a_window_goes_where_it_is_dropped() {
        let mut workspace = space(2, false);
        let second = workspace.find_container(WindowHandle(2)).unwrap();
        assert!(workspace.resize_container_edge(second, EdgeDirection::Left, -200, AREA));
        assert_eq!(place(&workspace, 2), Rect::new(1200, 0, 800, 1000));
        assert!(workspace.resize_container_axis(second, LayoutAxis::Vertical, -300, AREA));
        assert_eq!(place(&workspace, 2), Rect::new(1200, 0, 800, 700));
        assert_eq!(place(&workspace, 1), Rect::new(0, 0, 1000, 1000));
        // No larger than the display, no smaller than a tile is made.
        assert!(workspace.resize_container_axis(second, LayoutAxis::Vertical, 9000, AREA));
        assert_eq!(place(&workspace, 2).height, 1000);
        assert!(!workspace.resize_container_axis(second, LayoutAxis::Vertical, 10, AREA));
        assert!(workspace.resize_container_edge(second, EdgeDirection::Left, -9000, AREA));
        assert_eq!(
            place(&workspace, 2),
            Rect::new(2000 - SMALLEST_TILE, 0, SMALLEST_TILE, 1000)
        );

        // Dropped half below the display: it has that place, and the view
        // goes after it.
        let from = rect(&workspace, 1);
        let to = Rect::new(from.x + 50, from.y + 500, from.width, from.height);
        workspace.focus_window(WindowHandle(1));
        assert!(workspace.moved_on_canvas(WindowHandle(1), from, to, AREA));
        workspace.apply_layout(AREA);
        assert_eq!(place(&workspace, 1), Rect::new(50, 500, 1000, 1000));
        assert_eq!(workspace.camera, (0, 500));
        // Locked, it can be moved and not resized.
        workspace.layout_locked = true;
        let wider = Rect::new(to.x, to.y, to.width + 100, to.height);
        assert!(!workspace.moved_on_canvas(WindowHandle(1), to, wider, AREA));
    }

    #[test]
    fn the_view_can_be_moved_by_itself_and_follows_the_keyboard_again() {
        let mut workspace = space(3, false);
        assert_eq!(workspace.camera, (1000, 0));
        assert!(workspace.scroll_view(-300, AREA));
        workspace.apply_layout(AREA);
        assert_eq!(workspace.camera, (700, 0));
        assert_eq!(in_view(&workspace), [1, 2, 3]);
        // As far as the windows go; the keyboard goes to one in view.
        assert!(workspace.scroll_view(-5000, AREA));
        workspace.apply_layout(AREA);
        assert_eq!(workspace.camera, (0, 0));
        assert_ne!(workspace.focused_window(), Some(WindowHandle(3)));
        assert!(!workspace.scroll_view(-10, AREA));
        go_to(&mut workspace, 3);
        assert_eq!(workspace.camera, (1000, 0));
        // Not where only whole windows are shown.
        assert!(!space(3, true).scroll_view(-300, AREA));
    }

    #[test]
    fn two_windows_trade_places_and_a_window_that_leaves_a_group_gets_its_own() {
        let mut workspace = space(3, false);
        let (one, three) = (place(&workspace, 1), place(&workspace, 3));
        workspace.trade_places(0, 2);
        assert_eq!((place(&workspace, 1), place(&workspace, 3)), (three, one));

        // The third goes into the second's group: it is where the group is.
        workspace.remove_window(WindowHandle(3));
        let second = workspace.find_container(WindowHandle(2)).unwrap();
        workspace
            .containers
            .get_mut(second)
            .unwrap()
            .add_window(WindowHandle(3));
        workspace.apply_layout(AREA);
        assert_eq!(place(&workspace, 3), place(&workspace, 2));
        // It leaves the group again: not on top of it.
        workspace.remove_window(WindowHandle(3));
        workspace.add_window_at(WindowHandle(3), second + 1);
        workspace.apply_layout(AREA);
        assert!(!overlap(&place(&workspace, 3), &place(&workspace, 2)));
    }

    #[test]
    fn from_far_away_every_window_is_where_it_is_on_the_canvas() {
        let mut workspace = space(3, true);
        go_to(&mut workspace, 2);
        open(&mut workspace, 4);
        let seen = workspace.zoomed_out(AREA, &[]);
        assert_eq!(seen.len(), 4);
        let of = |window: isize| {
            *seen
                .iter()
                .find(|one| one.window == WindowHandle(window))
                .unwrap()
        };
        // One, two and three in a row, four below the second.
        let places: Vec<Rect> = (1..=4).map(|window| of(window).place).collect();
        assert!(places[0].x + places[0].width <= places[1].x);
        assert!(places[1].x + places[1].width <= places[2].x);
        assert_eq!(places[0].y, places[2].y);
        assert_eq!(places[3].x, places[1].x);
        assert!(places[1].y + places[1].height <= places[3].y);
        for place in &places {
            assert!(place.x >= AREA.x && place.x + place.width <= AREA.width);
            assert!(place.y >= AREA.y && place.y + place.height <= AREA.height);
        }
        // At home each is where it would be seen were the display larger,
        // also where a hidden one waits inside it.
        assert_eq!(workspace.camera, (1000, 1000));
        assert_eq!(of(1).home, Rect::new(-1000, -1000, 1000, 1000));
        assert_eq!(of(4).home, Rect::new(0, 0, 1000, 1000));
        // Chosen, the view goes just as far as it says.
        for window in [3, 1, 4, 2] {
            let seen = workspace.zoomed_out(AREA, &[]);
            let told = seen
                .iter()
                .find(|one| one.window == WindowHandle(window))
                .unwrap();
            let before = workspace.camera;
            go_to(&mut workspace, window);
            assert_eq!(
                workspace.camera,
                (before.0 + told.view_moves.0, before.1 + told.view_moves.1)
            );
            assert_eq!(
                rect(&workspace, window),
                Rect::new(
                    told.home.x - told.view_moves.0,
                    told.home.y - told.view_moves.1,
                    told.home.width,
                    told.home.height
                )
            );
        }
        // One that floats is shown over the part that is in view.
        let floats = Rect::new(100, 100, 300, 200);
        let seen = workspace.zoomed_out(AREA, &[(WindowHandle(9), floats)]);
        let last = seen.last().unwrap();
        assert_eq!((last.window, last.home), (WindowHandle(9), floats));
        assert!(!last.on_canvas && last.view_moves == (0, 0));
    }

    #[test]
    fn the_view_is_turned_and_mirrored_by_nothing() {
        let mut workspace = space(2, false);
        let before = (rect(&workspace, 1), rect(&workspace, 2));
        workspace.layout_rotation = 1;
        workspace.layout_flip_horizontal = true;
        workspace.apply_layout(AREA);
        assert_eq!((rect(&workspace, 1), rect(&workspace, 2)), before);
        let first = workspace.find_container(WindowHandle(1)).unwrap();
        assert!(workspace.resize_container_edge(first, EdgeDirection::Right, -100, AREA));
        assert_eq!(place(&workspace, 1).width, 900);
    }
}
