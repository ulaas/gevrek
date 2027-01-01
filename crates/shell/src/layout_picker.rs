//! Layout diagrams are drawn in logical points, including on narrow side panels.
use egui::{pos2, vec2, Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind, Ui};
use gevrek_model::layout::LayoutType;
use gevrek_ui::theme::{mix, Palette};
use std::sync::LazyLock;

static LAYOUTS: LazyLock<Vec<(LayoutType, String)>> = LazyLock::new(|| {
    LayoutType::all()
        .into_iter()
        .map(|layout| (layout, super::panel::layout_name(layout)))
        .collect()
});

pub fn lookup(name: &str) -> Option<LayoutType> {
    LAYOUTS
        .iter()
        .find(|(_, key)| key.eq_ignore_ascii_case(name))
        .map(|(kind, _)| *kind)
}

pub fn diagram(
    painter: &egui::Painter,
    rect: Rect,
    layout: LayoutType,
    primary: Color32,
    secondary: Color32,
) {
    use LayoutType::*;
    // Logical canvas of 12 by 8. The first pane gets the focus colour.
    let panes: &[[u8; 4]] = match layout {
        BSP => &[[0, 0, 6, 8], [6, 0, 12, 4], [6, 4, 9, 8], [9, 4, 12, 8]],
        Grid => &[[0, 0, 6, 4], [6, 0, 12, 4], [0, 4, 6, 8], [6, 4, 12, 8]],
        Columns => &[[0, 0, 4, 8], [4, 0, 8, 8], [8, 0, 12, 8]],
        Rows => &[[0, 0, 12, 3], [0, 3, 12, 5], [0, 5, 12, 8]],
        Monocle => &[[0, 0, 12, 8]],
        MasterStack => &[[0, 0, 7, 8], [7, 0, 12, 4], [7, 4, 12, 8]],
        CenteredMaster => &[[3, 0, 9, 8], [0, 0, 3, 8], [9, 0, 12, 8]],
        UltrawideVerticalStack => &[[0, 0, 8, 8], [8, 0, 12, 3], [8, 3, 12, 5], [8, 5, 12, 8]],
        Spiral => &[[0, 0, 7, 8], [7, 0, 12, 5], [10, 5, 12, 8], [7, 5, 10, 8]],
        Dwindle => &[
            [0, 0, 6, 8],
            [6, 0, 12, 4],
            [6, 4, 9, 8],
            [9, 4, 12, 6],
            [9, 6, 12, 8],
        ],
        Floating => &[[0, 3, 7, 8], [3, 1, 10, 6], [6, 0, 12, 4]],
        Space => &[
            [4, 2, 9, 6],
            [0, 0, 4, 3],
            [9, 0, 12, 4],
            [1, 5, 4, 8],
            [7, 6, 11, 8],
        ],
        Scrolling => &[[2, 0, 7, 8], [0, 0, 2, 8], [7, 0, 11, 8], [11, 0, 12, 8]],
    };
    let point = |x: u8, y: u8| {
        pos2(
            rect.left() + rect.width() * x as f32 / 12.,
            rect.top() + rect.height() * y as f32 / 8.,
        )
    };
    let large = rect.width() > 24.;
    for (i, &[x, y, r, b]) in panes.iter().enumerate().rev() {
        let pane =
            Rect::from_min_max(point(x, y), point(r, b)).shrink(if large { 1.25 } else { 0.55 });
        if pane.is_positive() {
            painter.rect_filled(
                pane,
                if large { 2.5 } else { 0.8 },
                if i == 0 { primary } else { secondary },
            );
        }
    }
}

const COLS: usize = 3;
/// A layout's height, and the gap to the next row.
const CARD: f32 = 69.;
const GAP: f32 = 7.;

/// As high as its rows need, with the title above and the words below them.
pub fn size() -> egui::Vec2 {
    let rows = LAYOUTS.len().div_ceil(COLS);
    vec2(414., 102. + rows as f32 * (CARD + GAP))
}

