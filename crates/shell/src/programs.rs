//! What programs are doing, for the panel's module `programs` and its list:
//! what they said themselves (`gevrek status`), and what the terminal
//! beacon tells of its panes.

use gevrek_system::beacon::{State, Watch};
use gevrek_ui::theme::{self, icons};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A command in a pane is told of once it has run for this long: most are
/// over before anybody could read of them.
pub const RUNS: Duration = Duration::from_secs(3);

/// How long a beacon that is not there, or ended at once, is left alone.
const AGAIN: Duration = Duration::from_secs(60);

/// How many lines the list shows before it scrolls.
const LINES: usize = 10;
const LINE: f32 = 42.0;

/// How a program stands, the ones that want the person first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    Waiting,
    Error,
    Done,
    Working,
}

impl Standing {
    fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waits for you",
            Self::Error => "failed",
            Self::Done => "is done",
            Self::Working => "is working",
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Self::Waiting => icons::BELL,
            Self::Error => icons::WARNING,
            Self::Done => icons::CHECK_CIRCLE,
            Self::Working => icons::TERMINAL_WINDOW,
        }
    }

    /// Its colour, where it has one of its own.
    fn colour(self) -> Option<egui::Color32> {
        match self {
            Self::Waiting => Some(egui::Color32::from_rgb(240, 180, 70)),
            Self::Error => Some(egui::Color32::from_rgb(240, 110, 90)),
            Self::Done | Self::Working => None,
        }
    }
}

/// Where a program is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Window(u64),
    /// A pane of beacon's, its session, and the processes of the windows
    /// that show it.
    Pane {
        pane: u64,
        session: String,
        windows: Vec<u32>,
    },
    Nowhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub standing: Standing,
    pub text: String,
    pub progress: Option<u8>,
    /// Where it is, in words.
    pub at: String,
    pub place: Place,
}

impl Program {
    /// What it is called: what it said, else where it is.
    fn words(&self) -> &str {
        match (self.text.trim(), self.at.trim()) {
            ("", "") => "A program",
            ("", at) => at,
            (text, _) => text,
        }
    }
}

/// Words cut to so many letters.
fn cut(words: &str, most: usize) -> String {
    if words.chars().count() <= most {
        return words.to_string();
    }
    let kept: String = words.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// The windows the window manager's state lists.
fn windows(state: &Value) -> impl Iterator<Item = &Value> {
    state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|monitor| monitor["workspaces"].as_array().into_iter().flatten())
        .flat_map(|workspace| {
            workspace["detailed_windows"]
                .as_array()
                .into_iter()
                .flatten()
        })
}

fn title_of(state: &Value, window: u64) -> Option<&str> {
    windows(state).find(|one| one["window_id"].as_u64() == Some(window))?["title"].as_str()
}

/// All programs there is something to say of: those of the window
/// manager's `state`, and `panes` of beacon's. A pane whose program has
/// said its own status is listed once, as that says.
pub fn all(state: Option<&Value>, panes: &[Program]) -> Vec<Program> {
    let mut found = Vec::new();
    let mut panes = panes.to_vec();
    let statuses = state.and_then(|state| state["statuses"].as_array());
    for status in statuses.into_iter().flatten() {
        let standing = match status["state"].as_str() {
            Some("waiting") => Standing::Waiting,
            Some("error") => Standing::Error,
            Some("done") => Standing::Done,
            Some("working") => Standing::Working,
            // (A later version's: better nothing than a wrong word.)
            _ => continue,
        };
        let window = status["window_id"].as_u64();
        let own = status["id"]
            .as_str()
            .and_then(|id| id.strip_prefix("beacon:")?.parse::<u64>().ok());
        let its = panes
            .iter()
            .position(|pane| matches!(pane.place, Place::Pane { pane, .. } if Some(pane) == own))
            .map(|at| panes.remove(at));
        let (at, place) = match (its, window) {
            (Some(pane), _) => (pane.at, pane.place),
            (None, Some(window)) => (
                state
                    .and_then(|state| title_of(state, window))
                    .unwrap_or_default()
                    .to_string(),
                Place::Window(window),
            ),
            (None, None) => (String::new(), Place::Nowhere),
        };
        found.push(Program {
            standing,
            text: status["text"].as_str().unwrap_or_default().to_string(),
            progress: status["progress"].as_u64().map(|percent| percent as u8),
            at,
            place,
        });
    }
    found.extend(panes);
    found.sort_by_key(|program| program.standing);
    found
}

