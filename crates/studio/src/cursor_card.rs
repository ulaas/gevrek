//! The pointer's card: gevrek's own sets, chosen by looking at them, and
//! how large the pointer is.
//!
//! A theme named for Linux alone (`platform.wayland.cursor_theme`, on the
//! System page) counts for more than the set; what is chosen here last is
//! what is meant, so a choice lets go of it.

use crate::document::Document;
use egui::{RichText, Sense, Ui};
use gevrek_cursors::{picture, CursorSet, Shape, FRAME_MS};
use gevrek_model::cursor::{CursorConfig, USUAL_SIZE};
use gevrek_ui::{icons, theme, widgets};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const PLACE: &str = "/desktop/cursor";
const WAYLAND: &str = "/desktop/platform/wayland";

/// What a tile shows of a set.
const SHOWN: [Shape; 4] = [Shape::Arrow, Shape::Hand, Shape::Text, Shape::Wait];

const TILE: egui::Vec2 = egui::vec2(172.0, 76.0);

/// What a picture was drawn for: the set, the shape, its size and moment.
type Which = (CursorSet, Shape, u32, usize);

#[derive(Default)]
pub struct CursorCard {
    drawn: HashMap<Which, egui::TextureHandle>,
}

/// Put a set or a size in the document, and let go of what Linux alone was
/// told of the same (`over`), as one step.
fn choose(document: &mut Document, key: &str, new: Value, over: (&str, Value)) {
    document.edit("/desktop", |desktop| {
        if let Some(cursor) = desktop["cursor"].as_object_mut() {
            cursor.insert(key.to_string(), new);
        }
        if let Some(wayland) = desktop["platform"]["wayland"].as_object_mut() {
            wayland.insert(over.0.to_string(), over.1);
        }
    });
}

