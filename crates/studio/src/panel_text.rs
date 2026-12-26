//! The font and the size of a panel's words: for all of its modules, and
//! for each that is to have its own.
//!
//! These are `font` and `text_size` of a panel of `desktop.shell.panels`,
//! and `font` and `size` of its modules' `looks`; and `layout_text`,
//! whether the layout's name stands beside its sign.

use crate::document::{escape, Document};
use crate::fonts_card::{FontPicker, Pick};
use egui::Ui;
use gevrek_model::settings::{ModuleLook, PanelModule};
use gevrek_ui::{theme, widgets};
use serde_json::Value;

/// How large words can be, in percent.
const SIZES: std::ops::RangeInclusive<u64> = 50..=200;

#[derive(Debug, Default)]
pub struct PanelText {
    picker: FontPicker,
}

/// The panel's modules that are drawn, each once, in their order.
fn modules_of(panel: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for side in ["left", "centre", "right"] {
        for name in panel[side].as_array().into_iter().flatten() {
            let Some(name) = name.as_str() else { continue };
            let gap = serde_json::from_value::<PanelModule>(Value::from(name))
                .is_ok_and(|module| module.may_repeat());
            if !gap && !names.iter().any(|there| there == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// Set one thing of a module's own look; a look that is as the panel's
/// again is taken out.
fn set_look(document: &mut Document, panel: &str, module: &str, key: &str, value: Value) {
    let looks = format!("{panel}/looks");
    let usual = serde_json::to_value(ModuleLook::default()).unwrap_or(Value::Null);
    let mut look = document
        .get(&format!("{looks}/{}", escape(module)))
        .cloned()
        .unwrap_or_else(|| usual.clone());
    look[key] = value;
    if look != usual {
        // (One place, so that a size being dragged is one step to undo.)
        document.set(&format!("{looks}/{}", escape(module)), look);
        return;
    }
    document.edit(&looks, |looks| {
        if let Some(looks) = looks.as_object_mut() {
            looks.remove(module);
        }
    });
}

impl PanelText {
    /// `panel`: the place of the panel in the document
    /// (`/desktop/shell/panels/0`).
    pub fn show(&mut self, ui: &mut Ui, document: &mut Document, panel: &str) {
        let whole = document.get(panel).cloned().unwrap_or(Value::Null);
        if let Some((font, size)) = self.row(
            ui,
            "All modules",
            "The font and the size of everything on this panel.",
            "The panel's usual",
            &whole["font"],
            &whole["text_size"],
        ) {
            document.set(&format!("{panel}/font"), font);
            document.set(&format!("{panel}/text_size"), size);
        }
        ui.add_space(6.0);
        ui.colored_label(
            theme::pal(ui.ctx()).muted,
            "A module can have a font of its own, and a size in percent of the one above.",
        );
        for module in modules_of(&whole) {
            let look = &whole["looks"][module.as_str()];
            if let Some((font, size)) = self.row(
                ui,
                &crate::panel_modules::piece_title(&module),
                "",
                "As all modules",
                &look["font"],
                &look["size"],
            ) {
                set_look(document, panel, &module, "font", font);
                set_look(document, panel, &module, "size", size);
            }
            // (Whether the layout is said in words at all.)
            if module == "layout" {
                crate::form::Form::new(document).only(ui, panel, &["layout_text"]);
            }
        }
    }

    /// One row: a font and a size. What they are now, where that changed.
    fn row(
        &mut self,
        ui: &mut Ui,
        label: &str,
        help: &str,
        default: &str,
        font: &Value,
        size: &Value,
    ) -> Option<(Value, Value)> {
        let before = (font.as_str().unwrap_or(""), size.as_u64().unwrap_or(100));
        let (mut font, mut size) = (before.0.to_string(), before.1);
        let is_set = before != ("", 100);
        let ((), reset) = widgets::row(ui, label, help, is_set, false, |ui| {
            let shown = if before.0.is_empty() {
                default
            } else {
                before.0
            };
            let id = format!("panel text {label}");
            match self.picker.show(ui, &id, shown, default, None) {
                Some(Pick::Font(picked)) => font = picked.family.clone(),
                Some(Pick::Default | Pick::Builtin) => font.clear(),
                None => {}
            }
            ui.add(
                egui::DragValue::new(&mut size)
                    .range(SIZES)
                    .speed(1.0)
                    .suffix("%"),
            )
            .on_hover_text("Size: drag, or press to type");
        });
        if reset {
            font.clear();
            size = 100;
        }
        ((font.as_str(), size) != before).then(|| (Value::from(font), Value::from(size)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: &str = "/desktop/shell/panels/0";

    #[test]
    fn a_module_gets_a_font_and_a_size_and_loses_its_look_when_both_are_usual() {
        let mut document = Document::new(&gevrek_model::Config::default());
        let look = format!("{PANEL}/looks/workspaces");
        set_look(&mut document, PANEL, "workspaces", "font", "Inter".into());
        set_look(&mut document, PANEL, "workspaces", "size", 130.into());
        assert_eq!(document.get(&look).unwrap()["font"], "Inter");
        let config = document.config().expect("the model reads it");
        let panel = config.desktop.shell.panel().expect("a panel");
        assert_eq!(panel.looks["workspaces"].size, 130);
        // What else its look says stays.
        set_look(&mut document, PANEL, "workspaces", "passive", true.into());
        set_look(&mut document, PANEL, "workspaces", "font", "".into());
        set_look(&mut document, PANEL, "workspaces", "size", 100.into());
        assert_eq!(document.get(&look).unwrap()["passive"], true);
        set_look(&mut document, PANEL, "workspaces", "passive", false.into());
        assert!(document.get(&look).is_none());
    }

    #[test]
    fn each_module_is_listed_once_and_no_gap() {
        let panel = serde_json::json!({ "left": ["workspaces", "spacer"],
            "centre": ["separator", "clock"], "right": ["clock#2", "spacer"] });
        assert_eq!(modules_of(&panel), ["workspaces", "clock", "clock#2"]);
    }
}
