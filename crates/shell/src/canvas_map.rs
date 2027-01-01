//! The panel's module `map`: a small map of the canvas of a space (the
//! layout Space), with its windows and the part that is in view.

use serde_json::Value;

/// A place on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub window: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasMap {
    pub view: Place,
    pub windows: Vec<Place>,
}

/// The canvas of this workspace of the state. `None` where it is no space,
/// or nothing stands on it.
pub fn of(workspace: &Value) -> Option<CanvasMap> {
    let place = |value: &Value| {
        let number = |name: &str| value[name].as_f64().map(|number| number as f32);
        let place = Place {
            window: value["window_id"].as_u64().unwrap_or(0),
            x: number("x")?,
            y: number("y")?,
            width: number("width")?,
            height: number("height")?,
        };
        (place.width > 0.0 && place.height > 0.0).then_some(place)
    };
    let canvas = &workspace["canvas"];
    let windows: Vec<Place> = canvas["windows"]
        .as_array()?
        .iter()
        .filter_map(place)
        .collect();
    Some(CanvasMap {
        view: place(&canvas["view"])?,
        windows,
    })
    .filter(|map| !map.windows.is_empty())
}

impl CanvasMap {
    /// How far everything goes: from where, and how large.
    fn whole(&self) -> (egui::Pos2, egui::Vec2) {
        let all = || self.windows.iter().chain(std::iter::once(&self.view));
        let least = |of: &dyn Fn(&Place) -> f32| all().map(of).fold(f32::INFINITY, f32::min);
        let most = |of: &dyn Fn(&Place) -> f32| all().map(of).fold(f32::NEG_INFINITY, f32::max);
        let from = egui::pos2(least(&|place| place.x), least(&|place| place.y));
        let to = egui::pos2(
            most(&|place| place.x + place.width),
            most(&|place| place.y + place.height),
        );
        (from, to - from)
    }

    /// How large the map is: `across` the panel, and along it as long as
    /// the canvas' shape asks for, between one and three times that.
    pub fn size(&self, across: f32, upright: bool) -> egui::Vec2 {
        let (_, whole) = self.whole();
        let shape = if upright {
            whole.y / whole.x
        } else {
            whole.x / whole.y
        };
        let along = across * shape.clamp(1.0, 3.0);
        if upright {
            egui::vec2(across, along)
        } else {
            egui::vec2(along, across)
        }
    }

    /// How large the map is within `most`, in the canvas' own shape.
    pub fn size_within(&self, most: egui::Vec2) -> egui::Vec2 {
        let (_, whole) = self.whole();
        whole * (most.x / whole.x).min(most.y / whole.y)
    }

    /// Whether a window of it is out of view, or partly.
    pub fn goes_on_beyond(&self) -> bool {
        // (Windows at the very edge are in view.)
        const NEAR: f32 = 8.0;
        let view = &self.view;
        self.windows.iter().any(|place| {
            place.x < view.x - NEAR
                || place.y < view.y - NEAR
                || place.x + place.width > view.x + view.width + NEAR
                || place.y + place.height > view.y + view.height + NEAR
        })
    }

    /// Where a place is on a map drawn in `room`, the canvas in the middle
    /// of it.
    pub fn on_map(&self, place: &Place, room: egui::Rect) -> egui::Rect {
        let (from, whole) = self.whole();
        let measure = (room.width() / whole.x).min(room.height() / whole.y);
        let corner = room.center() - whole * measure / 2.0;
        egui::Rect::from_min_size(
            corner + (egui::pos2(place.x, place.y) - from) * measure,
            egui::vec2(place.width, place.height) * measure,
        )
    }

    /// The window a press at `at` is on.
    pub fn at(&self, at: egui::Pos2, room: egui::Rect) -> Option<u64> {
        self.windows
            .iter()
            .rev()
            .find(|place| self.on_map(place, room).contains(at))
            .map(|place| place.window)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Three windows in a row and one below, the view on the middle.
    pub(crate) fn some() -> CanvasMap {
        let place = |window, x, y| {
            serde_json::json!({
                "window_id": window, "x": x, "y": y, "width": 800, "height": 900
            })
        };
        of(&serde_json::json!({ "canvas": {
            "view": { "window_id": 0, "x": 400, "y": 0, "width": 1600, "height": 900 },
            "windows": [place(1, 0, 0), place(2, 800, 0), place(3, 1600, 0), place(4, 800, 900)],
        }}))
        .unwrap()
    }

    #[test]
    fn a_press_on_the_map_finds_its_window() {
        let map = some();
        let (flat, upright) = (map.size(18.0, false), map.size(18.0, true));
        assert!((flat.x - 24.0).abs() < 0.01 && flat.y == 18.0);
        assert_eq!(upright, egui::vec2(18.0, 18.0));
        let room = egui::Rect::from_min_size(egui::pos2(100.0, 5.0), map.size(18.0, false));
        for place in &map.windows {
            let drawn = map.on_map(place, room);
            assert!(room.expand(0.01).contains_rect(drawn));
            assert_eq!(map.at(drawn.center(), room), Some(place.window));
        }
        // Left of the fourth there is nothing.
        let fourth = map.on_map(&map.windows[3], room);
        assert_eq!(
            map.at(fourth.left_center() - egui::vec2(3.0, 0.0), room),
            None
        );
    }

    #[test]
    fn what_is_no_space_has_no_map() {
        assert_eq!(of(&serde_json::json!({ "layout_type": "BSP" })), None);
        assert_eq!(of(&serde_json::json!({ "canvas": null })), None);
        let empty = serde_json::json!({ "canvas": {
            "view": { "x": 0, "y": 0, "width": 10, "height": 10 }, "windows": []
        }});
        assert_eq!(of(&empty), None);
    }
}
