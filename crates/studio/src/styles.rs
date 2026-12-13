//! Presets edit only the listed leaves. Everything else (including extensions
//! and accessibility settings) stays part of the same undoable draft.
use crate::document::Document;
use egui::{vec2, Color32, Rect, Stroke, StrokeKind, Ui};
use gevrek_ui::{
    theme::{self, mix},
    widgets,
};
use serde_json::{json, Value};
use std::sync::LazyLock;

struct Style {
    name: &'static str,
    hint: &'static str,
    patch: Value,
}

static PANELS: LazyLock<[Style; 4]> = LazyLock::new(|| {
    [
        Style {
            name: "Slate",
            hint: "A flush graphite bar with named workspaces.",
            patch: json!({
                "style": "bar",
                "height": 38,
                "floating": false,
                "background": [20, 23, 34],
                "text": [229, 233, 246],
                "accent": null,
                "opacity": 244,
                "outline": 0,
                "shadow": false,
                "workspaces": {"style": "tabs"},
            }),
        },
        Style {
            name: "Lagoon",
            hint: "Floating teal islands with compact workspace pills.",
            patch: json!({
                "style": "islands",
                "height": 40,
                "floating": true,
                "margin": 7,
                "corner_radius": 16,
                "background": [15, 37, 43],
                "text": [223, 249, 247],
                "accent": [86, 231, 206],
                "opacity": 242,
                "outline": 1,
                "shadow": true,
                "workspaces": {"style": "pills"},
            }),
        },
        Style {
            name: "Dusk",
            hint: "A floating violet bar with an icon for the focused workspace.",
            patch: json!({
                "style": "bar",
                "height": 42,
                "floating": true,
                "margin": 8,
                "corner_radius": 14,
                "background": [35, 27, 52],
                "text": [243, 233, 255],
                "accent": [204, 166, 255],
                "opacity": 245,
                "outline": 1,
                "shadow": true,
                "workspaces": {"style": "focus"},
            }),
        },
        Style {
            name: "Paper",
            hint: "A compact light bar with minimal workspace labels.",
            patch: json!({
                "style": "bar",
                "height": 34,
                "floating": false,
                "background": [239, 243, 250],
                "text": [30, 40, 62],
                "accent": [29, 86, 181],
                "opacity": 252,
                "outline": 0,
                "shadow": false,
                "workspaces": {"style": "minimal"},
            }),
        },
    ]
});
static FRAMES: LazyLock<[Style; 4]> = LazyLock::new(|| {
    [
        Style {
            name: "Crisp",
            hint: "A thin, square frame with no shadow.",
            patch: json!({
                "border_enabled": true,
                "border_width": 2,
                "effects": {"corner_radius": 0, "shadow": {"enabled": false}, "glow": {"enabled": false}, "gradient": {"enabled": false}},
            }),
        },
        Style {
            name: "Soft",
            hint: "Rounded corners and a soft, offset shadow.",
            patch: json!({
                "border_enabled": true,
                "border_width": 2,
                "effects": {"corner_radius": 12, "shadow": {"enabled": true, "radius": 24, "offset_y": 6, "opacity": 125, "inactive_opacity": 70}, "glow": {"enabled": false}, "gradient": {"enabled": false}},
            }),
        },
        Style {
            name: "Halo",
            hint: "A focused accent glow and a quiet inactive frame.",
            patch: json!({
                "border_enabled": true,
                "border_width": 3,
                "effects": {"corner_radius": 14, "shadow": {"enabled": false}, "glow": {"enabled": true, "radius": 16, "color": null, "opacity": 160, "inactive_opacity": 0}, "gradient": {"enabled": false}},
            }),
        },
        Style {
            name: "Aurora",
            hint: "An accent-to-violet gradient, shadow and subtle glow.",
            patch: json!({
                "border_enabled": true,
                "border_width": 3,
                "effects": {"corner_radius": 12, "shadow": {"enabled": true, "radius": 18, "offset_y": 4, "opacity": 96}, "glow": {"enabled": true, "radius": 10, "opacity": 90, "inactive_opacity": 0}, "gradient": {"enabled": true, "active_end": [190, 117, 255], "angle": 35.0, "spin_seconds": 0.0}},
            }),
        },
    ]
});

