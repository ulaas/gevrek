//! The display's own corners rounded (`desktop.shell.screen_corners`):
//! a small surface at each corner of each display, over everything and
//! let through by the pointer, black where the display's picture would
//! be rounded off. Four small ones and not one over all of the display:
//! a surface over a whole display has the compositor draw everything
//! under it again, a full-screen game too.

use crate::panel::{Flare, Rect};
use gevrek_shellkit::{Edge, Keyboard, Level, Place};
use serde_json::Value;

/// The four corners, in the order they are opened.
pub const CORNERS: [Edge; 4] = [
    Edge::TopLeft,
    Edge::TopRight,
    Edge::BottomRight,
    Edge::BottomLeft,
];

/// How round the corners are asked to be, in points (0: not rounded).
pub fn radius_of(config: &gevrek_model::settings::ShellConfig) -> u32 {
    config.screen_corners.min(64)
}

/// The displays of the window manager's state, each by its name (as the
/// panels have it), all of it in pixels, and its scale.
// (The Windows half's: Linux's host places the corners itself.)
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn wholes(state: &Value) -> Vec<(String, Rect, f32)> {
    crate::panel::displays(state)
        .into_iter()
        .filter_map(|(name, monitor)| {
            let whole = crate::panel::rect_of(&monitor["position"], &monitor["size"])?;
            let scale = monitor["scale"]
                .as_f64()
                .filter(|scale| scale.is_finite() && *scale >= 0.5)
                .unwrap_or(1.0) as f32;
            Some((name, whole, scale))
        })
        .collect()
}

/// Where the square of one corner of a display is, `side` pixels wide.
// (The Windows half's: Linux's host places the corners itself.)
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn square_at(whole: Rect, corner: Edge, side: i32) -> Rect {
    let (x, y, width, height) = whole;
    let side = side.clamp(1, width.min(height).max(1));
    let (left, top) = match corner {
        Edge::TopRight => (x + width - side, y),
        Edge::BottomRight => (x + width - side, y + height - side),
        Edge::BottomLeft => (x, y + height - side),
        _ => (x, y),
    };
    (left, top, side, side)
}

/// The surface of one corner: over everything, the pointer going
/// through it, in the whole display (not in what the panels leave).
pub fn place_of(corner: Edge, side: u32, output: Option<String>) -> Place {
    Place {
        name: "gevrek-screen-corner".to_string(),
        edge: corner,
        level: Level::Marks,
        width: side,
        height: side,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Never,
        margin: 0,
        output,
    }
}

/// The curve of one corner in a square: from the display's corner, round
/// about the square's other corner.
pub fn curve_of(square: egui::Rect, corner: Edge) -> Flare {
    let (at, centre) = match corner {
        Edge::TopRight => (square.right_top(), square.left_bottom()),
        Edge::BottomRight => (square.right_bottom(), square.left_top()),
        Edge::BottomLeft => (square.left_bottom(), square.right_top()),
        _ => (square.left_top(), square.right_bottom()),
    };
    Flare { at, centre }
}

/// Draw one corner: black outside its curve, nothing inside it.
pub fn draw(ui: &mut egui::Ui, corner: Edge) {
    let square = ui.max_rect();
    ui.painter()
        .extend(curve_of(square, corner).shapes(egui::Color32::BLACK, None));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_corner_of_a_display_has_its_square() {
        let whole = (1920, 0, 2560, 1440);
        assert_eq!(square_at(whole, Edge::TopLeft, 12), (1920, 0, 12, 12));
        assert_eq!(square_at(whole, Edge::TopRight, 12), (4468, 0, 12, 12));
        assert_eq!(
            square_at(whole, Edge::BottomRight, 12),
            (4468, 1428, 12, 12)
        );
        assert_eq!(square_at(whole, Edge::BottomLeft, 12), (1920, 1428, 12, 12));
        // Never more than the display.
        assert_eq!(square_at((0, 0, 8, 8), Edge::TopLeft, 50), (0, 0, 8, 8));
    }

    #[test]
    fn the_curve_of_a_corner_starts_at_the_displays_corner() {
        let square = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(10.0, 10.0));
        for corner in CORNERS {
            let curve = curve_of(square, corner);
            assert!(square.contains_rect(curve.square()));
            assert_eq!(curve.square(), square);
            // The display's corner is black, the opposite one is not.
            assert!(square.contains(curve.at));
            assert_ne!(curve.at, curve.centre);
        }
        assert_eq!(curve_of(square, Edge::TopLeft).at, egui::pos2(0.0, 0.0));
        assert_eq!(
            curve_of(square, Edge::BottomRight).at,
            egui::pos2(10.0, 10.0)
        );
    }

    #[test]
    fn the_displays_are_read_whole_with_their_scale() {
        let state = json!({"monitors": [
            {"connector": "DP-1", "position": {"x": 0, "y": 0},
             "size": {"width": 2560, "height": 1440}, "scale": 1.5,
             "work_position": {"x": 0, "y": 40}, "work_size": {"width": 2560, "height": 1400}},
            {"connector": "HDMI-A-1", "position": {"x": 2560, "y": 0},
             "size": {"width": 1920, "height": 1080}},
        ]});
        assert_eq!(
            wholes(&state),
            vec![
                ("DP-1".to_string(), (0, 0, 2560, 1440), 1.5),
                ("HDMI-A-1".to_string(), (2560, 0, 1920, 1080), 1.0),
            ]
        );
    }
}
