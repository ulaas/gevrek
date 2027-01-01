//! Windows of other machines, from the panel and the launcher: the list the
//! panel's module `remote_windows` opens, and the programs of another machine
//! the launcher finds after its name.
//!
//! The shell talks to no other machine itself: `gevrek-remote-window` does,
//! and is started for each thing (`gevrek_system::remote_windows`). The list
//! is connected for as long as it is open and no longer: a machine that shows
//! windows to somebody shows its desktop to nobody.

use crate::panel::menu_keys;
use gevrek_model::remote::{RemoteProgram, RemoteTell, RemoteWindow};
use gevrek_system::remote_windows as known;
use gevrek_ui::theme::{self, icons};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

/// How often it is looked which windows are shown here, while the list is
/// open.
const LOOK: Duration = Duration::from_millis(300);
/// A window that was asked for and is not there after this long does not come.
const COMES: Duration = Duration::from_secs(15);

/// What is known of a machine's windows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Said {
    #[default]
    Asking,
    Windows(Vec<RemoteWindow>),
    /// It says nothing (any more), and why.
    Not(String),
}

/// `gevrek-remote-window watch`, for as long as this is there.
struct Watch(Child);

impl Drop for Watch {
    fn drop(&mut self) {
        // (Its input ends with this, which ends it; and at once, so that the
        // other machine is free for its desktop.)
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Machine {
    name: String,
    said: Said,
    /// What went wrong with one of its windows.
    trouble: Option<String>,
    watch: Option<Watch>,
}

enum News {
    Said(String, Said),
    Done(String, u64, Result<(), String>),
}

/// The open list.
pub struct List {
    machines: Vec<Machine>,
    tell: Sender<News>,
    heard: Receiver<News>,
    shown: Vec<(String, u64)>,
    looked: Instant,
    /// Windows something was asked for, whether they are to be here, and
    /// when. (`None`: its program is to close.)
    wanted: HashMap<(String, u64), (Option<bool>, Instant)>,
}

/// A line of the list that can be pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Press {
    Window(String, u64),
    Close(String, u64),
    Again(String),
    Studio,
}

fn watch(name: &str, tell: &Sender<News>) -> Result<Watch, String> {
    let mut child = known::command(&["watch", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("gevrek-remote-window does not start: {error}"))?;
    let out = child.stdout.take();
    let (name, tell) = (name.to_string(), tell.clone());
    std::thread::spawn(move || {
        let mut why = "It ended without a word".to_string();
        for line in out.into_iter().flat_map(|out| BufReader::new(out).lines()) {
            let Ok(line) = line else { break };
            match serde_json::from_str(&line) {
                Ok(RemoteTell::Windows { windows }) => {
                    let said = Said::Windows(windows);
                    if tell.send(News::Said(name.clone(), said)).is_err() {
                        return;
                    }
                }
                Ok(RemoteTell::Refused { why: said }) => why = said,
                _ => {}
            }
        }
        let _ = tell.send(News::Said(name, Said::Not(why)));
    });
    Ok(Watch(child))
}

impl List {
    /// Ask every machine that is known.
    pub fn open() -> Self {
        let mut list = Self::of(&known::machines());
        for machine in &mut list.machines {
            begin(machine, &list.tell);
        }
        list.shown = known::shown();
        list
    }

    fn of(names: &[String]) -> Self {
        let (tell, heard) = std::sync::mpsc::channel();
        Self {
            machines: names
                .iter()
                .map(|name| Machine {
                    name: name.clone(),
                    said: Said::Asking,
                    trouble: None,
                    watch: None,
                })
                .collect(),
            tell,
            heard,
            shown: Vec::new(),
            looked: Instant::now(),
            wanted: HashMap::new(),
        }
    }

    fn hear(&mut self) {
        while let Ok(news) = self.heard.try_recv() {
            match news {
                News::Said(name, said) => {
                    if let Some(machine) = self.machines.iter_mut().find(|one| one.name == name) {
                        machine.said = said;
                    }
                }
                News::Done(name, window, done) => {
                    let key = (name.clone(), window);
                    let Err(why) = done else {
                        // (One that opens is waited for until it is here.)
                        if matches!(self.wanted.get(&key), Some((None, _))) {
                            self.wanted.remove(&key);
                        }
                        continue;
                    };
                    self.wanted.remove(&key);
                    if let Some(machine) = self.machines.iter_mut().find(|one| one.name == name) {
                        machine.trouble = Some(why);
                    }
                }
            }
        }
        if self.looked.elapsed() > LOOK {
            self.looked = Instant::now();
            self.shown = known::shown();
        }
        let shown = &self.shown;
        self.wanted.retain(|window, (wanted, since)| {
            Some(shown.contains(window)) != *wanted && since.elapsed() < COMES
        });
    }

    /// The windows of a machine as they are listed: those shown here that
    /// it does not tell of (it is out of reach) among them, to be hidden.
    fn windows(&self, machine: &Machine) -> Vec<RemoteWindow> {
        let mut windows = match &machine.said {
            Said::Windows(windows) => windows.clone(),
            _ => self
                .shown
                .iter()
                .filter(|(name, _)| *name == machine.name)
                .map(|(_, window)| RemoteWindow {
                    window: *window,
                    title: "A window that is shown here".to_string(),
                    ..Default::default()
                })
                .collect(),
        };
        // (An order that stays: a title is another with every page.)
        windows.sort_by(|one, other| (&one.app, one.window).cmp(&(&other.app, other.window)));
        windows
    }

    fn do_it(&mut self, press: Press) {
        let told = |wanted: Option<bool>| (wanted, Instant::now());
        match press {
            Press::Window(name, window) => {
                let key = (name.clone(), window);
                self.trouble_is_over(&name);
                if self.shown.contains(&key) {
                    known::hide(&name, window);
                    self.wanted.insert(key, told(Some(false)));
                    return;
                }
                self.wanted.insert(key, told(Some(true)));
                self.ask("open", name, window);
            }
            Press::Close(name, window) => {
                self.trouble_is_over(&name);
                self.wanted.insert((name.clone(), window), told(None));
                self.ask("close", name, window);
            }
            Press::Again(name) => {
                self.trouble_is_over(&name);
                if let Some(machine) = self.machines.iter_mut().find(|one| one.name == name) {
                    begin(machine, &self.tell);
                }
            }
            Press::Studio => crate::control::open_studio("remote-desktop"),
        }
    }

    fn trouble_is_over(&mut self, name: &str) {
        if let Some(machine) = self.machines.iter_mut().find(|one| one.name == name) {
            machine.trouble = None;
        }
    }

    /// Beside the drawing: the other machine is asked, which takes its time.
    fn ask(&self, what: &'static str, name: String, window: u64) {
        let tell = self.tell.clone();
        std::thread::spawn(move || {
            let done = known::ask(&[what, &name, &window.to_string()]).map(|_| ());
            let _ = tell.send(News::Done(name, window, done));
        });
    }
}

fn begin(machine: &mut Machine, tell: &Sender<News>) {
    machine.watch = None;
    machine.said = Said::Asking;
    match watch(&machine.name, tell) {
        Ok(watch) => machine.watch = Some(watch),
        Err(why) => machine.said = Said::Not(why),
    }
}

/// How large the list is. (It is not known yet how many windows there are:
/// room for a few, and what is more is scrolled to.)
pub fn size(machines: usize) -> egui::Vec2 {
    let high = 60.0 + 190.0 * machines as f32;
    egui::vec2(420.0, high.clamp(130.0, 480.0))
}

/// Draw the list and do what is pressed. Whether it is to go (gevrek studio
/// was opened from it).
pub fn draw(ui: &mut egui::Ui, palette: &theme::Palette, list: &mut List) -> bool {
    list.hear();
    ui.ctx().request_repaint_after(Duration::from_millis(150));
    let mut pressed = None;
    // (What the arrow keys go along: the windows, and nothing else.)
    let lines: Vec<(String, u64)> = list
        .machines
        .iter()
        .flat_map(|machine| {
            let of = |window: RemoteWindow| (machine.name.clone(), window.window);
            list.windows(machine).into_iter().map(of)
        })
        .collect();
    let (on, chose) = menu_keys(ui.ctx(), lines.len(), |_| true, false);
    let mut index = 0;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(8)),
        )
        .show(ui, |ui| {
            if list.machines.is_empty() {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("No machine is known yet").color(palette.text));
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Add one that runs gevrek: its windows can then be shown here.",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                if ui.button("Add a machine").clicked() {
                    pressed = Some(Press::Studio);
                }
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (at, machine) in list.machines.iter().enumerate() {
                        if at > 0 {
                            ui.add_space(6.0);
                        }
                        let windows = list.windows(machine);
                        heading(ui, palette, machine, &mut pressed);
                        for window in &windows {
                            let key = (machine.name.clone(), window.window);
                            let state = State {
                                here: list.shown.contains(&key),
                                wanted: list.wanted.get(&key).map(|(wanted, _)| *wanted),
                                marked: on == Some(index),
                                closes: matches!(machine.said, Said::Windows(_)),
                            };
                            if let Some(close) = line(ui, palette, window, &state) {
                                let (name, window) = key.clone();
                                pressed = Some(match close {
                                    true => Press::Close(name, window),
                                    false => Press::Window(name, window),
                                });
                            }
                            index += 1;
                        }
                        if matches!(&machine.said, Said::Windows(none) if none.is_empty()) {
                            quiet(ui, palette.muted, "Nothing is open there.");
                        }
                    }
                });
        });
    if let (true, Some((name, window))) = (chose, on.and_then(|on| lines.get(on).cloned())) {
        pressed = Some(Press::Window(name, window));
    }
    let Some(press) = pressed else {
        return false;
    };
    let goes = press == Press::Studio;
    list.do_it(press);
    goes
}

