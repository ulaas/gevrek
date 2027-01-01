//! The two lists of the remote desktop's page: the machines that may show
//! windows of this one (its clients), and the machines whose windows are
//! shown here.
//!
//! Neither is in the configuration, whose text is shown and copied: they are
//! kept where the password is, and what is done here is done at once. The
//! clients are a list this machine keeps by itself. For the others the other
//! machine is asked, which takes its time: beside the drawing, by the program
//! that shows the windows (`gevrek-remote-window`).

use egui::{RichText, Ui};
use gevrek_system::remote_clients::{self, Book, Client};
use gevrek_system::{remote_pairing, remote_windows};
use gevrek_ui::theme::{self, icons, Palette};
use gevrek_ui::widgets;
use serde_json::Value;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

/// How often it is looked whether a list is another.
const LOOK: Duration = Duration::from_secs(1);

/// How long ago something was, in words.
pub fn ago(then: u64, now: u64) -> String {
    let count = |number: u64, one: &str| match number {
        1 => format!("1 {one} ago"),
        _ => format!("{number} {one}s ago"),
    };
    match now.saturating_sub(then) {
        0..=119 => "just now".to_string(),
        seconds @ ..=7_199 => count(seconds / 60, "minute"),
        seconds @ ..=172_799 => count(seconds / 3_600, "hour"),
        seconds => count(seconds / 86_400, "day"),
    }
}

/// Somebody who is connected: all the connections of one machine together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connected {
    /// The id of the client it is; empty: it came by the password.
    pub client: String,
    pub name: String,
    pub address: String,
    pub encrypted: bool,
    /// What it sees, in words.
    pub sees: String,
    pub numbers: Vec<u64>,
}

/// Who is connected, from what the window manager says of the viewers.
pub fn connected(viewers: &[Value]) -> Vec<Connected> {
    let mut all: Vec<(Connected, Vec<String>)> = Vec::new();
    for viewer in viewers {
        let text = |key: &str| viewer[key].as_str().unwrap_or_default().to_string();
        let (client, address, shows) = (text("client"), text("address"), text("shows"));
        let number = viewer["number"].as_u64().unwrap_or_default();
        let known = all.iter_mut().find(|(one, _)| {
            one.client == client && (!client.is_empty() || one.address == address)
        });
        if let Some((one, seen)) = known {
            one.numbers.push(number);
            one.encrypted &= viewer["encrypted"] == true;
            seen.push(shows);
            continue;
        }
        all.push((
            Connected {
                client,
                name: text("name"),
                address,
                encrypted: viewer["encrypted"] == true,
                sees: String::new(),
                numbers: vec![number],
            },
            vec![shows],
        ));
    }
    all.into_iter()
        .map(|(mut one, mut seen)| {
            let before = seen.len();
            seen.retain(|what| what != "one window");
            match before - seen.len() {
                0 => {}
                // (The list goes along with the windows.)
                windows => {
                    seen.retain(|what| what != "the list of windows");
                    seen.push(match windows {
                        1 => "one window".to_string(),
                        _ => format!("{windows} windows"),
                    });
                }
            }
            seen.dedup();
            one.sees = seen.join(", ");
            one
        })
        .collect()
}

/// A list that is read again when its file is another.
#[derive(Default)]
struct Kept {
    book: Book,
    of: Option<SystemTime>,
    looked: Option<Instant>,
}

impl Kept {
    fn read(&mut self) -> &Book {
        if self.looked.is_none_or(|looked| looked.elapsed() > LOOK) {
            self.looked = Some(Instant::now());
            let changed = remote_clients::changed_at();
            if changed != self.of || changed.is_none() {
                self.of = changed;
                self.book = remote_clients::read();
            }
        }
        &self.book
    }

    fn change(&mut self, how: impl FnOnce(&mut Book)) -> Result<(), String> {
        self.looked = None;
        self.of = None;
        remote_clients::change(how).map_err(|error| format!("It could not be kept: {error}"))
    }
}

/// What a line of a list is being asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Open {
    #[default]
    Nothing,
    Rename(String, String),
    Remove(String),
    /// Another address for a machine.
    Address(String, String),
}

