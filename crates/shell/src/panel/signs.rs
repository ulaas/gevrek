//! The small signs: the tray, what is in use, the marks.

use super::*;

/// The icons of the tray. `from_right`: the layout runs from the right
/// (the first to come still stands first).
pub(super) fn draw_tray(
    ui: &mut egui::Ui,
    shown: &Shown,
    ink: &Ink,
    asked: &mut Asked,
    from_right: bool,
) {
    let mut one = |item: &crate::tray::Item| {
        let (pressed, over, middle) = draw_tray_icon(ui, item, ink);
        if let Some((menu, anchor)) = pressed {
            asked.tray = Some((item.key.clone(), menu, anchor));
        }
        if over {
            asked.over_tray = Some(item.key.clone());
        }
        if middle {
            asked.tray_middle = Some(item.key.clone());
        }
    };
    if from_right {
        shown.tray.iter().rev().for_each(&mut one);
    } else {
        shown.tray.iter().for_each(&mut one);
    }
}

/// Who uses what, as the privacy mark shows it: what the system says, and
/// gevrek's own sharing of the screen.
pub fn in_use_shown(
    system: &gevrek_system::privacy::InUse,
    sharing: bool,
) -> gevrek_system::privacy::InUse {
    let mut in_use = system.clone();
    if sharing {
        in_use.screen.insert(0, SHARED_BY_GEVREK.to_string());
    }
    in_use
}

/// What gevrek's own sharing of the screen is called in the privacy mark.
pub const SHARED_BY_GEVREK: &str = "shared through gevrek";

/// The privacy mark's signs: each in use, in its colour.
pub(super) fn privacy_signs(
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
) -> Vec<(&'static str, egui::Color32, &'static str)> {
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    [
        (
            !in_use.microphone.is_empty(),
            icons::MICROPHONE,
            mark.microphone_colour,
            "microphone",
        ),
        (
            !in_use.camera.is_empty(),
            icons::VIDEO_CAMERA,
            mark.camera_colour,
            "camera",
        ),
        (
            !in_use.screen.is_empty(),
            icons::SCREENCAST,
            mark.screen_colour,
            "screen",
        ),
    ]
    .into_iter()
    .filter(|(used, ..)| *used)
    .map(|(_, sign, colour, what)| (sign, rgb(colour), what))
    .collect()
}

/// What the privacy mark's hint says: who uses what.
pub fn privacy_hint(in_use: &gevrek_system::privacy::InUse) -> String {
    let mut lines = Vec::new();
    for (what, names) in [
        ("The microphone", &in_use.microphone),
        ("The camera", &in_use.camera),
        ("The screen", &in_use.screen),
    ] {
        if !names.is_empty() {
            lines.push(format!("{what}: {}", names.join(", ")));
        }
    }
    lines.push("A press lists them.".to_string());
    lines.join("\n")
}

/// Draw the privacy mark where anything is in use: its signs on a faint
/// ground, a press on it to be heard.
pub(super) fn draw_privacy(
    ui: &mut egui::Ui,
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
    ink: &Ink,
) -> Option<egui::Response> {
    let signs = privacy_signs(mark, in_use);
    if signs.is_empty() {
        return None;
    }
    let mut text = egui::text::LayoutJob::default();
    for (at, (sign, colour, _)) in signs.iter().enumerate() {
        let gap = if at == 0 { 0.0 } else { 5.0 };
        text.append(
            sign,
            gap,
            egui::TextFormat {
                font_id: egui::FontId::proportional(13.0),
                color: *colour,
                ..Default::default()
            },
        );
    }
    let button = egui::Button::new(text)
        .fill(ink.text.gamma_multiply(0.12))
        .corner_radius(10);
    let response = ui.add(button).hint(privacy_hint(in_use));
    Some(response)
}

