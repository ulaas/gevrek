//! The theme's card: a palette chosen by looking at it, and the accent
//! chosen among the palette's own colours.
//!
//! The two settings are names (`Gruvbox Dark`, `base0D`), and a name says
//! nothing of a colour: the palettes there are stand side by side as
//! their sixteen colours, and the accent is one of the chosen palette's
//! colours, pressed where it is. The wallpaper's own colour is the one
//! accent that is no palette's, and the wallpaper's colours a palette of
//! their own (Material You's, of the kind chosen). Or the accent is any
//! colour at all, from a few that go well or from the colour field.
//!
//! Other programs are given the palette too: which of them, by a tick
//! each, and how it went the last time (`state_dir/theme/applied.json`).

use crate::document::Document;
use egui::{Color32, RichText, Sense, Ui};
use gevrek_model::app_colours::{colours_of, Colour};
use gevrek_model::settings::{ThemeProfile, WallpaperScheme};
use gevrek_model::theme::{
    accent_colour, accent_index, accent_of, find_palette, palette_follows_wallpaper, Base16Palette,
    BASE16_PALETTES, DEFAULT_ACCENT_INDEX, WALLPAPER_ACCENT,
};
use gevrek_ui::theme;
use gevrek_ui::widgets;
use serde_json::Value;

const PLACE: &str = "/desktop/appearance/theme";
const APPEARANCE: &str = "/desktop/appearance";

/// The colours a theme gives, as long as they are not set by hand: what
/// its accent gives, and what its palette gives besides.
const OF_THE_ACCENT: &[&str] = &["/active_border_color", "/stackbar/active_text_color"];
const OF_THE_PALETTE: &[&str] = &[
    "/active_border_color",
    "/stackbar/active_text_color",
    "/inactive_border_color",
];

/// Whether one of `given` is set by hand (the theme does not give it then).
fn set_by_hand(document: &Document, given: &[&str]) -> bool {
    given
        .iter()
        .any(|at| document.differs_from_default(&format!("{APPEARANCE}{at}")))
}

/// A choice in this card: the theme's `key` becomes `new` (none: the
/// theme stays), and the colours in `given` are let go of where they
/// were set by hand, so that what was chosen last is what is seen. One
/// step to take back.
fn choose(document: &mut Document, change: Option<(&str, Value)>, given: &[&str]) {
    let defaults: Vec<(&str, Value)> = given
        .iter()
        .filter_map(|at| {
            let default = document.default_at(&format!("{APPEARANCE}{at}"))?;
            Some((*at, default.clone()))
        })
        .collect();
    document.edit(APPEARANCE, |appearance| {
        if let (Some((key, new)), Some(appearance)) = (change, appearance.as_object_mut()) {
            let theme = appearance
                .entry("theme")
                .or_insert_with(|| Value::Object(Default::default()));
            if let Some(theme) = theme.as_object_mut() {
                theme.insert(key.to_string(), new);
            }
        }
        for (at, default) in defaults {
            if let Some(place) = appearance.pointer_mut(at) {
                *place = default;
            }
        }
    });
}

