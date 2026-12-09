//! Where a surface goes on a display, worked out without asking the
//! system: the rectangle a [`Place`] means, the strip an edge panel keeps
//! free, where a popup finds room, and the names windows and displays go
//! by. The hosts of the systems where the shell is a guest (Windows,
//! macOS) share it: Windows measures in the pixels of the screen, macOS in
//! points.

use crate::{Edge, Keyboard, Level, Place};

/// A rectangle on the desktop, in the pixels of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }

    pub fn holds(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// Whether a press on one of the shell's own surfaces leaves the menus
/// that are open: where it is on a menu itself (one opened from it stays
/// too), or on the place a menu was opened from, whose button puts its
/// menu away itself. Anywhere else (the panel beside it, another panel,
/// the desktop) it closes them, as a press on another program does.
pub fn press_keeps_menus(
    on_a_menu: bool,
    opened_from: impl IntoIterator<Item = Area>,
    x: i32,
    y: i32,
) -> bool {
    on_a_menu || opened_from.into_iter().any(|place| place.holds(x, y))
}

/// How far in from each edge of a room (top, right, bottom, left) a
/// surface keeps, to stay clear of the shell's panels there: as far as
/// each says, unless what is left between two opposite edges would be
/// less than `least` (its width, its height); then it keeps clear of
/// neither of the two, and lies over them, there being no other way.
pub fn clear_insets(room: (i32, i32), wanted: [i32; 4], least: (i32, i32)) -> [i32; 4] {
    let [top, right, bottom, left] = wanted.map(|inset| inset.max(0));
    let (width, height) = room;
    let (top, bottom) = if height - top - bottom >= least.1 {
        (top, bottom)
    } else {
        (0, 0)
    };
    let (right, left) = if width - left - right >= least.0 {
        (right, left)
    } else {
        (0, 0)
    };
    [top, right, bottom, left]
}

/// How far in from each edge of `room` (top, right, bottom, left) the
/// panels at its edges reach, by their edges and rectangles.
pub fn panels_reach(room: Area, panels: impl IntoIterator<Item = (Edge, Area)>) -> [i32; 4] {
    let mut reach = [0; 4];
    for (edge, panel) in panels {
        // (Only one that lies in the room: on its display.)
        if shared(room, panel) <= 0 {
            continue;
        }
        let (at, deep) = match edge {
            Edge::Top => (0, panel.bottom() - room.y),
            Edge::Right => (1, room.right() - panel.x),
            Edge::Bottom => (2, room.bottom() - panel.y),
            Edge::Left => (3, panel.right() - room.x),
            _ => continue,
        };
        reach[at] = reach[at].max(deep);
    }
    reach
}

/// A room made smaller by insets (top, right, bottom, left).
pub fn inset(room: Area, insets: [i32; 4]) -> Area {
    let [top, right, bottom, left] = insets;
    Area {
        x: room.x + left,
        y: room.y + top,
        width: (room.width - left - right).max(1),
        height: (room.height - top - bottom).max(1),
    }
}

/// How much of one rectangle lies in another, in pixels.
pub fn shared(one: Area, other: Area) -> i64 {
    let width = one.right().min(other.right()) - one.x.max(other.x);
    let height = one.bottom().min(other.bottom()) - one.y.max(other.y);
    if width <= 0 || height <= 0 {
        0
    } else {
        i64::from(width) * i64::from(height)
    }
}

/// The display a rectangle is on: the one that holds most of it (the
/// first of equals), by its place in `displays`; `None` when no display
/// holds any of it.
pub fn display_holding(area: Area, displays: &[Area]) -> Option<usize> {
    let mut best: Option<(usize, i64)> = None;
    for (index, display) in displays.iter().enumerate() {
        let held = shared(area, *display);
        if held > 0 && best.is_none_or(|(_, most)| held > most) {
            best = Some((index, held));
        }
    }
    best.map(|(index, _)| index)
}

/// A length in logical pixels as pixels of a display with this scale.
pub fn pixels(logical: i32, scale: f32) -> i32 {
    (logical as f32 * scale).round() as i32
}

/// The rectangle of a surface within the room a display has for it.
/// A length of 0 is all the room there is; a surface never leaves it.
pub fn placed(place: &Place, within: Area, scale: f32) -> Area {
    let margin = pixels(place.margin, scale);
    let room = Area {
        x: within.x + margin,
        y: within.y + margin,
        width: (within.width - 2 * margin).max(1),
        height: (within.height - 2 * margin).max(1),
    };
    let length = |logical: u32, all: i32| {
        if logical == 0 {
            all
        } else {
            pixels(logical as i32, scale).clamp(1, all)
        }
    };
    let (width, height) = if place.edge == Edge::Fill {
        (room.width, room.height)
    } else {
        (
            length(place.width, room.width),
            length(place.height, room.height),
        )
    };
    let left = room.x;
    let right = room.right() - width;
    let across = room.x + (room.width - width) / 2;
    let top = room.y;
    let bottom = room.bottom() - height;
    let middle = room.y + (room.height - height) / 2;
    let (x, y) = match place.edge {
        Edge::Top => (across, top),
        Edge::Bottom => (across, bottom),
        Edge::Left => (left, middle),
        Edge::Right => (right, middle),
        Edge::TopLeft | Edge::Fill => (left, top),
        Edge::TopRight => (right, top),
        Edge::BottomLeft => (left, bottom),
        Edge::BottomRight => (right, bottom),
        Edge::Centre => (across, middle),
    };
    Area {
        x,
        y,
        width,
        height,
    }
}

/// The side of a display an application bar (Windows' name for a window
/// that others keep clear of) is fixed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    /// The number Windows knows the side by (`ABE_LEFT` and the others).
    pub fn number(self) -> u32 {
        match self {
            Side::Left => 0,
            Side::Top => 1,
            Side::Right => 2,
            Side::Bottom => 3,
        }
    }
}

