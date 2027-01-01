//! The layout picker uses the engine once to make a set of reference diagrams.
use crate::{document::Document, preview::layout_rects};
use egui::{vec2, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use gevrek_model::{layout::LayoutType, settings::WorkspaceProfile};
use gevrek_ui::{
    theme::{mix, Palette},
    widgets,
};
use std::sync::LazyLock;

const PATH: &str = "/desktop/layouts/layout";

struct Tile {
    layout: LayoutType,
    name: &'static str,
    windows: Vec<Rect>,
}

static TILES: LazyLock<Vec<Tile>> = LazyLock::new(|| {
    use LayoutType::*;
    [
        (BSP, "Binary split"),
        (MasterStack, "Main & stack"),
        (Grid, "Grid"),
        (Columns, "Columns"),
        (Monocle, "Monocle"),
        (Floating, "Floating"),
        (Dwindle, "Dwindle"),
        (Rows, "Rows"),
        (CenteredMaster, "Centred"),
        (UltrawideVerticalStack, "Ultrawide"),
        (Spiral, "Spiral"),
        (Scrolling, "Scrolling"),
        (Space, "Space"),
    ]
    .into_iter()
    .map(|(layout, name)| {
        let profile = WorkspaceProfile {
            layout: Some(layout),
            ..Default::default()
        };
        // Use a full display so minimum window sizes do not force a grid.
        // Floating windows have a fixed cascade offset, clearer at quarter size.
        let factor = if layout == Floating { 1 } else { 4 };
        let windows = layout_rects(
            &profile,
            &Default::default(),
            &Default::default(),
            5,
            (480 * factor, 270 * factor),
        )
        .into_iter()
        .map(|win| {
            Rect::from_min_size(
                egui::pos2(win.x as f32 / factor as f32, win.y as f32 / factor as f32),
                vec2(win.width as f32, win.height as f32) / factor as f32,
            )
        })
        .collect();
        Tile {
            layout,
            name,
            windows,
        }
    })
    .collect()
});

pub fn layouts(ui: &mut Ui, doc: &mut Document, p: &Palette, compact: bool) -> bool {
    let Some(config) = doc.config() else {
        return false;
    };
    let current = config.desktop.layouts.layout;
    let mut more = false;
    widgets::card(ui, "Default layout", |ui| {
        ui.colored_label(p.muted, "Applies to workspaces without their own layout.");
        ui.add_space(4.0);
        let mut chosen = None;
        // Include the current choice even when it is outside the shortlist.
        let tiles = if compact { &TILES[..6] } else { &TILES[..] };
        let extra = compact
            .then(|| TILES[6..].iter().find(|tile| tile.layout == current))
            .flatten();
        let gap = ui.spacing().item_spacing.x;
        let columns = if ui.available_width() >= 720.0 {
            6
        } else if ui.available_width() >= 350.0 {
            3
        } else {
            2
        };
        let width = ((ui.available_width() + gap) / columns as f32 - gap).floor();
        for row in tiles.chunks(columns) {
            ui.horizontal(|ui| {
                for tile in row {
                    let tile = if tile.layout == LayoutType::Floating {
                        extra.unwrap_or(tile)
                    } else {
                        tile
                    };
                    let selected = current == tile.layout;
                    let (rect, response, bg) = choice(ui, p, width, tile.name, selected);
                    let paint = ui.painter_at(rect);
                    let scale = ((width - 22.0) / 480.0).min(0.19);
                    let origin = rect.center_top() + vec2(-240.0 * scale, 37.0 - 135.0 * scale);
                    for (i, win) in tile.windows.iter().enumerate().rev() {
                        let area = Rect::from_min_size(
                            origin + win.min.to_vec2() * scale,
                            win.size() * scale,
                        )
                        .shrink(1.0);
                        if area.is_positive() {
                            paint.rect(
                                area,
                                3.0,
                                if i == 0 {
                                    p.accent
                                } else {
                                    mix(bg, p.muted, 0.65)
                                },
                                Stroke::new(1.0, bg),
                                StrokeKind::Inside,
                            );
                        }
                    }
                    if response.on_hover_text(tile.layout.description()).clicked() {
                        chosen = Some(tile.layout);
                    }
                }
            });
        }
        if let Some(layout) = chosen {
            doc.set(PATH, serde_json::json!(layout));
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(p.muted, format!("Selected · {}", current.display_name()));
            if compact {
                more = ui.link("All 13 layouts and spacing").clicked();
            }
            if doc.differs_from_default(PATH) && ui.link("Reset layout").clicked() {
                doc.reset(PATH);
            }
        });
    });
    more
}