fn colour((red, green, blue): (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

/// Accents to start from, around the wheel; the field has every other.
const READY: [(Colour, &str); 12] = [
    ((0xd9, 0x70, 0x1f), "Crust"),
    ((0xe5, 0xa5, 0x0a), "Amber"),
    ((0x7f, 0xb0, 0x3b), "Leaf"),
    ((0x2e, 0xa0, 0x5f), "Green"),
    ((0x1a, 0xa3, 0x9a), "Teal"),
    ((0x2b, 0x9f, 0xd9), "Sky"),
    ((0x3b, 0x78, 0xe7), "Blue"),
    ((0x6b, 0x5c, 0xe0), "Indigo"),
    ((0x9d, 0x57, 0xd8), "Violet"),
    ((0xd6, 0x4f, 0x9e), "Pink"),
    ((0xd8, 0x3b, 0x4b), "Red"),
    ((0x8a, 0x8f, 0x98), "Grey"),
];

/// The accent becomes this colour. A colour field that is dragged says
/// another at every frame: those are one step back, as with any setting.
fn choose_own(document: &mut Document, own: Colour) {
    let value = Value::String(gevrek_model::app_colours::hex(own));
    if set_by_hand(document, OF_THE_ACCENT) {
        choose(document, Some(("accent", value)), OF_THE_ACCENT);
    } else {
        document.set(&format!("{PLACE}/accent"), value);
    }
}

/// The colours to choose an accent of one's own from.
fn own_accent(ui: &mut Ui, document: &mut Document, now: Colour) {
    let p = theme::pal(ui.ctx());
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (ready, name) in READY {
            let is = ready == now;
            let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::click());
            let painter = ui.painter();
            painter.circle_filled(rect.center(), 10.0, colour(ready));
            if is || response.hovered() || response.has_focus() {
                let stroke = if is {
                    egui::Stroke::new(2.0, p.text)
                } else {
                    egui::Stroke::new(1.0, p.border_strong())
                };
                painter.circle_stroke(rect.center(), 12.5, stroke);
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), is, name)
            });
            if response.on_hover_text(name).clicked() && !is {
                choose_own(document, ready);
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let shown = gevrek_model::app_colours::hex(now);
        let id = ui.scope_id().with("own accent");
        if let Some(text) = widgets::color_field(ui, id, Some(&shown)) {
            // (An accent is solid: how see-through it is, is let go of.)
            if let Some(picked) = gevrek_ui::color::parse(&text) {
                choose_own(document, gevrek_ui::color::to_rgb(picked.to_opaque()));
            }
        }
        ui.label(RichText::new("Press the colour to choose any other.").color(p.muted));
    });
}

/// The slot's name as the configuration has it: `base0D`.
pub fn slot_name(index: usize) -> String {
    format!("base{index:02X}")
}

/// A palette as a tile: its sixteen colours in a strip, its name under
/// them. `None`: no palette (the colours set by hand hold).
fn palette_tile(ui: &mut Ui, palette: Option<&Base16Palette>, chosen: bool) -> egui::Response {
    tile(
        ui,
        palette.map_or("None", |palette| palette.name),
        palette.map(|palette| &palette.colors),
        chosen,
    )
}

/// A tile of a palette by its name and its colours (none: an empty strip).
fn tile(ui: &mut Ui, name: &str, colours: Option<&[Colour; 16]>, chosen: bool) -> egui::Response {
    let p = theme::pal(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 58.0), Sense::click());
    let painter = ui.painter();
    painter.rect(
        rect,
        10.0,
        if response.hovered() {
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
    let strip = egui::Rect::from_min_size(
        rect.min + egui::vec2(10.0, 10.0),
        egui::vec2(rect.width() - 20.0, 16.0),
    );
    match colours {
        Some(colours) => {
            let each = strip.width() / 16.0;
            for (index, slot) in colours.iter().enumerate() {
                let piece = egui::Rect::from_min_size(
                    strip.min + egui::vec2(index as f32 * each, 0.0),
                    egui::vec2(each + 0.5, strip.height()),
                );
                let round = match index {
                    0 => egui::CornerRadius {
                        nw: 4,
                        sw: 4,
                        ne: 0,
                        se: 0,
                    },
                    15 => egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: 4,
                        se: 4,
                    },
                    _ => egui::CornerRadius::ZERO,
                };
                painter.rect_filled(piece, round, colour(*slot));
            }
        }
        None => {
            painter.rect_stroke(
                strip,
                4.0,
                egui::Stroke::new(1.0, p.border_strong()),
                egui::StrokeKind::Inside,
            );
        }
    }
    painter.text(
        egui::pos2(rect.left() + 10.0, rect.bottom() - 10.0),
        egui::Align2::LEFT_BOTTOM,
        name,
        egui::FontId::proportional(12.5),
        if chosen { p.text } else { p.muted },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), chosen, name)
    });
    response
}