/// The side a surface keeps free, if it keeps any: only a surface along
/// one whole edge can, as on Linux.
pub fn reserving_side(place: &Place) -> Option<Side> {
    if !place.reserve {
        return None;
    }
    match place.edge {
        Edge::Top => Some(Side::Top),
        Edge::Bottom => Some(Side::Bottom),
        Edge::Left => Some(Side::Left),
        Edge::Right => Some(Side::Right),
        _ => None,
    }
}

/// How deep the strip is that windows keep clear of: the surface and
/// the gap between it and the screen's edge.
pub fn reserved_depth(place: &Place, side: Side, scale: f32) -> i32 {
    let surface = match side {
        Side::Top | Side::Bottom => place.height,
        Side::Left | Side::Right => place.width,
    };
    (pixels(surface as i32, scale) + pixels(place.margin, scale)).max(1)
}

/// The strip along a side of a display, `depth` deep: what is asked of
/// Windows first.
pub fn strip(side: Side, display: Area, depth: i32) -> Area {
    match side {
        Side::Top => Area::new(display.x, display.y, display.width, depth),
        Side::Bottom => Area::new(display.x, display.bottom() - depth, display.width, depth),
        Side::Left => Area::new(display.x, display.y, depth, display.height),
        Side::Right => Area::new(display.right() - depth, display.y, depth, display.height),
    }
}

/// Windows answers the first question with a rectangle moved clear of the
/// bars already there, which may have lost its depth on the way: this is
/// the strip of the right depth at the edge Windows left it at.
pub fn settled(side: Side, answered: Area, depth: i32) -> Area {
    match side {
        Side::Top => Area::new(answered.x, answered.y, answered.width, depth),
        Side::Bottom => Area::new(answered.x, answered.bottom() - depth, answered.width, depth),
        Side::Left => Area::new(answered.x, answered.y, depth, answered.height),
        Side::Right => Area::new(answered.right() - depth, answered.y, depth, answered.height),
    }
}

/// The rectangle of a surface in the strip kept clear for it: the margin
/// is at the screen's edge and at the strip's ends, and windows begin
/// where the surface ends.
pub fn placed_in_strip(place: &Place, side: Side, kept: Area, scale: f32) -> Area {
    // The room a strip gives has no margin at its inner side: it is
    // made that much deeper for the reckoning.
    let margin = pixels(place.margin, scale);
    let room = match side {
        Side::Top => Area::new(kept.x, kept.y, kept.width, kept.height + margin),
        Side::Bottom => Area::new(kept.x, kept.y - margin, kept.width, kept.height + margin),
        Side::Left => Area::new(kept.x, kept.y, kept.width + margin, kept.height),
        Side::Right => Area::new(kept.x - margin, kept.y, kept.width + margin, kept.height),
    };
    placed(place, room, scale)
}

/// A surface's rectangle made deeper by its overhang (`Place::overhang`)
/// on its side away from its edge: the room it keeps is `area`, what it
/// draws on is this.
pub fn with_overhang(place: &Place, area: Area, scale: f32) -> Area {
    let more = pixels(place.overhang as i32, scale);
    if more <= 0 {
        return area;
    }
    match place.edge {
        Edge::Top => Area::new(area.x, area.y, area.width, area.height + more),
        Edge::Bottom => Area::new(area.x, area.y - more, area.width, area.height + more),
        Edge::Left => Area::new(area.x, area.y, area.width + more, area.height),
        Edge::Right => Area::new(area.x - more, area.y, area.width + more, area.height),
        _ => area,
    }
}

