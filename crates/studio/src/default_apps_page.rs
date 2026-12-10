//! The page of default applications: which program opens web addresses,
//! mail, pictures, and every other kind of file or address.
//!
//! Nothing here is in gevrek's configuration: the defaults are the
//! system's own ([`gevrek_system::default_apps`]), read and chosen there,
//! so that every program (a browser's links, `xdg-open`, the portals,
//! the Explorer) follows the same choice. On Linux the program picked is
//! written at once; on Windows, which lets no program set another's
//! default, the button opens Windows' own chooser.
//!
//! What is known is read on a thread of its own (many files on Linux,
//! the registry on Windows), again after each choice.

use egui::{RichText, Ui};
use gevrek_system::default_apps::{self, Chosen, Handler, How, Kind, Table};
use gevrek_ui::{icons, theme, widgets};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// The height of a row of the list of every type: the list is long, and
/// only the rows that are seen are drawn.
const ROW_HEIGHT: f32 = 30.0;

#[derive(Default)]
pub struct DefaultAppsPage {
    table: Option<Table>,
    loading: Option<Receiver<Table>>,
    search: String,
    /// Kinds typed by the person that the table did not list.
    typed: Vec<String>,
    new_key: String,
    /// The programs that can open a kind, read when its list was opened.
    candidates: HashMap<String, Vec<Handler>>,
    /// What the last choice came to: an error, or what to do next.
    note: Option<(bool, String)>,
}

/// What was asked on the page this frame.
enum Wish {
    Choose(Vec<String>, Option<Handler>),
    Reset(Vec<String>),
}

impl DefaultAppsPage {
    /// The page with this table, read already: it is not read from the
    /// system until something is chosen (the page's picture in a test).
    pub fn showing(table: Table) -> Self {
        Self {
            table: Some(table),
            ..Self::default()
        }
    }

