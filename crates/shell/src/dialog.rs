//! The look and the size of the shell's small dialogs: those that ask for a
//! password, for a permission or for an answer.

use gevrek_ui::theme::Palette;

/// The tallest a dialog gets.
const MOST: f32 = 640.0;

/// A dialog's card, filled by `add`. How tall its surface has to be for all
/// of it: how many lines a text takes is known only once it is laid out (by
/// its font, its size and its language), and a surface of a height that was
/// guessed cut the buttons at its lower edge. Whoever draws the dialog gives
/// its surface that height (`Control::resize`, which leaves one that has it
/// alone).
pub fn card(ui: &mut egui::Ui, palette: &Palette, add: impl FnOnce(&mut egui::Ui)) -> u32 {
    let frame = egui::Frame::new()
        .fill(palette.surface)
        .stroke(egui::Stroke::new(1.0, palette.border_strong()))
        .corner_radius(14)
        .inner_margin(18);
    let around = frame.total_margin().sum().y;
    let inside = egui::CentralPanel::default()
        .frame(frame)
        .show(ui, |ui| ui.scope(add).response.rect.height())
        .inner;
    (inside + around).ceil().clamp(1.0, MOST) as u32
}

/// How tall a dialog drawn by `draw` wants to be, and how tall it is once it
/// has that height, `width` wide: for the checks that nothing is cut.
#[cfg(test)]
pub fn settled(width: u32, mut draw: impl FnMut(&mut egui::Ui) -> u32) -> (u32, u32) {
    let context = egui::Context::default();
    let settings = gevrek_ui::Settings::default();
    gevrek_ui::theme::install_fonts(&context, false);
    let palette = settings.resolve(egui::Theme::Dark, egui::Color32::RED);
    gevrek_ui::theme::apply(&context, &palette, &settings);
    let mut heights = (100, 100);
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32, heights.1 as f32),
            )),
            ..Default::default()
        };
        let mut wanted = 0;
        let mut output = context.run_ui(input, |ui| wanted = draw(ui));
        output.textures_delta.clear();
        heights = (heights.1, wanted);
    }
    heights
}