/// What a line's field came to.
enum Field {
    Typing,
    Done,
    Cancelled,
}

fn field(ui: &mut Ui, text: &mut String, hint: &str, word: &str, fine: bool) -> Field {
    let line = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(200.0),
    );
    let entered = line.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let pressed = widgets::primary_button(ui, fine, word).clicked();
    if fine && (pressed || entered) {
        return Field::Done;
    }
    if widgets::text_button(ui, "", "Cancel").clicked() {
        return Field::Cancelled;
    }
    Field::Typing
}

fn small(ui: &mut Ui, colour: egui::Color32, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).size(12.0).color(colour)).wrap());
}

/// The clients of this machine.
#[derive(Default)]
pub struct Clients {
    kept: Kept,
    open: Open,
    error: Option<String>,
    /// The pairing code that is of use now, for how many seconds still, and
    /// when that was looked at.
    code: Option<(String, u64)>,
    code_looked: Option<Instant>,
}

impl Clients {
    /// A code by which another machine adds itself.
    fn pairing(&mut self, ui: &mut Ui, palette: &Palette) {
        if self
            .code_looked
            .is_none_or(|looked| looked.elapsed() > LOOK)
        {
            self.code_looked = Some(Instant::now());
            self.code = remote_pairing::current();
        }
        let Some((code, left)) = self.code.clone() else {
            if widgets::secondary_button(ui, "Add by a code")
                .on_hover_text(
                    "A code is shown here that is typed on the other machine, in place of the \
                     password and the fingerprint",
                )
                .clicked()
            {
                self.error = remote_pairing::make()
                    .err()
                    .map(|error| format!("No code can be made up: {error}"));
                self.code_looked = None;
            }
            return;
        };
        ui.ctx().request_repaint_after(LOOK);
        ui.horizontal(|ui| {
            ui.label(RichText::new(code).monospace().size(22.0));
            let left = format!("{}:{:02}", left / 60, left % 60);
            ui.label(RichText::new(left).color(palette.muted));
            if widgets::text_button(ui, "", "Cancel").clicked() {
                self.error = remote_pairing::end()
                    .err()
                    .map(|error| format!("The code is of use still: {error}"));
                self.code_looked = None;
            }
        });
        small(
            ui,
            palette.muted,
            "Type it on the other machine: gevrek studio, this same page, \"Add a machine\". It \
             is of use once.",
        );
    }

    fn change(&mut self, how: impl FnOnce(&mut Book)) {
        self.error = self.kept.change(how).err();
    }