/// Draw the card's inside. `wallpaper`: the wallpaper's colour, where the
/// running desktop has it.
pub fn show(ui: &mut Ui, document: &mut Document, wallpaper: Option<Colour>, simple: bool) {
    let palette_at = format!("{PLACE}/palette");
    let accent_at = format!("{PLACE}/accent");
    let p = theme::pal(ui.ctx());
    let named = document
        .get(&palette_at)
        .and_then(Value::as_str)
        .map(str::to_string);
    let accent = document
        .get(&accent_at)
        .and_then(Value::as_str)
        .map(str::to_string);
    let palette = named.as_deref().and_then(find_palette);
    let theme_profile: ThemeProfile = document
        .config()
        .map(|config| config.desktop.appearance.theme.clone())
        .unwrap_or_default();
    let follows = palette_follows_wallpaper(&theme_profile);
    // The wallpaper's palette, where its colour is known.
    let made = colours_of(
        &ThemeProfile {
            palette: Some(WALLPAPER_ACCENT.to_string()),
            accent: None,
            ..theme_profile.clone()
        },
        wallpaper,
    );
    // The sixteen the accent is chosen among.
    let sixteen: Option<[Colour; 16]> = palette
        .map(|palette| palette.colors)
        .or_else(|| made.as_ref().filter(|_| follows).map(|made| made.base));

    widgets::caption(ui, "Palette");
    // The chosen one is what is seen; the others come when it is
    // pressed, and go again with a choice.
    let open_id = ui.scope_id().with("the palettes are open");
    let mut open: bool = ui.data(|data| data.get_temp(open_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let shown = if follows {
            tile(
                ui,
                "The wallpaper's",
                made.as_ref().map(|made| &made.base),
                true,
            )
        } else {
            palette_tile(ui, palette, true)
        };
        if shown
            .on_hover_text(if open {
                "The palette in use"
            } else {
                "The palette in use. A press shows the others."
            })
            .clicked()
        {
            open = !open;
        }
        if widgets::text_button(
            ui,
            if open {
                gevrek_ui::icons::CARET_UP
            } else {
                gevrek_ui::icons::CARET_DOWN
            },
            if open {
                "Put the others away"
            } else {
                "Choose another"
            },
        )
        .clicked()
        {
            open = !open;
        }
    });
    if open {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            if tile(
                ui,
                "The wallpaper's",
                made.as_ref().map(|made| &made.base),
                follows,
            )
            .on_hover_text(if made.is_some() {
                "Made from the colour that stands out in the wallpaper."
            } else {
                "Made from the colour that stands out in the wallpaper (seen once the desktop \
                 runs)."
            })
            .clicked()
            {
                if !follows {
                    choose(
                        document,
                        Some(("palette", Value::String(WALLPAPER_ACCENT.to_string()))),
                        OF_THE_PALETTE,
                    );
                }
                open = false;
            }
            if palette_tile(ui, None, named.is_none())
                .on_hover_text("No palette: the colours set by hand, or gevrek's own.")
                .clicked()
            {
                if named.is_some() {
                    document.set(&palette_at, Value::Null);
                }
                open = false;
            }
            for known in BASE16_PALETTES {
                let chosen = palette.is_some_and(|palette| palette.name == known.name);
                if palette_tile(ui, Some(known), chosen).clicked() {
                    if !chosen {
                        choose(
                            document,
                            Some(("palette", Value::String(known.name.to_string()))),
                            OF_THE_PALETTE,
                        );
                    }
                    open = false;
                }
            }
        });
    }
    ui.data_mut(|data| data.insert_temp(open_id, open));
    // A palette the file names that is none of these.
    if let (Some(name), None, false) = (&named, palette, follows) {
        ui.label(
            RichText::new(format!(
                "The file names the palette \"{name}\", which is none of these: it is taken as no \
                 palette."
            ))
            .color(p.warn),
        );
    }
    if follows {
        ui.add_space(6.0);
        widgets::caption(ui, "Made as");
        let options = [
            (WallpaperScheme::TonalSpot, "Calm"),
            (WallpaperScheme::Vibrant, "Vibrant"),
            (WallpaperScheme::Expressive, "Expressive"),
            (WallpaperScheme::Fidelity, "Faithful"),
            (WallpaperScheme::Neutral, "Near grey"),
            (WallpaperScheme::Monochrome, "Grey"),
        ];
        if let Some(picked) = widgets::segmented(
            ui,
            ui.scope_id().with("wallpaper scheme"),
            Some(&theme_profile.scheme),
            &options,
            false,
        ) {
            if picked != theme_profile.scheme {
                if let Ok(value) = serde_json::to_value(picked) {
                    document.set(&format!("{PLACE}/scheme"), value);
                }
            }
        }
    }
    ui.add_space(8.0);

    widgets::caption(ui, "Accent");
    let from_wallpaper = accent.as_deref() == Some(WALLPAPER_ACCENT);
    let slot = accent.as_deref().and_then(accent_index);
    let own = accent.as_deref().and_then(accent_colour);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        if let Some(sixteen) = &sixteen {
            // The palette's colours: the one that is the accent is ringed
            // (its usual one faintly, while none is named).
            for (index, colours) in sixteen.iter().enumerate() {
                let is = slot == Some(index);
                let usual = slot.is_none()
                    && own.is_none()
                    && !from_wallpaper
                    && index == DEFAULT_ACCENT_INDEX;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::click());
                let painter = ui.painter();
                painter.circle_filled(rect.center(), 10.0, colour(*colours));
                if is || usual {
                    painter.circle_stroke(
                        rect.center(),
                        12.5,
                        egui::Stroke::new(2.0, if is { p.text } else { p.faint }),
                    );
                } else if response.hovered() {
                    painter.circle_stroke(
                        rect.center(),
                        12.5,
                        egui::Stroke::new(1.0, p.border_strong()),
                    );
                }
                let name = slot_name(index);
                if response
                    .on_hover_text(if usual {
                        format!("{name}, the palette's usual accent")
                    } else {
                        name.clone()
                    })
                    .clicked()
                    && !is
                {
                    choose(
                        document,
                        Some(("accent", Value::String(name))),
                        OF_THE_ACCENT,
                    );
                }
            }
        } else if follows {
            ui.label(
                RichText::new("The wallpaper's palette's colours, once the desktop runs.")
                    .color(p.muted),
            );
        } else {
            ui.label(RichText::new("With a palette, one of its colours.").color(p.muted));
        }
    });
    ui.horizontal(|ui| {
        let chosen = if from_wallpaper {
            1
        } else if accent.is_none() {
            0
        } else if own.is_some() {
            2
        } else {
            3
        };
        let options = [
            (
                0,
                if palette.is_some() || follows {
                    "The palette's usual"
                } else {
                    "None"
                },
            ),
            (1, "The wallpaper's colour"),
            (2, "A colour of your own"),
        ];
        // (A colour of the palette is chosen above: none of these.)
        let selected = (chosen < 3).then_some(chosen);
        if let Some(picked) = widgets::segmented(
            ui,
            ui.scope_id().with("theme accent"),
            selected.as_ref(),
            &options,
            false,
        ) {
            if picked == 2 {
                // It begins as the accent there is.
                if own.is_none() {
                    let now = document.config().map_or(READY[0].0, |config| {
                        let appearance = &config.desktop.appearance;
                        let accent = accent_of(appearance, wallpaper);
                        // (No theme and nothing set by hand: gevrek's.)
                        if appearance.high_contrast {
                            READY[0].0
                        } else {
                            accent
                        }
                    });
                    choose_own(document, now);
                }
                return;
            }
            let new = if picked == 1 {
                Value::String(WALLPAPER_ACCENT.to_string())
            } else {
                Value::Null
            };
            // (Without a palette and without the wallpaper's colour the
            // theme gives nothing: the colours set by hand stay.)
            let gives = picked == 1 || palette.is_some() || follows;
            choose(
                document,
                Some(("accent", new)),
                if gives { OF_THE_ACCENT } else { &[] },
            );
        }
    });
    if let Some(own) = own {
        own_accent(ui, document, own);
    }
    // Colours set by hand hold over the theme: said here, where a theme
    // that changes nothing would be looked at.
    let given = if palette.is_some() || follows {
        OF_THE_PALETTE
    } else if from_wallpaper || own.is_some() {
        OF_THE_ACCENT
    } else {
        &[]
    };
    if set_by_hand(document, given) {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Colours of the borders or the stack bar override the theme.")
                    .color(p.muted),
            );
            if widgets::text_button(ui, gevrek_ui::icons::CARET_DOWN, "Take the theme's")
                .on_hover_text("Lets go of the colours set by hand, so the theme gives them.")
                .clicked()
            {
                choose(document, None, given);
            }
        });
    }
    // An accent the file names that is no slot.
    if let Some(name) = accent.as_deref().filter(|name| {
        *name != WALLPAPER_ACCENT && accent_index(name).is_none() && accent_colour(name).is_none()
    }) {
        ui.label(
            RichText::new(format!(
                "The file names the accent \"{name}\", which is neither a colour of a palette nor \
                 one like #d9701f."
            ))
            .color(p.warn),
        );
    }
    if simple {
        return;
    }
    ui.add_space(10.0);
    other_programs(ui, document, &theme_profile, palette.is_some() || follows);
}