/// What the module says: its sign, its words (`short`: a number alone),
/// its colour where it has one, and its hint. `None`: there is nothing.
pub fn face(
    programs: &[Program],
    short: bool,
) -> Option<(&'static str, String, Option<egui::Color32>, String)> {
    let first = programs.first()?;
    let words = if short {
        programs.len().to_string()
    } else {
        let mut words = cut(first.words(), 24);
        if let Some(progress) = first.progress {
            words.push_str(&format!("  {progress}%"));
        }
        if programs.len() > 1 {
            words.push_str(&format!("  +{}", programs.len() - 1));
        }
        words
    };
    let mut hint = String::new();
    for standing in [
        Standing::Waiting,
        Standing::Error,
        Standing::Done,
        Standing::Working,
    ] {
        for program in programs
            .iter()
            .filter(|one| one.standing == standing)
            .take(3)
        {
            hint.push_str(&format!(
                "{}: {}\n",
                cut(program.words(), 60),
                standing.word()
            ));
        }
    }
    hint.push_str("A press lists them.");
    Some((first.standing.sign(), words, first.standing.colour(), hint))
}

/// Go to where a program is. `dispatch` sends the window manager a command.
pub fn go(place: &Place, mut dispatch: impl FnMut(String)) {
    match place {
        Place::Window(window) => dispatch(crate::panel::go_to_window(*window)),
        Place::Pane {
            pane,
            session,
            windows,
        } => {
            // (The window by gevrek, which knows on which workspace it is;
            // the tab in it by beacon.)
            if let Some(window) = windows.first() {
                dispatch(crate::panel::go_to_window_of(*window));
            }
            gevrek_system::beacon::go_to(*pane, session, !windows.is_empty());
        }
        Place::Nowhere => {}
    }
}

/// How soon after a press the next one is of the same round, wherever the
/// keyboard is said to be: the state may not tell of the last one yet.
const AT_ONCE: Duration = Duration::from_secs(1);

/// How long a round goes on from a pane of beacon's: which window that is
/// in is beacon's to know, not whether the person has gone elsewhere.
const FROM_PANE: Duration = Duration::from_secs(120);

/// The way through what waits (`ShellAction::NextWaiting`): each once, and
/// then back to where it began. Over when the person goes elsewhere.
#[derive(Debug, Default)]
pub struct Round {
    /// The window with the keyboard before the first press.
    from: Option<u64>,
    went: Vec<Place>,
    pressed: Option<Instant>,
}

/// What a press does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    To(Place),
    Back(u64),
    /// Nothing waits, and there is nowhere to go back to.
    Nothing,
}

/// The same place, though the windows that show it may be others now.
fn same(one: &Place, other: &Place) -> bool {
    match (one, other) {
        (Place::Pane { pane: one, .. }, Place::Pane { pane: other, .. }) => one == other,
        _ => one == other,
    }
}

