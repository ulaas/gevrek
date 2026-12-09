//! The programs pinned to the panel being set, on the Panels page: its
//! list of pins (where each display has pins of its own, the chosen
//! display's), each moved, edited or taken off, a new one pinned, and
//! the list locked.
//!
//! The pins are not configuration: the shell keeps them in
//! `panel/pins.json` of its state folder. The card reads that file, and
//! asks for each change by the window manager's command `pins`, which
//! the shell carries out and writes; the card reads the file again when
//! it changed.

use egui::{RichText, Ui};
use gevrek_model::command::{display_pins, pins_base, OF_DISPLAY};
use gevrek_ui::theme::{self, icons};
use gevrek_ui::widgets;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::SystemTime;

/// One line of a list, as the card shows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    /// What it is known by to the commands (none: a line between pins).
    pub key: Option<String>,
    /// `app`, `command`, `file`, `folder`, `url` or `separator`.
    pub kind: String,
    /// What it is called, as the person said, or else what it is.
    pub said: String,
    pub label: String,
    pub icon: String,
    /// Its windows' class, as the person said.
    pub class: String,
}

/// The lines of a list in the pins' file (a display's own list that was
/// never changed: its panel's).
pub fn lines(file: &Value, list: &str) -> Vec<Line> {
    let mut pins = &file["lists"][list];
    if pins.is_null() {
        if let Some(base) = pins_base(list) {
            pins = &file["lists"][base];
        }
    }
    pins.as_array()
        .into_iter()
        .flatten()
        .map(|pin| {
            let text = |key: &str| pin[key].as_str().unwrap_or_default().to_string();
            let kind = text("kind");
            let key = match kind.as_str() {
                "app" => Some(text("id")),
                "command" => {
                    let exec: Vec<String> = pin["exec"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|part| part.as_str().map(str::to_string))
                        .collect();
                    Some(gevrek_model::command::join_command_line(&exec))
                }
                "file" | "folder" => Some(text("path")),
                "url" => Some(text("url")),
                _ => None,
            }
            .filter(|key| !key.is_empty());
            let label = text("label");
            let said = if !label.is_empty() {
                label.clone()
            } else {
                key.as_deref().map(known_as).unwrap_or_default()
            };
            Line {
                key,
                kind,
                said,
                label,
                icon: text("icon"),
                class: pin["windows"]["class"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            }
        })
        .collect()
}

/// What a pin is known as when nobody named it: a program's id without
/// what comes before its name (`org.mozilla.firefox`: firefox), a file's
/// name, an address as it is.
fn known_as(key: &str) -> String {
    if key.contains("://") {
        return key.to_string();
    }
    let file = key.rsplit(['/', '\\']).next().unwrap_or(key);
    let file = file.strip_suffix(".desktop").unwrap_or(file);
    if key.contains(['/', '\\']) || key.contains(' ') {
        file.to_string()
    } else {
        file.rsplit('.').next().unwrap_or(file).to_string()
    }
}

/// The displays that have pins of their own of a panel's list, by name.
pub fn own_displays(file: &Value, list: &str) -> Vec<String> {
    file["lists"]
        .as_object()
        .into_iter()
        .flat_map(|lists| lists.keys())
        .filter_map(|name| {
            let (base, display) = name.split_once(OF_DISPLAY)?;
            (base == list && !display.is_empty()).then(|| display.to_string())
        })
        .collect()
}

/// The command that asks the shell for this of the pins.
pub fn command(action: Value) -> String {
    json!({"command": "pins", "action": action}).to_string()
}

/// A pin being edited: what was typed so far.
#[derive(Debug, Clone, PartialEq, Default)]
struct Editing {
    key: String,
    label: String,
    icon: String,
    class: String,
}

/// The card's own memory.
#[derive(Debug)]
pub struct PinsCard {
    file: PathBuf,
    /// What was read of it, and when it was written then.
    read: Option<(Option<SystemTime>, Value)>,
    /// The display whose pins are shown (none: the panel's own list).
    display: Option<String>,
    editing: Option<Editing>,
    adding: String,
}

impl Default for PinsCard {
    fn default() -> Self {
        Self {
            file: gevrek_model::paths::state_dir()
                .join("panel")
                .join("pins.json"),
            read: None,
            display: None,
            editing: None,
            adding: String::new(),
        }
    }
}

impl PinsCard {
    /// The pins' file, read again where it was written since.
    fn file(&mut self) -> &Value {
        let written = std::fs::metadata(&self.file)
            .and_then(|data| data.modified())
            .ok();
        let fresh = self
            .read
            .as_ref()
            .is_some_and(|(when, _)| *when == written && written.is_some());
        if !fresh {
            let value = std::fs::read_to_string(&self.file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            self.read = Some((written, value));
        }
        &self.read.as_ref().expect("read").1
    }

    /// The card for the panel at `panel` (its entry in the document):
    /// the commands it asks for, to be sent to the window manager.
    pub fn show(&mut self, ui: &mut Ui, panel: &Value) -> Vec<String> {
        let palette = theme::pal(ui.ctx());
        let mut asked = Vec::new();
        let base = panel["pins"].as_str().unwrap_or("main").trim().to_string();
        if base.is_empty() {
            ui.label(
                RichText::new(
                    "This panel shows no pinned programs: its list (pins, below) is empty.",
                )
                .color(palette.muted),
            );
            return asked;
        }
        // (They are shown by its taskbar: where it has none, that is said.)
        let with_taskbar = ["left", "centre", "right"].iter().any(|side| {
            panel[side]
                .as_array()
                .is_some_and(|modules| modules.iter().any(|module| module == "taskbar"))
        });
        if !with_taskbar {
            ui.label(
                RichText::new(
                    "This panel has no taskbar: its pins are shown once one stands on it (above).",
                )
                .color(palette.muted),
            );
        }
        let per_display = panel["pins_per_display"].as_bool() == Some(true);
        let file = self.file().clone();
        // (Changes come back through the file: it is looked at now and then.)
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(700));
        if !per_display {
            self.display = None;
        }
        // Which display's pins, where each has its own: the chosen one
        // shown, the others on a press.
        let own = own_displays(&file, &base);
        if per_display {
            let mut displays: Vec<String> = own.clone();
            if let Some(chosen) = &self.display {
                if !displays.contains(chosen) {
                    displays.push(chosen.clone());
                }
            }
            ui.horizontal(|ui| {
                ui.label("Pins of");
                let said = |display: &Option<String>| match display {
                    None => "every display that has none of its own".to_string(),
                    Some(display) => display.clone(),
                };
                egui::ComboBox::from_id_salt("the display whose pins are shown")
                    .selected_text(said(&self.display))
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.display, None, said(&None));
                        for display in &displays {
                            ui.selectable_value(
                                &mut self.display,
                                Some(display.clone()),
                                said(&Some(display.clone())),
                            );
                        }
                    });
            });
            if own.is_empty() {
                ui.label(
                    RichText::new(
                        "No display has pins of its own yet: a display's own begin as these, the first time a pin is added, taken off or moved on its panel.",
                    )
                    .size(12.0)
                    .color(palette.muted),
                );
            }
        }
        let list = match &self.display {
            Some(display) => display_pins(&base, display),
            None => base.clone(),
        };
        let named = Some(list.clone());
        let lines = lines(&file, &list);
        if lines.is_empty() {
            ui.label(RichText::new("Nothing is pinned yet.").color(palette.muted));
        }
        let last = lines.len().saturating_sub(1);
        for (place, line) in lines.iter().enumerate() {
            ui.horizontal(|ui| {
                let sign = match line.kind.as_str() {
                    "app" => icons::APP_WINDOW,
                    "command" => icons::TERMINAL_WINDOW,
                    "file" => icons::FILE,
                    "folder" => icons::FOLDER,
                    "url" => icons::GLOBE,
                    _ => icons::MINUS,
                };
                ui.label(RichText::new(sign).color(palette.muted));
                let Some(key) = &line.key else {
                    ui.label(RichText::new("a line between pins").color(palette.muted));
                    return;
                };
                ui.label(&line.said).on_hover_text(key);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::TRASH, "Unpin").clicked() {
                        asked.push(command(json!({"kind": "unpin", "pin": key, "list": named})));
                    }
                    if widgets::icon_button(ui, icons::PENCIL_SIMPLE, "Edit").clicked() {
                        self.editing = Some(Editing {
                            key: key.clone(),
                            label: line.label.clone(),
                            icon: line.icon.clone(),
                            class: line.class.clone(),
                        });
                    }
                    let down = ui.add_enabled_ui(place < last, |ui| {
                        widgets::icon_button(ui, icons::ARROW_DOWN, "Later")
                    });
                    if down.inner.clicked() {
                        asked.push(command(
                            json!({"kind": "move", "pin": key, "to": place + 1, "list": named}),
                        ));
                    }
                    let up = ui.add_enabled_ui(place > 0, |ui| {
                        widgets::icon_button(ui, icons::ARROW_UP, "Sooner")
                    });
                    if up.inner.clicked() {
                        asked.push(command(
                            json!({"kind": "move", "pin": key, "to": place - 1, "list": named}),
                        ));
                    }
                });
            });
            // The editor of a pin, under it.
            let editing_this = self
                .editing
                .as_ref()
                .is_some_and(|editing| Some(&editing.key) == line.key.as_ref());
            if editing_this {
                let mut done = false;
                if let Some(editing) = &mut self.editing {
                    widgets::card_frame(ui, |ui| {
                        egui::Grid::new(("the pin being edited", &editing.key))
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Called");
                                ui.add(
                                    egui::TextEdit::singleline(&mut editing.label)
                                        .hint_text("the program's own name"),
                                );
                                ui.end_row();
                                ui.label("Picture");
                                ui.add(
                                    egui::TextEdit::singleline(&mut editing.icon)
                                        .hint_text("an icon's name or a file; the program's own"),
                                );
                                ui.end_row();
                                ui.label("Its windows' class");
                                ui.add(
                                    egui::TextEdit::singleline(&mut editing.class)
                                        .hint_text("where its windows are not found by themselves"),
                                );
                                ui.end_row();
                            });
                        ui.horizontal(|ui| {
                            if widgets::primary_button(ui, true, "Save").clicked() {
                                asked.push(command(json!({
                                    "kind": "edit",
                                    "pin": editing.key,
                                    "label": editing.label.trim(),
                                    "icon": editing.icon.trim(),
                                    "class": editing.class.trim(),
                                    "list": named,
                                })));
                                done = true;
                            }
                            if widgets::secondary_button(ui, "Cancel").clicked() {
                                done = true;
                            }
                        });
                    });
                }
                if done {
                    self.editing = None;
                }
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.adding)
                    .hint_text("a program's id, a file, a folder or https://…")
                    .desired_width(300.0),
            );
            let entered =
                field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let pressed = widgets::secondary_button(ui, "Pin").clicked();
            let what = self.adding.trim().to_string();
            if (entered || pressed) && !what.is_empty() {
                asked.push(command(json!({"kind": "pin", "app": what, "list": named})));
                self.adding.clear();
            }
        });
        ui.horizontal(|ui| {
            let locked = file["locked"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|name| name.as_str() == Some(list.as_str()))
                || (file["lists"][&list].is_null()
                    && file["locked"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|name| name.as_str() == Some(base.as_str())));
            let mut lock = locked;
            if ui
                .checkbox(
                    &mut lock,
                    "Locked: not dragged to other places, off the panel or onto it",
                )
                .changed()
            {
                asked.push(command(
                    json!({"kind": "lock", "locked": lock, "list": named}),
                ));
            }
        });
        if self.display.is_some()
            && !file["lists"][&list].is_null()
            && widgets::secondary_button(ui, "Same pins as the other displays").clicked()
        {
            asked.push(command(json!({"kind": "reset", "list": named})));
        }
        ui.label(
            RichText::new("The shell carries these out: without it nothing changes.")
                .size(12.0)
                .color(palette.muted),
        );
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Value {
        json!({
            "version": 1,
            "lists": {
                "main": [
                    {"kind": "app", "id": "org.mozilla.firefox"},
                    {"kind": "separator"},
                    {"kind": "folder", "path": "/home/ada/Projects", "label": "Work", "windows": {"class": "nautilus"}},
                    {"kind": "command", "exec": ["htop", "-d", "5"]},
                ],
                "main@DP-2": [{"kind": "url", "url": "https://example.org"}],
                "side": [],
            },
            "locked": ["main"],
        })
    }

    /// A list's lines say what each is known by and called; a display
    /// that has none of its own shows its panel's.
    #[test]
    fn a_lists_lines_say_what_each_pin_is() {
        let file = file();
        let main = lines(&file, "main");
        let said: Vec<(Option<&str>, &str)> = main
            .iter()
            .map(|line| (line.key.as_deref(), line.said.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                (Some("org.mozilla.firefox"), "firefox"),
                (None, ""),
                (Some("/home/ada/Projects"), "Work"),
                (Some("htop -d 5"), "htop -d 5"),
            ]
        );
        assert_eq!(main[2].class, "nautilus");
        assert_eq!(lines(&file, "main@HDMI-1"), main);
        assert_eq!(
            lines(&file, "main@DP-2")[0].key.as_deref(),
            Some("https://example.org")
        );
        assert!(lines(&Value::Null, "main").is_empty());
        assert_eq!(own_displays(&file, "main"), ["DP-2"]);
        assert!(own_displays(&file, "side").is_empty());
    }

    /// What the card asks is the window manager's command `pins`.
    #[test]
    fn the_card_asks_by_the_pins_command() {
        let asked = command(json!({"kind": "move", "pin": "org.web", "to": 2, "list": "main"}));
        let read: gevrek_model::command::DispatchCommand = serde_json::from_str(&asked).unwrap();
        assert_eq!(
            read,
            gevrek_model::command::DispatchCommand::Pins {
                action: gevrek_model::command::PinsAction::Move {
                    pin: "org.web".into(),
                    to: 2,
                    list: Some("main".into()),
                }
            }
        );
        let edit = command(
            json!({"kind": "edit", "pin": "org.web", "label": "", "icon": "globe", "class": "", "list": null}),
        );
        assert!(serde_json::from_str::<gevrek_model::command::DispatchCommand>(&edit).is_ok());
    }
}