    /// Who is connected now, each with a way to end that.
    pub fn connected(&mut self, ui: &mut Ui, viewers: &[Value]) {
        let palette = theme::pal(ui.ctx());
        for one in connected(viewers) {
            ui.horizontal(|ui| {
                let (icon, colour, word) = if one.encrypted {
                    (icons::LOCK, palette.ok, "encrypted")
                } else {
                    (icons::LOCK_OPEN, palette.warn, "not encrypted")
                };
                ui.label(RichText::new(icon).color(colour))
                    .on_hover_text(word);
                let who = if one.name.is_empty() {
                    &one.address
                } else {
                    &one.name
                };
                ui.label(who).on_hover_text(&one.address);
                ui.label(RichText::new(format!("sees {}", one.sees)).color(palette.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if one.client.is_empty()
                        && widgets::text_button(ui, icons::PROHIBIT, "Block")
                            .on_hover_text(
                                "Nobody is let in from this address any more, whatever they \
                                 know. (Its address may be another one tomorrow.)",
                            )
                            .clicked()
                    {
                        let address = one.address.clone();
                        self.change(|book| {
                            if !book.blocked.contains(&address) {
                                book.blocked.push(address);
                            }
                        });
                    }
                    if widgets::text_button(ui, icons::PLUGS, "Disconnect")
                        .on_hover_text("It may connect again.")
                        .clicked()
                    {
                        let numbers = one.numbers.clone();
                        self.change(|book| book.dismissed.extend(numbers));
                    }
                });
            });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, shared: bool, viewers: &[Value]) {
        let palette = theme::pal(ui.ctx());
        let book = self.kept.read().clone();
        if book.clients.is_empty() {
            let text = if shared {
                "No machine was added yet. On the other one: gevrek studio, this same page, \
                 \"Machines\", or in a terminal: gevrek remote add. It needs this machine's \
                 address, and a code that is shown here or the password."
            } else {
                "gevrek on another machine can show single windows of this one. Switch \
                 \"Windows\" on below to allow it; the machines that were added are listed here."
            };
            ui.add(egui::Label::new(RichText::new(text).color(palette.muted)).wrap());
        } else {
            small(
                ui,
                palette.muted,
                "These may show single windows of this machine, each by a key of its own: \
                 another password changes nothing for them. What is done here is done at once.",
            );
            if !shared {
                small(
                    ui,
                    palette.warn,
                    "None of them is let in now: \"Windows\" is switched off below.",
                );
            }
            ui.add_space(6.0);
        }
        if shared {
            self.pairing(ui, &palette);
            ui.add_space(6.0);
        }
        let connected = connected(viewers);
        for client in &book.clients {
            let sees = connected.iter().find(|one| one.client == client.id);
            ui.push_id(&client.id, |ui| {
                self.client(ui, &palette, &book, client, sees)
            });
        }
        if !book.blocked.is_empty() {
            ui.add_space(8.0);
            widgets::caption(ui, "Blocked addresses");
            for address in &book.blocked {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::PROHIBIT).color(palette.error));
                    ui.label(address);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::text_button(ui, "", "Let in again").clicked() {
                            self.change(|book| book.blocked.retain(|one| one != address));
                        }
                    });
                });
            }
        }
        if let Some(error) = &self.error {
            small(ui, palette.error, error);
        }
    }

    fn client(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        book: &Book,
        client: &Client,
        connected: Option<&Connected>,
    ) {
        ui.horizontal(|ui| {
            let mut on = !client.off;
            if widgets::switch(ui, &mut on)
                .on_hover_text(if client.off {
                    "It is not let in. Switch it on to allow it again."
                } else {
                    "Switched off it is not let in, and what it shows ends at once."
                })
                .changed()
            {
                self.change(|book| {
                    if let Some(client) = book.client(&client.id) {
                        client.off = !on;
                    }
                });
            }
            ui.add_space(4.0);
            if let Open::Rename(id, name) = &mut self.open {
                if *id == client.id {
                    let fine = !name.trim().is_empty();
                    match field(ui, name, "A name", "Rename", fine) {
                        Field::Typing => {}
                        Field::Cancelled => self.open = Open::Nothing,
                        Field::Done => {
                            let name = book.free_name(name, Some(&client.id));
                            self.open = Open::Nothing;
                            self.change(|book| {
                                if let Some(client) = book.client(&client.id) {
                                    client.name = name;
                                }
                            });
                        }
                    }
                    return;
                }
            }
            let ink = if client.off {
                palette.muted
            } else {
                palette.text
            };
            ui.label(RichText::new(&client.name).color(ink));
            let how = match connected {
                Some(one) => format!("connected, sees {}", one.sees),
                None if client.off => "switched off".to_string(),
                None => format!("seen {}", ago(client.seen, remote_clients::now())),
            };
            ui.label(RichText::new(how).size(12.0).color(match connected {
                Some(_) => palette.ok,
                None => palette.muted,
            }))
            .on_hover_text(format!(
                "From {}. Added {}.",
                client.address,
                ago(client.added, remote_clients::now())
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::small_icon_button(ui, icons::TRASH, "Remove").clicked() {
                    self.open = Open::Remove(client.id.clone());
                }
                if widgets::small_icon_button(ui, icons::PENCIL_SIMPLE, "Rename").clicked() {
                    self.open = Open::Rename(client.id.clone(), client.name.clone());
                }
            });
        });
        if self.open == Open::Remove(client.id.clone()) {
            let question = format!(
                "Remove {}? What it shows ends at once, and it has to be added again there, with \
                 the password.",
                client.name
            );
            match sure(ui, palette, &question) {
                Some(true) => {
                    self.open = Open::Nothing;
                    self.change(|book| book.clients.retain(|one| one.id != client.id));
                }
                Some(false) => self.open = Open::Nothing,
                None => {}
            }
        }
    }
}