fn quiet(ui: &mut egui::Ui, colour: egui::Color32, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(colour)).wrap());
}

fn heading(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    machine: &Machine,
    pressed: &mut Option<Press>,
) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icons::DESKTOP).color(palette.accent));
        ui.label(
            egui::RichText::new(&machine.name)
                .strong()
                .color(palette.text),
        );
        match &machine.said {
            Said::Asking => quiet(ui, palette.muted, "Asking…"),
            Said::Not(_) => {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Try again").clicked() {
                        *pressed = Some(Press::Again(machine.name.clone()));
                    }
                });
            }
            Said::Windows(_) => {}
        }
    });
    if let Said::Not(why) = &machine.said {
        quiet(ui, palette.muted, why);
    }
    if let Some(trouble) = &machine.trouble {
        quiet(ui, palette.error, trouble);
    }
}

struct State {
    here: bool,
    /// What was asked for and has not come yet (`None` within: to close).
    wanted: Option<Option<bool>>,
    /// The arrow keys are on it.
    marked: bool,
    /// Its program can be asked to close it.
    closes: bool,
}

/// A window's line. `Some(true)`: it is to close there; `Some(false)`: it is
/// to be shown or hidden.
fn line(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    window: &RemoteWindow,
    state: &State,
) -> Option<bool> {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    let over = response.hovered() || state.marked;
    if state.here || over {
        let ground = if state.here {
            theme::mix(palette.surface, palette.accent, 0.16)
        } else {
            palette.text.gamma_multiply(0.10)
        };
        ui.painter().rect_filled(rect, 6.0, ground);
    }
    if state.marked {
        ui.painter().rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
    let sign = if state.here {
        icons::EYE
    } else {
        icons::EYE_SLASH
    };
    ui.painter().text(
        rect.left_center() + egui::vec2(18.0, 0.0),
        egui::Align2::CENTER_CENTER,
        sign,
        egui::FontId::proportional(15.0),
        if state.here {
            palette.accent
        } else {
            palette.faint
        },
    );
    let title = match window.title.trim() {
        "" => &window.app,
        title => title,
    };
    let word = match state.wanted {
        Some(Some(true)) => "opening…",
        Some(Some(false)) => "hiding…",
        Some(None) => "closing…",
        None => &window.app,
    };
    let word = ui.painter().layout_no_wrap(
        crate::launcher::one_line(word, 24),
        egui::FontId::proportional(12.0),
        palette.muted,
    );
    // (The cross at the end, its program's name before it, the title in what
    // is left.)
    let end = rect.right() - 34.0;
    let word_at = end - word.size().x;
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_string(),
        egui::FontId::proportional(13.5),
        palette.text,
    );
    job.wrap.max_width = (word_at - rect.left() - 46.0).max(20.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let title = ui.painter().layout_job(job);
    let middle = |high: f32| rect.center().y - high / 2.0;
    let title_at = egui::pos2(rect.left() + 36.0, middle(title.size().y));
    ui.painter().galley(title_at, title, palette.text);
    let word_at = egui::pos2(word_at, middle(word.size().y));
    ui.painter().galley(word_at, word, palette.muted);

    let mut close = false;
    if state.closes {
        let place = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 16.0, rect.center().y),
            egui::vec2(24.0, 24.0),
        );
        let id = response.id.with(("close", window.window));
        let cross = ui
            .interact(place, id, egui::Sense::click())
            .on_hover_text("Close the program's window there");
        ui.painter().text(
            place.center(),
            egui::Align2::CENTER_CENTER,
            icons::X,
            egui::FontId::proportional(13.0),
            if cross.hovered() {
                palette.error
            } else {
                palette.muted
            },
        );
        close = cross.clicked();
    }
    let tip = if state.here {
        "Hide it here. It stays open there."
    } else {
        "Show it here"
    };
    let response = response.on_hover_text(tip);
    if state.wanted.is_some() {
        // (Once is enough.)
        return None;
    }
    (close || response.clicked()).then_some(close)
}

