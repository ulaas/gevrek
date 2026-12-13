//! Common elements of the shell's transient surfaces.
use egui::{Align2, Color32, FontId, Rect, RichText, Ui};
use gevrek_ui::theme::{self, icons, Palette};

pub fn badge(ui: &Ui, rect: Rect, sign: &str, colour: Color32, p: &Palette) {
    let fill = theme::mix(p.control, colour, 0.16);
    ui.painter()
        .rect_filled(rect, (rect.height() * 0.28) as u8, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        sign,
        FontId::proportional(rect.height() * 0.53),
        theme::readable(colour, fill, 4.5),
    );
}

pub fn title(ui: &mut Ui, p: &Palette, sign: &str, name: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::hover());
    badge(ui, rect, sign, p.accent, p);
    ui.label(RichText::new(name).size(18.0).strong().color(p.text));
}

pub fn section(ui: &mut Ui, p: &Palette, name: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(name).size(13.0).strong().color(p.muted));
}

/// The search takes focus on open only in surfaces that own the keyboard.
pub fn search(ui: &mut Ui, p: &Palette, text: &mut String, hint: &str, focus: bool) -> bool {
    let id = ui.scope_id().with("filter");
    if focus {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    egui::Frame::new()
        .fill(p.control)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::MAGNIFYING_GLASS)
                        .size(17.0)
                        .color(p.accent_fg()),
                );
                let width = (ui.available_width() - 46.0).max(36.0);
                let field = ui.add_sized(
                    [width, 26.0],
                    egui::TextEdit::singleline(text)
                        .align(egui::Align2::LEFT_CENTER)
                        .id(id)
                        .hint_text(hint)
                        .desired_width(width)
                        .frame(egui::Frame::NONE),
                );
                if !text.is_empty()
                    && gevrek_ui::widgets::small_icon_button(ui, icons::X, "Clear search").clicked()
                {
                    text.clear();
                    field.request_focus();
                    return true;
                }
                field.changed()
            })
            .inner
        })
        .inner
}

/// Words may match different fields in any order.
pub fn matches(query: &str, fields: [&str; 3]) -> bool {
    if query.is_empty() {
        return true;
    }
    let fields = fields.map(str::to_lowercase);
    query
        .split_whitespace()
        .all(|word| fields.iter().any(|field| field.contains(word)))
}