impl CursorCard {
    pub fn show(&mut self, ui: &mut Ui, document: &mut Document) {
        let p = theme::pal(ui.ctx());
        let config: CursorConfig = document
            .config()
            .map(|config| config.desktop.cursor.clone())
            .unwrap_or_default();
        let named = document
            .get(&format!("{WAYLAND}/cursor_theme"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let named_size = document
            .get(&format!("{WAYLAND}/cursor_size"))
            .and_then(Value::as_u64)
            .unwrap_or(0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for set in CursorSet::OWN.into_iter().chain([CursorSet::System]) {
                let chosen = config.set == set;
                if self.tile(ui, set, chosen).clicked() && (!chosen || !named.is_empty()) {
                    if let Ok(value) = serde_json::to_value(set) {
                        choose(document, "set", value, ("cursor_theme", json!("")));
                    }
                }
            }
        });
        ui.add_space(8.0);

        let sizes = [
            (16, "Small"),
            (0, "Usual"),
            (32, "Large"),
            (48, "Larger"),
            (64, "Very large"),
            (96, "Largest"),
        ];
        let current = if config.size == USUAL_SIZE {
            0
        } else {
            config.size
        };
        let (picked, reset) = widgets::row(
            ui,
            "Size",
            "How large the pointer is, on every display.",
            config.size != 0,
            false,
            |ui| {
                widgets::segmented(
                    ui,
                    ui.scope_id().with("pointer size"),
                    Some(&current),
                    &sizes,
                    false,
                )
            },
        );
        if let Some(size) = picked.or(reset.then_some(0)) {
            choose(document, "size", json!(size), ("cursor_size", json!(0)));
        }
        if !sizes.iter().any(|(size, _)| *size == current) {
            ui.label(
                RichText::new(format!("The file says {} pixels.", config.size)).color(p.muted),
            );
        }

        if !named.is_empty() || named_size > 0 {
            ui.add_space(4.0);
            let what = match (named.is_empty(), named_size) {
                (false, 0) => format!("the theme \"{named}\""),
                (false, size) => format!("the theme \"{named}\" at {size} pixels"),
                (true, size) => format!("a size of {size} pixels"),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "On Linux the System page names {what}, which holds there instead."
                    ))
                    .color(p.muted),
                );
                if widgets::text_button(ui, icons::CARET_DOWN, "Use what is chosen here")
                    .on_hover_text("Lets go of the theme and the size named for Linux.")
                    .clicked()
                {
                    document.edit(WAYLAND, |wayland| {
                        wayland["cursor_theme"] = json!("");
                        wayland["cursor_size"] = json!(0);
                    });
                }
            });
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "For every program while gevrek runs. On Linux, a program that draws the pointer \
                 itself takes it as it next starts.",
            )
            .size(12.0)
            .color(p.muted),
        );
    }

    /// A set as a tile: a few of its pointers, and its name.
    fn tile(&mut self, ui: &mut Ui, set: CursorSet, chosen: bool) -> egui::Response {
        let p = theme::pal(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(TILE, Sense::click());
        let hovered = response.hovered() || response.has_focus();
        ui.painter().rect(
            rect,
            10.0,
            if hovered {
                p.control_hover()
            } else {
                p.control
            },
            egui::Stroke::new(
                if chosen { 2.0 } else { 1.0 },
                if chosen { p.accent } else { p.border },
            ),
            egui::StrokeKind::Inside,
        );
        if set == CursorSet::System {
            ui.painter().text(
                egui::pos2(rect.left() + 12.0, rect.top() + 26.0),
                egui::Align2::LEFT_CENTER,
                "As the system has it",
                egui::FontId::proportional(12.5),
                p.faint,
            );
        }
        for (index, shape) in SHOWN.into_iter().enumerate() {
            // (What waits turns while it is looked at.)
            let frame = if hovered && shape.frames() > 1 {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(u64::from(FRAME_MS)));
                (ui.input(|input| input.time) * 1000.0 / f64::from(FRAME_MS)) as usize
                    % shape.frames()
            } else {
                0
            };
            let Some(texture) = self.texture(ui.ctx(), set, shape, frame) else {
                continue;
            };
            let side = texture.resolution_vec2() / ui.ctx().pixels_per_point();
            let at = egui::pos2(
                rect.left() + 10.0 + index as f32 * 39.0,
                rect.top() + 26.0 - side.y / 2.0,
            );
            ui.painter().image(
                texture.id(),
                egui::Rect::from_min_size(at, side),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.bottom() - 9.0),
            egui::Align2::LEFT_BOTTOM,
            set.title(),
            egui::FontId::proportional(12.5),
            if chosen { p.text } else { p.muted },
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                ui.is_enabled(),
                chosen,
                set.title(),
            )
        });
        response
    }

    fn texture(
        &mut self,
        context: &egui::Context,
        set: CursorSet,
        shape: Shape,
        frame: usize,
    ) -> Option<egui::TextureHandle> {
        let size = (USUAL_SIZE as f32 * context.pixels_per_point()).round() as u32;
        let which = (set, shape, size, frame);
        if let Some(texture) = self.drawn.get(&which) {
            return Some(texture.clone());
        }
        // (Pictures for another scale are not needed again.)
        self.drawn.retain(|(_, _, of, _), _| *of == size);
        let made = picture(set, shape, size, frame)?;
        let side = made.side as usize;
        let texture = context.load_texture(
            format!("gevrek-pointer-{}-{shape:?}-{frame}", set.title()),
            egui::ColorImage::from_rgba_premultiplied([side, side], &made.pixels),
            egui::TextureOptions::LINEAR,
        );
        self.drawn.insert(which, texture.clone());
        Some(texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_what_holds_on_linux_too_and_one_step_back() {
        let mut config = gevrek_model::Config::default();
        config.desktop.platform.wayland.cursor_theme = "Adwaita".to_string();
        config.desktop.platform.wayland.cursor_size = 48;
        let mut document = Document::new(&config);
        choose(
            &mut document,
            "set",
            json!("ember"),
            ("cursor_theme", json!("")),
        );
        let pointer = |document: &Document| {
            let desktop = &document.config().expect("read").desktop;
            let pointer = desktop.wayland_pointer();
            (pointer.own, pointer.size)
        };
        assert_eq!(pointer(&document), (Some(CursorSet::Ember), 48));
        choose(&mut document, "size", json!(32), ("cursor_size", json!(0)));
        assert_eq!(pointer(&document), (Some(CursorSet::Ember), 32));
        assert!(document.undo());
        assert!(document.undo());
        assert_eq!(pointer(&document), (None, 48));
    }

    #[test]
    fn the_card_draws_and_changes_nothing_by_itself() {
        let mut config = gevrek_model::Config::default();
        config.desktop.platform.wayland.cursor_theme = "Adwaita".to_string();
        config.desktop.cursor.size = 40;
        let mut document = Document::new(&config);
        let before = document.value().clone();
        let context = egui::Context::default();
        let mut card = CursorCard::default();
        for _ in 0..2 {
            let mut drawn = context.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| card.show(ui, &mut document));
            });
            drawn.textures_delta.clear();
        }
        assert_eq!(document.value(), &before);
        assert_eq!(card.drawn.len(), CursorSet::OWN.len() * SHOWN.len());
    }
}
