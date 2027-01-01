//! What a module draws.

use super::*;

/// What a cell of the panel shows before its words.
#[derive(Clone, Copy)]
pub(super) enum Sign<'a> {
    Layout(gevrek_model::layout::LayoutType),
    None,
    /// A sign of the icon font.
    Font(&'a str),
    /// One of the brand's own, and the icon font's for where that cannot
    /// be drawn.
    Brand(BrandIcon, &'a str),
}

/// How a cell is drawn.
pub(super) struct Cell<'a> {
    pub(super) sign: Sign<'a>,
    /// Its words: beside the sign, or under it (smaller) down a side.
    pub(super) words: Option<&'a str>,
    pub(super) colour: egui::Color32,
    /// A ground it has always (one that is pressed lights up besides).
    pub(super) fill: Option<egui::Color32>,
    /// It is a button.
    pub(super) pressed: bool,
}

impl Ink {
    /// The font of words this many points large on the panel, as large
    /// as they are drawn here.
    pub(super) fn font(&self, points: f32) -> egui::FontId {
        match self.face {
            Some(face) => egui::FontId::new(points * self.size, face.egui_family()),
            None => self.sign_font(points),
        }
    }

    /// The font of signs: never a module's own, which may have other
    /// pictures at the icon font's places.
    pub(super) fn sign_font(&self, points: f32) -> egui::FontId {
        egui::FontId::proportional(points * self.size)
    }

    /// This drawn with a module's own look over it.
    pub(super) fn with_look(
        &self,
        context: &egui::Context,
        look: Option<&gevrek_model::settings::ModuleLook>,
    ) -> Ink {
        let Some(look) = look else {
            return *self;
        };
        let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
        Ink {
            text: look.colour.map_or(self.text, rgb),
            icon: look.icon_colour.map(rgb).or(self.icon),
            face: gevrek_ui::fonts::family(context, &look.font).or(self.face),
            size: self.size * look.size.clamp(50, 200) as f32 / 100.0,
            peek: None,
            ..*self
        }
    }

    /// Words are written turned a quarter here: down a side, and wanted so.
    pub(super) fn turned(&self) -> bool {
        self.upright && self.side == gevrek_model::settings::SideText::Rotated
    }

    /// Words are kept short here (a number without its sign, a few
    /// letters of a name): down a side, where they are not turned.
    pub(super) fn short(&self) -> bool {
        self.upright && self.side != gevrek_model::settings::SideText::Rotated
    }

    /// No words at all here: down a side, the signs alone.
    pub(super) fn signs_only(&self) -> bool {
        self.upright && self.side == gevrek_model::settings::SideText::Signs
    }
}

/// The size of the words on a panel down a side where they are turned.
pub(super) const TURNED_SIZE: f32 = 12.0;

/// Paint words turned a quarter, read from the top down: in the column
/// whose middle is `centre_x`, from `top` on. (They take as much of the
/// panel's length as they are wide, and as much of its thickness as
/// they are high.)
pub(super) fn paint_turned(
    painter: &egui::Painter,
    words: std::sync::Arc<egui::Galley>,
    centre_x: f32,
    top: f32,
    colour: egui::Color32,
) {
    // (Turned about its upper left corner, which is the upper right one
    // of the place the turned words take.)
    let at = egui::pos2(centre_x + words.size().y / 2.0, top);
    painter.add(
        egui::epaint::TextShape::new(at, words, colour).with_angle(std::f32::consts::FRAC_PI_2),
    );
}

/// How thick the modules of a panel are across it, by the panel's own
/// thickness: a low panel has low modules.
pub(super) fn across_of(ui: &egui::Ui, upright: bool) -> f32 {
    if upright {
        (ui.max_rect().width() - 8.0).clamp(16.0, 64.0)
    } else {
        (ui.max_rect().height() - 10.0).clamp(14.0, 30.0)
    }
}