fn motion(name: &'static str, hint: &'static str, curve: &str, ms: u32) -> Style {
    Style {
        name,
        hint,
        patch: json!({"layout":{"duration_ms":ms,"curve":curve},"window":{"duration_ms":ms+20,"curve":curve},"workspace":{"duration_ms":ms+40,"curve":curve},"border":{"duration_ms":ms*2/3,"curve":"ease_out"}}),
    }
}
static MOTION: LazyLock<[Style; 4]> = LazyLock::new(|| {
    [
        motion(
            "Quick",
            "Short movements with a fast start.",
            "cubic_out",
            120,
        ),
        motion("Smooth", "Ease in and out over 200 ms.", "ease_in_out", 200),
        motion(
            "Spring",
            "Fast response with a soft landing.",
            "spring",
            300,
        ),
        motion(
            "Bounce",
            "An elastic finish that overshoots slightly.",
            "spring_bouncy",
            380,
        ),
    ]
});

fn includes(value: &Value, patch: &Value) -> bool {
    match patch.as_object() {
        Some(fields) => fields
            .iter()
            .all(|(key, part)| value.get(key).is_some_and(|v| includes(v, part))),
        None => value == patch,
    }
}
fn apply(value: &mut Value, patch: &Value) {
    if let Some(fields) = patch.as_object() {
        for (key, part) in fields {
            apply(&mut value[key], part);
        }
    } else {
        *value = patch.clone();
    }
}

#[derive(Clone, Copy)]
pub enum Gallery<'a> {
    Panel(&'a str),
    Frames,
    Motion,
}

