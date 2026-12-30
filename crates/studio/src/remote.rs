//! The remote desktop's card: on or off, the password, how it is, and what
//! to type into a viewer on the other machine.
//!
//! The studio is no viewer and does not mean to be one: any VNC viewer is.
//! The password is not in the configuration, whose text is shown, copied
//! and kept in versions: it goes to where the system keeps it, at once,
//! and cannot be read back here.

use crate::document::Document;
use egui::{RichText, Ui};
use gevrek_model::remote::{RemoteConfig, RemoteReach};
use gevrek_system::remote_secret;
use gevrek_ui::theme::{self, icons, Palette};
use gevrek_ui::widgets;
use serde_json::Value;
use std::time::{Duration, Instant};

pub const PLACE: &str = "/desktop/remote";

/// The card, and what it holds between frames.
#[derive(Default)]
pub struct Card {
    typed: String,
    /// What is typed is shown: it was made here, and has to be copied.
    shown: bool,
    /// Another password is being chosen while there is one.
    changing: bool,
    /// What came of the last thing done with the password.
    told: Option<Result<String, String>>,
    /// Whether there is one, and when that was looked at.
    known: Option<(bool, Instant)>,
}

/// How it is, in a sentence. `applied`: what is on the page is what runs.
pub fn said(enabled: bool, password: bool, applied: bool, state: Option<&Value>) -> String {
    let is = |name: &str| state.is_some_and(|state| state["state"] == name);
    if !enabled {
        return "Off: nothing listens.".to_string();
    }
    if !password || is("needs_password") {
        return "Nothing listens yet: set a password below.".to_string();
    }
    let Some(state) = state else {
        return "On whenever gevrek runs.".to_string();
    };
    if !applied || is("off") {
        return "It is switched on when the changes are applied.".to_string();
    }
    if is("failed") {
        return format!(
            "It does not run: {}.",
            state["error"]
                .as_str()
                .unwrap_or_default()
                .trim_end_matches('.')
        );
    }
    match state["viewers"].as_array().map_or(0, Vec::len) {
        _ if is("starting") => "Starting…".to_string(),
        0 => "On, and nobody is connected.".to_string(),
        1 => "On. One viewer is connected.".to_string(),
        count => format!("On. {count} viewers are connected."),
    }
}

/// What a viewer is given to connect to: `name:0` is VNC's own way to say
/// the port 5900, and any port is understood after two colons.
pub fn address(host: &str, port: u64) -> String {
    // (An IPv6 address has colons of its own.)
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if port == 5900 {
        host
    } else {
        format!("{host}::{port}")
    }
}

/// A line that is copied by a press.
fn to_copy(ui: &mut Ui, palette: &Palette, name: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [120.0, ui.spacing().interact_size.y],
            egui::Label::new(RichText::new(name).color(palette.muted)).truncate(),
        );
        if widgets::small_icon_button(ui, icons::COPY, "Copy").clicked() {
            ui.ctx().copy_text(value.to_string());
        }
        ui.add(egui::Label::new(RichText::new(value).monospace()).wrap());
    });
}