/// What is on a panel without being one of its modules, for as long as
/// there is something to say: the window manager's notices, and the keys'
/// mode when it is not the usual one.
pub(super) fn draw_marks(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
    // The tray, on a panel that gives it no place of its own.
    if !shown.bar.shows(PanelModule::Tray) {
        draw_tray(ui, shown, ink, asked, true);
    }
    // A film is being taken: said for as long as it is, and a press on
    // it ends it.
    if shown.recording {
        let red = egui::Color32::from_rgb(220, 60, 60);
        let words = if ink.upright { "" } else { "  recording" };
        let words = if ink.turned() { "recording" } else { words };
        let label = egui::RichText::new(format!("{}{words}", icons::RECORD))
            .size(12.5)
            .color(theme::readable(egui::Color32::WHITE, red, 4.5));
        let button = egui::Button::new(label).fill(red).corner_radius(10);
        if ui
            .add(button)
            .hint("The screen is being recorded. A press ends it.")
            .clicked()
        {
            asked.end_recording = true;
        }
    }
    // The microphone, the camera or the screen is in use: a sign for each,
    // in its colour; a press lists who uses them.
    if let Some(mark) = shown.privacy {
        let in_use = in_use_shown(&shown.system.privacy, shown.sharing);
        if let Some(response) = draw_privacy(ui, mark, &in_use, ink) {
            if response.clicked() {
                asked.privacy_menu = Some(response.rect);
            }
        }
    }
    // The screen is shared with an application: said for as long as it
    // is, and a press on it ends it. (Where the privacy mark is shown, it
    // says so.)
    if shown.sharing && shown.privacy.is_none() {
        let red = egui::Color32::from_rgb(220, 60, 60);
        let words = if ink.upright { "" } else { "  sharing" };
        let words = if ink.turned() { "sharing" } else { words };
        let label = egui::RichText::new(format!("{}{words}", icons::SCREENCAST))
            .size(12.5)
            .color(theme::readable(egui::Color32::WHITE, red, 4.5));
        let button = egui::Button::new(label).fill(red).corner_radius(10);
        let response = ui.add(button).hint(
            "The screen is being shared with an application. A press ends it, \
             one with the other button shows something else.",
        );
        if response.clicked() {
            asked.end_sharing = true;
        }
        if response.secondary_clicked() {
            asked.share_other = true;
        }
    }
    if shown.notices > 0 {
        let warning = egui::Color32::from_rgb(240, 180, 40);
        let label = egui::RichText::new(format!(
            "{}  {}",
            icons::WARNING,
            notices_label(shown.notices)
        ))
        .size(12.5)
        .color(theme::readable(egui::Color32::BLACK, warning, 4.5));
        let button = egui::Button::new(label).fill(warning).corner_radius(10);
        let response = ui.add(button);
        if response.clicked() {
            asked.notices = Some(response.rect);
        }
    }
    if !shown.mode.is_empty() {
        let label = egui::RichText::new(format!("keys: {}", shown.mode))
            .size(12.5)
            .color(theme::readable(egui::Color32::BLACK, ink.accent, 4.5));
        // A sign, not a button: nothing happens when it is pressed.
        egui::Frame::new()
            .fill(ink.accent)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| ui.label(label));
    }
}