/// Ask before something is removed.
fn sure(ui: &mut Ui, palette: &Palette, question: &str) -> Option<bool> {
    let mut answer = None;
    widgets::banner(ui, palette.warn, icons::WARNING, |ui| {
        ui.vertical(|ui| {
            ui.add(egui::Label::new(question).wrap());
            ui.horizontal(|ui| {
                if widgets::secondary_button(ui, "Remove").clicked() {
                    answer = Some(true);
                }
                if widgets::text_button(ui, "", "Keep it").clicked() {
                    answer = Some(false);
                }
            });
        });
    });
    answer
}

/// A machine that is being added, or added again.
#[derive(Default)]
struct Adding {
    address: String,
    /// What it showed, to be compared with what the studio there says.
    fingerprint: Option<String>,
    name: String,
    password: String,
    /// The code that is shown there, in place of the two before.
    code: String,
    /// It is known already, by this name, and is set up anew.
    again: bool,
}

/// What is done beside the drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Work {
    Fingerprint,
    Add,
    /// Something about a machine of the list.
    About(String),
}

#[derive(Default)]
struct Known {
    list: Vec<(String, String)>,
    shown: Vec<(String, u64)>,
    looked: Option<Instant>,
}

/// The machines whose windows are shown here.
#[derive(Default)]
pub struct Machines {
    known: Known,
    adding: Option<Adding>,
    open: Open,
    working: Option<(Work, Receiver<Result<String, String>>)>,
    /// What came of the last thing, and what it was about.
    told: Option<(Work, Result<String, String>)>,
}

/// A name for a machine that is reached so: `desk.local` is `desk`. A number
/// is no name.
fn name_of(address: &str) -> String {
    let first = address.split(['.', ':']).next().unwrap_or_default();
    let name = first.to_lowercase();
    if remote_windows::is_name(&name) && !name.chars().all(|letter| letter.is_ascii_digit()) {
        name
    } else {
        String::new()
    }
}

/// Why a machine cannot be called this.
fn refused(name: &str, known: &[(String, String)], own: Option<&str>) -> Option<&'static str> {
    if !remote_windows::is_name(name) {
        return Some("Small letters (a to z), digits and hyphens.");
    }
    (own != Some(name) && known.iter().any(|(other, _)| other == name))
        .then_some("Another machine is called that.")
}

impl Machines {
    fn begin(&mut self, work: Work, told: &[&str], line: &str) {
        let told: Vec<String> = told.iter().map(|word| word.to_string()).collect();
        let line = line.to_string();
        let (tell, heard) = std::sync::mpsc::channel();
        self.told = None;
        std::thread::spawn(move || {
            let told: Vec<&str> = told.iter().map(String::as_str).collect();
            let _ = tell.send(remote_windows::ask_with(&told, &line));
        });
        self.working = Some((work, heard));
    }

