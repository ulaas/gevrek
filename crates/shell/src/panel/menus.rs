//! The menus of the panel itself, and a tab's new name.

use super::*;

/// What comes of a new name typed for a workspace of a display.
#[derive(Debug, Clone)]
pub enum Renaming {
    /// It is shown by that already.
    Nothing,
    /// The configuration with the new title in it, to be given to the
    /// window manager: it shows the workspace by it at once, and has it
    /// again when it is started anew.
    Apply(Box<gevrek_model::Config>),
    /// It cannot be: why, in words for the person.
    Refused(String),
}

/// Give the workspace `name` of a display the title `new`, in a copy of
/// the configuration that runs. Only what is shown of the workspace
/// changes, and only on this display: the keys and rules that name it
/// mean it as before, and the workspaces of that name on the other
/// displays keep what they are shown by. A workspace the configuration
/// does not have for the display (one opened for the moment) is written
/// down for it with the title, so that a name given to it lasts.
pub fn renaming(
    config: Option<&gevrek_model::Config>,
    place: &gevrek_model::settings::DisplayRef,
    name: &str,
    new: &str,
) -> Renaming {
    use gevrek_model::settings::Titled;
    let Some(config) = config else {
        return Renaming::Refused(
            "The configuration is not known yet. Try again in a moment.".to_string(),
        );
    };
    if place.name().is_empty() {
        return Renaming::Refused(
            "This display has no name to write the title down for.".to_string(),
        );
    }
    let mut changed = config.clone();
    let taken = || {
        Renaming::Refused(format!(
            "Another workspace of this display is called \u{201c}{}\u{201d} already.",
            new.trim()
        ))
    };
    match changed.desktop.title_workspace_on(place, name, new) {
        Titled::Changed => Renaming::Apply(Box::new(changed)),
        Titled::Same => Renaming::Nothing,
        Titled::Taken => taken(),
        Titled::Unknown => {
            let shown = |profile: &&gevrek_model::settings::WorkspaceProfile| {
                profile.label().eq_ignore_ascii_case(new.trim())
                    || profile.name.trim().eq_ignore_ascii_case(new.trim())
            };
            if changed.desktop.workspaces_on(place).iter().any(shown) {
                return taken();
            }
            if changed.desktop.keep_workspace_on(place, name, new) {
                Renaming::Apply(Box::new(changed))
            } else {
                Renaming::Refused("This workspace could not be written down.".to_string())
            }
        }
    }
}

/// How large the box is that asks for a workspace's new name.
pub const RENAME_SIZE: (u32, u32) = (340, 132);

/// The box that asks for a workspace's new name. `Some(true)`: Enter was
/// pressed on a name; `Some(false)`: it is to be put away.
pub fn rename_box(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    old: &str,
    name: &mut String,
    problem: &str,
) -> Option<bool> {
    let mut answer = None;
    egui::Frame::new()
        .fill(palette.surface)
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(format!("Rename workspace \u{201c}{old}\u{201d}"))
                    .size(14.0)
                    .color(palette.text),
            );
            ui.add_space(8.0);
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .hint_text("Its new name"),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                answer = Some(!name.trim().is_empty());
            }
            ui.add_space(6.0);
            let words = if problem.is_empty() {
                "Enter keeps it, Escape leaves it as it is."
            } else {
                problem
            };
            ui.label(egui::RichText::new(words).size(12.0).color(palette.muted));
        });
    answer
}

/// What a panel's own menu can be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAsk {
    /// Open the settings at the panels.
    Settings,
    /// Another panel, made as this model.
    Add(gevrek_model::settings::PanelModel),
    /// This panel at another edge of its displays.
    Move(PanelEdge),
    /// This panel out of sight until the pointer comes to its edge, or
    /// always there.
    Hide(bool),
    /// This panel taken away.
    Remove,
    /// What stands on this panel placed by taking and putting down, on
    /// the panel itself; or done with that.
    Arrange(bool),
}