impl Gallery<'_> {
    pub fn show(self, ui: &mut Ui, doc: &mut Document) {
        let (title, path, styles) = match self {
            Self::Panel(path) => ("Panel styles", path, &*PANELS),
            Self::Frames => ("Window decorations", "/desktop/appearance", &*FRAMES),
            Self::Motion => ("Motion presets", "/desktop/animations", &*MOTION),
        };
        if doc.config().is_none() {
            return;
        }
        let Some(value) = doc.get(path) else {
            return;
        };
        let p = theme::pal(ui.ctx());
        let mut chosen = None;
        widgets::card(ui, title, |ui| {
            let columns = if ui.available_width() < 420. { 2 } else { 4 };
            let width = ((ui.available_width()
                - ui.spacing().item_spacing.x * (columns - 1) as f32)
                / columns as f32)
                .floor();
            let mut detail = match self {
                Self::Panel(_) => {
                    "Changes colours, shape and workspace markers. Keeps modules and pins."
                }
                Self::Frames => {
                    "Adjusts borders, corners, shadows and glow. Keeps your desktop accent."
                }
                Self::Motion => {
                    "Changes timing and easing. Keeps animation switches, speed and reduced motion."
                }
            };
            for row in styles.chunks(columns) {
                ui.horizontal(|ui| {
                    for style in row {
                        let selected = includes(value, &style.patch);
                        let (rect, response, bg) =
                            crate::simple::choice(ui, &p, width, style.name, selected);
                        let paint = ui.painter_at(rect);
                        let center = rect.center_top() + vec2(0., 37.);
                        let area = Rect::from_center_size(
                            center,
                            vec2((width - 18.).clamp(40., 108.), 46.),
                        );
                        match self {
                            Self::Panel(_) => {
                                let rgb = |key: &str, default: Color32| {
                                    let c = &style.patch[key];
                                    if c.is_null() {
                                        return default;
                                    }
                                    let channel = |i: usize| c[i].as_u64().unwrap_or(0) as u8;
                                    Color32::from_rgb(channel(0), channel(1), channel(2))
                                };
                                let ground = rgb("background", bg);
                                let accent = rgb("accent", p.accent);
                                let ink = rgb("text", p.text);
                                let bar = area.shrink2(vec2(0., 9.));
                                let floating = style.patch["floating"] == true;
                                if style.patch["style"] == "islands" {
                                    let (l, r) = bar.split_left_right_at_x(bar.center().x);
                                    for piece in [l, r] {
                                        paint.rect_filled(piece.shrink(2.), 10., ground);
                                    }
                                } else {
                                    paint.rect_filled(bar, if floating { 10. } else { 3. }, ground);
                                }
                                for (index, x) in [0.17, 0.34, 0.69, 0.83].into_iter().enumerate() {
                                    let pos = bar.left_center() + vec2(bar.width() * x, 0.);
                                    paint.circle_filled(
                                        pos,
                                        if index == 0 { 5. } else { 2.5 },
                                        if index == 0 { accent } else { ink },
                                    );
                                }
                            }
                            Self::Frames => {
                                let effects = &style.patch["effects"];
                                let round =
                                    effects["corner_radius"].as_u64().unwrap_or(0) as f32 * 0.55;
                                let frame = area.shrink2(vec2(10., 4.));
                                if effects["shadow"]["enabled"] == true {
                                    paint.rect_filled(
                                        frame.translate(vec2(2., 5.)),
                                        round,
                                        Color32::from_black_alpha(90),
                                    );
                                }
                                if effects["glow"]["enabled"] == true {
                                    for n in 1..=5 {
                                        paint.rect_stroke(
                                            frame.expand(n as f32),
                                            round,
                                            Stroke::new(
                                                1.,
                                                p.accent.gamma_multiply((6 - n) as f32 * 0.055),
                                            ),
                                            StrokeKind::Outside,
                                        );
                                    }
                                }
                                paint.rect(
                                    frame,
                                    round,
                                    p.surface,
                                    Stroke::new(2., p.accent),
                                    StrokeKind::Inside,
                                );
                                if effects["gradient"]["enabled"] == true {
                                    paint
                                        .with_clip_rect(frame.split_left_right_at_x(center.x).1)
                                        .rect_stroke(
                                            frame,
                                            round,
                                            Stroke::new(2., Color32::from_rgb(190, 117, 255)),
                                            StrokeKind::Inside,
                                        );
                                }
                                paint.rect_filled(
                                    Rect::from_min_size(
                                        frame.min + vec2(6., 7.),
                                        vec2(frame.width() * 0.4, 3.),
                                    ),
                                    1.,
                                    p.muted,
                                );
                            }
                            Self::Motion => {
                                let curve: gevrek_model::settings::AnimationCurve =
                                    serde_json::from_value(style.patch["layout"]["curve"].clone())
                                        .unwrap_or_default();
                                let point = |t: f32| {
                                    area.left_bottom()
                                        + vec2(
                                            area.width() * t,
                                            -area.height() * (0.08 + 0.78 * curve.sample(t)),
                                        )
                                };
                                paint.line_segment(
                                    [area.left_bottom(), area.right_bottom()],
                                    Stroke::new(1., mix(bg, p.text, 0.24)),
                                );
                                paint.add(egui::Shape::line(
                                    (0..=40).map(|i| point(i as f32 / 40.)).collect(),
                                    Stroke::new(2., p.accent),
                                ));
                                paint.circle_filled(point(0.5), 3., p.text);
                            }
                        }
                        if response.hovered() || response.has_focus() {
                            detail = style.hint;
                        }
                        if response.clicked() && !selected {
                            chosen = Some(style);
                        }
                    }
                });
            }
            ui.colored_label(p.muted, detail);
        });
        if let Some(style) = chosen {
            doc.edit(path, |value| apply(value, &style.patch));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_style_is_valid_and_undoable_and_keeps_custom_fields() {
        let panel = crate::panels_page::PanelsPage::default().pointer();
        for (path, styles) in [
            (&*panel, &*PANELS),
            ("/desktop/animations", &*MOTION),
            ("/desktop/appearance", &*FRAMES),
        ] {
            for style in styles {
                let mut doc = Document::new(&Default::default());
                doc.set("/desktop/animations/reduce_motion", true.into());
                doc.set(&format!("{panel}/name"), "Personal".into());
                let before = doc.value().clone();
                let changed = doc.edit(path, |v| apply(v, &style.patch));
                assert!(doc.config().is_some(), "{} {:?}", style.name, doc.error());
                assert!(includes(doc.get(path).unwrap(), &style.patch));
                assert!(doc.config().unwrap().desktop.animations.reduce_motion);
                assert_eq!(doc.get(&format!("{panel}/name")).unwrap(), "Personal");
                if changed {
                    assert!(doc.undo());
                }
                assert_eq!(doc.value(), &before);
            }
        }
    }
}