pub fn quick_settings(ui: &mut Ui, doc: &mut Document, p: &Palette) {
    widgets::card(ui, "Quick settings", |ui| {
        for (path, title, detail) in [
            (
                "/desktop/appearance/border_enabled",
                "Window borders",
                "Outline windows to make their edges easier to see.",
            ),
            (
                "/desktop/focus/focus_follows_mouse",
                "Focus follows mouse",
                "Focus a window when the pointer moves over it.",
            ),
            (
                "/desktop/animations/reduce_motion",
                "Reduce motion",
                "Skip sliding transitions while keeping fades.",
            ),
        ] {
            let Some(mut on) = doc.get(path).and_then(|v| v.as_bool()) else {
                continue;
            };
            ui.push_id(path, |ui| {
                ui.horizontal(|ui| {
                    if widgets::switch(ui, &mut on).changed() {
                        doc.set(path, on.into());
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(egui::RichText::new(title).color(p.text));
                        ui.label(egui::RichText::new(detail).size(13.0).color(p.muted));
                    });
                });
            });
        }
    });
}

pub(crate) fn choice(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    name: &str,
    selected: bool,
) -> (Rect, egui::Response, egui::Color32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 96.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name));
    let hot = response.hovered() || response.has_focus();
    let paint = ui.painter_at(rect);
    let bg = if selected {
        mix(p.surface, p.accent, 0.15)
    } else if hot {
        p.control_hover()
    } else {
        p.control
    };
    paint.rect(
        rect,
        9.0,
        bg,
        Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected || hot { p.accent } else { p.border },
        ),
        StrokeKind::Inside,
    );
    paint.text(
        rect.center_bottom() - vec2(0.0, 17.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(13.0),
        p.text,
    );

    (rect, response, bg)
}

pub fn panel_position(ui: &mut Ui, doc: &mut Document, pointer: &str, p: &Palette) {
    let path = format!("{pointer}/edge");
    let current = doc
        .get(&path)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("top");
    let mut chosen = None;
    let columns = if ui.available_width() < 390.0 { 2 } else { 4 };
    let width = ((ui.available_width() - ui.spacing().item_spacing.x * (columns - 1) as f32)
        / columns as f32)
        .floor();
    for row in ["Top", "Bottom", "Left", "Right"].chunks(columns) {
        ui.horizontal(|ui| {
            for &name in row {
                let selected = current.eq_ignore_ascii_case(name);
                let (rect, response, bg) = choice(ui, p, width, name, selected);
                let paint = ui.painter_at(rect);
                let screen = Rect::from_center_size(
                    rect.center_top() + vec2(0., 37.),
                    vec2((width - 20.).clamp(36., 94.), 54.),
                );
                paint.rect_filled(screen, 4., mix(bg, p.muted, 0.36));
                let mut body = screen.shrink(3.);
                let bar = match name {
                    "Top" => {
                        body.min.y += 9.;
                        screen.split_top_bottom_at_y(screen.top() + 7.).0
                    }
                    "Bottom" => {
                        body.max.y -= 9.;
                        screen.split_top_bottom_at_y(screen.bottom() - 7.).1
                    }
                    "Left" => {
                        body.min.x += 9.;
                        screen.split_left_right_at_x(screen.left() + 7.).0
                    }
                    _ => {
                        body.max.x -= 9.;
                        screen.split_left_right_at_x(screen.right() - 7.).1
                    }
                };
                paint.rect_filled(bar, 2., if selected { p.accent } else { p.text });
                let (left, right) = body.split_left_right_at_x(body.center().x);
                for pane in [left, right] {
                    paint.rect_filled(pane.shrink(1.), 2., bg);
                }
                if response.clicked() && !selected {
                    chosen = Some(name);
                }
            }
        });
    }
    if let Some(name) = chosen {
        doc.set(&path, name.to_ascii_lowercase().into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_a_panel_only_changes_the_edge_and_can_be_undone() {
        let mut doc = Document::new(&Default::default());
        let before = doc.value().clone();
        let pointer = crate::panels_page::PanelsPage::default().pointer();
        let path = format!("{pointer}/edge");
        let ctx = egui::Context::default();
        let palette = gevrek_ui::theme::pal(&ctx);
        let pos = egui::pos2(700., 42.);
        for events in [
            vec![],
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 180.))),
                    ..Default::default()
                },
                |ui| panel_position(ui, &mut doc, &pointer, &palette),
            );
            out.textures_delta.clear();
        }
        let mut expected = before.clone();
        *expected.pointer_mut(&path).unwrap() = "right".into();
        assert_eq!(doc.get(&path).unwrap(), "right");
        assert_eq!(doc.value(), &expected);
        assert!(doc.undo());
        assert_eq!(doc.value(), &before);
    }

    #[test]
    fn every_layout_has_a_preview_and_round_trips() {
        let mut doc = Document::new(&Default::default());
        for layout in LayoutType::all() {
            let tile = TILES.iter().find(|t| t.layout == layout).unwrap();
            assert!(!tile.windows.is_empty(), "{layout:?}");
            doc.set(PATH, serde_json::json!(layout));
            assert_eq!(doc.config().unwrap().desktop.layouts.layout, layout);
        }
    }
}