/// The lines of a panel's own menu, in their order: what each asks, its
/// sign and its words, and whether it is on already (marked, and not
/// to be chosen again).
pub(super) fn panel_lines(
    bar: &PanelProfile,
    panels: usize,
    arranging: bool,
) -> Vec<(PanelAsk, &'static str, String, bool)> {
    use gevrek_model::settings::{PanelHide, PanelModel};
    let mut lines = vec![
        (
            PanelAsk::Settings,
            icons::SLIDERS_HORIZONTAL,
            "Panel settings".to_string(),
            false,
        ),
        (
            PanelAsk::Arrange(!arranging),
            icons::HAND_GRABBING,
            "Move what stands on it".to_string(),
            arranging,
        ),
    ];
    for (edge, sign, words) in [
        (PanelEdge::Top, icons::ARROW_UP, "Move to the top"),
        (PanelEdge::Bottom, icons::ARROW_DOWN, "Move to the bottom"),
        (PanelEdge::Left, icons::ARROW_LEFT, "Move to the left side"),
        (
            PanelEdge::Right,
            icons::ARROW_RIGHT,
            "Move to the right side",
        ),
    ] {
        lines.push((
            PanelAsk::Move(edge),
            sign,
            words.to_string(),
            bar.edge == edge,
        ));
    }
    let hidden = bar.hide == PanelHide::Always;
    lines.push((
        PanelAsk::Hide(!hidden),
        icons::EYE_SLASH,
        "Hide until the pointer comes to its edge".to_string(),
        hidden,
    ));
    for model in PanelModel::ALL {
        lines.push((
            PanelAsk::Add(model),
            icons::PLUS,
            format!("Add: {}", model.label().to_lowercase()),
            false,
        ));
    }
    lines.push((
        PanelAsk::Remove,
        icons::TRASH,
        if panels > 1 {
            "Remove this panel".to_string()
        } else {
            "Remove this panel (the only one)".to_string()
        },
        false,
    ));
    lines
}

/// How large a panel's own menu is, in points.
pub fn panel_menu_size(bar: &PanelProfile, panels: usize) -> egui::Vec2 {
    egui::vec2(
        340.0,
        12.0 + (TRAY_LINE + 2.0) * panel_lines(bar, panels, false).len() as f32,
    )
}

/// A panel's own menu (the other button on the panel, where nothing
/// stands): its settings, another edge, out of sight or not, a panel
/// more, and this one taken away. `panels`: how many there are. What was
/// chosen, if anything was.
pub fn panel_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    bar: &PanelProfile,
    panels: usize,
    arranging: bool,
) -> Option<PanelAsk> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let lines = panel_lines(bar, panels, arranging);
            // (The edge it is at is read, not pressed.)
            let live = |index: usize| !matches!(lines[index], (PanelAsk::Move(_), _, _, true));
            let (on, chose) = menu_keys(ui.ctx(), lines.len(), live, false);
            let font = egui::FontId::proportional(13.0);
            for (index, (ask, sign, words, marked)) in lines.iter().enumerate() {
                let live = live(index);
                let (line, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), TRAY_LINE),
                    if live {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                if live && response.hovered() {
                    ui.painter()
                        .rect_filled(line, 6, palette.text.gamma_multiply(0.10));
                }
                if on == Some(index) {
                    menu_mark(ui, line, palette);
                }
                let ink = if live { palette.text } else { palette.muted };
                if *marked {
                    ui.painter().text(
                        egui::pos2(line.left() + 17.0, line.center().y),
                        egui::Align2::CENTER_CENTER,
                        icons::CHECK,
                        font.clone(),
                        palette.accent,
                    );
                }
                ui.painter().text(
                    egui::pos2(line.left() + 39.0, line.center().y),
                    egui::Align2::CENTER_CENTER,
                    *sign,
                    font.clone(),
                    ink,
                );
                ui.painter().text(
                    egui::pos2(line.left() + 56.0, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    words,
                    font.clone(),
                    ink,
                );
                if live && (response.clicked() || (chose && on == Some(index))) {
                    chosen = Some(*ask);
                }
            }
        });
    chosen
}

/// Carry out what a panel's own menu was asked, on a configuration:
/// whether it is another configuration now. (`Settings` changes none: it
/// opens the settings.)
pub fn panel_asked(config: &mut gevrek_model::config::Config, panel: &str, ask: PanelAsk) -> bool {
    use gevrek_model::settings::PanelHide;
    let shell = &mut config.desktop.shell;
    match ask {
        // (Neither is the configuration's: one opens the settings, the
        // other is how the panel is drawn for a while.)
        PanelAsk::Settings | PanelAsk::Arrange(_) => false,
        PanelAsk::Add(model) => {
            shell.add_panel(model.panel());
            true
        }
        PanelAsk::Remove => shell.remove_panel(panel),
        PanelAsk::Move(edge) => match shell.panel_of_mut(panel) {
            Some(own) if own.edge != edge => {
                own.edge = edge;
                true
            }
            _ => false,
        },
        PanelAsk::Hide(hide) => match shell.panel_of_mut(panel) {
            Some(own) => {
                let wanted = if hide {
                    PanelHide::Always
                } else {
                    PanelHide::Never
                };
                let other = own.hide != wanted;
                own.hide = wanted;
                other
            }
            None => false,
        },
    }
}

/// How large the menu of devices to play on is, in points.
pub fn sound_menu_size(outputs: usize) -> egui::Vec2 {
    egui::vec2(380.0, 14.0 + 32.0 * outputs.max(1) as f32)
}

