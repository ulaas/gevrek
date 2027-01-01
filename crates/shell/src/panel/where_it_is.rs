//! Where a panel is, what is left beside it, and when it hides.

use super::*;

/// A rectangle of the desktop, in the pixels of the screen: x, y, width,
/// height.
pub type Rect = (i32, i32, i32, i32);

/// What stands between a display's name and a panel's id in the key of
/// a panel on a display (a sign no name has).
pub(super) const KEY_BETWEEN: char = '\u{1f}';

/// What one panel on one display is known by among the open panels: the
/// display and the panel's id. (For a panel whose id is not told, the
/// display alone: a window manager from before there were several.)
pub fn key(display: &str, panel: &str) -> String {
    if panel.is_empty() {
        display.to_string()
    } else {
        format!("{display}{KEY_BETWEEN}{panel}")
    }
}

/// Which list of pins a panel shows on a display: its own (`pins`), or
/// where each display has pins of its own, that display's (nothing: no
/// pins on it).
pub fn pins_list(bar: &PanelProfile, display: &str) -> String {
    if bar.pins.trim().is_empty() {
        String::new()
    } else if bar.pins_per_display && !display.is_empty() {
        gevrek_model::command::display_pins(bar.pins.trim(), display)
    } else {
        bar.pins.trim().to_string()
    }
}

/// The display of a panel's key.
pub fn key_display(key: &str) -> &str {
    key.split(KEY_BETWEEN).next().unwrap_or(key)
}

/// The panel's id of a panel's key (nothing: the first there is).
pub fn key_panel(key: &str) -> &str {
    key.split_once(KEY_BETWEEN).map_or("", |(_, panel)| panel)
}

/// The rectangle a state gives by where it is and how large, where it
/// gives one that is a rectangle.
pub fn rect_of(at: &Value, size: &Value) -> Option<Rect> {
    let whole = |value: &Value| value.as_f64().map(|number| number.round() as i32);
    let rect = (
        whole(&at["x"])?,
        whole(&at["y"])?,
        whole(&size["width"])?,
        whole(&size["height"])?,
    );
    (rect.2 > 0 && rect.3 > 0).then_some(rect)
}

/// Where the panels of one display of the state belong: each one's id
/// (nothing where the state tells of one panel without saying which) and
/// its rectangle.
pub(super) fn panels_of(monitor: &Value) -> Vec<(String, Rect)> {
    let told: Vec<(String, Rect)> = monitor["panels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|panel| {
            Some((
                panel["id"].as_str().unwrap_or_default().to_string(),
                rect_of(&panel["position"], &panel["size"])?,
            ))
        })
        .collect();
    if !told.is_empty() {
        return told;
    }
    rect_of(&monitor["bar_position"], &monitor["bar_size"])
        .map(|rect| (String::new(), rect))
        .into_iter()
        .collect()
}

/// Where the window manager keeps room for the panels: the key of each
/// panel on each display ([`key`]) and its rectangle. A display the
/// window manager keeps no room on (no panel in its configuration) has
/// none among them.
///
/// This is how the window manager's names for the displays (the model's
/// name, `Monitor ACM2702 (2)`) and the system's (`DISPLAY1`) meet on
/// Windows: by the place. The panel of a display is put at the rectangle
/// the window manager gives for it, and is so on the display it means,
/// whatever either calls it.
pub fn places(state: &Value) -> Vec<(String, Rect)> {
    displays(state)
        .into_iter()
        .flat_map(|(name, monitor)| {
            panels_of(monitor)
                .into_iter()
                .map(move |(panel, rect)| (key(&name, &panel), rect))
        })
        .collect()
}

/// What the shell knows of a display to put a surface on it by itself:
/// the room windows have there, the panel's rectangle where there is one
/// (both in the pixels of the screen), and the pixels to a logical pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub work: Rect,
    /// The panels of the display, each where it is.
    pub bars: Vec<Rect>,
    pub scale: f32,
    /// The display has the keyboard's window.
    pub focused: bool,
    /// The window manager's name for the display (`name_of`): what a
    /// command names it by (`expect_window`).
    pub name: String,
}

