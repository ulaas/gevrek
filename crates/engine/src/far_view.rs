//! A space seen from far away (`layouts::space`): every window of the
//! canvas as a picture where it stands, and what a hand does to them there.
//!
//! The desktop shows the pictures and hears the mouse and the keys; what
//! they come to is worked out here, the same on every desktop:
//!
//! - a picture that is pressed and let go of is chosen;
//! - one that is dragged takes its window along on the canvas;
//! - the ground that is dragged moves the whole;
//! - the wheel goes nearer and further, around the pointer; near enough,
//!   the display is there, at full size.
//!
//! What was moved is told to the engine when it is let go of or when the
//! overview is over, whichever the desktop finds easier (`CanvasChange`).

use crate::container::Rect;
use crate::expose::{PICTURE_LARGEST, PICTURE_TITLE};
use crate::layouts::space;
use crate::WindowHandle;

/// So far (in pixels) a press may stray and still be a press.
const STRAYS: i32 = 6;
/// Nearer than this is full size: the overview is over, and the view is
/// where one looked.
const NEAR_ENOUGH: f64 = 0.9;
/// How much nearer one step of the wheel goes.
const STEP: f64 = 1.15;

/// What a hand did to a canvas from far away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CanvasChange {
    /// The window has this place on its canvas.
    Placed { window: WindowHandle, place: Rect },
    /// The view of the canvas this window is on is here.
    Viewed {
        window: WindowHandle,
        camera: (i32, i32),
    },
    /// The window, which floats, is here on its display.
    Floated { window: WindowHandle, rect: Rect },
    /// A space that stays far away was left for this window: it is seen at
    /// full size from now on.
    Near { window: WindowHandle },
}

/// How a space that stays far away is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaves {
    /// It is not to be seen any more: the keyboard stays where it is.
    Away,
    /// For the window that is pointed at.
    ForThePointed,
    /// For this window.
    For(WindowHandle),
}

/// A window as it stands there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Standing {
    pub window: WindowHandle,
    /// Where it is at full size, seen from where the view is: beyond the
    /// display for one that is out of view.
    pub home: Rect,
    /// Its place on the canvas.
    pub place: Rect,
    /// It stands on the canvas. One that floats stays where it is on the
    /// display when the view moves, unless it was dragged here.
    pub on_canvas: bool,
    /// It has the keyboard, on its workspace.
    pub focused: bool,
}

/// Where a window's picture is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    pub window: WindowHandle,
    pub rect: Rect,
    /// There is room for its title under it.
    pub titled: bool,
}

/// What a press came to when it was let go of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetGo {
    /// This window was chosen.
    Chosen(WindowHandle),
    /// The ground was pressed.
    Ground,
    /// Something was dragged: a window, now standing elsewhere, or (none)
    /// the whole.
    Dragged(Option<WindowHandle>),
}