pub fn show(ui: &mut Ui, p: &Palette, current: &str) -> Option<LayoutType> {
    let mut chosen = None;
    let id = ui.scope_id().with("layout cursor");
    let count = LAYOUTS.len();
    let current = lookup(current);
    let active = LAYOUTS
        .iter()
        .position(|(layout, _)| Some(*layout) == current)
        .unwrap_or(0);
    let mut cursor = ui.ctx().data(|d| d.get_temp::<usize>(id));
    let mut at = cursor.unwrap_or(active);
    let press = |key| {
        ui.ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
    };
    for (key, offset) in [
        (Key::ArrowLeft, count - 1),
        (Key::ArrowRight, 1),
        (Key::ArrowDown, COLS),
        (Key::ArrowUp, count - COLS),
    ] {
        if press(key) {
            at = (at + offset) % count;
            cursor = Some(at);
        }
    }
    if press(Key::Home) {
        cursor = Some(0);
    }
    if press(Key::End) {
        cursor = Some(count - 1);
    }
    if let Some(index) = cursor {
        ui.ctx().data_mut(|d| d.insert_temp(id, index));
    }
    let mut description = cursor.unwrap_or(active);
    if press(Key::Enter) || press(Key::Space) {
        chosen = Some(LAYOUTS[description].0);
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(13)
                .corner_radius(14)
                .stroke(Stroke::new(1., p.border)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            ui.horizontal(|ui| {
                super::surface::title(
                    ui,
                    p,
                    gevrek_ui::theme::icons::SQUARES_FOUR,
                    "Window layout",
                )
            });
            let width = ((ui.available_width() - 14.) / 3.).floor();
            for (row, layouts) in LAYOUTS.chunks(COLS).enumerate() {
                ui.horizontal(|ui| {
                    for (column, (kind, key)) in layouts.iter().enumerate() {
                        let index = row * COLS + column;
                        let selected = Some(*kind) == current;
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width, CARD), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                true,
                                selected,
                                kind.display_name(),
                            )
                        });
                        let hot = response.hovered() || cursor == Some(index);
                        if response.hovered() {
                            description = index;
                        }
                        let background = if selected {
                            mix(p.control, p.accent, 0.18)
                        } else if hot {
                            p.control_hover()
                        } else {
                            p.control
                        };
                        let paint = ui.painter_at(rect);
                        paint.rect(
                            rect,
                            9.,
                            background,
                            Stroke::new(
                                if hot { 2. } else { 1. },
                                if selected || hot { p.accent } else { p.border },
                            ),
                            StrokeKind::Inside,
                        );
                        diagram(
                            &paint,
                            Rect::from_center_size(
                                rect.center_top() + vec2(0., 24.),
                                vec2(54., 34.),
                            ),
                            *kind,
                            p.accent,
                            mix(background, p.text, 0.48),
                        );
                        let label = match kind {
                            LayoutType::UltrawideVerticalStack => "Ultrawide".to_owned(),
                            LayoutType::CenteredMaster => "Centred master".to_owned(),
                            _ => super::panel::layout_label(key),
                        };
                        paint.text(
                            rect.center_bottom() - vec2(0., 15.),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(12.5),
                            p.text,
                        );
                        if response.clicked() {
                            chosen = Some(*kind);
                        }
                    }
                });
            }
            ui.colored_label(p.muted, LAYOUTS[description].0.description());
        });
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrows_move_across_rows_from_the_active_layout() {
        let ctx = egui::Context::default();
        let palette = gevrek_ui::theme::pal(&ctx);
        let mut result = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                events: [Key::ArrowDown, Key::ArrowRight, Key::Enter]
                    .into_iter()
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    })
                    .collect(),
                ..Default::default()
            },
            |ui| {
                result = show(ui, &palette, "Grid");
            },
        );
        out.textures_delta.clear();
        assert_eq!(result, Some(LayoutType::UltrawideVerticalStack));
    }
    #[test]
    fn every_layout_and_its_description_fit() {
        let ctx = egui::Context::default();
        gevrek_ui::theme::install_fonts(&ctx, false);
        let settings = gevrek_ui::Settings::default();
        let palette = settings.resolve(egui::Theme::Dark, Color32::from_rgb(64, 224, 208));
        gevrek_ui::theme::apply(&ctx, &palette, &settings);
        for (layout, name) in LAYOUTS.iter() {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size())),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(ui, &palette, name);
            });
            out.textures_delta.clear();
            let texts: Vec<(String, f32)> = out
                .shapes
                .iter()
                .filter_map(|one| match &one.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_string(),
                        text.visual_bounding_rect().bottom(),
                    )),
                    _ => None,
                })
                .collect();
            assert!(texts.iter().any(|(text, _)| text == layout.description()));
            for (text, bottom) in texts {
                assert!(bottom <= size().y - 8., "{name}: {text:?} ends at {bottom}");
            }
        }
    }
    #[test]
    #[ignore = "render the layout picker"]
    fn the_layout_picker_is_drawn_to_be_looked_at() {
        let ctx = egui::Context::default();
        let s = gevrek_ui::Settings::default();
        gevrek_ui::theme::install_fonts(&ctx, false);
        let p = s.resolve(egui::Theme::Dark, Color32::from_rgb(64, 224, 208));
        gevrek_ui::theme::apply(&ctx, &p, &s);
        let mut paint =
            gevrek_ui::picture::Painter::sized((size().x as u32, size().y as u32)).unwrap();
        let data = paint.frame_of(&ctx, 0., vec![], |ui| {
            show(ui, &p, "Grid");
        });
        paint
            .save(
                &data,
                std::path::Path::new(&std::env::var("GEVREK_LOOK_OUT").unwrap()),
            )
            .unwrap();
    }
}