/// The rooms of the displays of the window manager's state. A display
/// the state gives no size for is not among them.
pub fn rooms(state: &Value) -> Vec<Room> {
    let rect = rect_of;
    state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|monitor| {
            // The room for windows where it is told, else all of the display.
            let work = rect(&monitor["work_position"], &monitor["work_size"])
                .or_else(|| rect(&monitor["position"], &monitor["size"]))?;
            Some(Room {
                work,
                bars: panels_of(monitor).into_iter().map(|(_, at)| at).collect(),
                scale: monitor["scale"]
                    .as_f64()
                    .filter(|scale| scale.is_finite() && *scale >= 0.5)
                    .unwrap_or(1.0) as f32,
                focused: monitor["is_focused"].as_bool().unwrap_or(false),
                name: name_of(monitor).unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// The display a surface the person asked for opens on.
///
/// What is pressed on a panel (its button, a line of its menu, what a
/// press on it was set to do) opens on that panel's display, whichever
/// display has the keyboard; what a key or a command asks for, on the one
/// with the keyboard. Never where the pointer happens to be, nor on the
/// display with the keyboard for a press on another display's panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// The display of the panel the window manager keeps this rectangle
    /// for.
    Panel(Rect),
    /// The display with the keyboard's window.
    Keyboard,
}

/// The room of the display a surface asked for `on` there opens in: for
/// a panel, the display that keeps room for it (else the one its middle
/// is on, else the one nearest to it); for the keyboard, the display with
/// it (else the first). `None` while the window manager has told of no
/// displays.
pub fn room_on(rooms: &[Room], on: On) -> Option<&Room> {
    match on {
        On::Keyboard => rooms.iter().find(|room| room.focused).or(rooms.first()),
        On::Panel(at) => rooms
            .iter()
            .find(|room| room.bars.contains(&at))
            .or_else(|| {
                // (Its middle, and how far that is from each room.)
                let (x, y) = (at.0 + at.2 / 2, at.1 + at.3 / 2);
                let away = |(left, top, width, height): Rect| {
                    let across = (left - x).max(x - (left + width)).max(0) as i64;
                    let down = (top - y).max(y - (top + height)).max(0) as i64;
                    across * across + down * down
                };
                rooms.iter().min_by_key(|room| away(room.work))
            }),
    }
}

/// The rectangle of a surface in the top right corner of a display's
/// room, `gap` from its edges, and under the panel where that is at the
/// top (the window manager keeps the panel's room, so nothing else knows
/// to keep clear of it). Never larger than the room that is left.
pub fn corner(room: &Room, size: (i32, i32), gap: i32) -> Rect {
    corner_at(
        room,
        size,
        gap,
        gevrek_model::settings::NotificationCorner::TopRight,
    )
}

/// The same in any corner of the room: under a panel at the top, over one
/// at the bottom.
pub fn corner_at(
    room: &Room,
    size: (i32, i32),
    gap: i32,
    corner: gevrek_model::settings::NotificationCorner,
) -> Rect {
    use gevrek_model::settings::NotificationCorner as Corner;
    let (x, y, width, height) = room.work;
    let (mut top, mut bottom) = (y, y + height);
    let (mut from, mut to) = (x, x + width);
    for (bar_x, bar_y, bar_width, bar_height) in room.bars.iter().copied() {
        if bar_width >= bar_height {
            // A panel in the upper half is at the top, else at the bottom.
            if bar_y + bar_height / 2 < y + height / 2 {
                top = top.max(bar_y + bar_height);
            } else {
                bottom = bottom.min(bar_y);
            }
        } else if bar_x + bar_width / 2 < x + width / 2 {
            // One down a side: at the left, or at the right. (It was
            // taken for one at the top, and nothing had room under it.)
            from = from.max(bar_x + bar_width);
        } else {
            to = to.min(bar_x);
        }
    }
    let wide = size.0.min(to - from - 2 * gap).max(1);
    let high = size.1.min(bottom - top - 2 * gap).max(1);
    let left = match corner {
        Corner::TopLeft | Corner::BottomLeft => from + gap,
        Corner::TopRight | Corner::BottomRight => to - gap - wide,
    };
    let up = match corner {
        Corner::TopLeft | Corner::TopRight => top + gap,
        Corner::BottomLeft | Corner::BottomRight => bottom - gap - high,
    };
    (left, up, wide, high)
}

/// The displays of the window manager's state, each with a name no other
/// has: its own (see [`name_of`]), or its number where it has none or
/// another display came with the same. Two displays are never one panel.
pub fn displays(state: &Value) -> Vec<(String, &Value)> {
    let mut found: Vec<(String, &Value)> = Vec::new();
    for (index, monitor) in state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let name = match name_of(monitor) {
            None => format!("#{index}"),
            Some(name) if found.iter().any(|(known, _)| known == name) => {
                format!("{name} #{index}")
            }
            Some(name) => name.to_string(),
        };
        found.push((name, monitor));
    }
    found
}

/// What has to happen to the panels that are open so that they are the
/// ones wanted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// Panels of displays that are gone, or that have none any more.
    pub close: Vec<String>,
    pub open: Vec<(String, Rect)>,
    /// Panels that stay, at another rectangle.
    pub put: Vec<(String, Rect)>,
}

/// Compare the panels that are open with the ones wanted, by display.
pub fn plan(open: &[(String, Rect)], wanted: &[(String, Rect)]) -> Plan {
    let mut plan = Plan::default();
    for (name, _) in open {
        if !wanted.iter().any(|(wanted, _)| wanted == name) {
            plan.close.push(name.clone());
        }
    }
    for (name, rect) in wanted {
        match open.iter().find(|(known, _)| known == name) {
            None => plan.open.push((name.clone(), *rect)),
            Some((_, now)) if now != rect => plan.put.push((name.clone(), *rect)),
            Some(_) => {}
        }
    }
    plan
}

/// Whether an event of the window manager can change what a panel shows:
/// then its state is asked for. Windows that are only moved or resized,
/// gestures on their way and keys that were pressed change nothing a
/// panel shows, and there are many of them.
pub fn follows(kind: &str) -> bool {
    kind.starts_with("workspace.")
        || kind.starts_with("layout.")
        || kind.starts_with("output.")
        || kind.starts_with("keyboard.")
        || kind.starts_with("notices.")
        // (A program that waits has its window ask for attention.)
        || kind.starts_with("status.")
        || matches!(
            kind,
            "window.created"
                | "window.destroyed"
                | "window.focused"
                | "window.minimized"
                | "window.restored"
                | "window.metadata_changed"
                | "window.attention"
                | "window.unmapped"
                // A window that was let go of may be on another display
                // now, or at another place among its workspace's: once
                // for a drag, not many times a second as while it moves.
                // (Left out, the panel of the display a window was
                // dragged from listed it until something else happened.)
                | "window.drag_ended"
                // And however else a window came to another workspace or
                // display: the window manager tells it from what it
                // publishes.
                | "window.workspace_changed"
                // A command may have moved a window to another workspace,
                // or changed the keys' mode: neither has an event.
                | "dispatch.succeeded"
                | "configuration.reloaded"
                | "runtime.started"
        )
}

/// How much deeper than the panel its surface is, on its side away from
/// its edge, in points: room for its shadow (none without one).
pub fn overhang(bar: &PanelProfile, shadow: Option<&gevrek_model::settings::ShellShadow>) -> u32 {
    // (Not on macOS: a surface there lets the pointer through all of
    // itself or none, and the room of a shadow would take the presses
    // meant for the windows beside the panel.)
    if cfg!(target_os = "macos") {
        return 0;
    }
    let cast = match shadow {
        Some(shadow) if bar.shadow && bar.style != PanelStyle::Bare && shadow.strength > 0 => {
            shadow.reach()
        }
        _ => 0,
    };
    // (A panel from side to side curves towards the windows at its ends.)
    let flare = if reaches_across(bar) {
        flare_of(bar)
    } else {
        0
    };
    cast.max(flare)
}

/// How far a panel's corners curve outward where it meets the display's
/// edge (`flare`): only a strip with no room between it and the edge.
pub(super) fn flare_of(bar: &PanelProfile) -> u32 {
    if bar.style != PanelStyle::Bar || margin_of(bar) != 0 {
        return 0;
    }
    bar.flare.min(64)
}

/// The panel reaches from one side of the display to the other.
pub(super) fn reaches_across(bar: &PanelProfile) -> bool {
    bar.fit == PanelFit::Full && bar.width == 0
}

/// The room between a panel and the display's edges. (One that is out of
/// sight at times stands at the display's very edge: the pointer comes
/// there to bring it back.)
pub(super) fn margin_of(bar: &PanelProfile) -> u32 {
    if bar.hide == gevrek_model::settings::PanelHide::Never {
        bar.margin.min(100)
    } else {
        0
    }
}

/// Each corner's radius (`corners`, else `corner_radius`), square where
/// an outward curve joins it (top left, top right, bottom right, bottom
/// left).
pub fn corners_of(bar: &PanelProfile, squared: [bool; 4]) -> egui::CornerRadius {
    let all = bar.corners.unwrap_or([bar.corner_radius; 4]);
    let at = |index: usize| {
        if squared[index] {
            0
        } else {
            all[index].min(100) as u8
        }
    };
    egui::CornerRadius {
        nw: at(0),
        ne: at(1),
        se: at(2),
        sw: at(3),
    }
}

/// One outward curve of a panel: the corner of the strip it starts at,
/// and the centre of the circle it is cut by (a square between them is
/// filled, all but the circle's quarter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flare {
    pub at: egui::Pos2,
    pub centre: egui::Pos2,
}