/// One icon of the tray. When it was pressed: whether its menu is asked
/// for, and where it stands.
/// An icon of the tray. What a press on it asks for (its menu or not,
/// and where a menu goes), whether the pointer is over it, and whether
/// the middle button was pressed on it.
pub(super) fn draw_tray_icon(
    ui: &mut egui::Ui,
    item: &crate::tray::Item,
    ink: &Ink,
) -> (Option<(bool, egui::Rect)>, bool, bool) {
    let high = ui.max_rect().height();
    let side = ((high - 8.0).clamp(12.0, 20.0) * ink.size).min((high - 4.0).max(12.0));
    let response = match &item.picture {
        Some(picture) => {
            // The picture is given to the drawing once, and again when
            // the program shows another.
            // (Grey, where it is drawn in one colour.)
            let grey = ink.tint.is_some();
            let id = egui::Id::unique(("tray-icon", &item.key, grey));
            let kept: Option<(u64, egui::TextureHandle)> = ui.ctx().data(|data| data.get_temp(id));
            let texture = match kept {
                Some((stamp, texture)) if stamp == item.stamp => texture,
                _ => {
                    let pixels = if grey {
                        greyed(&picture.pixels)
                    } else {
                        picture.pixels.clone()
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [picture.width as usize, picture.height as usize],
                        &pixels,
                    );
                    let texture = ui.ctx().load_texture(
                        format!("tray-{}", item.key),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(id, (item.stamp, texture.clone())));
                    texture
                }
            };
            let image = egui::Image::new((texture.id(), egui::vec2(side, side)))
                .tint(tinted(ink, egui::Color32::WHITE))
                .sense(egui::Sense::click());
            ui.add(image)
        }
        None => {
            let label = egui::RichText::new(item.letter())
                .font(ink.font(12.5))
                .color(ink.text);
            let button = egui::Button::new(label)
                .fill(ink.text.gamma_multiply(0.10))
                .corner_radius(10)
                .min_size(egui::vec2(side, side));
            ui.add(button)
        }
    };
    let response = if item.hint.is_empty() {
        response
    } else {
        response.hint(&item.hint)
    };
    // Its program wants to be looked at: a dot at the icon's corner.
    if item.attention {
        ui.painter().circle_filled(
            response.rect.right_top() + egui::vec2(-2.5, 2.5),
            3.5,
            egui::Color32::from_rgb(240, 180, 40),
        );
    }
    let pressed = if response.clicked() {
        Some((item.menu_only, response.rect))
    } else if response.secondary_clicked() {
        Some((true, response.rect))
    } else {
        None
    };
    (
        pressed,
        response.hovered(),
        response.clicked_by(egui::PointerButton::Middle),
    )
}

/// How high a line of a tray's menu is, and a separator in it, in points.
pub(super) const TRAY_LINE: f32 = 28.0;

pub(super) const TRAY_SEPARATOR: f32 = 9.0;

/// The line of a menu the keys are on, moved by the arrow keys among the
/// `count` lines of which `live` says whether one can be chosen; and
/// whether Enter (or the space key) chose it now. The menu remembers the
/// line between two frames; `fresh` forgets it (another menu is shown in
/// the same place).
pub fn menu_keys(
    context: &egui::Context,
    count: usize,
    live: impl Fn(usize) -> bool,
    fresh: bool,
) -> (Option<usize>, bool) {
    let id = egui::Id::unique("the line of a menu the keys are on");
    let mut on: Option<usize> = if fresh {
        None
    } else {
        context
            .data(|data| data.get_temp::<Option<usize>>(id))
            .flatten()
    };
    on = on.filter(|index| *index < count && live(*index));
    let pressed = |key| context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    let step = |from: Option<usize>, forward: bool| -> Option<usize> {
        // The next line that can be chosen, round the ends.
        let start = match (from, forward) {
            (Some(index), true) => index + 1,
            (Some(index), false) => index + count - 1,
            (None, true) => 0,
            (None, false) => count.saturating_sub(1),
        };
        (0..count)
            .map(|offset| {
                if forward {
                    (start + offset) % count
                } else {
                    (start + count - offset % count) % count
                }
            })
            .find(|index| live(*index))
    };
    if count > 0 {
        if pressed(egui::Key::ArrowDown) {
            on = step(on, true);
        }
        if pressed(egui::Key::ArrowUp) {
            on = step(on, false);
        }
        if pressed(egui::Key::Home) {
            on = step(None, true);
        }
        if pressed(egui::Key::End) {
            on = step(None, false);
        }
    }
    let chosen = on.is_some() && (pressed(egui::Key::Enter) || pressed(egui::Key::Space));
    context.data_mut(|data| data.insert_temp(id, on));
    (on, chosen)
}