impl Card {
    /// Draw the card's inside. `state` is what the window manager says of
    /// the remote desktop, where there is one.
    pub fn show(&mut self, ui: &mut Ui, document: &mut Document, state: Option<&Value>) {
        let palette = theme::pal(ui.ctx());
        if cfg!(target_os = "macos") {
            ui.label(
                RichText::new(
                    "Not on macOS yet. macOS has one of its own: System Settings, General, \
                     Sharing, Screen Sharing.",
                )
                .color(palette.muted),
            );
            return;
        }
        let config: RemoteConfig = document
            .get(PLACE)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let password = self.has_password();

        let mut enabled = config.enabled;
        ui.horizontal(|ui| {
            if widgets::switch(ui, &mut enabled).changed() {
                document.set(&format!("{PLACE}/enabled"), Value::Bool(enabled));
            }
            ui.add_space(4.0);
            let applied = state.is_none_or(|state| {
                state["state"] != "listening" || state["port"] == u64::from(config.port)
            });
            let wrong = enabled && state.is_some_and(|state| state["state"] == "failed");
            let colour = match (wrong, enabled) {
                (true, _) => palette.error,
                (_, true) => palette.text,
                _ => palette.muted,
            };
            let sentence = said(enabled, password, applied, state);
            ui.add(egui::Label::new(RichText::new(sentence).color(colour)).wrap());
        });
        ui.add_space(10.0);

        widgets::caption(ui, "Password");
        self.password(ui, &palette, password);

        if config.allow_unencrypted {
            ui.add_space(8.0);
            widgets::banner(ui, palette.warn, icons::WARNING, |ui| {
                ui.label(
                    "Viewers that cannot encrypt are let in: what is on the screen and what is \
                     typed can be read on the way, and only the password's first eight letters \
                     count.",
                );
            });
        } else if config.reach == RemoteReach::Anywhere {
            ui.add_space(8.0);
            widgets::banner(ui, palette.warn, icons::WARNING, |ui| {
                ui.label(
                    "Anybody who can reach this machine may try the password. A VPN, or this \
                     machine alone with a tunnel through SSH, is safer than an open port.",
                );
            });
        }

        let Some(state) = state.filter(|state| state["state"] == "listening") else {
            return;
        };
        let port = state["port"].as_u64().unwrap_or_default();
        let hosts: Vec<&str> = state["addresses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        ui.add_space(10.0);
        widgets::caption(ui, "Connect a VNC viewer to");
        for host in &hosts {
            to_copy(ui, &palette, "All displays", &address(host, port));
        }
        if let Some(host) = hosts.first() {
            for one in state["display_ports"].as_array().into_iter().flatten() {
                let port = one["port"].as_u64().unwrap_or_default();
                let name = one["display"].as_str().unwrap_or_default();
                to_copy(ui, &palette, name, &address(host, port));
            }
        }
        if let Some(print) = state["fingerprint"].as_str() {
            to_copy(ui, &palette, "Certificate", print);
        }
        ui.label(
            RichText::new(
                "TigerVNC connects encrypted, and asks once whether the certificate is right: \
                 it is when the line above is the one it shows. Any user name will do.",
            )
            .size(12.0)
            .color(palette.muted),
        );

        let viewers = state["viewers"].as_array().map_or(&[][..], Vec::as_slice);
        if !viewers.is_empty() {
            ui.add_space(10.0);
            widgets::caption(ui, "Connected now");
            for viewer in viewers {
                let encrypted = viewer["encrypted"] == true;
                ui.horizontal(|ui| {
                    let (icon, colour, word) = if encrypted {
                        (icons::LOCK, palette.ok, "encrypted")
                    } else {
                        (icons::LOCK_OPEN, palette.warn, "not encrypted")
                    };
                    ui.label(RichText::new(icon).color(colour))
                        .on_hover_text(word);
                    ui.label(viewer["address"].as_str().unwrap_or_default());
                    ui.label(
                        RichText::new(format!(
                            "sees {}",
                            viewer["shows"].as_str().unwrap_or_default()
                        ))
                        .color(palette.muted),
                    );
                });
            }
        }
    }

    fn has_password(&mut self) -> bool {
        match self.known {
            Some((known, looked)) if looked.elapsed() < Duration::from_secs(1) => known,
            _ => {
                let known = remote_secret::password_set_at().is_some();
                self.known = Some((known, Instant::now()));
                known
            }
        }
    }

    fn password(&mut self, ui: &mut Ui, palette: &Palette, there: bool) {
        if there && !self.changing {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::LOCK_KEY).color(palette.ok));
                ui.label("One is set.");
                if widgets::secondary_button(ui, "Change").clicked() {
                    self.changing = true;
                    self.told = None;
                }
                if widgets::text_button(ui, "", "Forget it")
                    .on_hover_text("Nothing listens without a password, and who is connected goes.")
                    .clicked()
                {
                    self.done(remote_secret::forget_password(), "It is forgotten.");
                }
            });
        } else {
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.typed)
                        .password(!self.shown)
                        .hint_text(format!("{} letters or more", remote_secret::SHORTEST))
                        .desired_width(220.0),
                );
                let entered =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                let (icon, tip) = if self.shown {
                    (icons::EYE_SLASH, "Hide it")
                } else {
                    (icons::EYE, "Show it")
                };
                if widgets::small_icon_button(ui, icon, tip).clicked() {
                    self.shown = !self.shown;
                }
                if widgets::secondary_button(ui, "Make one up").clicked() {
                    match remote_secret::made_up() {
                        Ok(made) => {
                            self.typed = made;
                            self.shown = true;
                            self.told = None;
                        }
                        Err(error) => self.told = Some(Err(error.to_string())),
                    }
                }
                let any = !self.typed.is_empty();
                if (widgets::primary_button(ui, any, "Set").clicked() || entered) && any {
                    match remote_secret::refused(&self.typed) {
                        Some(why) => self.told = Some(Err(why)),
                        None => {
                            let set = remote_secret::set_password(&self.typed);
                            self.done(set, "The password is set.");
                        }
                    }
                }
                if there && widgets::text_button(ui, "", "Keep the old one").clicked() {
                    (self.typed, self.shown, self.changing) = Default::default();
                    self.told = None;
                }
            });
            if self.shown && !self.typed.is_empty() {
                ui.label(
                    RichText::new("Write it down now: it cannot be read here again.")
                        .size(12.0)
                        .color(palette.muted),
                );
            }
        }
        match &self.told {
            Some(Ok(text)) => {
                ui.label(RichText::new(text).size(12.0).color(palette.muted));
            }
            Some(Err(text)) => {
                ui.label(RichText::new(text).size(12.0).color(palette.error));
            }
            None => {}
        }
    }

    fn done(&mut self, result: std::io::Result<()>, text: &str) {
        self.known = None;
        self.told = Some(match result {
            Ok(()) => {
                (self.typed, self.shown, self.changing) = Default::default();
                Ok(text.to_string())
            }
            Err(error) => Err(format!("It could not be kept: {error}")),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_sentence_says_how_it_is() {
        let state = |name: &str, viewers: usize| json!({"state": name, "error": "the port is taken.", "viewers": vec![json!({}); viewers]});
        assert_eq!(said(false, true, true, None), "Off: nothing listens.");
        let on = |password, state: Value| said(true, password, true, Some(&state));
        assert!(on(false, state("needs_password", 0)).contains("set a password"));
        assert!(on(true, state("off", 0)).contains("when the changes are applied"));
        assert_eq!(
            on(true, state("listening", 0)),
            "On, and nobody is connected."
        );
        assert_eq!(
            on(true, state("listening", 1)),
            "On. One viewer is connected."
        );
        assert_eq!(
            on(true, state("listening", 2)),
            "On. 2 viewers are connected."
        );
        assert_eq!(
            on(true, state("failed", 0)),
            "It does not run: the port is taken."
        );
    }

    #[test]
    fn an_address_is_written_as_a_viewer_reads_it() {
        assert_eq!(address("192.168.1.5", 5900), "192.168.1.5");
        assert_eq!(address("192.168.1.5", 5901), "192.168.1.5::5901");
        assert_eq!(address("fe80::1", 5901), "[fe80::1]::5901");
    }
}