impl Flare {
    /// The square it fills.
    pub fn square(&self) -> egui::Rect {
        egui::Rect::from_two_pos(self.at, self.centre)
    }

    /// Its curve, from the strip's side to the display's edge.
    pub(super) fn curve(&self) -> Vec<egui::Pos2> {
        let radius = (self.centre.x - self.at.x).abs();
        let first = (self.at.y - self.centre.y).signum();
        let second = (self.at.x - self.centre.x).signum();
        let from = f32::atan2(first, 0.0);
        let to = f32::atan2(0.0, second);
        let mut turn = to - from;
        if turn > std::f32::consts::PI {
            turn -= std::f32::consts::TAU;
        } else if turn < -std::f32::consts::PI {
            turn += std::f32::consts::TAU;
        }
        let steps = ((radius / 2.0).ceil() as usize).clamp(4, 24);
        (0..=steps)
            .map(|step| {
                let angle = from + turn * step as f32 / steps as f32;
                self.centre + radius * egui::vec2(angle.cos(), angle.sin())
            })
            .collect()
    }

    /// What is drawn of it: filled in the panel's colour, the curve in
    /// its line where it has one.
    pub fn shapes(&self, fill: egui::Color32, line: Option<egui::Stroke>) -> Vec<egui::Shape> {
        let curve = self.curve();
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.at, fill);
        for point in &curve {
            mesh.colored_vertex(*point, fill);
        }
        for index in 1..curve.len() as u32 {
            mesh.add_triangle(0, index, index + 1);
        }
        let mut shapes = vec![egui::Shape::mesh(mesh)];
        match line {
            Some(line) => shapes.push(egui::Shape::line(curve, line)),
            // (Its edge smooth: a mesh is drawn without it.)
            None if fill.a() == 255 => {
                shapes.push(egui::Shape::line(curve, egui::Stroke::new(1.0, fill)));
            }
            None => {}
        }
        shapes
    }
}