/// The machines and their programs, as the launcher finds them.
#[derive(Default)]
pub struct Programs {
    pub machines: Vec<String>,
    /// Of the machines whose name was typed: as they were when it was last
    /// asked, until it answers.
    known: HashMap<String, Vec<RemoteProgram>>,
    waiting: HashMap<String, Receiver<Result<Vec<RemoteProgram>, String>>>,
    /// Why a machine did not answer.
    trouble: HashMap<String, String>,
}

impl Programs {
    pub fn of_known_machines() -> Self {
        Self {
            machines: known::machines(),
            ..Self::default()
        }
    }

    /// The machine whose name is typed first, and what is typed after it.
    pub fn named<'a>(&self, typed: &'a str) -> Option<(&str, &'a str)> {
        let (word, rest) = typed.trim_start().split_once(char::is_whitespace)?;
        let machine = self
            .machines
            .iter()
            .find(|name| name.eq_ignore_ascii_case(word))?;
        Some((machine, rest.trim()))
    }

    /// The machines whose name begins with what is typed.
    pub fn beginning(&self, typed: &str) -> Vec<usize> {
        let typed = typed.trim_start().to_lowercase();
        if typed.is_empty() || typed.contains(char::is_whitespace) {
            return Vec::new();
        }
        (0..self.machines.len())
            .filter(|at| self.machines[*at].starts_with(&typed))
            .collect()
    }

    /// What Tab makes of what is typed: the name of the machine that begins
    /// so, or as much of it as those that do have in common.
    pub fn completed(&self, typed: &str) -> Option<String> {
        let typed = typed.trim_start();
        let found = self.beginning(typed);
        let first = &self.machines[*found.first()?];
        let common = found.iter().fold(first.len(), |common, at| {
            // (By whole letters: `büro` and `bär` have half a one in common.)
            let same = first.chars().zip(self.machines[*at].chars());
            let same = same.take_while(|(one, other)| one == other);
            common.min(same.map(|(one, _)| one.len_utf8()).sum())
        });
        if found.len() > 1 && common > typed.len() {
            return Some(first[..common].to_string());
        }
        Some(format!("{first} "))
    }

    /// A machine was named: what it had is there at once, and it is asked
    /// what it has now, once.
    pub fn ask(&mut self, machine: &str) {
        if self.known.contains_key(machine) {
            return;
        }
        self.known
            .insert(machine.to_string(), known::programs(machine));
        let (tell, heard) = std::sync::mpsc::channel();
        let name = machine.to_string();
        std::thread::spawn(move || {
            let came = known::ask(&["programs", &name, "--json"]).and_then(|said| {
                serde_json::from_str(&said)
                    .map_err(|_| "It says what is not understood".to_string())
            });
            let _ = tell.send(came);
        });
        self.waiting.insert(machine.to_string(), heard);
    }

    /// Whether what is known is other than it was.
    pub fn hear(&mut self) -> bool {
        let mut other = false;
        let (known, trouble) = (&mut self.known, &mut self.trouble);
        self.waiting.retain(|name, heard| {
            let came = match heard.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(_) => Err("It fell over".to_string()),
                Ok(came) => came,
            };
            match came {
                Ok(programs) => {
                    other |= known.insert(name.clone(), programs.clone()) != Some(programs);
                }
                Err(why) => {
                    trouble.insert(name.clone(), why);
                    other = true;
                }
            }
            false
        });
        other
    }

    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Why nothing is found on a machine: a title, and what is behind it.
    pub fn nothing(&self, machine: &str) -> (String, String) {
        if self.waiting.contains_key(machine) {
            let title = format!("Asking {machine} for its programs…");
            return (title, "The next time they are there at once.".to_string());
        }
        match self.trouble.get(machine) {
            Some(why) if self.known.get(machine).is_none_or(Vec::is_empty) => {
                (format!("{machine} does not tell its programs"), why.clone())
            }
            _ => (
                format!("No matching programs on {machine}"),
                "Try fewer letters.".to_string(),
            ),
        }
    }

    /// The programs of a machine that match, the best first.
    pub fn matching(&self, machine: &str, typed: &str) -> Vec<usize> {
        let typed = typed.to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let mut found: Vec<(u8, String, usize)> = self
            .known
            .get(machine)
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(at, program)| {
                let name = program.name.to_lowercase();
                if !words.iter().all(|word| name.contains(word)) {
                    return None;
                }
                let begins =
                    |word: &&str| name.split_whitespace().any(|one| one.starts_with(*word));
                let rank = match () {
                    () if name.starts_with(&typed) => 0,
                    () if words.iter().all(begins) => 1,
                    () => 2,
                };
                Some((rank, name, at))
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, _, at)| at).collect()
    }

    pub fn program(&self, machine: &str, at: usize) -> Option<&RemoteProgram> {
        self.known.get(machine)?.get(at)
    }
}

