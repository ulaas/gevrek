//! What the automation graph waits for outside the windows
//! (`gevrek_model::happening`): looked at beside the shell, and told to the
//! window manager. Only what a node of the graph is for is looked at.

use crate::programs;
use gevrek_model::graph::NodeType;
use gevrek_model::happening::{watched_path, Happening};
use gevrek_model::Config;
use gevrek_system::beacon;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    files: BTreeSet<PathBuf>,
    battery: bool,
    /// What beacon's panes do: a command that is over, a program that
    /// waits.
    panes: bool,
    pub notifications: bool,
}

impl Wanted {
    pub fn of(config: &Config) -> Self {
        let mut wanted = Self {
            // (Another machine that shows windows of this one hears of them
            // by way of the window manager.)
            notifications: config.desktop.remote.tells_of_notifications(),
            ..Self::default()
        };
        for node in config.node_graph.nodes.values() {
            match &node.node_type {
                NodeType::OnFileChanged { path } => wanted.files.extend(watched_path(path)),
                NodeType::OnBattery { .. } => wanted.battery = true,
                NodeType::OnCommandFinished { .. } | NodeType::OnProgramWaiting => {
                    wanted.panes = true
                }
                NodeType::OnNotification { .. } => wanted.notifications = true,
                _ => {}
            }
        }
        wanted
    }

    fn needs_a_thread(&self) -> bool {
        !self.files.is_empty() || self.battery || self.panes
    }
}

/// What is looked at now; the thread for it ends with this.
#[derive(Default)]
pub struct Triggers {
    wanted: Wanted,
    stop: Option<(Arc<AtomicBool>, std::thread::Thread)>,
}

impl Drop for Triggers {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

/// The command that tells of it, as it is sent.
fn command(happening: Happening) -> Option<String> {
    let command = gevrek_model::command::DispatchCommand::Happened { what: happening };
    serde_json::to_string(&command).ok()
}

impl Triggers {
    fn stop_thread(&mut self) {
        if let Some((stop, thread)) = self.stop.take() {
            stop.store(true, Ordering::Release);
            thread.unpark();
        }
    }

    /// The configuration is this one now.
    pub fn follow(&mut self, config: &Config, mut tell: impl FnMut(String) + Send + 'static) {
        let wanted = Wanted::of(config);
        if wanted == self.wanted {
            return;
        }
        self.stop_thread();
        self.wanted = wanted.clone();
        if !wanted.needs_a_thread() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&stop);
        let started = std::thread::Builder::new()
            .name("gevrek-triggers".to_string())
            .spawn(move || {
                look(&wanted, &ended, &mut |happening| {
                    log::debug!("for the automation graph: {happening:?}");
                    if let Some(command) = command(happening) {
                        tell(command);
                    }
                })
            });
        match started {
            Ok(thread) => self.stop = Some((stop, thread.thread().clone())),
            Err(error) => log::warn!("nothing looks at what the graph waits for: {error}"),
        }
    }

    /// A notification arrived. The command to send, where a node is for it.
    pub fn notified(&self, app: &str, title: &str, text: &str) -> Option<String> {
        if !self.wanted.notifications {
            return None;
        }
        command(Happening::Notification {
            app: app.to_string(),
            title: title.to_string(),
            text: text.to_string(),
        })
    }
}

fn look(wanted: &Wanted, ended: &AtomicBool, tell: &mut impl FnMut(Happening)) {
    let mut files: Vec<Watched> = wanted.files.iter().map(|path| Watched::new(path)).collect();
    let mut battery = None;
    let mut panes = wanted.panes.then(Panes::default);
    let mut due = Instant::now();
    // (Files and the battery are looked at; beacon tells, and is only
    // started again by the clock.)
    let by_looking = !files.is_empty() || wanted.battery;
    let every = Duration::from_secs(if by_looking { 1 } else { 10 });
    while !ended.load(Ordering::Acquire) {
        if let Some(panes) = &mut panes {
            panes.look().into_iter().for_each(&mut *tell);
        }
        if Instant::now() >= due {
            due = Instant::now() + every;
            for file in &mut files {
                if file.changed(stamp(&file.path)) {
                    tell(Happening::FileChanged {
                        path: file.path.display().to_string(),
                    });
                }
            }
            if wanted.battery {
                if let Some(now) = gevrek_system::status::battery() {
                    drained(&mut battery, now).into_iter().for_each(&mut *tell);
                }
            }
        }
        // (Woken before by what beacon tells, and when the configuration
        // is another. It looked around four times a second.)
        std::thread::park_timeout(due.saturating_duration_since(Instant::now()));
    }
}

/// When a file was written last, and how long it is; nothing where it is
/// not there.
type Stamp = Option<(Option<SystemTime>, u64)>;