/// Whether the Escape key asks a menu to go.
pub fn menu_escape(context: &egui::Context) -> bool {
    context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The mark of the line of a menu the keys are on: an edge around it.
pub(super) fn menu_mark(ui: &egui::Ui, line: egui::Rect, palette: &theme::Palette) {
    ui.painter().rect_stroke(
        line,
        6,
        egui::Stroke::new(1.5, palette.accent),
        egui::StrokeKind::Inside,
    );
}

/// How large one menu of a tray's icon is, in points: `back` when it is
/// a submenu, which has a line that leads back above its own.
pub(super) fn tray_lines_size(entries: &[crate::tray::Entry], back: bool) -> egui::Vec2 {
    let marked = entries.iter().any(|entry| entry.toggle.is_some());
    let pictured = entries.iter().any(|entry| entry.picture.is_some());
    // About how wide the longest line is written, with what stands
    // before and after it.
    let widest = entries
        .iter()
        .map(|entry| {
            7.5 * entry.label.chars().count() as f32
                + if entry.keys.is_empty() {
                    0.0
                } else {
                    18.0 + 7.0 * entry.keys.chars().count() as f32
                }
                + if entry.submenu { 18.0 } else { 0.0 }
        })
        .fold(0.0, f32::max);
    // Each line is two points apart from the next.
    let height: f32 = entries
        .iter()
        .map(|entry| {
            2.0 + if entry.separator {
                TRAY_SEPARATOR
            } else {
                TRAY_LINE
            }
        })
        .sum::<f32>()
        + if back { TRAY_LINE + 2.0 } else { 0.0 };
    egui::vec2(
        40.0 + widest + if marked { 22.0 } else { 0.0 } + if pictured { 22.0 } else { 0.0 },
        12.0 + height,
    )
}

/// How large the menu of a tray's icon is, in points: as large as the
/// largest of the menu and its submenus, each of which is shown in the
/// same place.
pub fn tray_menu_size(menu: &crate::tray::Node) -> egui::Vec2 {
    fn largest(menu: &crate::tray::Node, back: bool, size: &mut egui::Vec2) {
        *size = size.max(tray_lines_size(&crate::tray::lines(menu), back));
        for child in menu.children.iter().filter(|child| child.visible) {
            if !child.children.is_empty() {
                largest(child, true, size);
            }
        }
    }
    let mut size = egui::Vec2::ZERO;
    largest(menu, false, &mut size);
    egui::vec2(size.x.clamp(160.0, 420.0), size.y.clamp(40.0, 600.0))
}

/// What was done in the menu of a tray's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMenuAsk {
    /// A line was pressed: its number.
    Press(i32),
    /// A submenu was opened: its number.
    Open(i32),
}