/// Start a program of another machine and show its window here, beside the
/// shell. `failed` hears why it did not work, as a sentence.
pub fn start(machine: String, program: String, failed: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || match known::ask(&["start", &machine, &program]) {
        Ok(_) => log::info!("a program is started on {machine}"),
        Err(why) => failed(format!("On {machine}: {why}")),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programs(machines: &[&str], of_desk: &[&str]) -> Programs {
        let program = |name: &&str| RemoteProgram {
            id: name.to_lowercase(),
            name: name.to_string(),
        };
        Programs {
            machines: machines.iter().map(|name| name.to_string()).collect(),
            known: [("desk".to_string(), of_desk.iter().map(program).collect())].into(),
            ..Programs::default()
        }
    }

    #[test]
    fn tab_completes_a_machines_name() {
        let some = programs(&["desk", "laptop-anna", "laptop-ben"], &[]);
        assert_eq!(some.completed("d").as_deref(), Some("desk "));
        assert_eq!(some.completed("DESK").as_deref(), Some("desk "));
        assert_eq!(some.completed("la").as_deref(), Some("laptop-"));
        assert_eq!(some.completed("laptop-").as_deref(), Some("laptop-anna "));
        assert_eq!(some.completed("laptop-b").as_deref(), Some("laptop-ben "));
        let alike = programs(&["büro", "bäro"], &[]);
        assert_eq!(alike.completed("b").as_deref(), Some("büro "));
        for typed in ["", " ", "x", "desk f", "desk "] {
            assert_eq!(some.completed(typed), None, "{typed:?}");
        }
    }

    #[test]
    fn programs_are_found_after_the_machines_name_alone() {
        let some = programs(
            &["desk"],
            &["Text Editor", "Firefox", "Fire Tools", "Campfire"],
        );
        assert_eq!(some.named("desk"), None);
        assert_eq!(some.named("desk "), Some(("desk", "")));
        assert_eq!(some.named("Desk  fire "), Some(("desk", "fire")));
        assert_eq!(some.named("other fire"), None);
        let names = |typed: &str| -> Vec<&str> {
            let found = some.matching("desk", typed);
            found
                .into_iter()
                .map(|at| some.program("desk", at).unwrap().name.as_str())
                .collect()
        };
        assert_eq!(names("fire"), ["Fire Tools", "Firefox", "Campfire"]);
        assert_eq!(names("ed"), ["Text Editor"]);
        assert_eq!(names("").len(), 4);
        assert!(names("nothing").is_empty());
    }

    fn list() -> List {
        let mut list = List::of(&["desk".to_string(), "laptop".to_string()]);
        let window = |window: u64, app: &str, title: &str| RemoteWindow {
            window,
            app: app.to_string(),
            title: title.to_string(),
            ..Default::default()
        };
        list.machines[0].said = Said::Windows(vec![
            window(
                9,
                "firefox",
                "A page with a title that goes on and on and does not end soon",
            ),
            window(4, "Code", "main.rs"),
        ]);
        list.machines[1].said = Said::Not("192.168.1.9 does not answer".to_string());
        list.shown = vec![("desk".to_string(), 4), ("laptop".to_string(), 7)];
        list
    }

    #[test]
    fn a_window_of_a_machine_out_of_reach_can_still_be_hidden() {
        let list = list();
        let numbers = |at: usize| -> Vec<u64> {
            let windows = list.windows(&list.machines[at]);
            windows.iter().map(|window| window.window).collect()
        };
        assert_eq!(numbers(0), [4, 9]);
        assert_eq!(numbers(1), [7]);
    }

    /// The list of the panel's module as a picture, to be looked at:
    ///
    ///     GEVREK_LOOK_OUT=list.png cargo test -p gevrek-shell \
    ///         remote_windows_are_drawn_to_be_looked_at -- --ignored
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_remote_windows_are_drawn_to_be_looked_at() {
        let out = std::env::var("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file");
        let (width, height) = size(2).into();
        let mut painter =
            gevrek_ui::picture::Painter::sized((width as u32, height as u32)).unwrap();
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        theme::apply(&context, &palette, &settings);
        let mut list = list();
        list.looked = Instant::now() + Duration::from_secs(60);
        list.wanted
            .insert(("desk".to_string(), 9), (Some(true), Instant::now()));
        let mut pixels = Vec::new();
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                draw(ui, &palette, &mut list);
            });
        }
        painter.save(&pixels, std::path::Path::new(&out)).unwrap();
    }
}