/// Where a strip's corners curve outward (`flare`), and which of its
/// corners they join, square (top left, top right, bottom right, bottom
/// left). From side to side, it curves towards the windows at both its
/// ends, in `room` (the surface, deeper by its overhang); narrower than
/// the display, it curves into the display beside it, in `whole`.
pub fn flares(
    bar: &PanelProfile,
    strip: egui::Rect,
    whole: egui::Rect,
    room: egui::Rect,
) -> (Vec<Flare>, [bool; 4]) {
    let radius = flare_of(bar) as f32;
    let mut squared = [false; 4];
    if radius < 1.0 {
        return (Vec::new(), squared);
    }
    let (left, top, right, bottom) = (strip.left(), strip.top(), strip.right(), strip.bottom());
    let across = if bar.edge.is_upright() {
        top <= whole.top() + 0.5 && bottom >= whole.bottom() - 0.5
    } else {
        left <= whole.left() + 0.5 && right >= whole.right() - 0.5
    };
    // Each: the strip's corner, which way it goes (across, down) and the
    // corner of the strip it joins.
    type Piece = ((f32, f32), (f32, f32), usize);
    let pieces: [Piece; 2] = match (bar.edge, across) {
        (PanelEdge::Top, true) => [
            ((left, bottom), (1.0, 1.0), 3),
            ((right, bottom), (-1.0, 1.0), 2),
        ],
        (PanelEdge::Top, false) => [((left, top), (-1.0, 1.0), 0), ((right, top), (1.0, 1.0), 1)],
        (PanelEdge::Bottom, true) => [
            ((left, top), (1.0, -1.0), 0),
            ((right, top), (-1.0, -1.0), 1),
        ],
        (PanelEdge::Bottom, false) => [
            ((left, bottom), (-1.0, -1.0), 3),
            ((right, bottom), (1.0, -1.0), 2),
        ],
        (PanelEdge::Left, true) => [
            ((right, top), (1.0, 1.0), 1),
            ((right, bottom), (1.0, -1.0), 2),
        ],
        (PanelEdge::Left, false) => [
            ((left, top), (1.0, -1.0), 0),
            ((left, bottom), (1.0, 1.0), 3),
        ],
        (PanelEdge::Right, true) => [
            ((left, top), (-1.0, 1.0), 0),
            ((left, bottom), (-1.0, -1.0), 3),
        ],
        (PanelEdge::Right, false) => [
            ((right, top), (-1.0, -1.0), 1),
            ((right, bottom), (-1.0, 1.0), 2),
        ],
    };
    // (Beside the strip it is no deeper than the strip; it is drawn only
    // where there is room for all of it.)
    let thick = if bar.edge.is_upright() {
        strip.width()
    } else {
        strip.height()
    };
    let radius = if across { radius } else { radius.min(thick) };
    let within = if across { room } else { whole };
    let mut made = Vec::new();
    for ((x, y), (dx, dy), corner) in pieces {
        let flare = Flare {
            at: egui::pos2(x, y),
            centre: egui::pos2(x + dx * radius, y + dy * radius),
        };
        if within.expand(0.5).contains_rect(flare.square()) {
            made.push(flare);
            squared[corner] = true;
        }
    }
    (made, squared)
}