impl Round {
    /// The next step, by the window manager's `state` and the `programs`
    /// there are (`all`).
    pub fn next(&mut self, state: &Value, programs: &[Program], now: Instant) -> Step {
        let focused = crate::pins::focused_window(state).map(|(window, _)| window);
        let since = self.pressed.map(|pressed| now.duration_since(pressed));
        let goes_on = match (self.went.last(), since) {
            (Some(_), Some(since)) if since < AT_ONCE => true,
            (Some(Place::Window(window)), _) => focused == Some(*window),
            (Some(_), Some(since)) => since < FROM_PANE,
            _ => false,
        };
        if !goes_on {
            *self = Self {
                from: focused,
                ..Self::default()
            };
        }
        // What says that it waits, and then what only asks for attention.
        let said = programs
            .iter()
            .filter(|program| program.standing == Standing::Waiting)
            .map(|program| program.place.clone());
        let asks = windows(state)
            .filter(|window| window["is_urgent"].as_bool() == Some(true))
            .filter(|window| window["is_border_window"].as_bool() != Some(true))
            .filter_map(|window| window["window_id"].as_u64().map(Place::Window));
        let next = said.chain(asks).find(|place| {
            *place != Place::Nowhere
                && focused.map(Place::Window).as_ref() != Some(place)
                && !self.went.iter().any(|went| same(went, place))
        });
        if let Some(place) = next {
            self.went.push(place.clone());
            self.pressed = Some(now);
            return Step::To(place);
        }
        let (from, went) = (self.from, !self.went.is_empty());
        *self = Self::default();
        match from {
            Some(window)
                if went
                    && focused != from
                    && windows(state).any(|one| one["window_id"].as_u64() == from) =>
            {
                Step::Back(window)
            }
            _ => Step::Nothing,
        }
    }
}

/// Ask beacon what its panes do now, beside the shell, and tell it: for a
/// press while no panel shows the module, when nothing follows beacon.
pub fn ask(tell: impl FnOnce(Vec<Program>) + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("gevrek-waiting".to_string())
        .spawn(move || {
            let state = gevrek_system::beacon::state_now().unwrap_or_default();
            tell(of_beacon(&state, &mut HashMap::new(), Instant::now()));
        });
    if let Err(error) = started {
        log::warn!("beacon is not asked what waits: {error}");
    }
}

/// What runs in a pane, in words.
pub fn words_of(pane: &gevrek_system::beacon::Pane) -> String {
    [&pane.about, &pane.title]
        .into_iter()
        .find(|words| !words.trim().is_empty())
        .cloned()
        .unwrap_or_default()
}

/// The panes of beacon's that run something or wait. `since` keeps since
/// when each is busy.
fn of_beacon(state: &State, since: &mut HashMap<u64, Instant>, now: Instant) -> Vec<Program> {
    since.retain(|id, _| {
        state
            .panes
            .iter()
            .any(|pane| pane.id == *id && pane.status == "busy")
    });
    let mut found = Vec::new();
    for pane in &state.panes {
        let named = words_of(pane);
        let (standing, text) = match pane.status.as_str() {
            "waiting" => (
                Standing::Waiting,
                pane.message
                    .clone()
                    .filter(|message| !message.trim().is_empty())
                    .unwrap_or(named),
            ),
            "busy" => {
                let began = *since.entry(pane.id).or_insert(now);
                if now.duration_since(began) < RUNS {
                    continue;
                }
                (Standing::Working, named)
            }
            _ => continue,
        };
        found.push(Program {
            standing,
            text,
            progress: pane.progress.as_ref().and_then(|progress| progress.percent),
            at: format!("beacon · {}", pane.session),
            place: Place::Pane {
                pane: pane.id,
                session: pane.session.clone(),
                windows: state.windows_of(pane.id).to_vec(),
            },
        });
    }
    found
}

/// Beacon, followed for as long as this lives. Where it does not run it is
/// started again after a while.
pub struct Follow {
    watch: Option<Watch>,
    due: Instant,
    state: State,
}

impl Default for Follow {
    fn default() -> Self {
        Self {
            watch: None,
            due: Instant::now(),
            state: State::default(),
        }
    }
}

impl Follow {
    /// What it told since this was asked, where it told anything. (Asked
    /// often: it only looks at what came in.)
    pub fn look(&mut self) -> Option<&State> {
        let now = Instant::now();
        if self.watch.is_none() && now >= self.due {
            self.watch = Watch::start();
            self.due = now + AGAIN;
        }
        match self.watch.as_ref()?.latest() {
            Ok(Some(state)) => self.state = state,
            Ok(None) => return None,
            Err(_) => {
                self.watch = None;
                self.state = State::default();
            }
        }
        Some(&self.state)
    }
}