    /// Something that was begun is done.
    fn hear(&mut self) {
        let Some((work, heard)) = &self.working else {
            return;
        };
        let came = match heard.try_recv() {
            Ok(came) => came,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("It fell over".to_string()),
        };
        let work = work.clone();
        self.working = None;
        self.known.looked = None;
        let came = came.map(|said| said.trim().to_string());
        match (&work, &came, &mut self.adding) {
            (Work::Fingerprint, Ok(print), Some(adding)) => {
                adding.fingerprint = Some(print.clone());
                if adding.name.is_empty() {
                    adding.name = name_of(&adding.address);
                }
                return;
            }
            // (Cancelled meanwhile.)
            (Work::Fingerprint, _, None) => return,
            (Work::Add, Ok(_), _) => self.adding = None,
            _ => {}
        }
        self.told = Some((work, came));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let palette = theme::pal(ui.ctx());
        self.hear();
        if self.working.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if self
            .known
            .looked
            .is_none_or(|looked| looked.elapsed() > LOOK)
        {
            self.known = Known {
                list: remote_windows::machines()
                    .into_iter()
                    .map(|name| {
                        let address = remote_windows::address(&name).unwrap_or_default();
                        (name, address)
                    })
                    .collect(),
                shown: remote_windows::shown(),
                looked: Some(Instant::now()),
            };
        }
        small(
            ui,
            palette.muted,
            "Machines that run gevrek and whose windows can be shown here, among this one's: \
             from the panel's module \"Remote windows\", or in the launcher after the machine's \
             name.",
        );
        ui.add_space(6.0);
        for (name, address) in self.known.list.clone() {
            ui.push_id(&name, |ui| self.machine(ui, &palette, &name, &address));
        }
        ui.add_space(4.0);
        if self.adding.is_some() {
            self.add(ui, &palette);
        } else if widgets::secondary_button(ui, "Add a machine").clicked() {
            self.adding = Some(Adding::default());
            self.open = Open::Nothing;
            self.told = None;
        }
        // (What is about a machine of the list stands with that machine.)
        if let Some((Work::Add | Work::Fingerprint, came)) = &self.told {
            tell(ui, &palette, came);
        }
        if let Some((Work::About(name), came)) = &self.told {
            if !self.known.list.iter().any(|(known, _)| known == name) {
                tell(ui, &palette, came);
            }
        }
    }