/// One cell of the panel: a sign, words, or both, on a rounded ground
/// that lights under the pointer where it is a button. Along a panel
/// that lies, the words stand beside the sign; down a side they stand
/// under it, smaller, and the cell is as wide as the panel.
pub(super) fn cell(ui: &mut egui::Ui, ink: &Ink, cell: &Cell) -> egui::Response {
    let across = across_of(ui, ink.upright);
    let turned = ink.turned();
    // (Everything in it as large as the module is drawn.)
    let k = ink.size;
    let font = ink.font(if turned {
        TURNED_SIZE
    } else if ink.upright {
        10.5
    } else {
        12.5
    });
    let has_sign = !matches!(cell.sign, Sign::None);
    // Peeking: how far its words are out, from whether the pointer was on
    // it (along a panel at the top or the bottom, a sign with words).
    let peek_id = ink.peek.unwrap_or(egui::Id::NULL);
    let peeking = ink.peek.is_some()
        && !ink.upright
        && has_sign
        && cell.words.is_some_and(|words| !words.is_empty());
    let out = if peeking {
        // (On it in the frame before: any of the module's cells.)
        let frame = ui.ctx().cumulative_frame_nr();
        let was = ui
            .ctx()
            .data(|data| data.get_temp::<(u64, bool)>(peek_id))
            .is_some_and(|(when, on)| on && when + 1 >= frame);
        let time = moving(ui, 0.16);
        ui.ctx()
            .animate_bool_with_time(peek_id.with("out"), was, time)
    } else {
        1.0
    };
    let words = cell
        .words
        .filter(|words| !words.is_empty())
        // (The signs alone: no words beside a sign. Words that have no
        // sign are all the cell says, and stay.)
        .filter(|_| !(ink.signs_only() && has_sign))
        .map(|words| {
            ui.painter()
                .layout_no_wrap(words.to_string(), font, cell.colour.gamma_multiply(out))
        });
    let size = if turned {
        // The sign, and under it the words, turned: as long as they are.
        let high = 5.0 * k
            + if has_sign { 17.0 * k } else { 0.0 }
            + words.as_ref().map_or(0.0, |words| {
                words.size().x + if has_sign { 3.0 * k } else { 0.0 }
            })
            + 5.0 * k;
        egui::vec2(across, high.max(22.0 * k))
    } else if ink.upright {
        let high = 5.0 * k
            + if has_sign { 17.0 * k } else { 0.0 }
            + words.as_ref().map_or(0.0, |words| words.size().y + 1.0 * k)
            + 5.0 * k;
        egui::vec2(across, high.max(22.0 * k))
    } else {
        let wide = match (&words, has_sign) {
            (Some(words), true) => (8.0 + 16.0 + 5.0) * k + words.size().x + 8.0 * k,
            (Some(words), false) => 9.0 * k + words.size().x + 9.0 * k,
            (None, _) => across.max(26.0 * k),
        };
        // (Peeking: from the sign alone to all of it.)
        let alone = across.max(26.0 * k);
        egui::vec2(alone + (wide - alone) * out, across)
    };
    let sense = if cell.pressed {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if peeking {
        // (Not where it is measured, off where nothing is seen.)
        if ui.is_visible() && ui.rect_contains_pointer(rect) {
            let frame = ui.ctx().cumulative_frame_nr();
            ui.ctx()
                .data_mut(|data| data.insert_temp(peek_id, (frame, true)));
        }
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let lit = cell.pressed && (response.hovered() || response.has_focus());
    if let Some(fill) = cell.fill {
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    if cell.pressed {
        let t =
            ui.ctx()
                .animate_bool_with_time(response.id.with("panel hover"), lit, moving(ui, 0.12));
        if t > 0.0 {
            let strength = if response.is_pointer_button_down_on() {
                0.23
            } else {
                0.13
            };
            ui.painter()
                .rect_filled(rect, 8., ink.text.gamma_multiply(strength * t));
        }
    }
    let sign_at = if ink.upright {
        egui::pos2(
            rect.center().x,
            if words.is_some() {
                rect.top() + (5.0 + 8.5) * k
            } else {
                rect.center().y
            },
        )
    } else if words.is_some() {
        // (Peeking: from the middle of the sign's room to its place.)
        let alone = across.max(26.0 * k) / 2.0;
        let x = alone + ((8.0 + 8.0) * k - alone) * out;
        egui::pos2(rect.left() + x, rect.center().y)
    } else {
        rect.center()
    };
    // (Its signs in a colour of their own, where they would be in the
    // words' colour.)
    let sign_colour = match ink.icon {
        Some(icon) if cell.colour == ink.text => icon,
        _ => cell.colour,
    };
    let font_sign = |ui: &egui::Ui, sign: &str| {
        ui.painter().text(
            sign_at,
            egui::Align2::CENTER_CENTER,
            sign,
            ink.sign_font(16.0),
            sign_colour,
        );
    };
    match cell.sign {
        Sign::None => {}
        Sign::Font(sign) => font_sign(ui, sign),
        Sign::Layout(layout) => crate::layout_picker::diagram(
            ui.painter(),
            egui::Rect::from_center_size(sign_at, egui::vec2(17., 14.) * k),
            layout,
            sign_colour,
            sign_colour.gamma_multiply(0.57),
        ),
        Sign::Brand(icon, or) => {
            match gevrek_ui::brand_icons::image(ui.ctx(), icon, 15.0 * k, sign_colour) {
                Some(image) => image.paint_at(
                    ui,
                    egui::Rect::from_center_size(sign_at, egui::Vec2::splat(15.0 * k)),
                ),
                None => font_sign(ui, or),
            }
        }
    }
    if let (Some(words), true) = (&words, turned) {
        let top = rect.top() + 5.0 * k + if has_sign { (17.0 + 3.0) * k } else { 0.0 };
        // (In the middle of what room there is, where the cell is longer
        // than its words: one that is 22 high at the least.)
        let room = rect.bottom() - 5.0 * k - top;
        let top = top + ((room - words.size().x) / 2.0).max(0.0);
        paint_turned(
            ui.painter(),
            words.clone(),
            rect.center().x,
            top,
            cell.colour,
        );
        return response;
    }
    if let Some(words) = words {
        let at = if ink.upright {
            egui::pos2(
                rect.center().x - words.size().x / 2.0,
                if has_sign {
                    rect.top() + (5.0 + 17.0 + 1.0) * k
                } else {
                    rect.center().y - words.size().y / 2.0
                },
            )
        } else {
            egui::pos2(
                rect.left()
                    + if has_sign {
                        (8.0 + 16.0 + 5.0) * k
                    } else {
                        9.0 * k
                    },
                rect.center().y - words.size().y / 2.0,
            )
        };
        // (Peeking, the words do not reach past the cell.)
        if out > 0.01 {
            ui.painter()
                .with_clip_rect(rect.intersect(ui.clip_rect()))
                .galley(at, words, cell.colour);
        }
    }
    response
}

/// The workspaces module, in the style the panel asks for
/// (`workspaces.style`): tabs with their names, small pills
/// the shown one long, names alone, or dots the shown one a pill with
/// the picture of the program that has the keyboard. In each, the shown
/// one, one with windows, an empty one and one that asks for attention
/// have colours of their own; a press shows one, the other button
/// renames it.
pub(super) fn draw_workspaces(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
    use gevrek_model::settings::WorkspaceStyle as Style;
    let (bar, view, text) = (shown.bar, shown.view, ink.text);
    let look = &bar.workspaces;
    let upright = ink.upright;
    let across = across_of(ui, upright);
    let k = ink.size;
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    let shown_colour = look.shown_colour.map_or(ink.accent, rgb);
    let windows_colour = look.windows_colour.map_or(text, rgb);
    let empty_colour = look.empty_colour.map_or(text.gamma_multiply(0.45), rgb);
    let urgent_colour = look
        .urgent_colour
        .map_or(egui::Color32::from_rgb(235, 90, 70), rgb);
    // (Along the panel, across it.)
    let along = |long: f32, thick: f32| {
        if upright {
            egui::vec2(thick, long)
        } else {
            egui::vec2(long, thick)
        }
    };
    // Which are shown: not the empty ones where they are left out.
    let tabs: Vec<(usize, &Tab)> = view
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, tab)| !(look.hide_empty && tab.windows == 0 && !tab.shown))
        .collect();
    let name_of = |tab: &Tab| {
        let said = if ink.short() {
            short_name(&tab.label)
        } else {
            tab.label.clone()
        };
        if look.label_length > 0 {
            said.chars().take(look.label_length as usize).collect()
        } else {
            said
        }
    };
    // Its colour by how it stands: one that asks for attention first.
    let colour_of = |tab: &Tab| {
        if tab.urgent && !tab.shown {
            urgent_colour
        } else if tab.shown {
            shown_colour
        } else if tab.windows > 0 {
            windows_colour
        } else {
            empty_colour
        }
    };
    // The picture of the program that has the keyboard where it is shown.
    let context = ui.ctx().clone();
    let focused_picture = || {
        view.tasks
            .iter()
            .find(|task| task.focused)
            .and_then(|task| task_picture(&context, &task.icon, false))
    };
    let gap = match look.style {
        Style::Tabs => 2.0,
        Style::Minimal => 4.0,
        Style::Pills | Style::Focus => 5.0,
    } * k;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(gap);
        for (place, (index, tab)) in tabs.iter().enumerate() {
            let (index, tab) = (*index, *tab);
            // (Words between two names, where it has them.)
            if let (true, Some(between)) = (
                place > 0 && matches!(look.style, Style::Tabs | Style::Minimal),
                look.separator.as_deref().filter(|words| !words.is_empty()),
            ) {
                let words = ui.painter().layout_no_wrap(
                    between.to_string(),
                    ink.font(12.0),
                    text.gamma_multiply(0.4),
                );
                let (rect, _) = ui.allocate_exact_size(
                    along(
                        if upright {
                            words.size().y
                        } else {
                            words.size().x
                        } + 2.0,
                        across,
                    ),
                    egui::Sense::hover(),
                );
                ui.painter().galley(
                    rect.center() - words.size() / 2.0,
                    words,
                    text.gamma_multiply(0.4),
                );
            }
            let colour = colour_of(tab);
            let response = match look.style {
                Style::Tabs | Style::Minimal => {
                    let tabs = look.style == Style::Tabs;
                    // (On the shown one's fill, words that read on it.)
                    let words_colour = if tabs && tab.shown {
                        theme::readable(egui::Color32::BLACK, shown_colour, 4.5)
                    } else {
                        colour
                    };
                    let words =
                        ui.painter()
                            .layout_no_wrap(name_of(tab), ink.font(12.5), words_colour);
                    let size = if ink.turned() {
                        egui::vec2(across, (words.size().x + 16.0 * k).max(26.0 * k))
                    } else if upright {
                        egui::vec2(across, 26.0 * k)
                    } else if tabs {
                        egui::vec2((words.size().x + 18.0 * k).max(28.0 * k), across)
                    } else {
                        egui::vec2(words.size().x + 8.0 * k, across)
                    };
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    if tabs && tab.shown {
                        ui.painter().rect_filled(
                            rect,
                            rect.height().min(rect.width()) / 2.,
                            shown_colour,
                        );
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, 7.0, text.gamma_multiply(0.12));
                    }
                    if ink.turned() {
                        paint_turned(
                            ui.painter(),
                            words.clone(),
                            rect.center().x,
                            rect.center().y - words.size().x / 2.0,
                            words_colour,
                        );
                    } else {
                        ui.painter().galley(
                            rect.center() - words.size() / 2.0,
                            words,
                            words_colour,
                        );
                    }
                    // (A dot under one with windows, or one that asks
                    // for attention; the names alone: under the shown
                    // one, a line.)
                    if tabs && !tab.shown && (tab.windows > 0 || tab.urgent) {
                        let dot = if ink.turned() {
                            egui::pos2(rect.left() + 3.0, rect.center().y)
                        } else {
                            egui::pos2(rect.center().x, rect.bottom() - 3.0)
                        };
                        if tab.urgent {
                            ui.painter().circle_filled(dot, 2.0 * k, urgent_colour);
                        } else {
                            let length = (3.0 + 2.0 * tab.windows.min(5) as f32) * k;
                            let dash = egui::Rect::from_center_size(
                                dot,
                                if ink.turned() {
                                    egui::vec2(2.5 * k, length)
                                } else {
                                    egui::vec2(length, 2.5 * k)
                                },
                            );
                            ui.painter()
                                .rect_filled(dash, 2.0, text.gamma_multiply(0.6));
                        }
                    }
                    if !tabs && tab.shown && !upright {
                        let line = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.bottom() - 4.0),
                            egui::vec2((rect.width() - 8.0 * k).max(4.0), 2.0),
                        );
                        ui.painter().rect_filled(line, 1.0, shown_colour);
                    }
                    response
                }
                Style::Pills | Style::Focus => {
                    let focus = look.style == Style::Focus;
                    let picture = (focus && tab.shown).then(focused_picture).flatten();
                    let thick = if focus { 7.0 } else { 8.0 } * k;
                    let thick = if picture.is_some() { 18.0 * k } else { thick };
                    // The shown one is long; it grows there, the one
                    // before shrinks: the pill slides.
                    let wanted = if tab.shown {
                        if focus {
                            if picture.is_some() {
                                34.0
                            } else {
                                22.0
                            }
                        } else {
                            26.0
                        }
                    } else if focus {
                        7.0
                    } else {
                        10.0
                    } * k;
                    let long = ui.ctx().animate_value_with_time(
                        egui::Id::unique(("panel-workspace-pill", shown.output, &tab.name)),
                        wanted,
                        // (Still where less motion is wanted.)
                        moving(ui, 0.18),
                    );
                    let (rect, response) =
                        ui.allocate_exact_size(along(long, across), egui::Sense::click());
                    let pill = egui::Rect::from_center_size(rect.center(), along(long, thick));
                    let fill = if response.hovered() && !tab.shown {
                        colour.gamma_multiply(0.8)
                    } else {
                        colour
                    };
                    ui.painter().rect_filled(pill, thick / 2.0, fill);
                    if let Some(picture) = picture {
                        let side = thick - 4.0 * k;
                        ui.painter().image(
                            picture.id(),
                            egui::Rect::from_center_size(pill.center(), egui::Vec2::splat(side)),
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    response
                }
            };
            let response = response.hint(format!(
                "Workspace {}{}. Right-click to rename.",
                tab.name,
                if tab.urgent {
                    ", asking for attention"
                } else {
                    ""
                }
            ));
            if response.clicked() && !tab.shown {
                asked.show = Some(index);
            }
            if response.secondary_clicked() {
                asked.rename = Some(index);
            }
        }
    });
}