/// The rectangle a surface keeps, without its overhang.
pub fn without_overhang(place: &Place, area: Area, scale: f32) -> Area {
    let more = pixels(place.overhang as i32, scale);
    if more <= 0 {
        return area;
    }
    match place.edge {
        Edge::Top => Area::new(area.x, area.y, area.width, (area.height - more).max(1)),
        Edge::Bottom => Area::new(
            area.x,
            area.y + more,
            area.width,
            (area.height - more).max(1),
        ),
        Edge::Left => Area::new(area.x, area.y, (area.width - more).max(1), area.height),
        Edge::Right => Area::new(
            area.x + more,
            area.y,
            (area.width - more).max(1),
            area.height,
        ),
        _ => area,
    }
}

/// Whether a press at a point of a surface (in its points) is one it
/// takes: no parts said, all of it; else one of the parts.
pub fn reaches(parts: Option<&[egui::Rect]>, at: egui::Pos2) -> bool {
    parts.is_none_or(|parts| parts.iter().any(|part| part.contains(at)))
}

/// Where a popup goes: below the rectangle it belongs to, their left
/// edges in line; above it where it would leave the display below, and
/// slid along where it would leave it at a side. As the Linux host asks
/// of the compositor.
pub fn popup_at(anchor: Area, size: (i32, i32), display: Area, gap: i32) -> Area {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let below = anchor.bottom() + gap;
    let above = anchor.y - gap - height;
    let y = if below + height <= display.bottom() || above < display.y {
        below
    } else {
        above
    };
    let x = anchor.x.min(display.right() - width).max(display.x);
    Area {
        x,
        y,
        width,
        height,
    }
}

/// Where a hint beside a panel that goes down a side lies: to the right
/// of the rectangle it is about, their middles in line; to its left where
/// it would leave the display at the right, and slid along where it would
/// leave it above or below.
pub fn beside(anchor: Area, size: (i32, i32), display: Area, gap: i32) -> Area {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let right = anchor.right() + gap;
    let left = anchor.x - gap - width;
    let x = if right + width <= display.right() || left < display.x {
        right
    } else {
        left
    };
    let y = (anchor.y + (anchor.height - height) / 2)
        .min(display.bottom() - height)
        .max(display.y);
    Area {
        x,
        y,
        width,
        height,
    }
}

/// Where a menu goes that opens from a line of another: to the right of
/// the line, their tops in line; to its left where it would leave the
/// display at the right, and slid up where it would leave it below. `gap`
/// is the room between the two (less than nothing: over each other by
/// that much).
pub fn beside_line(anchor: Area, size: (i32, i32), display: Area, gap: i32) -> Area {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let right = anchor.right() + gap;
    let left = anchor.x - gap - width;
    let x = if right + width <= display.right() || left < display.x {
        right.min(display.right() - width).max(display.x)
    } else {
        left
    };
    let y = anchor.y.min(display.bottom() - height).max(display.y);
    Area {
        x,
        y,
        width,
        height,
    }
}

/// Where a window stands among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Below every window.
    Bottom,
    /// Above every window that is not itself kept above.
    Topmost,
}

/// Where a surface of this level stands. `covered`: a window fills its
/// display (a film, a game), which a bar steps down for; what is meant
/// to lie over everything does not.
pub fn order_of(level: Level, covered: bool) -> Order {
    match level {
        Level::Background | Level::Below => Order::Bottom,
        Level::Above if covered => Order::Bottom,
        Level::Above | Level::Overlay | Level::Marks => Order::Topmost,
    }
}

/// Whether a window of this class and at this place covers a display, so
/// that a bar steps down for it: a window of a program that fills the
/// whole display. Not the desktop, which always does, and nothing of
/// gevrek's own (the surface the zones of the desktop are drawn on fills
/// its display too).
pub fn covers_display(class: &str, window: Area, display: Area) -> bool {
    let own_or_desktop = class.starts_with("Gevrek") || matches!(class, "Progman" | "WorkerW");
    !own_or_desktop
        && window.x <= display.x
        && window.y <= display.y
        && window.right() >= display.right()
        && window.bottom() >= display.bottom()
}

/// Whether a window of this level keeps itself below the others,
/// whatever tries to raise it (a click, another program).
pub fn stays_below(level: Level) -> bool {
    order_of(level, false) == Order::Bottom
}

/// Whether an open surface can go from one level to another. Marks are
/// made as a window of another kind (the pointer goes through it), which
/// a window does not become while it is shown: a surface is marks from
/// the start or never.
pub fn can_change_level(from: Level, to: Level) -> bool {
    from == to || (from != Level::Marks && to != Level::Marks)
}