    fn machine(&mut self, ui: &mut Ui, palette: &Palette, name: &str, address: &str) {
        let about = Work::About(name.to_string());
        let free = self.working.is_none();
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::DESKTOP).color(palette.muted));
            match &mut self.open {
                Open::Rename(of, new) if of == name => {
                    let why = refused(new, &self.known.list, Some(name));
                    let new = new.clone();
                    let mut typed = new.clone();
                    let came = field(ui, &mut typed, "A name", "Rename", free && why.is_none());
                    if let Some(why) = why {
                        small(ui, palette.muted, why);
                    }
                    match came {
                        Field::Typing => self.open = Open::Rename(name.to_string(), typed),
                        Field::Cancelled => self.open = Open::Nothing,
                        Field::Done => {
                            self.open = Open::Nothing;
                            // (It is another line of the list from then on.)
                            let about = Work::About(new.clone());
                            self.begin(about, &["rename", name, &new], "");
                        }
                    }
                    return;
                }
                Open::Address(of, new) if of == name => {
                    let fine = free && !new.trim().is_empty();
                    match field(ui, new, "192.168.1.20", "Use this", fine) {
                        Field::Typing => {}
                        Field::Cancelled => self.open = Open::Nothing,
                        Field::Done => {
                            let new = new.trim().to_string();
                            self.open = Open::Nothing;
                            self.begin(about.clone(), &["address", name, &new], "");
                        }
                    }
                    return;
                }
                _ => {}
            }
            ui.label(name);
            let here = self.known.shown.iter().filter(|(of, _)| of == name).count();
            let mut text = if address.is_empty() {
                "what is kept of it cannot be read: add it again".to_string()
            } else {
                address.to_string()
            };
            match here {
                0 => {}
                1 => text.push_str(", one window here"),
                _ => text.push_str(&format!(", {here} windows here")),
            }
            ui.label(RichText::new(text).size(12.0).color(palette.muted));
            if matches!(&self.working, Some((work, _)) if *work == about) {
                widgets::busy(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(free, |ui| {
                    if widgets::small_icon_button(ui, icons::TRASH, "Remove").clicked() {
                        self.open = Open::Remove(name.to_string());
                    }
                    if widgets::small_icon_button(
                        ui,
                        icons::KEY,
                        "Add it again: after it was removed there, or set up anew",
                    )
                    .clicked()
                    {
                        self.open = Open::Nothing;
                        self.told = None;
                        self.adding = Some(Adding {
                            address: address.to_string(),
                            name: name.to_string(),
                            again: true,
                            ..Adding::default()
                        });
                    }
                    if widgets::small_icon_button(ui, icons::MAP_PIN, "Another address").clicked() {
                        self.open = Open::Address(name.to_string(), address.to_string());
                    }
                    if widgets::small_icon_button(ui, icons::PENCIL_SIMPLE, "Rename").clicked() {
                        self.open = Open::Rename(name.to_string(), name.to_string());
                    }
                    if widgets::text_button(ui, "", "Try")
                        .on_hover_text("Whether it answers, and lets this machine in")
                        .clicked()
                    {
                        self.begin(about.clone(), &["try", name], "");
                    }
                });
            });
        });
        if self.open == Open::Remove(name.to_string()) {
            let question = format!(
                "Remove {name}? Its windows go from here (they stay open there), and it is told \
                 to forget this machine."
            );
            match sure(ui, palette, &question) {
                Some(true) => {
                    self.open = Open::Nothing;
                    self.begin(about.clone(), &["forget", name], "");
                }
                Some(false) => self.open = Open::Nothing,
                None => {}
            }
        }
        if let Some((work, came)) = &self.told {
            if *work == about {
                tell(ui, palette, came);
            }
        }
    }

    fn add(&mut self, ui: &mut Ui, palette: &Palette) {
        let free = self.working.is_none();
        let Some(adding) = &mut self.adding else {
            return;
        };
        let (mut look, mut done, mut cancel) = (false, false, false);
        widgets::caption(
            ui,
            &if adding.again {
                format!("Add {} again", adding.name)
            } else {
                "Add a machine".to_string()
            },
        );
        let label = |ui: &mut Ui, text: &str| {
            ui.add_sized(
                [120.0, ui.spacing().interact_size.y],
                egui::Label::new(RichText::new(text).color(palette.muted)).truncate(),
            );
        };
        let Some(print) = adding.fingerprint.clone() else {
            ui.horizontal(|ui| {
                label(ui, "Its address");
                let fine = free && !adding.address.trim().is_empty();
                match field(ui, &mut adding.address, "192.168.1.20", "Look", fine) {
                    Field::Typing => {}
                    Field::Done => look = true,
                    Field::Cancelled => cancel = true,
                }
                if !free {
                    widgets::busy(ui);
                }
            });
            let mut pair = false;
            ui.horizontal(|ui| {
                label(ui, "Its code");
                ui.add(
                    egui::TextEdit::singleline(&mut adding.code)
                        .hint_text("K7QF-2MXD")
                        .desired_width(120.0),
                )
                .on_hover_text(
                    "From \"Add by a code\" on the page Remote desktop there. Without one: Look, \
                     and then its fingerprint and its password.",
                );
                if adding.code.trim().is_empty() {
                    return;
                }
                if !adding.again {
                    if adding.name.is_empty() {
                        adding.name = name_of(&adding.address);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut adding.name)
                            .hint_text("A name for it here")
                            .desired_width(140.0),
                    );
                }
                let named = adding.again || refused(&adding.name, &self.known.list, None).is_none();
                let fine = free
                    && named
                    && !adding.address.trim().is_empty()
                    && remote_pairing::plain(&adding.code).len() == 8;
                pair = widgets::primary_button(ui, fine, "Add").clicked();
            });
            if pair {
                let (name, code) = (adding.name.clone(), adding.code.trim().to_string());
                let address = adding.address.trim().to_string();
                self.begin(Work::Add, &["add", &name, &address, "--code"], &code);
                return;
            }
            small(
                ui,
                palette.muted,
                "The page Remote desktop there says which it is. Its remote desktop is on, and \
                 \"Windows\" with it.",
            );
            if look {
                let address = adding.address.trim().to_string();
                adding.address.clone_from(&address);
                self.begin(Work::Fingerprint, &["fingerprint", &address], "");
            } else if cancel {
                self.adding = None;
                self.working = None;
                self.told = None;
            }
            return;
        };
        ui.horizontal(|ui| {
            label(ui, "Its address");
            ui.label(&adding.address);
        });
        ui.horizontal(|ui| {
            label(ui, "Certificate");
            ui.add(egui::Label::new(RichText::new(&print).monospace()).wrap());
        });
        small(
            ui,
            palette.text,
            "Compare it with the line \"Certificate\" on the page Remote desktop there. If it is \
             another one, something else answers in its place: do not go on.",
        );
        ui.add_space(4.0);
        let why = if adding.again {
            None
        } else {
            ui.horizontal(|ui| {
                label(ui, "Name here");
                ui.add(
                    egui::TextEdit::singleline(&mut adding.name)
                        .hint_text("desk")
                        .desired_width(200.0),
                );
            });
            refused(&adding.name, &self.known.list, None)
        };
        let mut entered = false;
        ui.horizontal(|ui| {
            label(ui, "Its password");
            let field = ui.add(
                egui::TextEdit::singleline(&mut adding.password)
                    .password(true)
                    .hint_text("of its remote desktop")
                    .desired_width(200.0),
            );
            entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        });
        if let Some(why) = why.filter(|_| !adding.name.is_empty()) {
            small(ui, palette.muted, format!("Name: {why}"));
        }
        ui.horizontal(|ui| {
            let fine = free && why.is_none() && !adding.password.is_empty();
            done = (widgets::primary_button(ui, fine, "It is the same: add it").clicked()
                || entered)
                && fine;
            cancel = widgets::text_button(ui, "", "Cancel").clicked();
            if !free {
                widgets::busy(ui);
            }
        });
        if done {
            let (name, address) = (adding.name.clone(), adding.address.clone());
            let password = std::mem::take(&mut adding.password);
            self.begin(
                Work::Add,
                &["add", &name, &address, "--fingerprint", &print],
                &password,
            );
        } else if cancel {
            self.adding = None;
            // (What was begun goes on, and is told of when it is done.)
            self.told = None;
        }
    }
}