/// A name in as few letters as a narrow place has room for: a number as
/// it is, else its first two letters.
pub(super) fn short_name(name: &str) -> String {
    let name = name.trim();
    if name.chars().all(|letter| letter.is_ascii_digit()) {
        return name.chars().take(3).collect();
    }
    let mut letters = name.chars().filter(|letter| !letter.is_whitespace());
    match letters.next() {
        Some(first) => first
            .to_uppercase()
            .chain(letters.next().into_iter().flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// A small meter in the cell's padding, away from the label. Its
/// identifier belongs to the visible cell, never to the sizing pass.
pub(super) fn meter(
    ui: &egui::Ui,
    ink: &Ink,
    response: &egui::Response,
    percent: u32,
    colour: egui::Color32,
) {
    let rect = response.rect;
    if !ui.is_rect_visible(rect) || rect.width().min(rect.height()) < 24. * ink.size {
        return;
    }
    let level = ui
        .ctx()
        .animate_value_with_time(
            response.id.with("level"),
            percent.min(100) as f32 / 100.,
            moving(ui, 0.14),
        )
        .clamp(0., 1.);
    let k = ink.size;
    let (a, b) = if ink.upright {
        (
            rect.left_bottom() + egui::vec2(1.8, -6.) * k,
            rect.left_top() + egui::vec2(1.8, 6.) * k,
        )
    } else {
        (
            rect.left_bottom() + egui::vec2(7., -1.8) * k,
            rect.right_bottom() + egui::vec2(-7., -1.8) * k,
        )
    };
    let stroke = |c| egui::Stroke::new(1.8 * k, c);
    ui.painter()
        .line_segment([a, b], stroke(ink.text.gamma_multiply(0.16)));
    if level > 0. {
        ui.painter()
            .line_segment([a, a + (b - a) * level], stroke(colour));
    }
}

/// One module, wherever it stands.
pub(super) fn draw_module(
    ui: &mut egui::Ui,
    module: &PanelModule,
    shown: &Shown,
    ink: &Ink,
    asked: &mut Asked,
) {
    if !works_here(module) {
        return;
    }
    let (bar, view, text) = (shown.bar, shown.view, ink.text);
    let upright = ink.upright;
    let across = across_of(ui, upright);
    // (Along the panel, across it.)
    let along = |long: f32| {
        if upright {
            egui::vec2(across, long)
        } else {
            egui::vec2(long, across)
        }
    };
    let quiet = text.gamma_multiply(0.55);
    // A cell that only says something, and one that is pressed.
    fn says<'a>(sign: Sign<'a>, words: Option<&'a str>, colour: egui::Color32) -> Cell<'a> {
        Cell {
            sign,
            words,
            colour,
            fill: None,
            pressed: false,
        }
    }
    // (A copy is drawn as what it is a copy of, with its own settings.)
    let name = module.key();
    match &module.kind() {
        PanelModule::Launcher => {
            // gevrek's mark is the launcher's button: the one for a dark
            // ground where the panel's words are light, and the other way
            // round. (Where the picture cannot be read: the glass.)
            let on_dark = theme::luminance(text) > 0.5;
            let side = ((across - 4.0).clamp(12.0, 22.0) * ink.size).min(across);
            let button = match gevrek_ui::brand::mark(ui.ctx(), on_dark, side) {
                Some(mark) => {
                    let (rect, response) = ui.allocate_exact_size(
                        along(across.max(26.0 * ink.size)),
                        egui::Sense::click(),
                    );
                    if !ui.is_rect_visible(rect) {
                        return;
                    }
                    let hover = ui.ctx().animate_bool_with_time(
                        response.id.with("launcher hover"),
                        response.hovered(),
                        moving(ui, 0.16),
                    );
                    ui.painter().rect(
                        rect,
                        9.,
                        ink.accent.gamma_multiply(0.11 + 0.13 * hover),
                        egui::Stroke::new(1., ink.accent.gamma_multiply(0.23 + 0.35 * hover)),
                        egui::StrokeKind::Inside,
                    );
                    let side = side * (0.90 + 0.1 * hover);
                    ui.painter().image(
                        mark.id(),
                        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(side)),
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    response
                }
                None => cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(
                            Sign::Brand(BrandIcon::Launcher, icons::MAGNIFYING_GLASS),
                            None,
                            text,
                        )
                    },
                ),
            };
            let button = button.hint("Launcher");
            if button.clicked() {
                asked.pressed = Some(PanelModule::Launcher);
            }
            // The other button: the system's own tools (on Windows, what
            // the other button on its Start button offers).
            if button.secondary_clicked() {
                asked.launcher_menu = Some(button.rect);
            }
        }
        PanelModule::Workspaces => draw_workspaces(ui, shown, ink, asked),
        PanelModule::Layout if !view.layout.is_empty() => {
            // The layout, and a press on it the menu of them: its sign,
            // the word as a hint, and beside the sign where the panel
            // says so (`layout_text`; not where words are short).
            let said = if view.floating {
                "Floating".to_string()
            } else {
                layout_label(&view.layout)
            };
            let response = cell(
                ui,
                ink,
                &Cell {
                    sign: crate::layout_picker::lookup(if view.floating {
                        "Floating"
                    } else {
                        &view.layout
                    })
                    .map_or(Sign::Font(icons::SQUARES_FOUR), Sign::Layout),
                    words: (bar.layout_text && !ink.short()).then_some(said.as_str()),
                    colour: text,
                    fill: Some(ink.accent.gamma_multiply(0.11)),
                    pressed: true,
                },
            )
            .hint(format!("Layout: {said}. A press chooses another."));
            if response.clicked() {
                asked.layout_menu = Some(response.rect);
            }
        }
        // Down a side a title runs down it, turned, in a place as long as
        // `title_width` (as long as it is where that is 0, but never more
        // than a third of a screen): one that is longer ends in "…".
        PanelModule::Title if !view.title.is_empty() && ink.turned() => {
            let colour = text.gamma_multiply(if view.focused { 0.95 } else { 0.55 });
            // (Not by the room its group has just now: the group is placed
            // by how long it was the last time, which is nothing before
            // the title was ever drawn. By the display: never more than
            // two fifths of how high the panel is.)
            let most = if bar.title_width == 0 {
                360.0
            } else {
                bar.title_width as f32
            }
            .min(ui.ctx().content_rect().height() * 0.4)
            // (And by what its group may take: in the middle of a panel,
            // what the ends leave it.)
            .min(ink.room);
            if most < 48.0 {
                return;
            }
            let title: String = view.title.chars().take(200).collect();
            let mut job =
                egui::text::LayoutJob::simple_singleline(title, ink.font(TURNED_SIZE), colour);
            job.wrap = egui::text::TextWrapping::truncate_at_width(most - 8.0);
            let words = ui.painter().layout_job(job);
            let long = if bar.title_width == 0 {
                words.size().x + 8.0
            } else {
                most
            }
            .min(most);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(across, long), egui::Sense::hover());
            paint_turned(
                ui.painter(),
                words,
                rect.center().x,
                rect.top() + 4.0,
                colour,
            );
        }
        // (Not where words are short or left out: a title is as long as
        // it is.)
        PanelModule::Title if !view.title.is_empty() && !upright => {
            // The measuring pass has an intentionally huge UI. The panel
            // group, not that UI, knows what is left between its neighbours.
            let limit = if bar.title_width == 0 {
                ui.ctx().content_rect().width() * 0.4
            } else {
                bar.title_width as f32
            };
            let wide = limit.min(ink.room).min(ui.available_width());
            if wide < 48. {
                return;
            }
            let colour = text.gamma_multiply(if view.focused { 0.95 } else { 0.55 });
            let mut job = egui::text::LayoutJob::simple_singleline(
                view.title.chars().take(200).collect(),
                ink.font(13.),
                colour,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
            let words = ui.painter().layout_job(job);
            let width = if bar.title_width == 0 {
                words.size().x.min(wide)
            } else {
                wide
            };
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(width, across), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let at = egui::pos2(rect.left(), rect.center().y - words.size().y * 0.5);
                if words.elided {
                    response.hint(&view.title);
                }
                ui.painter_at(rect).galley(at, words, colour);
            }
        }
        PanelModule::Clock => {
            let now = jiff::ZonedDateTime::now();
            let format = match bar.clock_format_of(&name) {
                format if format.trim().is_empty() => "%H:%M",
                format => format,
            };
            let said = clock_text(format, &now);
            let month = "A press shows the month.";
            if ink.turned() {
                // One line, turned, as along the top.
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(Sign::None, Some(said.trim()), text)
                    },
                )
                .hint(month);
                if pressed.clicked() {
                    asked.calendar = Some(pressed.rect);
                }
            } else if upright {
                // Its parts under each other, in their order; the time
                // itself (the part with a colon) larger, its hours over
                // its minutes.
                let parts: Vec<&str> = said.split_whitespace().collect();
                let lines: Vec<(String, f32, egui::Color32)> = parts
                    .iter()
                    .flat_map(|part| {
                        if part.contains(':') {
                            part.split(':')
                                .map(|piece| (piece.to_string(), 14.5, text))
                                .collect::<Vec<_>>()
                        } else {
                            vec![(part.to_string(), 10.5, text.gamma_multiply(0.7))]
                        }
                    })
                    .collect();
                let laid: Vec<_> = lines
                    .into_iter()
                    .map(|(line, size, colour)| {
                        (
                            ui.painter().layout_no_wrap(line, ink.font(size), colour),
                            colour,
                        )
                    })
                    .collect();
                let high: f32 = laid.iter().map(|(line, _)| line.size().y).sum::<f32>() + 8.0;
                let (rect, pressed) =
                    ui.allocate_exact_size(egui::vec2(across, high), egui::Sense::click());
                if pressed.hovered() {
                    ui.painter()
                        .rect_filled(rect, 8.0, text.gamma_multiply(0.10));
                }
                if pressed.hint(month).clicked() {
                    asked.calendar = Some(rect);
                }
                let mut y = rect.top() + 4.0;
                for (line, colour) in laid {
                    let x = rect.center().x - line.size().x / 2.0;
                    let down = line.size().y;
                    ui.painter().galley(egui::pos2(x, y), line, colour);
                    y += down;
                }
            } else {
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        fill: Some(text.gamma_multiply(0.085)),
                        ..says(Sign::None, Some(&said), text)
                    },
                )
                .hint(month);
                if pressed.clicked() {
                    asked.calendar = Some(pressed.rect);
                }
            }
            // Drawn again when the time it shows changes.
            let wait = if format.contains("%S") || format.contains("%T") {
                1000 - u64::from(now.millisecond().unsigned_abs()).min(999)
            } else {
                (60 - u64::from(now.second().unsigned_abs()).min(59)) * 1000
            };
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(wait.max(50)));
        }
        PanelModule::Stats => {
            let windows = view
                .tabs
                .iter()
                .find(|tab| tab.shown)
                .map_or(0, |tab| tab.windows);
            let count = windows.to_string();
            cell(
                ui,
                ink,
                &says(
                    Sign::Font(icons::APP_WINDOW),
                    Some(&count),
                    text.gamma_multiply(0.7),
                ),
            )
            .hint(if windows == 1 {
                "1 window on this workspace".to_string()
            } else {
                format!("{windows} windows on this workspace")
            });
        }
        PanelModule::Notifications => {
            // (The brand has one bell: while nothing is to disturb, it
            // is the icon font's bell with the stroke through it.)
            let (sign, hint) = if shown.quiet {
                (
                    Sign::Font(icons::BELL_SLASH),
                    "Notifications (do not disturb)",
                )
            } else {
                (
                    Sign::Brand(BrandIcon::Notifications, icons::BELL),
                    "Notifications",
                )
            };
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    ..says(sign, None, text)
                },
            );
            if pressed.hint(hint).clicked() {
                asked.pressed = Some(PanelModule::Notifications);
            }
        }
        PanelModule::Power => {
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    fill: Some(text.gamma_multiply(0.075)),
                    ..says(Sign::Brand(BrandIcon::Power, icons::POWER), None, text)
                },
            );
            if pressed.hint("Power").clicked() {
                asked.pressed = Some(PanelModule::Power);
            }
        }
        PanelModule::ControlCentre => {
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    fill: Some(ink.accent.gamma_multiply(0.16)),
                    ..says(Sign::Font(icons::SLIDERS_HORIZONTAL), None, text)
                },
            );
            if pressed.hint("Control centre").clicked() {
                asked.pressed = Some(PanelModule::ControlCentre);
            }
        }
        PanelModule::Tray => {
            let from_right = ui.layout().main_dir() == egui::Direction::RightToLeft;
            draw_tray(ui, shown, ink, asked, from_right);
        }
        PanelModule::Sound => {
            if let Some((percent, muted)) = shown.system.volume {
                // (Upright down a side there is no room for the sign
                // of percent.)
                let said = if ink.short() {
                    percent.to_string()
                } else {
                    format!("{percent}%")
                };
                let colour = if muted { quiet } else { text };
                let hint = if muted {
                    "Sound: muted. A press lets it be heard; the wheel makes it louder and quieter; right-click chooses the device."
                } else {
                    "Sound. A press mutes it; the wheel makes it louder and quieter; right-click chooses the device."
                };
                // (The brand's sign where it has one for how it is: it
                // has none for "muted" and "no sound".)
                let sign = match sound_sign(percent, muted) {
                    Some(sign) => Sign::Brand(sign, sound_icon(percent, muted)),
                    None => Sign::Font(sound_icon(percent, muted)),
                };
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(sign, Some(&said), colour)
                    },
                )
                .hint(hint);
                meter(
                    ui,
                    ink,
                    &button,
                    if muted { 0 } else { percent },
                    ink.accent,
                );
                if button.clicked() {
                    asked.sound = Some(SoundAsk::Mute);
                }
                // The other button: which device to play on.
                if button.secondary_clicked() {
                    asked.sound_menu = Some(button.rect);
                }
                if button.contains_pointer() {
                    asked.over_sound = true;
                }
            }
        }
        PanelModule::Brightness => {
            if let Some(percent) = shown.system.brightness {
                let said = if ink.short() {
                    percent.to_string()
                } else {
                    format!("{percent}%")
                };
                let response = cell(ui, ink, &says(Sign::Font(icons::SUN), Some(&said), text))
                    .hint("Brightness. The wheel makes it brighter and darker.");
                meter(
                    ui,
                    ink,
                    &response,
                    percent,
                    egui::Color32::from_rgb(248, 184, 83),
                );
                // (The wheel over it is its own, as over the sound.)
                if response.contains_pointer() {
                    asked.over_brightness = true;
                }
            }
        }
        PanelModule::Battery => {
            if let Some(battery) = shown.system.battery {
                let said = if ink.short() {
                    battery.percent.to_string()
                } else {
                    format!("{}%", battery.percent)
                };
                let low = !battery.charging && battery.percent < 15;
                let colour = if low {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text
                };
                // (The brand's battery, but while it is charged: for
                // that the pack has no sign.)
                let sign = if battery.charging {
                    Sign::Font(battery_icon(battery))
                } else {
                    Sign::Brand(BrandIcon::Battery, battery_icon(battery))
                };
                let response =
                    cell(ui, ink, &says(sign, Some(&said), colour)).hint(if battery.charging {
                        "Battery, on the mains"
                    } else {
                        "Battery"
                    });
                meter(
                    ui,
                    ink,
                    &response,
                    battery.percent as u32,
                    if low {
                        colour
                    } else {
                        egui::Color32::from_rgb(87, 205, 146)
                    },
                );
            }
        }
        PanelModule::Network => {
            if let Some(network) = &shown.system.network {
                let (icon, hint) = match (network.connected, network.wireless) {
                    (true, true) => (icons::WIFI_HIGH, "Wireless network"),
                    (true, false) => (icons::PLUGS_CONNECTED, "Network by cable"),
                    (false, _) => (icons::WIFI_SLASH, "No network"),
                };
                let colour = if network.connected { text } else { quiet };
                let hint = if network.name.is_empty() {
                    hint.to_string()
                } else {
                    format!("{hint}: {}", network.name)
                };
                // A press opens the control centre, where the network is
                // named with the rest of what is set often.
                // (The brand's sign is the wireless one: a cable and
                // "none" stay the icon font's.)
                let sign = if network.connected && network.wireless {
                    Sign::Brand(BrandIcon::Network, icon)
                } else {
                    Sign::Font(icon)
                };
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(sign, None, colour)
                    },
                );
                if pressed
                    .hint(format!("{hint}. A press opens the control centre."))
                    .clicked()
                {
                    asked.pressed = Some(PanelModule::Network);
                }
            }
        }
        PanelModule::Taskbar => draw_tasks(ui, shown, ink, asked),
        PanelModule::Keyboard => {
            if let Some(layout) = shown.keyboard {
                // Its short word; the hint has the whole name and what a
                // press does.
                let short = layout.short.to_uppercase();
                let hint = if layout.count > 1 {
                    format!(
                        "Keyboard: {} ({} of {}). A press goes to the next layout.",
                        layout.name,
                        layout.index + 1,
                        layout.count
                    )
                } else {
                    format!(
                        "Keyboard: {}. More layouts are named in the settings (Input).",
                        layout.name
                    )
                };
                let response = cell(
                    ui,
                    ink,
                    &Cell {
                        sign: Sign::None,
                        words: Some(&short),
                        colour: text,
                        fill: Some(text.gamma_multiply(0.07)),
                        pressed: layout.count > 1,
                    },
                )
                .hint(hint);
                if layout.count > 1 {
                    if response.clicked() {
                        asked.keyboard = Some(true);
                    } else if response.secondary_clicked() {
                        asked.keyboard = Some(false);
                    }
                }
            }
        }
        PanelModule::Spacer => {
            ui.add_space(12.0);
        }
        PanelModule::Separator => {
            // A thin line across the panel, shorter than it is thick.
            let (rect, _) = ui.allocate_exact_size(along(7.0), egui::Sense::hover());
            let stroke = egui::Stroke::new(1.0, text.gamma_multiply(0.22));
            let reach = (across * 0.32).max(4.0);
            if upright {
                ui.painter().hline(
                    (rect.center().x - reach)..=(rect.center().x + reach),
                    rect.center().y,
                    stroke,
                );
            } else {
                ui.painter().vline(
                    rect.center().x,
                    (rect.center().y - reach)..=(rect.center().y + reach),
                    stroke,
                );
            }
        }
        PanelModule::Load => {
            if let Some(load) = shown.extras.load {
                // The processor, and how full the memory is. (Upright and
                // short: the processor alone.)
                let said = if ink.short() {
                    load.processor.to_string()
                } else {
                    format!("{}%  {}%", load.processor, load.memory)
                };
                let colour = if load.processor >= 90 || load.memory >= 90 {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text.gamma_multiply(0.8)
                };
                cell(ui, ink, &says(Sign::Font(icons::CPU), Some(&said), colour)).hint(format!(
                    "The processor is {} % busy; the memory is {} % full.",
                    load.processor, load.memory
                ));
            }
        }
        PanelModule::Gpu => {
            if let Some(gpu) = shown.extras.gpu {
                // How busy the card is, and how full its memory. (Upright
                // and short: how busy alone.)
                let said = match gpu.memory {
                    _ if ink.short() => gpu.busy.to_string(),
                    Some(memory) => format!("{}%  {memory}%", gpu.busy),
                    None => format!("{}%", gpu.busy),
                };
                let hot = gpu.busy >= 90
                    || gpu.memory.is_some_and(|memory| memory >= 90)
                    || gpu.temperature.is_some_and(|degrees| degrees >= 85);
                let colour = if hot {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text.gamma_multiply(0.8)
                };
                let mut hint = format!("The graphics card is {} % busy", gpu.busy);
                if let Some(memory) = gpu.memory {
                    hint.push_str(&format!("; its memory is {memory} % full"));
                }
                if let Some(degrees) = gpu.temperature {
                    hint.push_str(&format!("; it is {degrees} °C"));
                }
                hint.push('.');
                cell(
                    ui,
                    ink,
                    &says(Sign::Font(icons::GRAPHICS_CARD), Some(&said), colour),
                )
                .hint(hint);
            }
        }
        PanelModule::Map => {
            let Some(map) = &view.map else {
                return;
            };
            let size = map.size(across_of(ui, ink.upright) - 4.0, ink.upright);
            let (room, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let painter = ui.painter();
            let under = response.hover_pos().and_then(|at| map.at(at, room));
            let focused = view.tasks.iter().find(|task| task.focused);
            for place in &map.windows {
                let colour = if focused.is_some_and(|task| task.id == place.window) {
                    ink.accent
                } else {
                    text.gamma_multiply(if under == Some(place.window) {
                        0.7
                    } else {
                        0.35
                    })
                };
                // (A hair between two that stand side by side.)
                painter.rect_filled(map.on_map(place, room).shrink(0.75), 1.5, colour);
            }
            painter.rect_stroke(
                map.on_map(&map.view, room),
                2.0,
                egui::Stroke::new(1.0, text.gamma_multiply(0.9)),
                egui::StrokeKind::Inside,
            );
            let named = under
                .and_then(|window| view.tasks.iter().find(|task| task.id == window))
                .map(|task| task.title.clone());
            let response = response
                .hint(named.unwrap_or_else(|| "The space, and the part of it in view".to_string()));
            if response.clicked() {
                asked.go = under;
            }
        }
        PanelModule::RemoteWindows => {
            let count = shown.extras.remote;
            let said = count.to_string();
            let hint = match count {
                0 => "Windows of other machines".to_string(),
                1 => "One window of another machine is shown here".to_string(),
                _ => format!("{count} windows of other machines are shown here"),
            };
            let button = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    ..says(
                        Sign::Font(icons::SCREENCAST),
                        (count > 0).then_some(said.as_str()),
                        if count > 0 { ink.accent } else { text },
                    )
                },
            )
            .hint(format!("{hint}. A press lists them."));
            if button.clicked() {
                asked.remote_menu = Some(button.rect);
            }
        }
        PanelModule::Programs => {
            let face = crate::programs::face(&shown.extras.programs, ink.short());
            if let Some((sign, said, colour, hint)) = face {
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(Sign::Font(sign), Some(&said), colour.unwrap_or(text))
                    },
                )
                .hint(hint);
                if button.clicked() {
                    asked.programs_menu = Some(button.rect);
                }
            }
        }
        PanelModule::Media => {
            if let Some((line, playing)) = &shown.extras.playing {
                // What is on, cut to what a panel has room for; a press
                // pauses it or lets it go on, the other button is the
                // next piece.
                let most = if upright { 28 } else { 36 };
                let said = media_words(line, most);
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        sign: Sign::Font(if *playing { icons::PAUSE } else { icons::PLAY }),
                        words: (!ink.short()).then_some(said.as_str()),
                        colour: if *playing { text } else { quiet },
                        fill: None,
                        pressed: true,
                    },
                )
                .hint(format!(
                    "{line}. A press {}; right-click is the next piece.",
                    if *playing {
                        "pauses it"
                    } else {
                        "lets it go on"
                    }
                ));
                if button.clicked() {
                    asked.media = Some(MediaAsk::PlayPause);
                }
                if button.secondary_clicked() {
                    asked.media = Some(MediaAsk::Next);
                }
            }
        }
        PanelModule::Custom => {
            // What its program wrote, else its own words; nothing where
            // there is neither.
            let custom = bar.custom_of(&name);
            let wrote = shown.extras.custom.get(&name);
            let said = wrote
                .map_or(custom.text.as_str(), |wrote| wrote.text.as_str())
                .trim();
            if !said.is_empty() {
                let starts = !custom.on_press.is_empty() || custom.live && wrote.is_some();
                let colour = wrote.and_then(|wrote| wrote.colour);
                let colour = colour.map_or(text, |[red, green, blue]| {
                    egui::Color32::from_rgb(red, green, blue)
                });
                let mut button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: starts,
                        ..says(Sign::None, Some(said), colour)
                    },
                );
                if let Some(wrote) = wrote.filter(|wrote| !wrote.hint.is_empty()) {
                    button = button.hint(wrote.hint.as_str());
                }
                if starts && button.clicked() {
                    asked.custom_pressed = Some(name.clone());
                }
                if starts && custom.live && button.secondary_clicked() {
                    asked.custom_second = Some(name.clone());
                }
            }
        }
        // Nothing to show now, or not known to this version.
        PanelModule::Layout | PanelModule::Title | PanelModule::Other(_) => {}
    }
}

/// What is playing, as a panel writes it: on one line, whatever breaks
/// the player put in the piece's name (a video's, a post's), and of
/// `most` letters at the most, the last an "…" where it was longer.
pub(super) fn media_words(line: &str, most: usize) -> String {
    let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= most {
        return flat;
    }
    let kept: String = flat.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}