/// How it went the last time the colours were given, read again when the
/// record changed.
fn applied(ui: &Ui) -> std::sync::Arc<gevrek_system::app_colours::Record> {
    let file = gevrek_model::paths::state_dir()
        .join("theme")
        .join("applied.json");
    let changed = std::fs::metadata(&file)
        .and_then(|meta| meta.modified())
        .ok();
    let id = ui.scope_id().with("theme card: applied");
    type Kept = (
        Option<std::time::SystemTime>,
        std::sync::Arc<gevrek_system::app_colours::Record>,
    );
    if let Some((when, record)) = ui.data(|data| data.get_temp::<Kept>(id)) {
        if when == changed {
            return record;
        }
    }
    let record = std::sync::Arc::new(gevrek_system::app_colours::Record::read(&file));
    ui.data_mut(|data| data.insert_temp::<Kept>(id, (changed, record.clone())));
    record
}

/// What each program gevrek knows is called on the card.
fn program_title(name: &str) -> &str {
    match name {
        "gtk" => "GTK apps (and the desktop's dark or light wish)",
        "qt" => "Qt and KDE apps",
        "beacon" => "Beacon (1.0.10 or later)",
        "kitty" => "kitty",
        "foot" => "foot",
        "alacritty" => "Alacritty",
        "wezterm" => "WezTerm",
        "windows-terminal" => "Windows Terminal",
        "windows" => "Windows' own accent, and dark or light apps",
        other => other,
    }
}