/// The shadow a panel's piece casts, as egui paints it.
pub(super) fn shadow_of(
    bar: &PanelProfile,
    shadow: Option<&gevrek_model::settings::ShellShadow>,
) -> Option<egui::epaint::Shadow> {
    let shadow = shadow.filter(|_| overhang(bar, shadow) > 0)?;
    let (x, y) = shadow.offset();
    // (As dark as it is asked, times how solid the panel is.)
    let alpha = (u32::from(shadow.strength) * u32::from(bar.opacity) / 255) as u8;
    Some(egui::epaint::Shadow {
        offset: [x.round() as i8, y.round() as i8],
        blur: shadow.size.min(48) as u8,
        spread: 0,
        color: egui::Color32::from_black_alpha(alpha),
    })
}

/// The line around a panel's piece, where it has one.
pub(super) fn outline_of(bar: &PanelProfile, text: egui::Color32) -> Option<egui::Stroke> {
    (bar.outline > 0).then(|| {
        let colour = match bar.outline_colour {
            Some((red, green, blue)) => egui::Color32::from_rgb(red, green, blue),
            None => text.gamma_multiply(0.22),
        };
        egui::Stroke::new(f32::from(bar.outline.min(16)), colour)
    })
}

/// What decides where a panel's surface is: when it changes, the surface
/// is made anew. (Its overhang is the last.)
pub fn geometry(
    bar: &PanelProfile,
    shadow: Option<&gevrek_model::settings::ShellShadow>,
) -> (PanelEdge, u32, u32, bool, u32) {
    (
        bar.edge,
        bar.height.clamp(16, 200),
        // (One that is out of sight at times stands at the display's
        // very edge: the pointer comes there to bring it back.)
        margin_of(bar),
        // Over the windows: no room is kept for it.
        !bar.keeps_room(),
        overhang(bar, shadow),
    )
}

/// How long a panel that is to be out of sight stays after the pointer
/// left it (or the window that covers it came).
pub const HIDE_AFTER: std::time::Duration = std::time::Duration::from_millis(700);

/// How much of a panel that is out of sight is left at the display's
/// edge for the pointer to come to, in points.
pub const HIDDEN_STRIP: f32 = 3.0;

/// How long a panel takes to slide out of sight, or back.
pub const SLIDE: std::time::Duration = std::time::Duration::from_millis(160);

/// While a panel slides it is drawn again at once: the display sets the
/// pace, as each frame waits until the one before is shown.
pub(super) const SLIDE_FRAME: std::time::Duration = std::time::Duration::ZERO;

/// Whether a panel that is out of sight at times is in sight now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Hiding {
    /// Since when nothing has held it in sight.
    pub(super) away_since: Option<std::time::Instant>,
    /// It is out of sight.
    pub hidden: bool,
    /// It slides: since when, and whether out of sight (else back).
    pub(super) sliding: Option<(std::time::Instant, bool)>,
    /// How fast it slides, in percent (`animations.speed`; none: 100).
    pub speed: Option<u32>,
    /// It is raised over everything, full-screen windows too (while a
    /// menu of a panel or the control centre is open).
    pub raised: bool,
}

