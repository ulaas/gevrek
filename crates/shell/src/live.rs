//! A panel's module `custom` whose program keeps running (`live`): every
//! line it writes is what the module shows from then on, and a press is
//! written to it. It is started again when it ends, later each time.

use gevrek_system::helper::Helper;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What a module `custom` shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Said {
    pub text: String,
    /// Red, green and blue; none: the panel's own colour.
    pub colour: Option<[u8; 3]>,
    /// What stands there when the pointer rests on it.
    pub hint: String,
}

impl From<String> for Said {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// A line as a live program writes it: words, or a JSON object with
/// `text`, `colour` (`#rrggbb`) and `hint`. `None`: nothing is to be shown.
fn read(line: &str) -> Option<Said> {
    #[derive(serde::Deserialize)]
    struct Line {
        text: String,
        #[serde(default, alias = "color")]
        colour: String,
        #[serde(default)]
        hint: String,
    }
    let said = match serde_json::from_str::<Line>(line) {
        Ok(line) => Said {
            text: crate::extras::line_of(&line.text)?,
            colour: gevrek_model::theme::accent_colour(&line.colour)
                .map(|(red, green, blue)| [red, green, blue]),
            hint: line.hint.chars().take(400).collect(),
        },
        Err(_) => crate::extras::line_of(line)?.into(),
    };
    Some(said)
}

/// How much of a line is kept.
const LINE_MOST: usize = 4096;

/// Hand on each line, the ends of those that are too long left out, until
/// there are no more.
fn lines(mut from: impl BufRead, mut tell: impl FnMut(&str)) {
    let mut line = Vec::new();
    loop {
        let (used, whole) = match from.fill_buf() {
            Ok([]) | Err(_) => break,
            Ok(some) => {
                let end = some.iter().position(|byte| *byte == b'\n');
                let part = &some[..end.unwrap_or(some.len())];
                let room = LINE_MOST - line.len();
                line.extend_from_slice(&part[..part.len().min(room)]);
                (end.map_or(some.len(), |end| end + 1), end.is_some())
            }
        };
        from.consume(used);
        if whole {
            tell(&String::from_utf8_lossy(&line));
            line.clear();
        }
    }
    // (A last one without an end counts too.)
    if !line.is_empty() {
        tell(&String::from_utf8_lossy(&line));
    }
}

/// What the reader of a program's lines leaves for the panel's thread: the
/// last line only, however many came.
#[derive(Default)]
struct Left {
    said: Option<Option<Said>>,
    ended: bool,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Where presses go, by what each module is kept by (`panel::custom_key`),
/// with the number of the run they are for.
type Presses = HashMap<String, (u64, SyncSender<&'static str>)>;
static PRESSES: LazyLock<Mutex<Presses>> = LazyLock::new(Default::default);

/// A module was pressed: its program is told, where it has one that runs.
/// (`second`: with the other button.)
pub fn press(key: &str, second: bool) {
    if let Some((_, to)) = held(&PRESSES).get(key) {
        // (One that does not read what it is told is told no more.)
        let _ = to.try_send(if second { "second" } else { "press" });
    }
}

struct Run {
    key: String,
    number: u64,
    left: Arc<Mutex<Left>>,
    since: Instant,
    _helper: Helper,
}

impl Run {
    fn start(key: &str, command: &[String]) -> std::io::Result<Self> {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let (program, arguments) = command.split_first().ok_or(std::io::ErrorKind::NotFound)?;
        let mut helper = Helper::start(
            Command::new(program)
                .args(arguments)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null()),
        )?;
        let left = Arc::new(Mutex::new(Left::default()));
        if let Some(output) = helper.child.stdout.take() {
            let left = Arc::clone(&left);
            // (Whoever starts it looks at what it says: woken for it.)
            let looks = std::thread::current();
            std::thread::Builder::new()
                .name("gevrek-live".to_string())
                .spawn(move || {
                    lines(std::io::BufReader::new(output), |line| {
                        held(&left).said = Some(read(line));
                        looks.unpark();
                    });
                    held(&left).ended = true;
                    looks.unpark();
                })?;
        }
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        if let Some(mut input) = helper.child.stdin.take() {
            // (On a thread of its own: a program that does not read holds
            // up nobody.)
            let (tell, told) = std::sync::mpsc::sync_channel::<&str>(8);
            std::thread::Builder::new()
                .name("gevrek-live-press".to_string())
                .spawn(move || {
                    for word in told {
                        if writeln!(input, "{word}")
                            .and_then(|()| input.flush())
                            .is_err()
                        {
                            break;
                        }
                    }
                })?;
            held(&PRESSES).insert(key.to_string(), (number, tell));
        }
        Ok(Self {
            key: key.to_string(),
            number,
            left,
            since: Instant::now(),
            _helper: helper,
        })
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // (Not that of the run that came after this one.)
        let mut presses = held(&PRESSES);
        if presses
            .get(&self.key)
            .is_some_and(|(number, _)| *number == self.number)
        {
            presses.remove(&self.key);
        }
    }
}

/// How long until a program that ended is started again: at first, and at
/// the most. One that ran longer than the most begins anew.
const REST: Duration = Duration::from_secs(2);
const REST_MOST: Duration = Duration::from_secs(300);

/// A live module, for as long as the panel shows it.
pub struct Live {
    key: String,
    command: Vec<String>,
    run: Option<Run>,
    due: Instant,
    rest: Duration,
}

impl Live {
    pub fn new(key: &str, command: &[String]) -> Self {
        Self {
            key: key.to_string(),
            command: command.to_vec(),
            run: None,
            due: Instant::now(),
            rest: REST,
        }
    }