/// How the whole is after it was made nearer or further.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoomed {
    Same,
    Changed,
    /// Full size: the view is to be here, and this window, which is in
    /// view there, has the keyboard.
    There {
        camera: (i32, i32),
        window: WindowHandle,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    from: (i32, i32),
    /// The window pressed, and where it stood.
    window: Option<(WindowHandle, Rect)>,
    corner: (f64, f64),
    strayed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FarView {
    /// The part of the display it is in.
    pub area: Rect,
    /// What the gaps around leave of it at full size.
    room: Rect,
    camera: (i32, i32),
    /// The view was moved by hand and stays although the keyboard's window
    /// is not wholly in it.
    held: bool,
    /// Only what is wholly in view is shown at full size.
    whole: bool,
    /// The one on top last.
    windows: Vec<Standing>,
    /// The places as they were.
    before: Vec<(WindowHandle, Rect)>,
    /// How large a pixel of the canvas is here.
    measure: f64,
    /// What of the canvas is at the top left corner of the area.
    corner: (f64, f64),
    /// As far away as one can go.
    furthest: f64,
    press: Option<Press>,
    /// How near (as seen here) the edges of a dragged window meet another's.
    snap: i32,
}

impl FarView {
    /// All of these windows, seen in `area`. `None` where there is none.
    pub fn new(
        area: Rect,
        room: Rect,
        camera: (i32, i32),
        held: bool,
        whole: bool,
        windows: Vec<Standing>,
    ) -> Option<Self> {
        if windows.is_empty() {
            return None;
        }
        let mut far = Self {
            area,
            room,
            camera,
            held,
            whole,
            before: windows.iter().map(|one| (one.window, one.place)).collect(),
            windows,
            measure: 1.0,
            corner: (0.0, 0.0),
            furthest: 0.0,
            press: None,
            snap: 0,
        };
        far.fit();
        far.furthest = far.measure / 2.0;
        Some(far)
    }

    /// The edges of a window that is dragged meet another's from so many
    /// pixels away, as seen here.
    pub fn snapping(mut self, snap: i32) -> Self {
        self.snap = snap;
        self
    }

    /// The windows in even rows (`space::tidied`), and all of them in view.
    /// Returns whether the pictures are elsewhere.
    pub fn tidy(&mut self) -> bool {
        if self.press.is_some() {
            return false;
        }
        let places: Vec<Rect> = self
            .windows
            .iter()
            .filter(|one| one.on_canvas)
            .map(|one| one.place)
            .collect();
        let tidy = space::tidied(&places);
        let mut moved = tidy != places;
        for (one, place) in self
            .windows
            .iter_mut()
            .filter(|one| one.on_canvas)
            .zip(tidy)
        {
            one.place = place;
        }
        moved |= self.fit();
        moved
    }

    pub fn windows(&self) -> &[Standing] {
        &self.windows
    }

    /// Where the view was when one went far away.
    pub fn camera(&self) -> (i32, i32) {
        self.camera
    }

    /// Only these windows have a picture.
    pub fn keep(&mut self, has: impl Fn(WindowHandle) -> bool) {
        self.windows.retain(|one| has(one.window));
    }

    /// The order the windows lie on one another in, the top one last.
    pub fn in_order(&mut self, order: impl Fn(WindowHandle) -> usize) {
        self.windows.sort_by_key(|one| order(one.window));
    }

    /// As near as shows all of them, the whole in the middle.
    pub fn fit(&mut self) -> bool {
        let Some((left, top, right, bottom)) = self.ends() else {
            return false;
        };
        let margin = (
            (self.area.width / 14).max(24),
            (self.area.height / 14).max(24),
        );
        let room = (
            f64::from((self.area.width - 2 * margin.0).max(1)),
            f64::from((self.area.height - 2 * margin.1).max(1)),
        );
        let whole = ((right - left).max(1.0), (bottom - top).max(1.0));
        let measure = (room.0 / whole.0)
            .min(room.1 / whole.1)
            .min(PICTURE_LARGEST);
        let corner = (
            left - (f64::from(self.area.width) / measure - whole.0) / 2.0,
            top - (f64::from(self.area.height) / measure - whole.1) / 2.0,
        );
        let changed = (measure, corner) != (self.measure, self.corner);
        (self.measure, self.corner) = (measure, corner);
        changed
    }

    /// How far the windows go: left, top, right, bottom.
    fn ends(&self) -> Option<(f64, f64, f64, f64)> {
        let places = || self.windows.iter().map(|one| one.place);
        Some((
            f64::from(places().map(|place| place.x).min()?),
            f64::from(places().map(|place| place.y).min()?),
            f64::from(places().map(|place| place.x + place.width).max()?),
            f64::from(places().map(|place| place.y + place.height).max()?),
        ))
    }

    /// The pictures, the one on top last. Each leaves room for its title
    /// at its foot, and keeps its window's shape.
    pub fn pictures(&self) -> Vec<Picture> {
        self.windows
            .iter()
            .map(|one| self.picture(one.window, &one.place))
            .collect()
    }

    fn picture(&self, window: WindowHandle, place: &Rect) -> Picture {
        let x = f64::from(self.area.x) + (f64::from(place.x) - self.corner.0) * self.measure;
        let y = f64::from(self.area.y) + (f64::from(place.y) - self.corner.1) * self.measure;
        let wide = f64::from(place.width) * self.measure;
        let high = f64::from(place.height) * self.measure;
        // (One too small for a title has none.)
        let title = f64::from(PICTURE_TITLE);
        let titled = high >= 4.0 * title;
        let shown = if titled { (high - title) / high } else { 1.0 };
        Picture {
            window,
            rect: Rect::new(
                (x + wide * (1.0 - shown) / 2.0).round() as i32,
                y.round() as i32,
                ((wide * shown).round() as i32).max(1),
                ((high * shown).round() as i32).max(1),
            ),
            titled,
        }
    }

    /// The window whose picture is here, the top one.
    pub fn at(&self, (x, y): (i32, i32)) -> Option<WindowHandle> {
        self.pictures()
            .iter()
            .rev()
            .find(|picture| {
                let rect = picture.rect;
                x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
            })
            .map(|picture| picture.window)
    }

    /// The button went down here.
    pub fn press(&mut self, at: (i32, i32)) {
        let window = self.at(at).and_then(|window| {
            let one = self.windows.iter().find(|one| one.window == window)?;
            Some((window, one.place))
        });
        self.press = Some(Press {
            from: at,
            window,
            corner: self.corner,
            strayed: false,
        });
    }

    /// Whether something is held.
    pub fn is_pressed(&self) -> bool {
        self.press.is_some()
    }

    /// The window that is being dragged.
    pub fn dragged(&self) -> Option<WindowHandle> {
        let press = self.press.filter(|press| press.strayed)?;
        let (window, _) = press.window?;
        self.windows
            .iter()
            .any(|one| one.window == window)
            .then_some(window)
    }

    /// The pointer is here, the button down. Returns whether the pictures
    /// are elsewhere.
    pub fn drag(&mut self, at: (i32, i32)) -> bool {
        let Some(press) = self.press.as_mut() else {
            return false;
        };
        let by = (at.0 - press.from.0, at.1 - press.from.1);
        if !press.strayed && by.0.abs().max(by.1.abs()) < STRAYS {
            return false;
        }
        press.strayed = true;
        let press = *press;
        let by = (
            f64::from(by.0) / self.measure,
            f64::from(by.1) / self.measure,
        );
        let Some((window, stood)) = press.window else {
            self.corner = (press.corner.0 - by.0, press.corner.1 - by.1);
            self.keep_some_in_sight();
            return true;
        };
        let Some(index) = self.windows.iter().position(|one| one.window == window) else {
            return false;
        };
        // (On top of the others while it is dragged, and after.)
        let mut one = self.windows.remove(index);
        let others: Vec<Rect> = self
            .windows
            .iter()
            .filter(|other| other.on_canvas)
            .map(|other| other.place)
            .collect();
        let to = Rect::new(
            (f64::from(stood.x) + by.0).round() as i32,
            (f64::from(stood.y) + by.1).round() as i32,
            stood.width,
            stood.height,
        );
        let reach = (f64::from(self.snap) / self.measure).round() as i32;
        // (One that floats can be larger than the room, and stays so.)
        let largest = if one.on_canvas {
            (self.room.width.max(1), self.room.height.max(1))
        } else {
            (stood.width, stood.height)
        };
        one.place = space::kept_to(space::caught(&stood, to, &others, reach), largest);
        self.windows.push(one);
        true
    }

    /// Nearer (or further) by a key: around this window's picture, or the
    /// middle.
    pub fn zoom_by_key(&mut self, window: Option<WindowHandle>, steps: f64) -> Zoomed {
        let middle = |rect: Rect| (rect.x + rect.width / 2, rect.y + rect.height / 2);
        let at = window
            .and_then(|window| self.windows.iter().find(|one| one.window == window))
            .map(|one| middle(self.picture(one.window, &one.place).rect))
            .unwrap_or(middle(self.area));
        self.zoom(at, steps)
    }

    /// The button came up. `None` where it had not gone down here.
    pub fn let_go(&mut self) -> Option<LetGo> {
        let dragged = self.dragged();
        let press = self.press.take()?;
        Some(match press.window {
            _ if press.strayed => LetGo::Dragged(dragged),
            Some((window, _)) => LetGo::Chosen(window),
            None => LetGo::Ground,
        })
    }

    /// Nearer (or further: a negative number) by so many steps, what is
    /// under the pointer staying there.
    pub fn zoom(&mut self, at: (i32, i32), steps: f64) -> Zoomed {
        if self.press.is_some() || steps == 0.0 || !steps.is_finite() {
            return Zoomed::Same;
        }
        let from = (f64::from(at.0 - self.area.x), f64::from(at.1 - self.area.y));
        let under = (
            self.corner.0 + from.0 / self.measure,
            self.corner.1 + from.1 / self.measure,
        );
        let measure = (self.measure * STEP.powf(steps)).max(self.furthest);
        if measure > NEAR_ENOUGH {
            if let Some((camera, window)) = self.there(at, under) {
                return Zoomed::There { camera, window };
            }
        }
        let measure = measure.min(NEAR_ENOUGH);
        if measure == self.measure {
            return Zoomed::Same;
        }
        self.measure = measure;
        self.corner = (under.0 - from.0 / measure, under.1 - from.1 / measure);
        self.keep_some_in_sight();
        Zoomed::Changed
    }

    /// The view at full size with `under` at the pointer, as far as a view
    /// goes, and the window in it that has the keyboard then.
    fn there(&self, at: (i32, i32), under: (f64, f64)) -> Option<((i32, i32), WindowHandle)> {
        let wanted = (
            (under.0 - f64::from(at.0 - self.room.x)).round() as i32,
            (under.1 - f64::from(at.1 - self.room.y)).round() as i32,
        );
        let on_canvas: Vec<&Standing> = self.windows.iter().filter(|one| one.on_canvas).collect();
        let places: Vec<Rect> = on_canvas.iter().map(|one| one.place).collect();
        let by = (
            wanted.0.saturating_sub(self.camera.0),
            wanted.1.saturating_sub(self.camera.1),
        );
        let size = (self.room.width.max(1), self.room.height.max(1));
        let camera = space::panned(self.camera, by, &places, size);
        // The one the pointer is on is the one that is meant.
        let pointed = places.iter().rposition(|place| {
            let along = |at: f64, start: i32, length: i32| {
                at >= f64::from(start) && at < f64::from(start + length)
            };
            along(under.0, place.x, place.width) && along(under.1, place.y, place.height)
        });
        let focused = pointed.or_else(|| on_canvas.iter().position(|one| one.focused));
        let in_view =
            space::keyboard_in_view(camera, &places, &self.area, &self.room, self.whole, focused);
        if let Some(index) = in_view {
            return Some((camera, on_canvas[index].window));
        }
        // (Between windows, or where none is wholly in view and no other
        // is shown: on to the nearest.)
        let index = pointed.or_else(|| space::nearest(camera, &places, &self.room, |_| true))?;
        let camera = space::followed(camera, &places[index], size);
        Some((camera, on_canvas[index].window))
    }

    /// Some of the windows stay in sight, however the whole is moved.
    fn keep_some_in_sight(&mut self) {
        let Some((left, top, right, bottom)) = self.ends() else {
            return;
        };
        let size = (
            f64::from(self.area.width) / self.measure,
            f64::from(self.area.height) / self.measure,
        );
        let along = |corner: f64, size: f64, start: f64, end: f64| {
            let least = (size / 5.0).min((end - start) / 2.0);
            corner.clamp(start + least - size, end - least)
        };
        self.corner = (
            along(self.corner.0, size.0, left, right),
            along(self.corner.1, size.1, top, bottom),
        );
    }

    /// The whole is moved as far as brings this window's picture in sight.
    pub fn reveal(&mut self, window: WindowHandle) -> bool {
        let Some(one) = self.windows.iter().find(|one| one.window == window) else {
            return false;
        };
        let size = (
            f64::from(self.area.width) / self.measure,
            f64::from(self.area.height) / self.measure,
        );
        let along = |corner: f64, size: f64, start: i32, length: i32| {
            let (start, length) = (f64::from(start), f64::from(length));
            if start < corner || length >= size {
                start
            } else {
                corner.max(start + length - size)
            }
        };
        let corner = (
            along(self.corner.0, size.0, one.place.x, one.place.width),
            along(self.corner.1, size.1, one.place.y, one.place.height),
        );
        let moved = corner != self.corner;
        self.corner = corner;
        moved
    }

    /// How far a window was dragged from where it stood.
    fn carried(&self, one: &Standing) -> (i32, i32) {
        let before = self.before.iter().find(|(known, _)| *known == one.window);
        before.map_or((0, 0), |(_, before)| {
            (one.place.x - before.x, one.place.y - before.y)
        })
    }

    /// The windows that stand elsewhere on the canvas than they did.
    pub fn changes(&self) -> Vec<CanvasChange> {
        self.windows
            .iter()
            .filter(|one| one.on_canvas && self.carried(one) != (0, 0))
            .map(|one| CanvasChange::Placed {
                window: one.window,
                place: one.place,
            })
            .collect()
    }

    /// As `changes`, told once: what was dragged stands where it is now.
    pub fn take_changes(&mut self) -> Vec<CanvasChange> {
        let changes = self.changes();
        for change in &changes {
            let CanvasChange::Placed { window, place } = *change else {
                continue;
            };
            let before = self.before.iter_mut().find(|(known, _)| *known == window);
            let one = self.windows.iter_mut().find(|one| one.window == window);
            if let (Some((_, before)), Some(one)) = (before, one) {
                one.home.x += place.x - before.x;
                one.home.y += place.y - before.y;
                *before = place;
            }
        }
        changes
    }

    /// Seen from where `other` was, and the windows that float and were
    /// dragged there where they were let go of.
    pub fn seen_as(&mut self, other: &FarView) {
        if other.area == self.area {
            (self.measure, self.corner) = (other.measure, other.corner);
            self.keep_some_in_sight();
        }
        for one in self.windows.iter_mut().filter(|one| !one.on_canvas) {
            let dragged = other
                .windows
                .iter()
                .find(|known| known.window == one.window && !known.on_canvas)
                .filter(|known| other.carried(known) != (0, 0));
            if let Some(dragged) = dragged {
                one.place = dragged.place;
            }
        }
    }

    /// The windows that float and were dragged, and where each is on the
    /// display once the view is at `camera`: where it was let go of, or as
    /// near to that as the display goes.
    pub fn floated(&self, camera: (i32, i32)) -> Vec<CanvasChange> {
        self.windows
            .iter()
            .filter(|one| !one.on_canvas && self.carried(one) != (0, 0))
            .filter_map(|one| {
                Some(CanvasChange::Floated {
                    window: one.window,
                    rect: self.home(one.window, camera)?,
                })
            })
            .collect()
    }

    /// Whether a window does not stay where it is on the display: it
    /// stands on the canvas, or floats and was dragged.
    pub fn is_moving(&self, window: WindowHandle) -> bool {
        self.windows
            .iter()
            .any(|one| one.window == window && (one.on_canvas || self.carried(one) != (0, 0)))
    }

    /// Where the view is once the keyboard is with this window (`None`:
    /// with the one that has it).
    pub fn camera_for(&self, window: Option<WindowHandle>) -> (i32, i32) {
        let found = self
            .windows
            .iter()
            .filter(|one| one.on_canvas)
            .find(|one| window.map_or(one.focused, |window| one.window == window));
        match found {
            Some(one) if !(self.held && one.focused) => space::followed(
                self.camera,
                &one.place,
                (self.room.width.max(1), self.room.height.max(1)),
            ),
            _ => self.camera,
        }
    }

    /// Where a window is at full size once the view is at `camera`.
    pub fn home(&self, window: WindowHandle, camera: (i32, i32)) -> Option<Rect> {
        let one = self.windows.iter().find(|one| one.window == window)?;
        let by = self.carried(one);
        if !one.on_canvas && by == (0, 0) {
            return Some(one.home);
        }
        let mut home = Rect::new(
            one.home.x + by.0 - (camera.0 - self.camera.0),
            one.home.y + by.1 - (camera.1 - self.camera.1),
            one.home.width,
            one.home.height,
        );
        if !one.on_canvas {
            // (No view goes after one that floats: off the display it
            // would be lost.)
            let within =
                |at: i32, size: i32, start: i32, room: i32| at.min(start + room - size).max(start);
            home.x = within(home.x, home.width, self.area.x, self.area.width);
            home.y = within(home.y, home.height, self.area.y, self.area.height);
        }
        Some(home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 100,
        y: 50,
        width: 2000,
        height: 1000,
    };
    const fn window(id: isize) -> WindowHandle {
        WindowHandle(id)
    }

    /// Four windows in a row, each half as wide as the display; the view
    /// is on the first two, the keyboard with the first.
    fn far() -> FarView {
        let windows = (0..4)
            .map(|n| Standing {
                window: window(n as isize + 1),
                home: Rect::new(AREA.x + n * 1000, AREA.y, 1000, 1000),
                place: Rect::new(n * 1000, 0, 1000, 1000),
                on_canvas: true,
                focused: n == 0,
            })
            .collect();
        FarView::new(AREA, AREA, (0, 0), false, true, windows).unwrap()
    }

    fn picture(far: &FarView, id: isize) -> Rect {
        far.pictures()
            .iter()
            .find(|picture| picture.window == window(id))
            .unwrap()
            .rect
    }

    fn middle(rect: Rect) -> (i32, i32) {
        (rect.x + rect.width / 2, rect.y + rect.height / 2)
    }

    #[test]
    fn what_was_dragged_is_told_once_and_the_window_is_at_home_there() {
        let mut far = far();
        let second = middle(picture(&far, 2));
        far.press(second);
        far.drag((second.0, second.1 + 100));
        far.let_go();
        let (there, home) = (picture(&far, 2), far.home(window(2), (300, 0)));
        assert_eq!(far.take_changes().len(), 1);
        assert!(far.take_changes().is_empty());
        assert_eq!(picture(&far, 2), there);
        assert_eq!(far.home(window(2), (300, 0)), home);

        // Seen anew, it is seen from where it was.
        far.zoom(middle(there), 2.0);
        let mut anew = self::far();
        anew.seen_as(&far);
        assert_eq!(picture(&anew, 1), picture(&far, 1));
    }

    #[test]
    fn a_press_chooses_and_a_drag_takes_the_window_along() {
        let mut far = far();
        let second = middle(picture(&far, 2));
        far.press(second);
        assert!(!far.drag((second.0 + 3, second.1)), "it only strayed");
        assert_eq!(far.let_go(), Some(LetGo::Chosen(window(2))));
        assert!(far.changes().is_empty());
        assert_eq!(far.let_go(), None);

        // Dragged down by a tenth of the display.
        let before = picture(&far, 2);
        far.press(second);
        assert!(far.drag((second.0, second.1 + 100)));
        assert_eq!(far.dragged(), Some(window(2)));
        assert_eq!(far.let_go(), Some(LetGo::Dragged(Some(window(2)))));
        let now = picture(&far, 2);
        assert!((now.y - before.y - 100).abs() <= 1 && now.x == before.x);
        let down = (100.0 / far.measure).round() as i32;
        let place = Rect::new(1000, down, 1000, 1000);
        assert_eq!(
            far.changes(),
            [CanvasChange::Placed {
                window: window(2),
                place
            }]
        );
        // On top from now on, and home is as far down; no other moved.
        assert_eq!(far.pictures().last().unwrap().window, window(2));
        assert_eq!(
            far.home(window(2), (0, 0)),
            Some(Rect::new(AREA.x + 1000, AREA.y + down, 1000, 1000))
        );
        assert_eq!(
            far.home(window(3), (1000, 0)),
            Some(Rect::new(AREA.x + 1000, AREA.y, 1000, 1000))
        );
    }

    #[test]
    fn a_dragged_window_meets_its_neighbour_and_all_are_tidied() {
        let mut far = far().snapping(16);
        let second = middle(picture(&far, 2));
        // Ten pixels off its line down, and far away from it across.
        far.press(second);
        assert!(far.drag((second.0 + 60, second.1 + 10)));
        let place = far.windows().last().unwrap().place;
        assert_eq!(place.y, 0);
        assert!(place.x > 1000);
        assert!(!far.tidy(), "not while one is held");
        // Let go of half below the others and tidied: under them, in line.
        assert!(far.drag((second.0, second.1 + 260)));
        far.let_go();
        assert!(far.tidy());
        let CanvasChange::Placed { place, .. } = far.changes()[0] else {
            panic!("{:?}", far.changes());
        };
        assert_eq!((place.x % 1000, place.y % 1000), (0, 0));
        assert!(!far.tidy());
    }

    #[test]
    fn the_ground_moves_the_whole_and_some_of_it_stays_in_sight() {
        let mut far = far();
        let ground = (AREA.x + 2, AREA.y + 2);
        assert_eq!(far.at(ground), None);
        far.press(ground);
        assert_eq!(far.let_go(), Some(LetGo::Ground));
        let before: Vec<Rect> = (1..=4).map(|id| picture(&far, id)).collect();
        far.press(ground);
        assert!(far.drag((ground.0 + 40, ground.1 + 30)));
        for (at, was) in before.iter().enumerate() {
            let now = picture(&far, at as isize + 1);
            assert!((now.x - was.x - 40).abs() <= 1 && (now.y - was.y - 30).abs() <= 1);
        }
        assert_eq!(far.dragged(), None);
        assert!(far.drag((ground.0 + 90_000, ground.1 - 90_000)));
        assert_eq!(far.let_go(), Some(LetGo::Dragged(None)));
        let in_sight = (1..=4).any(|id| space::overlap(&picture(&far, id), &AREA));
        assert!(in_sight);
        assert!(far.changes().is_empty());
        assert!(far.fit());
        assert_eq!(picture(&far, 1), before[0]);
    }

    #[test]
    fn the_wheel_goes_nearer_around_the_pointer_until_it_is_there() {
        let mut far = far();
        let third = middle(picture(&far, 3));
        assert_eq!(far.zoom(third, 1.0), Zoomed::Changed);
        assert_eq!(far.at(third), Some(window(3)));
        let mut end = Zoomed::Changed;
        for _ in 0..40 {
            end = far.zoom(third, 1.0);
            if end != Zoomed::Changed {
                break;
            }
        }
        // The view is on the third, and it has the keyboard: the first,
        // which had it, is not in view there.
        let Zoomed::There { camera, window: on } = end else {
            panic!("{end:?}");
        };
        assert_eq!(on, window(3));
        let home = far.home(window(3), camera).unwrap();
        assert!(home.x >= AREA.x && home.x + home.width <= AREA.x + AREA.width);

        // Further away than all of them and no further.
        for _ in 0..60 {
            far.zoom(third, -1.0);
        }
        assert_eq!(far.zoom(third, -1.0), Zoomed::Same);
        assert!(far.measure >= far.furthest);
        assert!((1..=4).any(|id| space::overlap(&picture(&far, id), &AREA)));
    }

    #[test]
    fn where_no_window_is_whole_the_view_goes_on_to_the_nearest() {
        // Two windows further apart than the display is wide, and the
        // wheel turned over the ground between them.
        let windows: Vec<Standing> = [0, 3000]
            .iter()
            .enumerate()
            .map(|(n, x)| Standing {
                window: window(n as isize + 1),
                home: Rect::new(AREA.x + x, AREA.y, 1000, 1000),
                place: Rect::new(*x, 0, 1000, 1000),
                on_canvas: true,
                focused: n == 0,
            })
            .collect();
        let mut far = FarView::new(AREA, AREA, (0, 0), false, true, windows).unwrap();
        let between = (middle(AREA).0 + 20, middle(AREA).1);
        assert_eq!(far.at(between), None);
        let end = (0..40)
            .map(|_| far.zoom(between, 1.0))
            .find(|end| *end != Zoomed::Changed);
        let Some(Zoomed::There { camera, window: on }) = end else {
            panic!("{end:?}");
        };
        assert_eq!(on, window(2));
        assert_eq!(camera, (2000, 0));
    }

    #[test]
    fn a_window_out_of_sight_is_brought_in_by_the_keys() {
        let mut far = far();
        let first = middle(picture(&far, 1));
        for _ in 0..3 {
            far.zoom(first, 1.0);
        }
        while picture(&far, 4).x < AREA.x + AREA.width {
            assert_eq!(far.zoom(first, 0.5), Zoomed::Changed);
        }
        assert!(far.reveal(window(4)));
        let shown = picture(&far, 4);
        assert!(shown.x >= AREA.x && shown.x + shown.width <= AREA.x + AREA.width);
        assert!(!far.reveal(window(4)));
    }

    #[test]
    fn one_that_floats_is_dragged_and_stays_on_the_display() {
        let mut windows = far().windows().to_vec();
        windows.push(Standing {
            window: window(9),
            home: Rect::new(300, 200, 400, 300),
            place: Rect::new(200, 150, 400, 300),
            on_canvas: false,
            focused: false,
        });
        let mut far = FarView::new(AREA, AREA, (0, 0), false, true, windows).unwrap();
        let at = middle(picture(&far, 9));
        assert_eq!(far.at(at), Some(window(9)));
        assert!(!far.is_moving(window(9)));
        assert_eq!(
            far.home(window(9), (2000, 0)),
            Some(Rect::new(300, 200, 400, 300))
        );
        far.press(at);
        assert!(far.drag((at.0 + 300, at.1)));
        assert_eq!(far.dragged(), Some(window(9)));
        assert_eq!(far.let_go(), Some(LetGo::Dragged(Some(window(9)))));
        // It is none of the canvas's, and keeps its size.
        assert!(far.changes().is_empty() && far.is_moving(window(9)));
        let right = (300.0 / far.measure).round() as i32;
        let floated = |camera| {
            let [CanvasChange::Floated { window: one, rect }] = far.floated(camera)[..] else {
                panic!("{:?}", far.floated(camera));
            };
            assert_eq!((one, rect.width, rect.height), (window(9), 400, 300));
            (rect.x, rect.y)
        };
        // Where it was let go of, seen from where the view is then; beyond
        // the display it is at its edge.
        assert_eq!(floated((500, 0)), (300 + right - 500, 200));
        assert_eq!(floated((-5000, 0)), (AREA.x + AREA.width - 400, 200));
        assert_eq!(floated((5000, 0)), (AREA.x, 200));
        // The view does not go to it: it is in view wherever that is.
        assert_eq!(far.camera_for(Some(window(9))), (0, 0));
        assert_eq!(far.camera_for(Some(window(4))), (2000, 0));
    }
}