impl Hiding {
    /// How long it takes to slide, at its speed.
    pub(super) fn slide_length(&self) -> std::time::Duration {
        SLIDE.mul_f32(100.0 / self.speed.unwrap_or(100).clamp(25, 400) as f32)
    }

    /// One look: whether the panel is in sight (also while it slides),
    /// and when to look again where that depends on the clock.
    /// `in_the_way`: what it hides for is there ([`in_the_way`]). `held`: the pointer is over it, or
    /// a menu of its is open. `still`: nothing is to move (the person
    /// asked for less motion): it is there or not.
    pub fn step(
        &mut self,
        hide: gevrek_model::settings::PanelHide,
        in_the_way: bool,
        held: bool,
        still: bool,
        now: std::time::Instant,
    ) -> (bool, Option<std::time::Duration>) {
        use gevrek_model::settings::PanelHide;
        let to_hide = match hide {
            PanelHide::Never => false,
            PanelHide::Always => true,
            PanelHide::Covered | PanelHide::Occupied => in_the_way,
        };
        if !to_hide || held {
            self.away_since = None;
            // Back from out of sight, or turned round on its way out:
            // from where it is.
            let out = self.slide(now);
            let was_hidden = std::mem::replace(&mut self.hidden, false);
            match self.sliding {
                _ if still || hide == PanelHide::Never && !was_hidden && out == 0.0 => {
                    self.sliding = None;
                }
                Some((_, false)) => {}
                _ if out > 0.0 => {
                    self.sliding = Some((now - self.slide_length().mul_f32(1.0 - out), false));
                }
                _ => self.sliding = None,
            }
            if let Some((since, false)) = self.sliding {
                if now.saturating_duration_since(since) >= self.slide_length() {
                    self.sliding = None;
                }
            }
            return (true, self.sliding.map(|_| SLIDE_FRAME));
        }
        if self.hidden {
            return (false, None);
        }
        // On its way out: until it is.
        if let Some((since, true)) = self.sliding {
            if now.saturating_duration_since(since) >= self.slide_length() {
                self.sliding = None;
                self.hidden = true;
                return (false, None);
            }
            return (true, Some(SLIDE_FRAME));
        }
        let since = *self.away_since.get_or_insert(now);
        let gone = now.saturating_duration_since(since);
        if gone < HIDE_AFTER {
            return (true, Some(HIDE_AFTER - gone));
        }
        if still {
            self.sliding = None;
            self.hidden = true;
            return (false, None);
        }
        // (From where it is, where it was on its way back.)
        let out = self.slide(now);
        self.sliding = Some((now - self.slide_length().mul_f32(out), true));
        (true, Some(SLIDE_FRAME))
    }

    /// How far out of sight the panel is now: 0 in its place, 1 all the
    /// way out, and between the two while it slides.
    pub fn slide(&self, now: std::time::Instant) -> f32 {
        match self.sliding {
            Some((since, out)) => {
                let gone = (now.saturating_duration_since(since).as_secs_f32()
                    / self.slide_length().as_secs_f32())
                .clamp(0.0, 1.0);
                if out {
                    gone
                } else {
                    1.0 - gone
                }
            }
            None if self.hidden => 1.0,
            None => 0.0,
        }
    }
}

/// A slide as it is seen: slow at its ends.
pub fn eased(slide: f32) -> f32 {
    let slide = slide.clamp(0.0, 1.0);
    slide * slide * (3.0 - 2.0 * slide)
}

/// The part of a hidden panel's surface that stays for the pointer to
/// come to: a strip at the surface's outer edge (the display's).
pub fn hidden_reach(whole: egui::Rect, edge: PanelEdge) -> egui::Rect {
    match edge {
        PanelEdge::Top => egui::Rect::from_min_max(
            whole.min,
            egui::pos2(whole.right(), whole.top() + HIDDEN_STRIP),
        ),
        PanelEdge::Bottom => egui::Rect::from_min_max(
            egui::pos2(whole.left(), whole.bottom() - HIDDEN_STRIP),
            whole.max,
        ),
        PanelEdge::Left => egui::Rect::from_min_max(
            whole.min,
            egui::pos2(whole.left() + HIDDEN_STRIP, whole.bottom()),
        ),
        PanelEdge::Right => egui::Rect::from_min_max(
            egui::pos2(whole.right() - HIDDEN_STRIP, whole.top()),
            whole.max,
        ),
    }
}

