//! The words beside what the pointer rests on.

use super::*;

/// Nothing at all on a panel's surface: the panel is out of sight.
pub fn draw_nothing(ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |_| {});
}

/// How large the surface of a hint is for its words, in points.
pub fn hint_size(ui: &egui::Ui, text: &str) -> egui::Vec2 {
    let words = ui.fonts_mut(|fonts| {
        fonts.layout(
            text.to_string(),
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
            HINT_WIDE,
        )
    });
    // (The words, the room around them, the line around that, and a
    // point to spare so that rounding never breaks a line.)
    (words.size() + egui::vec2(24.0, 16.0)).ceil()
}

/// A hint's words go on to a new line beyond this width.
pub(super) const HINT_WIDE: f32 = 420.0;

/// Draw a hint: the words on the panel's own colours, on one line (or,
/// long ones, on several under each other).
pub fn draw_hint(ui: &mut egui::Ui, bar: &PanelProfile, text: &str) {
    let (red, green, blue) = bar.background;
    let (text_red, text_green, text_blue) = bar.text;
    let ink = egui::Color32::from_rgb(text_red, text_green, text_blue);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(red, green, blue))
                .stroke(egui::Stroke::new(1.0, ink.gamma_multiply(0.25)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(13.0).color(ink))
                    .wrap_mode(egui::TextWrapMode::Wrap)
                    .selectable(false),
            );
        });
}

/// The room a window's picture has in the hint of its button on the
/// taskbar, in points.
pub const TASK_PICTURE_ROOM: egui::Vec2 = egui::vec2(240.0, 150.0);

/// How large the hint of a window's button is: its words, and over them
/// room for the window's picture.
pub fn task_hint_size(ui: &egui::Ui, text: &str) -> egui::Vec2 {
    let words = hint_size(ui, text);
    egui::vec2(
        words.x.max(TASK_PICTURE_ROOM.x + 20.0),
        words.y + TASK_PICTURE_ROOM.y + 8.0,
    )
}

/// The hint of a window's button on the taskbar: the window's picture
/// (where one was taken; until then its place is empty) and its title.
pub fn draw_task_hint(
    ui: &mut egui::Ui,
    bar: &PanelProfile,
    text: &str,
    picture: Option<&egui::TextureHandle>,
) {
    let (red, green, blue) = bar.background;
    let (text_red, text_green, text_blue) = bar.text;
    let ink = egui::Color32::from_rgb(text_red, text_green, text_blue);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(red, green, blue))
                .stroke(egui::Stroke::new(1.0, ink.gamma_multiply(0.25)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            let (room, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), TASK_PICTURE_ROOM.y),
                egui::Sense::hover(),
            );
            match picture {
                Some(picture) => {
                    // As large as its room lets it be, in its own shape.
                    let size = picture.resolution_vec2();
                    let by = (room.width() / size.x.max(1.0)).min(room.height() / size.y.max(1.0));
                    let place = egui::Rect::from_center_size(room.center(), size * by);
                    ui.painter().image(
                        picture.id(),
                        place,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                None => {
                    ui.painter()
                        .rect_filled(room.shrink(2.0), 6.0, ink.gamma_multiply(0.06));
                }
            }
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(13.0).color(ink))
                    .wrap_mode(egui::TextWrapMode::Wrap)
                    .selectable(false),
            );
        });
}

/// When the pointer has rested on something this long, its hint comes.
pub const HINT_AFTER: std::time::Duration = std::time::Duration::from_millis(450);

/// The hint of a panel, from frame to frame: which words are shown (and
/// on which surface), and which are waited for.
pub struct Hints<Surface> {
    pub shown: Option<(Surface, String)>,
    pub(super) waiting: Option<(String, std::time::Instant)>,
}

impl<Surface> Default for Hints<Surface> {
    fn default() -> Self {
        Self {
            shown: None,
            waiting: None,
        }
    }
}

/// What is to be done about a panel's hint in this frame.
#[derive(Debug, PartialEq)]
pub enum HintStep<Surface> {
    Nothing,
    /// Put this one away.
    Close(Surface),
    /// Put the one shown away (if one is), and show these words.
    Open(Option<Surface>),
    /// Look again after this long.
    Wait(std::time::Duration),
}

impl<Surface: Copy> Hints<Surface> {
    /// `wanted`: the words of what the pointer rests on now.
    pub fn step(&mut self, wanted: Option<&str>, now: std::time::Instant) -> HintStep<Surface> {
        let Some(wanted) = wanted else {
            self.waiting = None;
            return match self.shown.take() {
                Some((surface, _)) => HintStep::Close(surface),
                None => HintStep::Nothing,
            };
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|(_, words)| words == wanted)
        {
            return HintStep::Nothing;
        }
        // Once a hint is up, going on to the next thing shows its hint
        // at once; from nothing, the pointer has to rest first.
        let rested = match &self.waiting {
            Some((words, since)) if words == wanted => now.saturating_duration_since(*since),
            _ => {
                self.waiting = Some((wanted.to_string(), now));
                std::time::Duration::ZERO
            }
        };
        if self.shown.is_some() || rested >= HINT_AFTER {
            self.waiting = None;
            return HintStep::Open(self.shown.take().map(|(surface, _)| surface));
        }
        HintStep::Wait(HINT_AFTER - rested)
    }

    /// The hint that was to open (`HintStep::Open`) is not shown yet (what
    /// it shows is not there yet: a window's picture): it opens at the
    /// next step that still wants it, without the pointer resting anew.
    pub fn not_yet(&mut self, wanted: &str, now: std::time::Instant) {
        self.waiting = Some((
            wanted.to_string(),
            now.checked_sub(HINT_AFTER).unwrap_or(now),
        ));
    }
}