/// Beacon's panes, followed for as long as this lives.
pub struct Panes {
    follow: Follow,
    since: HashMap<u64, Instant>,
    said: Vec<Program>,
}

impl Panes {
    pub fn new() -> Self {
        Self {
            follow: Follow::default(),
            since: HashMap::new(),
            said: Vec::new(),
        }
    }

    /// The panes there is something to say of, where that is other than it
    /// was. (Asked often: a command is told of once it ran for a while.)
    pub fn look(&mut self) -> Option<Vec<Program>> {
        let now = Instant::now();
        self.follow.look();
        let found = of_beacon(&self.follow.state, &mut self.since, now);
        (found != self.said).then(|| {
            self.said = found.clone();
            found
        })
    }
}

pub fn size(count: usize) -> egui::Vec2 {
    egui::vec2(360.0, 14.0 + LINE * count.clamp(1, LINES) as f32)
}

/// The list. The line that was pressed, if one was.
pub fn list(ui: &mut egui::Ui, palette: &theme::Palette, programs: &[Program]) -> Option<usize> {
    let mut chosen = None;
    let live = |index: usize| programs[index].place != Place::Nowhere;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            let (on, chose) = crate::panel::menu_keys(ui.ctx(), programs.len(), live, false);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (index, program) in programs.iter().enumerate() {
                        let sense = if live(index) {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        };
                        let room = egui::vec2(ui.available_width(), LINE - 2.0);
                        let (rect, response) = ui.allocate_exact_size(room, sense);
                        let lit = on == Some(index) || (response.hovered() && live(index));
                        if lit {
                            ui.painter()
                                .rect_filled(rect, 6, palette.accent.gamma_multiply(0.18));
                        }
                        if on == Some(index) {
                            response.scroll_to_me(None);
                        }
                        let colour = program.standing.colour().unwrap_or(palette.text);
                        let painter = ui.painter_at(rect);
                        painter.text(
                            rect.left_center() + egui::vec2(18.0, 0.0),
                            egui::Align2::CENTER_CENTER,
                            program.standing.sign(),
                            egui::FontId::proportional(17.0),
                            colour,
                        );
                        let mut right = rect.right() - 8.0;
                        if let Some(progress) = program.progress {
                            let drawn = painter.text(
                                egui::pos2(right, rect.center().y),
                                egui::Align2::RIGHT_CENTER,
                                format!("{progress}%"),
                                egui::FontId::proportional(12.5),
                                palette.muted,
                            );
                            right = drawn.left() - 8.0;
                        }
                        let mut below = program.standing.word().to_string();
                        if !program.text.trim().is_empty() && !program.at.trim().is_empty() {
                            below = format!("{below} · {}", program.at.trim());
                        }
                        let left = rect.left() + 36.0;
                        let lines = [
                            (program.words(), 13.0, palette.text, -8.5),
                            (below.as_str(), 11.5, palette.muted, 8.5),
                        ];
                        for (words, size, colour, down) in lines {
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                words.to_string(),
                                egui::FontId::proportional(size),
                                colour,
                            );
                            job.wrap = egui::text::TextWrapping::truncate_at_width(right - left);
                            let drawn = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            let top = rect.center().y + down - drawn.size().y / 2.0;
                            painter.galley(egui::pos2(left, top), drawn, colour);
                        }
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                live(index),
                                format!("{} {}", program.words(), program.standing.word()),
                            )
                        });
                        if response.clicked() || (chose && on == Some(index)) {
                            chosen = Some(index);
                        }
                    }
                });
        });
    chosen
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn beacon() -> State {
        serde_json::from_value(serde_json::json!({
            "sessions": [{"name": "work", "pids": [70]}, {"name": "away", "pids": []}],
            "panes": [
                {"id": 1, "status": "busy", "title": "cargo test", "session": "work",
                 "progress": {"state": "normal", "percent": 60}},
                {"id": 2, "status": "waiting", "title": "claude", "session": "away",
                 "message": "Allow this command?"},
                {"id": 3, "status": "idle", "title": "pwsh", "session": "work"},
            ]
        }))
        .unwrap()
    }

    fn state() -> Value {
        serde_json::json!({
            "monitors": [{"workspaces": [{"detailed_windows": [
                {"window_id": 9, "title": "Windows Terminal"}]}]}],
            "statuses": [
                {"id": "window:9", "state": "working", "text": "Compiling", "progress": 37, "window_id": 9},
                {"id": "beacon:1", "state": "error", "text": "2 tests failed", "window_id": 8},
                {"id": "x", "state": "something later", "text": "?"},
                {"id": "process:5", "state": "done", "text": "Backup", "progress": null},
            ]
        })
    }

    pub fn some() -> Vec<Program> {
        let start = Instant::now();
        let mut since = HashMap::new();
        of_beacon(&beacon(), &mut since, start);
        all(
            Some(&state()),
            &of_beacon(&beacon(), &mut since, start + RUNS),
        )
    }

    #[test]
    fn a_command_is_told_of_once_it_has_run_for_a_while() {
        let (state, start) = (beacon(), Instant::now());
        let mut since = HashMap::new();
        let first = of_beacon(&state, &mut since, start);
        assert_eq!(first.len(), 1, "what waits is told at once");
        assert_eq!(first[0].text, "Allow this command?");
        assert_eq!(of_beacon(&state, &mut since, start + RUNS).len(), 2);
        // It ended, and another began: counted from there.
        of_beacon(&State::default(), &mut since, start + RUNS);
        assert_eq!(of_beacon(&state, &mut since, start + RUNS).len(), 1);
    }

    #[test]
    fn what_wants_the_person_comes_first_and_a_pane_is_listed_once() {
        let programs = some();
        let said: Vec<_> = programs
            .iter()
            .map(|program| (program.standing, program.words()))
            .collect();
        assert_eq!(
            said,
            [
                (Standing::Waiting, "Allow this command?"),
                (Standing::Error, "2 tests failed"),
                (Standing::Done, "Backup"),
                (Standing::Working, "Compiling"),
            ]
        );
        assert!(
            matches!(&programs[1].place, Place::Pane { pane: 1, windows, .. } if windows == &[70])
        );
        assert_eq!(programs[3].at, "Windows Terminal");
        assert!(all(None, &[]).is_empty());
    }

    #[test]
    fn the_module_says_the_first_and_how_many_more() {
        assert_eq!(face(&[], false), None);
        let programs = some();
        let (_, words, colour, hint) = face(&programs, false).unwrap();
        assert_eq!(words, "Allow this command?  +3");
        assert!(colour.is_some() && hint.contains("Compiling: is working"));
        assert_eq!(face(&programs, true).unwrap().1, "4");
        assert_eq!(face(&programs[3..], false).unwrap().1, "Compiling  37%");
        assert_eq!(cut(&"x".repeat(30), 24).chars().count(), 24);
    }

    #[test]
    fn a_window_is_gone_to_by_its_id() {
        let mut sent = Vec::new();
        go(&Place::Window(9), |command| sent.push(command));
        go(&Place::Nowhere, |command| sent.push(command));
        assert_eq!(sent, [crate::panel::go_to_window(9)]);
        // And what is sent for a pane's window is a command gevrek knows.
        let command = r#"{"command":"focus_window","selector":{"kind":"process_id","value":70}}"#;
        serde_json::from_str::<gevrek_model::command::DispatchCommand>(command).unwrap();
    }

    #[test]
    fn a_key_goes_to_each_that_waits_and_back() {
        // The windows, the one with the keyboard, and those that ask.
        let state = |focused: u64, urgent: &[u64]| {
            let windows: Vec<Value> = [1, 2, 3]
                .iter()
                .map(|id| {
                    serde_json::json!({"window_id": id, "title": id.to_string(),
                        "is_focused": *id == focused, "is_urgent": urgent.contains(id)})
                })
                .collect();
            serde_json::json!({"monitors": [{"is_focused": true, "workspace": {"id": 1},
                "workspaces": [{"id": 1, "detailed_windows": windows}]}]})
        };
        let waits = |place: Place| Program {
            standing: Standing::Waiting,
            text: String::new(),
            progress: None,
            at: String::new(),
            place,
        };
        let pane = Place::Pane {
            pane: 5,
            session: "work".to_string(),
            windows: vec![70],
        };
        let programs = [waits(Place::Window(2)), waits(pane.clone())];
        let mut round = Round::default();
        let mut now = Instant::now();
        let mut press = |state: &Value, programs: &[Program]| {
            now += Duration::from_secs(5);
            round.next(state, programs, now)
        };
        // Each once, though 2 still says that it waits; then back.
        assert_eq!(
            press(&state(1, &[2, 3]), &programs),
            Step::To(Place::Window(2))
        );
        assert_eq!(press(&state(2, &[3]), &programs), Step::To(pane));
        assert_eq!(
            press(&state(9, &[3]), &programs),
            Step::To(Place::Window(3))
        );
        assert_eq!(press(&state(3, &[]), &programs), Step::Back(1));
        // Begun anew; the person goes elsewhere: from there, then.
        assert_eq!(
            press(&state(1, &[]), &programs[..1]),
            Step::To(Place::Window(2))
        );
        assert_eq!(
            press(&state(3, &[]), &programs[..1]),
            Step::To(Place::Window(2))
        );
        assert_eq!(press(&state(2, &[]), &programs[..1]), Step::Back(3));
        // Nothing waits, but where one is already; no window to go back to.
        assert_eq!(press(&state(2, &[]), &programs[..1]), Step::Nothing);
        assert_eq!(press(&state(0, &[3]), &[]), Step::To(Place::Window(3)));
        assert_eq!(press(&state(3, &[]), &[]), Step::Nothing);
    }

    #[test]
    fn a_second_press_does_not_wait_for_the_state() {
        let state = serde_json::json!({"monitors": [{"is_focused": true, "workspace": {"id": 1},
            "workspaces": [{"id": 1, "detailed_windows": [
                {"window_id": 1, "is_focused": true}, {"window_id": 2, "is_urgent": true},
                {"window_id": 3, "is_urgent": true}]}]}]});
        let (mut round, now) = (Round::default(), Instant::now());
        assert_eq!(round.next(&state, &[], now), Step::To(Place::Window(2)));
        assert_eq!(round.next(&state, &[], now), Step::To(Place::Window(3)));
    }

    /// Follow the beacon on the PATH for ten seconds (its daemon may be
    /// another than the user's own: `BEACON_PIPE`), and say what is found.
    #[test]
    #[ignore = "needs beacon, with something running in it"]
    fn beacons_panes_are_followed() {
        let (mut panes, start) = (Panes::new(), Instant::now());
        let mut told = Vec::new();
        while start.elapsed() < Duration::from_secs(10) {
            if let Some(found) = panes.look() {
                println!("{:.1}s {found:?}", start.elapsed().as_secs_f32());
                told.extend(found);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!told.is_empty(), "nothing was told");
    }

    /// Draw the list, to look at:
    ///
    ///     GEVREK_LOOK_OUT=list.png cargo test -p gevrek-shell \
    ///         the_programs_are_drawn_to_be_looked_at -- --ignored
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_programs_are_drawn_to_be_looked_at() {
        let out = std::env::var("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file");
        let programs = some();
        let (width, height) = size(programs.len()).into();
        let mut painter =
            gevrek_ui::picture::Painter::sized((width as u32, height as u32)).unwrap();
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        theme::apply(&context, &palette, &settings);
        let mut pixels = Vec::new();
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                list(ui, &palette, &programs);
            });
        }
        painter.save(&pixels, std::path::Path::new(&out)).unwrap();
    }
}