/// The same for a panel that is a window placed at `at` (the pixels of
/// the screen): the strip of the screen its window is while it is out of
/// sight, `strip` pixels thick at the panel's outer edge.
pub fn hidden_place(at: Rect, edge: PanelEdge, strip: i32) -> Rect {
    let (x, y, width, height) = at;
    let strip = strip.max(1);
    match edge {
        PanelEdge::Top => (x, y, width, strip.min(height)),
        PanelEdge::Bottom => (x, y + (height - strip).max(0), width, strip.min(height)),
        PanelEdge::Left => (x, y, strip.min(width), height),
        PanelEdge::Right => (x + (width - strip).max(0), y, strip.min(width), height),
    }
}

/// Whether what a panel hides for is there: a window where it stands
/// (`covered`), or any on the workspace (`occupied`).
pub fn in_the_way(
    state: &Value,
    display: &str,
    at: Rect,
    hide: gevrek_model::settings::PanelHide,
) -> bool {
    use gevrek_model::settings::PanelHide;
    let everywhere = (i32::MIN / 4, i32::MIN / 4, i32::MAX / 2, i32::MAX / 2);
    match hide {
        PanelHide::Never | PanelHide::Always => false,
        PanelHide::Covered => covered(state, display, at),
        PanelHide::Occupied => covered(state, display, everywhere),
    }
}

/// Whether a window lies where a panel stands: one of the workspace its
/// display shows, that is there to be seen, over the rectangle `at` (the
/// pixels of the screen).
pub fn covered(state: &Value, display: &str, at: Rect) -> bool {
    let Some(monitor) = displays(state)
        .into_iter()
        .find(|(name, _)| name == display)
        .map(|(_, monitor)| monitor)
        .or_else(|| monitor_of(state, display).map(|(_, monitor)| monitor))
    else {
        return false;
    };
    let (x, y, width, height) = at;
    monitor["workspace"]["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|window| !window["is_border_window"].as_bool().unwrap_or(false))
        .filter(|window| !window["is_minimized"].as_bool().unwrap_or(false))
        .filter_map(|window| rect_of(&window["position"], &window["size"]))
        .any(|(left, top, wide, high)| {
            left < x + width && x < left + wide && top < y + height && y < top + high
        })
}

/// The parts of a panel's surface behind which the desktop is shown
/// soft: what the panel is drawn on, where the panel says so, is not
/// solid, and whoever draws it can (`can`). None otherwise.
pub fn soft_parts(
    bar: &PanelProfile,
    reach: &[egui::Rect],
    can: bool,
) -> Vec<gevrek_shellkit::look::BlurRegion> {
    if !(bar.blur && bar.opacity < 255 && can) {
        return Vec::new();
    }
    // (One radius for all: the largest of its corners.)
    let corners = corners_of(bar, [false; 4]);
    let radius = f32::from(corners.nw.max(corners.ne).max(corners.se).max(corners.sw));
    reach
        .iter()
        .map(|part| gevrek_shellkit::look::BlurRegion::new(*part, radius))
        .collect()
}

/// What a panel was asked that is carried out the same wherever the
/// panel is drawn: what is playing paused, let go on or passed over (on
/// a thread of its own: the player may take its time), the panel's own
/// program started, and a window closed (`dispatch` sends the window
/// manager a command).
pub fn carry_out(asked: &Asked, bar: &PanelProfile, mut dispatch: impl FnMut(String)) {
    if let Some(ask) = asked.media {
        tell_player(ask);
    }
    // What a program plays, muted or heard again.
    if let Some(sounds) = &asked.mute {
        toggle_mute(sounds.clone());
    }
    if let Some(name) = &asked.custom_pressed {
        crate::extras::start(&bar.custom_of(name).on_press);
        crate::live::press(&custom_key(&bar.id, name), false);
    }
    if let Some(name) = &asked.custom_second {
        crate::live::press(&custom_key(&bar.id, name), true);
    }
    if let Some(window) = asked.close_window {
        dispatch(close_window(window));
    }
    if asked.minimize {
        dispatch(serde_json::json!({"command": "minimize_active"}).to_string());
    }
}