/// Whether a press on a surface leaves the keyboard where it is: one
/// that takes no keyboard, and marks, which take nothing at all.
pub fn never_active(keyboard: Keyboard, level: Level) -> bool {
    keyboard == Keyboard::Never || level == Level::Marks
}

/// Every window class of the shell's surfaces begins with this; the
/// window manager leaves such windows alone (its rules match the start).
pub const CLASS_PREFIX: &str = "Gevrek_Shell";

const SURFACE_CLASS: &str = "Gevrek_Shell_";
const POPUP_CLASS: &str = "Gevrek_ShellPopup_";
const HINT_CLASS: &str = "Gevrek_ShellHint_";
const BACKDROP_CLASS: &str = "Gevrek_ShellBackdrop_";

/// The window class of the window that lies under the surface with this
/// name and shows the desktop soft (`win::look`). Not a surface's class:
/// who looks for the panel or the zones by their class does not find it.
pub fn backdrop_class_of(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|letter| if letter.is_control() { '_' } else { letter })
        .take(200)
        .collect();
    format!("{BACKDROP_CLASS}{name}")
}

/// The window class of a hint of the surface with this name.
pub fn hint_class_of(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|letter| if letter.is_control() { '_' } else { letter })
        .take(200)
        .collect();
    format!("{HINT_CLASS}{name}")
}

/// The window class of a surface with this name, or of a popup of it.
/// The name is in the class so that a rule, or a look at the windows,
/// can tell a panel from a launcher without reading titles.
pub fn class_of(name: &str, popup: bool) -> String {
    // Windows takes 256 letters for a class name at most.
    let name: String = name
        .chars()
        .map(|letter| if letter.is_control() { '_' } else { letter })
        .take(200)
        .collect();
    format!("{}{name}", if popup { POPUP_CLASS } else { SURFACE_CLASS })
}

/// The surface's name from a window class, and whether it is a popup's;
/// `None` for a class that is not a shell surface's.
pub fn name_of(class: &str) -> Option<(&str, bool)> {
    if let Some(name) = class.strip_prefix(POPUP_CLASS) {
        return Some((name, true));
    }
    class.strip_prefix(SURFACE_CLASS).map(|name| (name, false))
}