    /// What it says now, where that came since this was asked last.
    /// `Some(None)`: nothing (any more).
    pub fn look(&mut self) -> Option<Option<Said>> {
        let Some(run) = &self.run else {
            if Instant::now() >= self.due {
                match Run::start(&self.key, &self.command) {
                    Ok(run) => self.run = Some(run),
                    Err(error) => {
                        log::warn!(
                            "the panel's program for {} did not start: {error}",
                            self.key
                        );
                        self.wait(Duration::ZERO);
                    }
                }
            }
            return None;
        };
        let (said, ended) = {
            let mut left = held(&run.left);
            (left.said.take(), left.ended)
        };
        if !ended {
            return said;
        }
        let ran = run.since.elapsed();
        self.run = None;
        self.wait(ran);
        log::debug!(
            "the panel's program for {} ended; again in {:?}",
            self.key,
            self.due.saturating_duration_since(Instant::now())
        );
        Some(None)
    }

    fn wait(&mut self, ran: Duration) {
        if ran > REST_MOST {
            self.rest = REST;
        }
        self.due = Instant::now() + self.rest;
        self.rest = (self.rest * 2).min(REST_MOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_words_or_says_its_colour_and_hint() {
        assert_eq!(read(" 3 new "), Some("3 new".to_string().into()));
        assert_eq!(read(""), None);
        let said = read(r##"{"text":"Build\nfailed","colour":"#ff8000","hint":"2 tests"}"##);
        let said = said.expect("said");
        assert_eq!(
            (said.text.as_str(), said.hint.as_str()),
            ("Build", "2 tests")
        );
        assert_eq!(said.colour, Some([255, 128, 0]));
        // A colour that is none is none; nothing to say is nothing; what is
        // no such object is words.
        let plain = read(r#"{"text":"on","color":"reddish"}"#).expect("said");
        assert_eq!(plain.colour, None);
        assert_eq!(read(r#"{"text":""}"#), None);
        assert_eq!(read("{ok}").expect("said").text, "{ok}");
        assert_eq!(read("42").expect("said").text, "42");
    }

    #[test]
    fn a_line_without_an_end_is_not_kept_whole() {
        let long = "x".repeat(LINE_MOST * 3);
        let mut told = Vec::new();
        lines(format!("{long}\nshort\n\nlast").as_bytes(), |line| {
            told.push(line.to_string())
        });
        assert_eq!(told[0].len(), LINE_MOST);
        assert_eq!(told[1..], ["short", "", "last"]);
    }

    /// A program that says it is there, and then each line it is told.
    fn echoes() -> Vec<String> {
        let words: &[&str] = if cfg!(windows) {
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "'ready'; while ($null -ne ($l = [Console]::In.ReadLine())) { \"got $l\" }",
            ]
        } else {
            &["sh", "-c", "echo ready; while read l; do echo got $l; done"]
        };
        words.iter().map(|word| word.to_string()).collect()
    }

    fn until(live: &mut Live, wanted: &str) {
        let begun = Instant::now();
        loop {
            if let Some(Some(said)) = live.look() {
                assert_eq!(said.text, wanted);
                return;
            }
            assert!(begun.elapsed() < Duration::from_secs(30), "no {wanted}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_program_that_runs_on_is_heard_told_of_presses_and_ended() {
        let mut live = Live::new("test/custom", &echoes());
        until(&mut live, "ready");
        press("test/custom", false);
        until(&mut live, "got press");
        press("test/custom", true);
        until(&mut live, "got second");
        let id = live.run.as_ref().expect("it runs")._helper.child.id();
        assert!(gevrek_system::processes::is_running(id));
        drop(live);
        assert!(!gevrek_system::processes::is_running(id));
        assert!(!held(&PRESSES).contains_key("test/custom"));
    }

    #[test]
    fn a_program_that_ends_is_started_again_later_each_time() {
        let mut live = Live::new("test/gone", &["gevrek-no-such-program".to_string()]);
        assert_eq!(live.look(), None);
        assert!(live.run.is_none() && live.due > Instant::now());
        assert_eq!(live.rest, REST * 2);
        for _ in 0..20 {
            live.wait(Duration::ZERO);
        }
        assert_eq!(live.rest, REST_MOST);
        live.wait(REST_MOST * 2);
        assert_eq!(live.rest, REST * 2);
    }
}