fn tell(ui: &mut Ui, palette: &Palette, came: &Result<String, String>) {
    match came {
        Ok(text) => small(ui, palette.muted, text),
        Err(text) => small(ui, palette.error, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_connections_of_one_machine_are_one_line() {
        let viewers = [
            json!({"address": "10.0.0.2", "shows": "the list of windows", "encrypted": true, "number": 1, "client": "a", "name": "laptop"}),
            json!({"address": "10.0.0.2", "shows": "one window", "encrypted": true, "number": 2, "client": "a", "name": "laptop"}),
            json!({"address": "10.0.0.2", "shows": "one window", "encrypted": true, "number": 4, "client": "a", "name": "laptop"}),
            json!({"address": "10.0.0.3", "shows": "the list of windows", "encrypted": true, "number": 5}),
        ];
        let all = connected(&viewers);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].name.as_str(), &all[0].numbers),
            ("laptop", &vec![1, 2, 4])
        );
        assert_eq!(all[0].sees, "2 windows");
        assert_eq!(all[1].sees, "the list of windows");
        let displays = [
            json!({"address": "10.0.0.2", "shows": "all displays", "encrypted": true, "number": 1}),
            json!({"address": "10.0.0.2", "shows": "display 2", "encrypted": false, "number": 2}),
        ];
        let all = connected(&displays);
        assert_eq!((all.len(), all[0].encrypted), (1, false));
        assert_eq!(all[0].sees, "all displays, display 2");
    }

    #[test]
    fn a_time_is_said_in_words() {
        let said = |seconds: u64| ago(1_000_000, 1_000_000 + seconds);
        assert_eq!(said(5), "just now");
        assert_eq!(said(120), "2 minutes ago");
        assert_eq!(said(7_200), "2 hours ago");
        assert_eq!(said(172_800), "2 days ago");
        assert_eq!(ago(10, 5), "just now", "a clock that was set back");
    }

    #[test]
    fn a_name_is_made_of_a_name_and_refused_where_it_is_taken() {
        assert_eq!(name_of("Desk.local:5900"), "desk");
        assert_eq!(name_of("192.168.1.20"), "");
        assert_eq!(name_of("[fe80::1]"), "");
        let known = [("desk".to_string(), String::new())];
        assert!(refused("desk", &known, None).is_some());
        assert!(refused("desk", &known, Some("desk")).is_none());
        assert!(refused("laptop", &known, None).is_none());
        assert!(refused("My PC", &known, None).is_some());
    }
}