fn stamp(path: &Path) -> Stamp {
    let data = std::fs::metadata(path).ok()?;
    Some((data.modified().ok(), data.len()))
}

struct Watched {
    path: PathBuf,
    told: Stamp,
    /// What it was at the last look: told once it stays so, so that a file
    /// that is being written is told of when it is whole.
    seen: Stamp,
}

impl Watched {
    fn new(path: &Path) -> Self {
        let now = stamp(path);
        Self {
            path: path.to_path_buf(),
            told: now,
            seen: now,
        }
    }

    fn changed(&mut self, now: Stamp) -> bool {
        let stays = self.seen == now;
        self.seen = now;
        let changed = stays && self.told != now;
        if changed {
            self.told = now;
        }
        changed
    }
}

/// The battery has less than it had. `before` is what was known of it; on
/// the mains nothing is.
fn drained(before: &mut Option<u8>, now: gevrek_system::status::Battery) -> Option<Happening> {
    if now.charging {
        *before = None;
        return None;
    }
    let was = before.replace(now.percent).unwrap_or(101);
    (now.percent < was).then_some(Happening::Battery {
        percent: now.percent,
        before: was,
    })
}

/// Beacon's panes, as they were at the last look.
#[derive(Default)]
struct Panes {
    follow: programs::Follow,
    /// Beacon's state was read before: what differs from it is news. What
    /// the first one says was so already when this began to look.
    read: bool,
    known: HashMap<u64, Known>,
}

struct Known {
    status: String,
    since: Instant,
    /// What ran, by the words it was told of with while it did.
    ran: String,
}

impl Panes {
    fn look(&mut self) -> Vec<Happening> {
        match self.follow.look() {
            Some(state) => told(&mut self.read, &mut self.known, state, Instant::now()),
            None => Vec::new(),
        }
    }
}

/// What is news in this state; in the first one that is read, nothing.
fn told(
    read: &mut bool,
    known: &mut HashMap<u64, Known>,
    state: &beacon::State,
    now: Instant,
) -> Vec<Happening> {
    let found = news(known, state, now);
    match std::mem::replace(read, true) {
        true => found,
        false => Vec::new(),
    }
}

