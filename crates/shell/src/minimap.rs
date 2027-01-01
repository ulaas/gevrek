//! The map of a space in a corner of its display (`desktop.shell.space_map`):
//! the windows on its canvas and the part that is in view. What it shows and
//! how it is drawn is the same on every system; the surface is each system's
//! own.

use crate::canvas_map::CanvasMap;
use gevrek_model::settings::{ScreenCorner, SpaceMapProfile, SpaceMapShown};
use gevrek_shellkit::{Edge, Keyboard, Level, Place};
use gevrek_ui::theme;
use serde_json::Value;

/// What the map of one display shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Minimap {
    pub map: CanvasMap,
    pub focused: Option<u64>,
    pub corner: ScreenCorner,
}

/// How far the map is from the edges of the room it is in, and its card
/// from what is drawn on it.
pub const GAP: i32 = 12;
const INSIDE: f32 = 8.0;

/// The map for this display of the state. `None`: none is shown there.
pub fn of(monitor: &Value, profile: &SpaceMapProfile) -> Option<Minimap> {
    if profile.shown == SpaceMapShown::Never {
        return None;
    }
    let shown = &monitor["workspace"]["id"];
    let workspace = monitor["workspaces"]
        .as_array()?
        .iter()
        .find(|workspace| &workspace["id"] == shown)?;
    // (From far away the space is its own map.)
    if workspace["canvas"]["from_far"].as_bool() == Some(true) {
        return None;
    }
    let map = crate::canvas_map::of(workspace)?;
    if profile.shown == SpaceMapShown::Needed && !map.goes_on_beyond() {
        return None;
    }
    let focused = workspace["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|window| window["is_focused"].as_bool() == Some(true))
        .and_then(|window| window["window_id"].as_u64());
    Some(Minimap {
        map,
        focused,
        corner: profile.corner,
    })
}

/// The size of its surface, in logical pixels: what the card may fill.
pub fn size(profile: &SpaceMapProfile) -> (u32, u32) {
    let width = profile.width.clamp(120, 480);
    (width, width * 7 / 10)
}

/// Its surface: over the windows, in its corner of what the panels leave.
pub fn place_of(profile: &SpaceMapProfile, output: Option<String>) -> Place {
    let (width, height) = size(profile);
    Place {
        name: "gevrek-space-map".to_string(),
        edge: match profile.corner {
            ScreenCorner::TopLeft => Edge::TopLeft,
            ScreenCorner::TopRight => Edge::TopRight,
            ScreenCorner::BottomLeft => Edge::BottomLeft,
            ScreenCorner::BottomRight => Edge::BottomRight,
        },
        level: Level::Above,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Never,
        margin: GAP,
        output,
    }
}

/// Where the card is on the surface: as large as the canvas' shape asks
/// for, in the corner.
fn card_of(seen: &Minimap, room: egui::Rect) -> egui::Rect {
    let most = room.size() - egui::Vec2::splat(2.0 * INSIDE);
    let size = seen.map.size_within(most) + egui::Vec2::splat(2.0 * INSIDE);
    let align = match seen.corner {
        ScreenCorner::TopLeft => egui::Align2::LEFT_TOP,
        ScreenCorner::TopRight => egui::Align2::RIGHT_TOP,
        ScreenCorner::BottomLeft => egui::Align2::LEFT_BOTTOM,
        ScreenCorner::BottomRight => egui::Align2::RIGHT_BOTTOM,
    };
    align.align_size_within_rect(size, room)
}

/// Draw it. The part of the surface it fills (the pointer reaches nothing
/// else), and the window that was pressed.
pub fn draw(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    seen: &Minimap,
) -> (egui::Rect, Option<u64>) {
    let card = card_of(seen, ui.max_rect());
    let response = ui.allocate_rect(card, egui::Sense::click());
    let painter = ui.painter();
    painter.rect(
        card.shrink(0.5),
        10.0,
        palette.surface.gamma_multiply(0.92),
        egui::Stroke::new(1.0, palette.border_strong()),
        egui::StrokeKind::Inside,
    );
    let room = card.shrink(INSIDE);
    let view = seen.map.on_map(&seen.map.view, room);
    painter.rect_filled(view, 3.0, palette.text.gamma_multiply(0.08));
    let under = response.hover_pos().and_then(|at| seen.map.at(at, room));
    for place in &seen.map.windows {
        let colour = if seen.focused == Some(place.window) {
            palette.accent
        } else {
            palette.text.gamma_multiply(if under == Some(place.window) {
                0.7
            } else {
                0.35
            })
        };
        let drawn = seen.map.on_map(place, room).shrink(1.0);
        painter.rect_filled(drawn, 2.0, colour);
    }
    painter.rect_stroke(
        view,
        3.0,
        egui::Stroke::new(1.5, palette.text.gamma_multiply(0.9)),
        egui::StrokeKind::Inside,
    );
    (card, under.filter(|_| response.clicked()))
}

/// What a press on a window of the map asks of the window manager.
pub fn goes_to(window: u64) -> String {
    serde_json::json!({
        "command": "focus_window",
        "selector": {"kind": "handle", "value": window},
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn display(canvas: Value) -> Value {
        json!({
            "workspace": { "id": 2 },
            "workspaces": [
                { "id": 1, "canvas": null },
                { "id": 2, "canvas": canvas, "detailed_windows": [
                    { "window_id": 7, "is_focused": false },
                    { "window_id": 8, "is_focused": true },
                ]},
            ],
        })
    }

    fn canvas(view_x: i32, from_far: bool) -> Value {
        json!({
            "view": { "x": view_x, "y": 0, "width": 1600, "height": 900 },
            "windows": [
                { "window_id": 7, "x": 0, "y": 0, "width": 800, "height": 900 },
                { "window_id": 8, "x": 800, "y": 0, "width": 800, "height": 900 },
            ],
            "from_far": from_far,
        })
    }

    #[test]
    fn a_space_has_its_map_while_something_is_out_of_view() {
        let usual = SpaceMapProfile::default();
        let found = of(&display(canvas(400, false)), &usual).expect("partly out of view");
        assert_eq!(found.focused, Some(8));
        assert_eq!(of(&display(canvas(0, false)), &usual), None, "all in view");
        assert_eq!(of(&display(canvas(400, true)), &usual), None, "from far");
        assert_eq!(of(&display(Value::Null), &usual), None, "no space");
        let with = |shown| SpaceMapProfile {
            shown,
            ..Default::default()
        };
        let always = with(SpaceMapShown::Always);
        assert!(of(&display(canvas(0, false)), &always).is_some());
        let never = with(SpaceMapShown::Never);
        assert_eq!(of(&display(canvas(400, false)), &never), None);
    }

    #[test]
    fn the_card_is_in_its_corner_and_a_press_goes_to_the_window_under_it() {
        let profile = SpaceMapProfile::default();
        let seen = of(&display(canvas(400, false)), &profile).unwrap();
        let (width, height) = size(&profile);
        let room =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32));
        let card = card_of(&seen, room);
        assert!(room.expand(0.01).contains_rect(card));
        assert!((card.max - room.max).length() < 0.01);

        let at = seen
            .map
            .on_map(&seen.map.windows[0], card.shrink(INSIDE))
            .center();
        let context = egui::Context::default();
        let palette = theme::pal(&context);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut asked = None;
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![press(true)],
            vec![press(false)],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(room),
                events,
                ..Default::default()
            };
            let mut out = context.run_ui(input, |ui| {
                asked = draw(ui, &palette, &seen).1;
            });
            out.textures_delta.clear();
        }
        assert_eq!(asked, Some(7));
        assert!(goes_to(7).contains("focus_window"));
    }

    #[test]
    #[ignore = "render the map of a space"]
    fn the_map_is_drawn_to_be_looked_at() {
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let palette = settings.resolve(egui::Theme::Dark, accent);
        theme::apply(&context, &palette, &settings);
        let seen = Minimap {
            map: crate::canvas_map::tests::some(),
            focused: Some(2),
            corner: ScreenCorner::BottomRight,
        };
        let mut paint =
            gevrek_ui::picture::Painter::sized(size(&SpaceMapProfile::default())).unwrap();
        let data = paint.frame_of(&context, 0.0, vec![], |ui| {
            draw(ui, &palette, &seen);
        });
        let out = std::env::var("GEVREK_LOOK_OUT").unwrap();
        paint.save(&data, std::path::Path::new(&out)).unwrap();
    }
}