/// The name a display goes by: Windows' own (`\\.\DISPLAY1`) without the
/// marks in front.
pub fn display_name(device: &str) -> &str {
    device.strip_prefix(r"\\.\").unwrap_or(device)
}

/// Whether a display is the one asked for, however it is written.
pub fn is_display(wanted: &str, device: &str) -> bool {
    display_name(wanted).eq_ignore_ascii_case(display_name(device))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar steps down for a program's window that fills its display,
    /// and for nothing else: not for the desktop, not for the surface the
    /// zones are drawn on, not for a window that leaves room.
    /// A press on a menu, or on the button it was opened from, leaves the
    /// menus; anywhere else on the shell (the panel beside it, the
    /// desktop) closes them.
    #[test]
    fn an_overhang_deepens_a_surface_away_from_its_edge_only() {
        let area = Area::new(0, 0, 1920, 40);
        let mut top = place(Edge::Top, 0, 40, 0);
        assert_eq!(with_overhang(&top, area, 1.0), area);
        top.overhang = 12;
        let deeper = with_overhang(&top, area, 1.5);
        assert_eq!(deeper, Area::new(0, 0, 1920, 58));
        assert_eq!(without_overhang(&top, deeper, 1.5), area);
        let mut bottom = place(Edge::Bottom, 0, 40, 0);
        bottom.overhang = 10;
        let low = Area::new(0, 1040, 1920, 40);
        assert_eq!(
            with_overhang(&bottom, low, 1.0),
            Area::new(0, 1030, 1920, 50)
        );
        let mut right = place(Edge::Right, 40, 0, 0);
        right.overhang = 10;
        let side = Area::new(1880, 0, 40, 1080);
        assert_eq!(
            with_overhang(&right, side, 1.0),
            Area::new(1870, 0, 50, 1080)
        );
        assert_eq!(
            without_overhang(&right, Area::new(1870, 0, 50, 1080), 1.0),
            side
        );
        // Parts: only where they are.
        let parts = [egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(100.0, 40.0),
        )];
        assert!(reaches(None, egui::pos2(500.0, 50.0)));
        assert!(reaches(Some(&parts), egui::pos2(50.0, 20.0)));
        assert!(!reaches(Some(&parts), egui::pos2(50.0, 45.0)));
        assert!(!reaches(Some(&[]), egui::pos2(50.0, 20.0)));
    }

    #[test]
    fn a_surface_keeps_clear_of_the_panels_unless_there_is_no_other_way() {
        let display = Area::new(0, 0, 1920, 1080);
        let panels = [
            (Edge::Top, Area::new(0, 0, 1920, 32)),
            // A dock in the middle of the bottom, off the edge a little.
            (Edge::Bottom, Area::new(700, 1004, 520, 64)),
            // Another display's: nothing to this one.
            (Edge::Left, Area::new(-1920, 0, 48, 1080)),
        ];
        let reach = panels_reach(display, panels);
        assert_eq!(reach, [32, 0, 76, 0]);
        assert_eq!(clear_insets((1920, 1080), reach, (380, 320)), reach);
        assert_eq!(inset(display, reach), Area::new(0, 32, 1920, 972));
        // Too little left between them: over them, there being no other way.
        assert_eq!(clear_insets((1920, 400), reach, (380, 320)), [0, 0, 0, 0]);
        // A side's panel is kept clear of across, the others still.
        assert_eq!(
            clear_insets((500, 1080), [32, 200, 0, 0], (380, 320)),
            [32, 0, 0, 0]
        );
    }

    #[test]
    fn a_press_elsewhere_on_the_shell_closes_its_menus() {
        let button = Area::new(100, 0, 40, 32);
        assert!(press_keeps_menus(true, [], 500, 500));
        assert!(press_keeps_menus(false, [button], 120, 16));
        assert!(!press_keeps_menus(false, [button], 160, 16));
        assert!(!press_keeps_menus(false, [], 120, 16));
    }

    #[test]
    fn only_a_programs_window_that_fills_the_display_covers_it() {
        let second = Area {
            x: 2560,
            y: 0,
            width: 2560,
            height: 1440,
        };
        assert!(covers_display("UnrealWindow", second, second));
        // (A game that reaches over the display's rim, as some do.)
        let over = Area {
            x: 2559,
            y: -1,
            width: 2562,
            height: 1442,
        };
        assert!(covers_display("UnrealWindow", over, second));
        for class in [
            "Progman",
            "WorkerW",
            "Gevrek_Shell_gevrek-zones",
            "Gevrek_Border",
        ] {
            assert!(!covers_display(class, second, second), "{class}");
        }
        // A maximized window leaves the bar's strip.
        let maximized = Area {
            y: 36,
            height: 1404,
            ..second
        };
        assert!(!covers_display("Chrome_WidgetWin_1", maximized, second));
        // One that fills the display beside it.
        let first = Area { x: 0, ..second };
        assert!(!covers_display("UnrealWindow", first, second));
    }

    const DISPLAY: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn place(edge: Edge, width: u32, height: u32, margin: i32) -> Place {
        Place {
            name: "test".to_string(),
            edge,
            level: Level::Above,
            width,
            height,
            reserve: false,
            overhang: 0,
            keyboard: Keyboard::Never,
            margin,
            output: None,
        }
    }

    #[test]
    fn a_level_is_a_place_below_or_above_the_windows() {
        let table = [
            (Level::Background, false, Order::Bottom),
            (Level::Below, false, Order::Bottom),
            (Level::Above, false, Order::Topmost),
            (Level::Overlay, false, Order::Topmost),
            (Level::Marks, false, Order::Topmost),
            // A window fills the display: a bar steps down, and only a bar.
            (Level::Background, true, Order::Bottom),
            (Level::Below, true, Order::Bottom),
            (Level::Above, true, Order::Bottom),
            (Level::Overlay, true, Order::Topmost),
            (Level::Marks, true, Order::Topmost),
        ];
        for (level, covered, order) in table {
            assert_eq!(order_of(level, covered), order, "{level:?}, {covered}");
        }
        assert!(stays_below(Level::Background) && stays_below(Level::Below));
        assert!(!stays_below(Level::Above) && !stays_below(Level::Overlay));
        assert!(!stays_below(Level::Marks));
    }

    #[test]
    fn an_open_surface_goes_to_any_level_but_to_or_from_marks() {
        let all = [
            Level::Background,
            Level::Below,
            Level::Above,
            Level::Overlay,
            Level::Marks,
        ];
        for from in all {
            for to in all {
                let marks = from == Level::Marks || to == Level::Marks;
                assert_eq!(
                    can_change_level(from, to),
                    from == to || !marks,
                    "{from:?} to {to:?}"
                );
            }
        }
        // What peek does: below the windows, over them, and back.
        assert!(can_change_level(Level::Below, Level::Overlay));
        assert!(can_change_level(Level::Overlay, Level::Below));
    }

    #[test]
    fn a_surface_without_the_keyboard_and_marks_are_never_the_active_window() {
        assert!(never_active(Keyboard::Never, Level::Below));
        assert!(!never_active(Keyboard::OnDemand, Level::Below));
        assert!(!never_active(Keyboard::Exclusive, Level::Overlay));
        assert!(never_active(Keyboard::Exclusive, Level::Marks));
        assert!(never_active(Keyboard::OnDemand, Level::Marks));
    }

    #[test]
    fn a_backdrops_window_class_is_no_surfaces() {
        let class = backdrop_class_of("gevrek-zones");
        assert_eq!(class, "Gevrek_ShellBackdrop_gevrek-zones");
        assert!(class.starts_with(CLASS_PREFIX));
        assert_eq!(name_of(&class), None);
    }

    #[test]
    fn a_hint_lies_beside_what_it_is_about_where_there_is_room() {
        // A panel down the left side: the hint to its right, middles in line.
        let anchor = Area::new(4, 100, 40, 30);
        assert_eq!(
            beside(anchor, (120, 20), DISPLAY, 6),
            Area::new(50, 105, 120, 20)
        );
        // Down the right side: to the left.
        let anchor = Area::new(1876, 100, 40, 30);
        assert_eq!(
            beside(anchor, (120, 20), DISPLAY, 6),
            Area::new(1750, 105, 120, 20)
        );
        // At the display's upper end it is slid down on to the display.
        let anchor = Area::new(4, 0, 40, 10);
        assert_eq!(beside(anchor, (120, 40), DISPLAY, 6).y, 0);
    }

    #[test]
    fn a_panel_at_the_top_is_as_wide_as_its_display() {
        let panel = Place::panel("panel", 40);
        assert_eq!(placed(&panel, DISPLAY, 1.0), Area::new(0, 0, 1920, 40));
    }

    #[test]
    fn a_panel_on_a_scaled_display_is_as_many_pixels_higher() {
        let panel = Place::panel("panel", 40);
        assert_eq!(placed(&panel, DISPLAY, 1.5), Area::new(0, 0, 1920, 60));
        assert_eq!(placed(&panel, DISPLAY, 1.25), Area::new(0, 0, 1920, 50));
    }

    #[test]
    fn a_panel_on_the_second_display_starts_where_that_display_does() {
        let second = Area::new(1920, -200, 2560, 1440);
        let panel = place(Edge::Bottom, 0, 30, 0);
        assert_eq!(placed(&panel, second, 1.0), Area::new(1920, 1210, 2560, 30));
    }

    #[test]
    fn a_margin_keeps_a_panel_off_every_edge_it_would_touch() {
        let panel = place(Edge::Top, 0, 40, 8);
        assert_eq!(placed(&panel, DISPLAY, 1.0), Area::new(8, 8, 1904, 40));
        let side = place(Edge::Right, 60, 0, 8);
        assert_eq!(placed(&side, DISPLAY, 1.0), Area::new(1852, 8, 60, 1064));
    }

    #[test]
    fn a_short_panel_lies_in_the_middle_of_its_edge() {
        let panel = place(Edge::Top, 600, 40, 0);
        assert_eq!(placed(&panel, DISPLAY, 1.0), Area::new(660, 0, 600, 40));
        let side = place(Edge::Left, 60, 400, 0);
        assert_eq!(placed(&side, DISPLAY, 1.0), Area::new(0, 340, 60, 400));
    }

    #[test]
    fn a_notification_lies_in_its_corner_with_its_margin() {
        let note = place(Edge::TopRight, 360, 90, 12);
        assert_eq!(placed(&note, DISPLAY, 1.0), Area::new(1548, 12, 360, 90));
        let note = place(Edge::BottomLeft, 360, 90, 12);
        assert_eq!(placed(&note, DISPLAY, 1.0), Area::new(12, 978, 360, 90));
        let note = place(Edge::BottomRight, 360, 90, 0);
        assert_eq!(placed(&note, DISPLAY, 1.0), Area::new(1560, 990, 360, 90));
        let note = place(Edge::TopLeft, 360, 90, 0);
        assert_eq!(placed(&note, DISPLAY, 1.0), Area::new(0, 0, 360, 90));
    }

    #[test]
    fn a_launcher_lies_in_the_middle_of_the_display() {
        let launcher = place(Edge::Centre, 640, 420, 0);
        assert_eq!(
            placed(&launcher, DISPLAY, 1.0),
            Area::new(640, 330, 640, 420)
        );
        // On a scaled display it is larger, and still in the middle.
        assert_eq!(
            placed(&launcher, DISPLAY, 2.0),
            Area::new(320, 120, 1280, 840)
        );
    }

    #[test]
    fn a_surface_that_fills_covers_the_display_whatever_size_it_names() {
        let cover = place(Edge::Fill, 10, 10, 0);
        assert_eq!(placed(&cover, DISPLAY, 1.0), DISPLAY);
    }

    #[test]
    fn a_surface_larger_than_the_display_is_cut_to_it() {
        let launcher = place(Edge::Centre, 4000, 3000, 0);
        assert_eq!(placed(&launcher, DISPLAY, 1.0), DISPLAY);
    }

    #[test]
    fn only_a_surface_along_an_edge_keeps_room_free() {
        let mut panel = Place::panel("panel", 40);
        assert_eq!(reserving_side(&panel), Some(Side::Top));
        panel.edge = Edge::Left;
        assert_eq!(reserving_side(&panel), Some(Side::Left));
        panel.edge = Edge::TopRight;
        assert_eq!(reserving_side(&panel), None);
        panel.edge = Edge::Bottom;
        panel.reserve = false;
        assert_eq!(reserving_side(&panel), None);
    }

    #[test]
    #[cfg(windows)]
    fn the_sides_have_the_numbers_windows_gives_them() {
        use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP};
        assert_eq!(Side::Left.number(), ABE_LEFT);
        assert_eq!(Side::Top.number(), ABE_TOP);
        assert_eq!(Side::Right.number(), ABE_RIGHT);
        assert_eq!(Side::Bottom.number(), ABE_BOTTOM);
    }

    #[test]
    fn the_room_kept_free_is_the_panel_and_its_margin() {
        let mut panel = Place::panel("panel", 40);
        panel.margin = 6;
        assert_eq!(reserved_depth(&panel, Side::Top, 1.0), 46);
        assert_eq!(reserved_depth(&panel, Side::Top, 1.5), 69);
        assert_eq!(strip(Side::Top, DISPLAY, 46), Area::new(0, 0, 1920, 46));
        assert_eq!(
            strip(Side::Bottom, DISPLAY, 46),
            Area::new(0, 1034, 1920, 46)
        );
        assert_eq!(strip(Side::Left, DISPLAY, 46), Area::new(0, 0, 46, 1080));
        assert_eq!(
            strip(Side::Right, DISPLAY, 46),
            Area::new(1874, 0, 46, 1080)
        );
    }

    #[test]
    fn a_panel_with_a_margin_lies_at_the_inner_side_of_its_strip() {
        let mut panel = Place::panel("panel", 40);
        panel.margin = 6;
        let kept = strip(Side::Top, DISPLAY, reserved_depth(&panel, Side::Top, 1.0));
        // Windows end where the panel ends: the margin is at the screen's edge.
        assert_eq!(
            placed_in_strip(&panel, Side::Top, kept, 1.0),
            Area::new(6, 6, 1908, 40)
        );
        panel.edge = Edge::Bottom;
        let kept = strip(Side::Bottom, DISPLAY, 46);
        assert_eq!(
            placed_in_strip(&panel, Side::Bottom, kept, 1.0),
            Area::new(6, 1034, 1908, 40)
        );
        panel.edge = Edge::Left;
        panel.width = 50;
        panel.height = 0;
        let kept = strip(Side::Left, DISPLAY, 56);
        assert_eq!(
            placed_in_strip(&panel, Side::Left, kept, 1.0),
            Area::new(6, 6, 50, 1068)
        );
        panel.edge = Edge::Right;
        let kept = strip(Side::Right, DISPLAY, 56);
        assert_eq!(
            placed_in_strip(&panel, Side::Right, kept, 1.0),
            Area::new(1864, 6, 50, 1068)
        );
    }

    #[test]
    fn a_strip_moved_by_another_bar_keeps_its_depth() {
        // The taskbar is at the top already: Windows moved the strip below
        // it, past its own far edge.
        let answered = Area::new(0, 48, 1920, -8);
        assert_eq!(settled(Side::Top, answered, 40), Area::new(0, 48, 1920, 40));
        // At the bottom, the strip ends where the taskbar begins.
        let answered = Area::new(0, 1040, 1920, 0);
        assert_eq!(
            settled(Side::Bottom, answered, 40),
            Area::new(0, 1000, 1920, 40)
        );
        let answered = Area::new(1870, 0, -10, 1080);
        assert_eq!(
            settled(Side::Right, answered, 50),
            Area::new(1810, 0, 50, 1080)
        );
        let answered = Area::new(60, 0, 10, 1080);
        assert_eq!(
            settled(Side::Left, answered, 50),
            Area::new(60, 0, 50, 1080)
        );
    }

    #[test]
    fn a_menu_from_a_line_of_another_opens_beside_that_line() {
        let display = Area::new(0, 0, 1920, 1080);
        // The line: 224 wide at 500, 300 (of a menu that begins at 494).
        let line = Area::new(500, 300, 224, 28);
        // To its right, their tops in line, three pixels over the rim.
        assert_eq!(
            beside_line(line, (236, 200), display, -3),
            Area::new(721, 300, 236, 200)
        );
        // No room at the right: to the left of the line.
        let far = Area::new(1650, 300, 224, 28);
        assert_eq!(
            beside_line(far, (236, 200), display, -3),
            Area::new(1417, 300, 236, 200)
        );
        // No room below: slid up until it ends with the display.
        let low = Area::new(500, 1000, 224, 28);
        assert_eq!(beside_line(low, (236, 200), display, -3).y, 880);
        // On a display that begins elsewhere, and one too narrow for
        // either side: it stays on the display.
        let second = Area::new(1920, 0, 400, 600);
        let there = beside_line(Area::new(2000, 100, 224, 28), (236, 200), second, -3);
        assert!(there.x >= 1920 && there.right() <= 2320, "{there:?}");
    }

    #[test]
    fn a_menu_opens_below_its_button_their_left_edges_in_line() {
        let button = Area::new(300, 5, 120, 30);
        assert_eq!(
            popup_at(button, (220, 130), DISPLAY, 4),
            Area::new(300, 39, 220, 130)
        );
    }

    #[test]
    fn a_menu_of_a_panel_at_the_bottom_opens_upwards() {
        let button = Area::new(300, 1045, 120, 30);
        assert_eq!(
            popup_at(button, (220, 130), DISPLAY, 4),
            Area::new(300, 911, 220, 130)
        );
    }

    #[test]
    fn a_menu_at_the_right_edge_is_slid_back_onto_the_display() {
        let button = Area::new(1850, 5, 60, 30);
        assert_eq!(
            popup_at(button, (220, 130), DISPLAY, 4),
            Area::new(1700, 39, 220, 130)
        );
        // On a display to the left of the first, it never leaves by the left.
        let left = Area::new(-1920, 0, 1920, 1080);
        let button = Area::new(-1930, 5, 60, 30);
        assert_eq!(popup_at(button, (220, 130), left, 4).x, -1920);
    }

    #[test]
    fn a_surfaces_name_is_read_back_from_its_window_class() {
        let class = class_of("gevrek-panel", false);
        assert_eq!(class, "Gevrek_Shell_gevrek-panel");
        assert!(class.starts_with(CLASS_PREFIX));
        assert_eq!(name_of(&class), Some(("gevrek-panel", false)));
        let popup = class_of("gevrek-panel", true);
        assert!(popup.starts_with(CLASS_PREFIX));
        assert_eq!(name_of(&popup), Some(("gevrek-panel", true)));
        assert_eq!(name_of("Gevrek_Border"), None);
        assert_eq!(name_of("Shell_TrayWnd"), None);
    }

    #[test]
    fn a_name_no_window_class_can_carry_is_made_to_fit() {
        let class = class_of(&"x".repeat(1000), false);
        assert!(class.encode_utf16().count() < 256);
        assert_eq!(class_of("a\0b", false), "Gevrek_Shell_a_b");
    }

    #[test]
    fn a_display_is_found_by_its_name_with_or_without_windows_marks() {
        assert_eq!(display_name(r"\\.\DISPLAY1"), "DISPLAY1");
        assert!(is_display("DISPLAY1", r"\\.\DISPLAY1"));
        assert!(is_display(r"\\.\DISPLAY1", r"\\.\DISPLAY1"));
        assert!(is_display("display1", r"\\.\DISPLAY1"));
        assert!(!is_display("DISPLAY2", r"\\.\DISPLAY1"));
    }

    #[test]
    fn a_point_is_in_an_area_up_to_its_far_edges() {
        let area = Area::new(10, 10, 100, 50);
        assert!(area.holds(10, 10));
        assert!(area.holds(109, 59));
        assert!(!area.holds(110, 59));
        assert!(!area.holds(9, 30));
    }
    #[test]
    fn a_rectangle_is_on_the_display_that_holds_most_of_it() {
        let left = Area::new(0, 0, 1920, 1080);
        let right = Area::new(1920, 0, 2560, 1440);
        let displays = [left, right];
        // A panel along the top of the second display.
        assert_eq!(
            display_holding(Area::new(1926, 6, 2548, 36), &displays),
            Some(1)
        );
        // Across the border: where most of it is.
        assert_eq!(
            display_holding(Area::new(1800, 0, 400, 30), &displays),
            Some(1)
        );
        assert_eq!(
            display_holding(Area::new(1700, 0, 400, 30), &displays),
            Some(0)
        );
        // Half and half: the first.
        assert_eq!(
            display_holding(Area::new(1820, 0, 200, 30), &displays),
            Some(0)
        );
        // Far off every display, or with no size: on none.
        assert_eq!(
            display_holding(Area::new(-32000, -32000, 200, 30), &displays),
            None
        );
        assert_eq!(display_holding(Area::new(10, 10, 0, 30), &displays), None);
        assert_eq!(display_holding(Area::new(10, 10, 100, 30), &[]), None);
    }
}