    fn reload(&mut self) {
        if self.loading.is_some() {
            return;
        }
        let (send, receive) = channel();
        let started = std::thread::Builder::new()
            .name("gevrek-default-apps".to_string())
            .spawn(move || {
                let _ = send.send(Table::load());
            });
        match started {
            Ok(_) => self.loading = Some(receive),
            Err(error) => log::warn!("the default applications could not be read: {error}"),
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(receive) = &self.loading {
            match receive.try_recv() {
                Ok(table) => {
                    self.table = Some(table);
                    self.candidates.clear();
                    self.loading = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.loading = None,
            }
        } else if self.table.is_none() {
            self.reload();
        }
        let palette = theme::pal(ui.ctx());
        match default_apps::HOW {
            How::SystemChooser => {
                widgets::banner(ui, palette.accent_fg(), icons::INFO, |ui| {
                    ui.label(
                        "Windows lets only you choose a default: no program may set one for \
                         another. Change opens Windows' own chooser, for one ending, or the \
                         default apps of its Settings. Read again when you have chosen.",
                    );
                });
                ui.add_space(6.0);
            }
            How::Direct if cfg!(target_os = "macos") => {
                widgets::banner(ui, palette.accent_fg(), icons::INFO, |ui| {
                    ui.label(
                        "macOS asks you to confirm a new web browser. It keeps no list of \
                         every type: the common ones are here, and any other can be typed \
                         below (a uniform type as public.html, or a scheme as https).",
                    );
                });
                ui.add_space(6.0);
            }
            How::Direct => {}
        }
        if let Some((error, text)) = &self.note {
            let colour = if *error {
                palette.warn
            } else {
                palette.accent_fg()
            };
            let icon = if *error { icons::WARNING } else { icons::INFO };
            widgets::banner(ui, colour, icon, |ui| {
                ui.label(text.as_str());
            });
            ui.add_space(6.0);
        }
        let Some(table) = self.table.as_ref() else {
            ui.horizontal(|ui| {
                widgets::busy(ui);
                ui.label("Reading which program opens what…");
            });
            return;
        };
        let mut wishes: Vec<Wish> = Vec::new();
        let mut read_again = false;
        let candidates = &mut self.candidates;

        widgets::card(ui, "Common kinds", |ui| {
            for role in default_apps::roles() {
                let keys: Vec<String> = role.keys.iter().map(|key| key.to_string()).collect();
                let defaults: Vec<Option<Handler>> =
                    keys.iter().map(|key| table.default_for(key)).collect();
                let first = defaults.iter().flatten().next().cloned();
                // (Mixed where two programs share the kinds; a kind that
                // nothing opens is said when the pointer rests on it.)
                let mixed = defaults
                    .iter()
                    .flatten()
                    .any(|default| first.as_ref().is_some_and(|first| first.id != default.id));
                let some_unopened = first.is_some() && defaults.iter().any(Option::is_none);
                let chosen = keys.iter().any(|key| table.chosen(key));
                let help = format!("{} ({})", role.help, keys.join(", "));
                let (wish, reset) = widgets::row(ui, role.title, &help, chosen, false, |ui| {
                    let shown = match (&first, mixed) {
                        (None, _) => "Nothing".to_string(),
                        (Some(handler), false) => handler.name.clone(),
                        (Some(handler), true) => format!("{} and others", handler.name),
                    };
                    let mixed_help = (mixed || some_unopened).then(|| {
                        keys.iter()
                            .zip(&defaults)
                            .map(|(key, default)| {
                                format!(
                                    "{key}: {}",
                                    default.as_ref().map_or("nothing", |it| it.name.as_str())
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                    picker(ui, table, candidates, role.title, &keys, &shown, mixed_help)
                });
                if let Some(wish) = wish {
                    wishes.push(wish);
                }
                if reset {
                    wishes.push(Wish::Reset(keys));
                }
            }
        });

        widgets::card(ui, "Every type", |ui| {
            ui.horizontal(|ui| {
                widgets::search_field(
                    ui,
                    &mut self.search,
                    "Search by name, type or ending",
                    280.0,
                );
                if widgets::text_button(ui, icons::ARROWS_CLOCKWISE, "Read again").clicked() {
                    read_again = true;
                }
            });
            ui.horizontal(|ui| {
                let hint = if cfg!(windows) {
                    "Another kind: .ending or protocol"
                } else if cfg!(target_os = "macos") {
                    "Another kind: public.html or https"
                } else {
                    "Another kind: image/x-foo or x-scheme-handler/foo"
                };
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_key)
                        .hint_text(hint)
                        .desired_width(280.0),
                );
                let key = self.new_key.trim().to_string();
                if ui
                    .add_enabled(
                        !key.is_empty(),
                        egui::Button::new(format!("{} Add", icons::PLUS)),
                    )
                    .clicked()
                {
                    if !self.typed.contains(&key)
                        && !table.kinds().iter().any(|kind| kind.key == key)
                    {
                        self.typed.push(key.clone());
                    }
                    self.search = key;
                    self.new_key.clear();
                }
            });
            ui.add_space(4.0);
            let typed: Vec<Kind> = self.typed.iter().map(|key| table.kind(key)).collect();
            let found: Vec<&Kind> = typed
                .iter()
                .chain(table.kinds())
                .filter(|kind| kind.found_by(&self.search))
                .collect();
            ui.label(
                RichText::new(format!(
                    "{} of {}",
                    found.len(),
                    table.kinds().len() + typed.len()
                ))
                .weak(),
            );
            egui::ScrollArea::vertical()
                .id_salt("default-apps-every-type")
                .max_height(520.0)
                .auto_shrink([false, true])
                .show_rows(ui, ROW_HEIGHT, found.len(), |ui, rows| {
                    for kind in &found[rows] {
                        let keys = vec![kind.key.clone()];
                        let shown = table
                            .default_for(&kind.key)
                            .map_or_else(|| "Nothing".to_string(), |it| it.name);
                        let title = if kind.description.is_empty() {
                            kind.key.clone()
                        } else {
                            kind.description.clone()
                        };
                        // (Beside the program: the type where the title is
                        // its description, and the names of its files.)
                        let mut beside: Vec<&str> = Vec::new();
                        if title != kind.key {
                            beside.push(&kind.key);
                        }
                        beside.extend(kind.endings.iter().take(4).map(String::as_str));
                        let beside = beside.join("  ");
                        let help = format!("{}  {}", kind.key, kind.endings.join(" "));
                        let (wish, reset) = widgets::row(
                            ui,
                            &title,
                            help.trim(),
                            table.chosen(&kind.key),
                            false,
                            |ui| {
                                let wish =
                                    picker(ui, table, candidates, &kind.key, &keys, &shown, None);
                                if !beside.is_empty() {
                                    ui.add(
                                        egui::Label::new(RichText::new(beside).weak().small())
                                            .truncate(),
                                    );
                                }
                                wish
                            },
                        );
                        if let Some(wish) = wish {
                            wishes.push(wish);
                        }
                        if reset {
                            wishes.push(Wish::Reset(keys));
                        }
                    }
                });
        });

        for wish in wishes {
            self.note = Some(match wish {
                Wish::Choose(keys, handler) => {
                    match default_apps::choose(&keys, handler.as_ref()) {
                        Ok(Chosen::Set) => (
                            false,
                            format!(
                                "{} opens {} now.",
                                handler.map_or_else(String::new, |it| it.name),
                                keys.join(", ")
                            ),
                        ),
                        Ok(Chosen::Asked) => (
                            false,
                            "Choose in the window Windows opened, then read again.".to_string(),
                        ),
                        Err(error) => (true, format!("Not chosen: {error}")),
                    }
                }
                Wish::Reset(keys) => match default_apps::reset(&keys) {
                    Ok(()) => (
                        false,
                        format!("The system's default holds again for {}.", keys.join(", ")),
                    ),
                    Err(error) => (true, format!("Not taken back: {error}")),
                },
            });
            read_again = true;
        }
        if read_again {
            self.reload();
        }
    }
}

/// The program that opens the kinds, and what can be chosen instead: a
/// list of the programs that can (read when it is opened), or on Windows
/// a button to its own chooser.
fn picker(
    ui: &mut Ui,
    table: &Table,
    candidates: &mut HashMap<String, Vec<Handler>>,
    id: &str,
    keys: &[String],
    shown: &str,
    hover: Option<String>,
) -> Option<Wish> {
    let mut wish = None;
    match default_apps::HOW {
        How::SystemChooser => {
            let label = ui.label(shown);
            if let Some(hover) = hover {
                label.on_hover_text(hover);
            }
            if widgets::secondary_button(ui, "Change…").clicked() {
                wish = Some(Wish::Choose(keys.to_vec(), None));
            }
        }
        How::Direct => {
            let response = egui::ComboBox::from_id_salt(("default-app", id))
                .selected_text(shown)
                .width(220.0)
                .show_ui(ui, |ui| {
                    let list = candidates
                        .entry(keys.join("|"))
                        .or_insert_with(|| default_apps::candidates_of_all(table, keys));
                    if list.is_empty() {
                        ui.label(RichText::new("No program says it can open this.").weak());
                    }
                    for handler in list.iter() {
                        let current = handler.name == shown;
                        if ui
                            .selectable_label(current, &handler.name)
                            .on_hover_text(&handler.id)
                            .clicked()
                            && !current
                        {
                            wish = Some(Wish::Choose(keys.to_vec(), Some(handler.clone())));
                        }
                    }
                });
            if let Some(hover) = hover {
                response.response.on_hover_text(hover);
            }
        }
    }
    wish
}