/// The menu of a tray's icon: the lines its program gives, with their
/// pictures, marks and keys. A line with a submenu opens it in the menu's
/// place (`path`: the submenus gone down into), under a line that leads
/// back. What was done, if anything.
pub fn tray_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    menu: &crate::tray::Node,
    path: &mut Vec<i32>,
) -> Option<TrayMenuAsk> {
    use crate::tray::Toggle;
    // (A submenu that is gone since: as far as the path still holds.)
    let (shown, held) = menu.at(path);
    path.truncate(held);
    let entries = crate::tray::lines(shown);
    let heading = (!path.is_empty()).then(|| crate::tray::plain(&shown.label));
    let mut asked = None;
    let mut back = ui
        .ctx()
        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
        && !path.is_empty();
    // The keys: the arrows go from line to line, Enter chooses, the
    // right arrow opens a submenu (the left one leads back).
    let level = egui::Id::unique("the menu of a tray's icon that was shown last");
    let fresh = ui.ctx().data(|data| data.get_temp::<i32>(level)) != Some(shown.id);
    ui.ctx().data_mut(|data| data.insert_temp(level, shown.id));
    let (on, chose) = menu_keys(
        ui.ctx(),
        entries.len(),
        |index| !entries[index].separator && entries[index].enabled,
        fresh,
    );
    let right = ui
        .ctx()
        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
    if let Some(entry) = on.and_then(|index| entries.get(index)) {
        if entry.submenu && (chose || right) {
            asked = Some(TrayMenuAsk::Open(entry.id));
        } else if chose {
            asked = Some(TrayMenuAsk::Press(entry.id));
        }
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let font = egui::FontId::proportional(13.0);
            // In a submenu: its name, and a press leads back.
            if let Some(heading) = &heading {
                let (line, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), TRAY_LINE),
                    egui::Sense::click(),
                );
                if response.hovered() {
                    ui.painter()
                        .rect_filled(line, 6, palette.text.gamma_multiply(0.10));
                }
                ui.painter().text(
                    egui::pos2(line.left() + 10.0, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{}  {heading}", icons::CARET_LEFT),
                    font.clone(),
                    palette.muted,
                );
                if response.clicked() {
                    back = true;
                }
            }
            // Room for the marks and the pictures only where a line has one.
            let marked = entries.iter().any(|entry| entry.toggle.is_some());
            let pictured = entries.iter().any(|entry| entry.picture.is_some());
            for (index, entry) in entries.iter().enumerate() {
                if entry.separator {
                    let (line, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), TRAY_SEPARATOR),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        line.shrink2(egui::vec2(4.0, (TRAY_SEPARATOR - 1.0) / 2.0)),
                        0,
                        palette.muted.gamma_multiply(0.35),
                    );
                    continue;
                }
                // A line its program has switched off is read, not pressed.
                let live = entry.enabled;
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
                let mut left = line.left() + 10.0;
                if marked {
                    let mark = match entry.toggle {
                        Some((Toggle::Check, true)) => icons::CHECK,
                        Some((Toggle::Radio, true)) => "•",
                        _ => "",
                    };
                    ui.painter().text(
                        egui::pos2(left + 7.0, line.center().y),
                        egui::Align2::CENTER_CENTER,
                        mark,
                        font.clone(),
                        ink,
                    );
                    left += 22.0;
                }
                if pictured {
                    if let Some(picture) = &entry.picture {
                        // Given to the drawing once for as long as the
                        // menu is shown (a menu's pictures do not change
                        // under the pointer).
                        let id = egui::Id::unique(("tray-line", shown.id, entry.id));
                        let kept: Option<egui::TextureHandle> =
                            ui.ctx().data(|data| data.get_temp(id));
                        let texture = kept.unwrap_or_else(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [picture.width as usize, picture.height as usize],
                                &picture.pixels,
                            );
                            let texture = ui.ctx().load_texture(
                                format!("tray-line-{}-{}", shown.id, entry.id),
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            ui.ctx()
                                .data_mut(|data| data.insert_temp(id, texture.clone()));
                            texture
                        });
                        let place = egui::Rect::from_center_size(
                            egui::pos2(left + 8.0, line.center().y),
                            egui::vec2(16.0, 16.0),
                        );
                        let whole =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        let tint = if live {
                            egui::Color32::WHITE
                        } else {
                            egui::Color32::from_white_alpha(110)
                        };
                        ui.painter().image(texture.id(), place, whole, tint);
                    }
                    left += 22.0;
                }
                ui.painter().text(
                    egui::pos2(left, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    &entry.label,
                    font.clone(),
                    ink,
                );
                // At the right: that it leads on, or its keys.
                if entry.submenu {
                    ui.painter().text(
                        egui::pos2(line.right() - 10.0, line.center().y),
                        egui::Align2::RIGHT_CENTER,
                        icons::CARET_RIGHT,
                        font.clone(),
                        ink,
                    );
                } else if !entry.keys.is_empty() {
                    ui.painter().text(
                        egui::pos2(line.right() - 10.0, line.center().y),
                        egui::Align2::RIGHT_CENTER,
                        &entry.keys,
                        egui::FontId::proportional(12.0),
                        palette.muted,
                    );
                }
                if response.clicked() {
                    asked = Some(if entry.submenu {
                        TrayMenuAsk::Open(entry.id)
                    } else {
                        TrayMenuAsk::Press(entry.id)
                    });
                }
            }
        });
    if back {
        path.pop();
        ui.ctx().request_repaint();
        return None;
    }
    if let Some(TrayMenuAsk::Open(id)) = asked {
        path.push(id);
        ui.ctx().request_repaint();
    }
    asked
}