/// The programs the palette is given to: a tick each.
fn other_programs(ui: &mut Ui, document: &mut Document, theme_profile: &ThemeProfile, has: bool) {
    let p = theme::pal(ui.ctx());
    widgets::caption(ui, "Other programs");
    if !has {
        ui.label(
            RichText::new("With a palette, other programs can be given its colours too.")
                .color(p.muted),
        );
    }
    let named = &theme_profile.apply_to;
    let mut all: Vec<String> = gevrek_system::app_colours::known()
        .iter()
        .map(|name| name.to_string())
        .collect();
    // (Templates of one's own, and others the file names.)
    for name in named {
        if !all.contains(name) {
            all.push(name.clone());
        }
    }
    let mut wanted = named.clone();
    ui.add_enabled_ui(has, |ui| {
        for name in &all {
            let mut on = named.contains(name);
            if widgets::checkbox(ui, &mut on, program_title(name)).changed() {
                if on {
                    wanted.push(name.clone());
                } else {
                    wanted.retain(|there| there != name);
                }
            }
        }
        let mut light = theme_profile.light;
        if widgets::checkbox(ui, &mut light, "Give them the palette's light version").changed() {
            document.set(&format!("{PLACE}/light"), Value::Bool(light));
        }
    });
    if wanted != *named {
        document.set(
            &format!("{PLACE}/apply_to"),
            Value::Array(wanted.into_iter().map(Value::String).collect()),
        );
    }
    ui.label(
        RichText::new(
            "A template of your own: templates/<name>.json beside the configuration, its name \
             added to the list in the file.",
        )
        .color(p.faint),
    );
    let record = applied(ui);
    if !record.applied.is_empty() {
        ui.label(
            RichText::new(format!(
                "Given the colours{}: {}.",
                record
                    .palette
                    .as_deref()
                    .map(|name| format!(" of {name}"))
                    .unwrap_or_default(),
                record
                    .applied
                    .iter()
                    .map(|name| program_title(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
            .color(p.muted),
        );
    }
    for problem in &record.problems {
        ui.label(RichText::new(problem).color(p.warn));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_named_as_the_configuration_names_it() {
        assert_eq!(slot_name(0), "base00");
        assert_eq!(slot_name(0x0D), "base0D");
        assert_eq!(slot_name(15), "base0F");
        // Every name the card writes is one the model reads back.
        for index in 0..16 {
            assert_eq!(accent_index(&slot_name(index)), Some(index));
        }
        // And every palette's name is one the model finds.
        for palette in BASE16_PALETTES {
            assert!(find_palette(palette.name).is_some(), "{}", palette.name);
        }
    }

    #[test]
    fn a_choice_lets_go_of_the_colours_set_by_hand_in_one_step() {
        let mut config = gevrek_model::Config::default();
        config.desktop.appearance.active_border_color = (181, 0, 125);
        config.desktop.appearance.inactive_border_color = (172, 167, 91);
        let mut document = Document::new(&config);
        assert!(set_by_hand(&document, OF_THE_PALETTE));
        // An accent: the focused border's colour is the theme's again,
        // the other border's stays as it was set.
        choose(
            &mut document,
            Some(("accent", Value::String("base08".into()))),
            OF_THE_ACCENT,
        );
        let appearance = document.config().expect("read").desktop.appearance.clone();
        let defaults = gevrek_model::settings::AppearanceProfile::default();
        assert_eq!(appearance.theme.accent.as_deref(), Some("base08"));
        assert_eq!(appearance.active_border_color, defaults.active_border_color);
        assert_eq!(appearance.inactive_border_color, (172, 167, 91));
        // A palette: both, and the desktop's accent is the palette's.
        choose(
            &mut document,
            Some(("palette", Value::String("Ocean".into()))),
            OF_THE_PALETTE,
        );
        let appearance = document.config().expect("read").desktop.appearance.clone();
        assert!(!set_by_hand(&document, OF_THE_PALETTE));
        assert_eq!(
            gevrek_model::theme::accent_of(&appearance, None),
            (0xbf, 0x61, 0x6a)
        );
        // Each choice is one step back.
        assert!(document.undo());
        assert!(document.undo());
        let appearance = document.config().expect("read").desktop.appearance.clone();
        assert_eq!(appearance.active_border_color, (181, 0, 125));
        assert_eq!(appearance.theme.palette, None);
    }

    #[test]
    fn a_colour_of_ones_own_is_the_accent_and_dragging_it_is_one_step() {
        let mut config = gevrek_model::Config::default();
        config.desktop.appearance.active_border_color = (181, 0, 125);
        let mut document = Document::new(&config);
        let accent = |document: &Document| {
            accent_of(
                &document.config().expect("read").desktop.appearance,
                Some((1, 2, 3)),
            )
        };
        for step in 0..20 {
            choose_own(&mut document, (200, step, 40));
            assert_eq!(accent(&document), (200, step, 40));
            assert!(document.issues().is_empty(), "{:?}", document.issues());
        }
        // The first let go of the colour set by hand; the rest is one step.
        assert!(document.undo());
        assert_eq!(accent(&document), (200, 0, 40));
        assert!(document.undo());
        assert_eq!(accent(&document), (181, 0, 125));
    }

    #[test]
    fn the_card_draws_and_changes_nothing_by_itself() {
        let mut document = Document::new(&gevrek_model::Config::default());
        let context = egui::Context::default();
        for palette in [
            Value::Null,
            Value::String("Ocean".into()),
            Value::String("no such".into()),
            Value::String("wallpaper".into()),
        ] {
            document.set("/desktop/appearance/theme/palette", palette.clone());
            for _ in 0..2 {
                let mut drawn = context.run_ui(egui::RawInput::default(), |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| show(ui, &mut document, Some((40, 90, 200)), false));
                });
                drawn.textures_delta.clear();
            }
            assert_eq!(
                document
                    .get("/desktop/appearance/theme/palette")
                    .cloned()
                    .unwrap_or(Value::Null),
                palette
            );
        }
    }
}