/// The menu under a panel's sound: the devices to play on, the one in
/// use marked. The one that was pressed, if one was.
pub fn sound_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    outputs: &[gevrek_system::sound::Output],
) -> Option<u32> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if outputs.is_empty() {
                ui.label(
                    egui::RichText::new("No device to play on is known.").color(palette.muted),
                );
            }
            let (on, chose) = menu_keys(ui.ctx(), outputs.len(), |_| true, false);
            for (index, output) in outputs.iter().enumerate() {
                let name: String = output.name.chars().take(48).collect();
                let label = egui::RichText::new(name).size(13.0);
                let button = egui::Button::selectable(output.chosen, label)
                    .min_size(egui::vec2(ui.available_width(), 28.0));
                let response = ui.add(button);
                if on == Some(index) {
                    menu_mark(ui, response.rect, palette);
                }
                if (response.clicked() || (chose && on == Some(index))) && !output.chosen {
                    chosen = Some(output.id);
                }
            }
        });
    chosen
}

/// How large the list of notices is, in points: wide enough to read a
/// sentence in, and as high as what there is to read asks for, roughly
/// (it is scrolled when that was too little).
pub fn notices_size(notices: &[Notice]) -> egui::Vec2 {
    const WIDTH: f32 = 420.0;
    // About sixty letters to a line of this width.
    let lines: usize = notices
        .iter()
        .map(|notice| 1 + notice.text.chars().count().div_ceil(60).max(1))
        .sum();
    egui::vec2(
        WIDTH,
        (20.0 + 19.0 * lines as f32 + 10.0 * notices.len() as f32).clamp(60.0, 420.0),
    )
}

/// What a line of the privacy menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyAsk {
    /// Mute the microphone in use, or let it be heard again.
    ToggleMicrophone,
    /// End gevrek's own sharing of the screen.
    EndSharing,
    /// Show something else in gevrek's own sharing.
    ShareOther,
}

/// How large the privacy menu is for who uses what.
pub fn privacy_menu_size(in_use: &gevrek_system::privacy::InUse) -> egui::Vec2 {
    let kinds = [&in_use.microphone, &in_use.camera, &in_use.screen];
    let lines: usize = kinds.iter().map(|names| names.len()).sum();
    let headings = kinds.iter().filter(|names| !names.is_empty()).count();
    let buttons = usize::from(!in_use.microphone.is_empty())
        + 2 * usize::from(in_use.screen.iter().any(|name| name == SHARED_BY_GEVREK));
    egui::vec2(
        300.0,
        (24.0 + 24.0 * headings as f32 + 20.0 * lines as f32 + 34.0 * buttons as f32)
            .clamp(60.0, 420.0),
    )
}

/// The privacy menu: who uses the microphone, the camera and the screen,
/// with the microphone's mute (`muted`: it is muted now) and an end to
/// gevrek's own sharing. What was pressed.
pub fn privacy_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
    muted: bool,
) -> Option<PrivacyAsk> {
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    let mut asked = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            if in_use.is_empty() {
                ui.label(egui::RichText::new("Nothing is in use.").color(palette.muted));
            }
            for (sign, colour, what, names) in [
                (
                    icons::MICROPHONE,
                    mark.microphone_colour,
                    "Microphone",
                    &in_use.microphone,
                ),
                (
                    icons::VIDEO_CAMERA,
                    mark.camera_colour,
                    "Camera",
                    &in_use.camera,
                ),
                (
                    icons::SCREENCAST,
                    mark.screen_colour,
                    "Screen",
                    &in_use.screen,
                ),
            ] {
                if names.is_empty() {
                    continue;
                }
                ui.label(
                    egui::RichText::new(format!("{sign}  {what}"))
                        .size(13.5)
                        .strong()
                        .color(rgb(colour)),
                );
                for name in names {
                    ui.label(egui::RichText::new(name).size(13.0).color(palette.text));
                }
                if what == "Microphone" {
                    let words = if muted {
                        "Let the microphone be heard"
                    } else {
                        "Mute the microphone"
                    };
                    if ui.button(words).clicked() {
                        asked = Some(PrivacyAsk::ToggleMicrophone);
                    }
                }
                if what == "Screen" && names.iter().any(|name| name == SHARED_BY_GEVREK) {
                    if ui.button("Show something else").clicked() {
                        asked = Some(PrivacyAsk::ShareOther);
                    }
                    if ui.button("End the sharing").clicked() {
                        asked = Some(PrivacyAsk::EndSharing);
                    }
                }
                ui.add_space(6.0);
            }
        });
    asked
}

/// What the window manager has to tell, in full.
pub fn notices_list(ui: &mut egui::Ui, palette: &theme::Palette, notices: &[Notice]) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if notices.is_empty() {
                        ui.label(egui::RichText::new("Nothing to tell.").color(palette.muted));
                    }
                    for notice in notices {
                        ui.label(
                            egui::RichText::new(&notice.title)
                                .size(13.5)
                                .strong()
                                .color(palette.text),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&notice.text)
                                    .size(13.0)
                                    .color(palette.muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                    }
                });
        });
}