fn news(known: &mut HashMap<u64, Known>, state: &beacon::State, now: Instant) -> Vec<Happening> {
    known.retain(|id, _| state.panes.iter().any(|pane| pane.id == *id));
    let mut found = Vec::new();
    for pane in &state.panes {
        let words = programs::words_of(pane);
        let before = known.get(&pane.id);
        let id = format!("beacon:{}", pane.id);
        if before.is_some_and(|before| before.status == pane.status) {
            if let Some(before) = known.get_mut(&pane.id).filter(|_| pane.status == "busy") {
                before.ran = words;
            }
            continue;
        }
        if pane.status == "waiting" {
            let message = pane.message.clone().unwrap_or_default();
            found.push(Happening::Waiting {
                text: match message.trim() {
                    "" => words.clone(),
                    message => message.to_string(),
                },
                place: pane.session.clone(),
                id: id.clone(),
            });
        }
        // (As in the panel: what was over before anybody could read of it
        // is no news.)
        let ran = before.filter(|before| {
            pane.status == "idle"
                && before.status != "idle"
                && now.duration_since(before.since) >= programs::RUNS
        });
        if let Some(before) = ran {
            found.push(Happening::CommandFinished {
                text: before.ran.clone(),
                place: pane.session.clone(),
                failed: pane.exit.is_some_and(|code| code != 0),
                id,
            });
        }
        // (A program that waited and works on is the same one still.)
        let goes_on = before.filter(|before| before.status != "idle" && pane.status != "idle");
        let since = goes_on.map_or(now, |before| before.since);
        known.insert(
            pane.id,
            Known {
                status: pane.status.clone(),
                since,
                ran: words,
            },
        );
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use gevrek_system::status::Battery;

    #[test]
    fn only_what_the_graph_has_a_node_for_is_looked_at() {
        let mut config = Config::new();
        config.node_graph = gevrek_model::graph::NodeGraph::new();
        let mut other = config.clone();
        assert_eq!(Wanted::of(&config), Wanted::default());
        let (tell, told) = std::sync::mpsc::channel();
        let file = std::env::temp_dir().join(format!("gevrek-trigger-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let at = |path: &Path| NodeType::OnFileChanged {
            path: path.display().to_string(),
        };
        config.node_graph.add_node(at(&file), [0.0, 0.0]);
        config
            .node_graph
            .add_node(at(Path::new("nowhere in particular")), [0.0, 0.0]);
        let mut triggers = Triggers::default();
        assert!(triggers.notified("a", "b", "c").is_none());
        triggers.follow(&config, move |command| drop(tell.send(command)));
        assert_eq!(triggers.wanted.files.len(), 1);
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(&file, "new").unwrap();
        let said = told.recv_timeout(Duration::from_secs(10)).expect("told");
        let said: serde_json::Value = serde_json::from_str(&said).unwrap();
        assert_eq!(said["command"], "happened");
        assert_eq!(said["what"]["kind"], "file_changed");
        assert_eq!(said["what"]["path"], file.display().to_string());
        std::fs::remove_file(&file).unwrap();
        // The thread, and what it tells by, end with the last such node.
        let words = NodeType::OnNotification {
            app: String::new(),
            text: String::new(),
        };
        other.node_graph.add_node(words, [0.0, 0.0]);
        triggers.follow(&other, |_| {});
        assert!(triggers.stop.is_none());
        assert!(triggers
            .notified("a", "b", "c")
            .unwrap()
            .contains("notification"));
        while told.recv_timeout(Duration::from_secs(5)).is_ok() {}

        // Another machine hears of them, where it may.
        other.node_graph = gevrek_model::graph::NodeGraph::new();
        assert!(!Wanted::of(&other).notifications);
        (other.desktop.remote.enabled, other.desktop.remote.windows) = (true, true);
        assert!(Wanted::of(&other).notifications);
        other.desktop.remote.notifications = false;
        assert!(!Wanted::of(&other).notifications);
    }

    #[test]
    fn a_file_is_told_of_once_it_is_whole() {
        let mut file = Watched {
            path: PathBuf::new(),
            told: None,
            seen: None,
        };
        let of = |length| Some((None, length));
        assert!(!file.changed(None));
        assert!(!file.changed(of(1)));
        assert!(!file.changed(of(2)), "it grows");
        assert!(file.changed(of(2)));
        assert!(!file.changed(of(2)));
        // (Gone and back at once: an editor that writes a new one.)
        assert!(!file.changed(None));
        assert!(!file.changed(of(2)));
        assert!(!file.changed(None));
        assert!(file.changed(None));
    }

    #[test]
    fn the_battery_is_told_of_as_it_gets_less() {
        let mut before = None;
        let mut at = |percent, charging| {
            drained(&mut before, Battery { percent, charging }).map(|what| match what {
                Happening::Battery { percent, before } => (before, percent),
                other => panic!("{other:?}"),
            })
        };
        assert_eq!(at(80, true), None);
        assert_eq!(at(80, false), Some((101, 80)));
        assert_eq!(at(80, false), None);
        assert_eq!(at(79, false), Some((80, 79)));
        assert_eq!(at(79, true), None);
        assert_eq!(at(81, false), Some((101, 81)));
    }

    #[test]
    fn a_command_that_ran_a_while_is_told_of_when_it_is_over() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let state = |status: &str, title: &str, exit| beacon::State {
            panes: vec![beacon::Pane {
                id: 3,
                status: status.to_string(),
                title: title.to_string(),
                session: "work".to_string(),
                exit,
                ..Default::default()
            }],
            ..Default::default()
        };
        // A program that waited already when this began to look is no news;
        // one that waits again is.
        let (mut read, mut before) = (false, HashMap::new());
        let mut first = |status: &str, now| {
            told(&mut read, &mut before, &state(status, "vim", None), now).len()
        };
        assert_eq!(first("waiting", at(0)), 0);
        assert_eq!(first("busy", at(1)), 0);
        assert_eq!(first("waiting", at(2)), 1);

        let mut known = HashMap::new();
        let mut then = |state: beacon::State, now| news(&mut known, &state, now);
        assert!(then(state("idle", "pwsh", Some(1)), at(0)).is_empty());
        assert!(then(state("busy", "ls", None), at(1)).is_empty());
        assert!(
            then(state("idle", "pwsh", Some(0)), at(2)).is_empty(),
            "short"
        );
        assert!(then(state("busy", "pwsh", None), at(3)).is_empty());
        assert!(then(state("busy", "cargo test", None), at(4)).is_empty());
        let waits = then(state("waiting", "cargo test", None), at(5));
        assert!(matches!(&waits[..], [Happening::Waiting { place, .. }] if place == "work"));
        assert!(then(state("busy", "cargo test", None), at(6)).is_empty());
        let over = then(state("idle", "pwsh", Some(101)), at(7));
        assert_eq!(
            over,
            [Happening::CommandFinished {
                text: "cargo test".to_string(),
                place: "work".to_string(),
                failed: true,
                id: "beacon:3".to_string(),
            }]
        );
        assert!(then(state("idle", "pwsh", Some(101)), at(8)).is_empty());
    }
}
