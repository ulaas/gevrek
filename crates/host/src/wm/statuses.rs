//! What programs say they are doing (`gevrek status`,
//! `DispatchCommand::ProgramStatus`): kept here for as long as it is so,
//! and published with the rest of the state.
//!
//! A status is of the window its program runs in, where one is found, and
//! goes with it. One that says how something ended (done, or an error) is
//! news until it was seen: it goes when its window is given the keyboard
//! again, and without a window after [`KEPT`].

use gevrek_engine::overlay_data::{MonitorData, ProgramStatusData};
use gevrek_model::command::ProgramState;
use gevrek_model::happening::Happening;
use gevrek_model::ids::WindowId;
use std::time::{Duration, SystemTime};

/// How long the end of a program that has no window is told of.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// What a status' words are cut off at, in letters.
const TEXT_MOST: usize = 120;

/// A window, as far as a status is concerned with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub id: WindowId,
    pub pid: Option<u32>,
    pub focused: bool,
}

/// What a program said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub state: ProgramState,
    pub text: String,
    pub progress: Option<u8>,
    pub id: String,
    pub window: Option<u64>,
    pub processes: Vec<u32>,
}

/// What a status is for the automation graph: a program waits, or is done.
pub fn happening(status: &ProgramStatusData) -> Option<Happening> {
    let (text, id) = (status.text.clone(), status.id.clone());
    let place = String::new();
    match status.state {
        ProgramState::Waiting => Some(Happening::Waiting { text, place, id }),
        ProgramState::Done | ProgramState::Error => Some(Happening::CommandFinished {
            text,
            place,
            failed: status.state == ProgramState::Error,
            id,
        }),
        _ => None,
    }
}

struct Kept {
    status: ProgramStatusData,
    /// Its window had the keyboard when it was last looked at.
    focused: bool,
}

#[derive(Default)]
pub struct Statuses {
    kept: Vec<Kept>,
}

/// The window whose program `processes` run in, the nearest first. Of
/// several windows of one process (Windows Terminal has all of its windows
/// in one) it is the one with the keyboard, or none: a guess would put the
/// status on a window it is not of.
fn window_of(processes: &[u32], windows: &[Seen]) -> Option<WindowId> {
    let of = |pid: u32| windows.iter().filter(move |window| window.pid == Some(pid));
    let pid = *processes.iter().find(|pid| of(**pid).next().is_some())?;
    let mut its = of(pid);
    match (its.next(), its.next()) {
        (Some(only), None) => Some(only.id),
        _ => of(pid)
            .find(|window| window.focused)
            .map(|window| window.id),
    }
}

/// Words as they are shown: one line, with nothing in it that cannot be
/// drawn, and not longer than there is room for.
fn line(text: &str) -> String {
    let plain: String = text
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    plain.trim().chars().take(TEXT_MOST).collect()
}

impl Statuses {
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub fn list(&self) -> Vec<ProgramStatusData> {
        self.kept.iter().map(|kept| kept.status.clone()).collect()
    }

    /// A program said something: the status as it is now, or `None` where
    /// that changes nothing.
    pub fn say(
        &mut self,
        said: Said,
        windows: &[Seen],
        now: SystemTime,
    ) -> anyhow::Result<Option<ProgramStatusData>> {
        let window = match said.window {
            Some(id) => Some(
                windows
                    .iter()
                    .find(|window| window.id.0 as u64 == id)
                    .ok_or_else(|| anyhow::anyhow!("There is no window {id}"))?
                    .id,
            ),
            None => window_of(&said.processes, windows),
        };
        let id = match (line(&said.id), window, said.processes.last()) {
            (name, _, _) if !name.is_empty() => name,
            (_, Some(window), _) => format!("window:{}", window.0 as u64),
            // (The outermost: what is nearest is often a script that is
            // over as soon as it has said this.)
            (_, None, Some(process)) => format!("process:{process}"),
            (_, None, None) => "program".to_string(),
        };
        let at = self.kept.iter().position(|kept| kept.status.id == id);
        if said.state == ProgramState::Clear {
            return Ok(at.map(|at| cleared(self.kept.remove(at).status)));
        }
        let before = at.map(|at| &self.kept[at].status);
        let status = ProgramStatusData {
            id,
            state: said.state,
            text: line(&said.text),
            progress: said.progress.map(|progress| progress.min(100)),
            window,
            since: before
                .filter(|before| before.state == said.state)
                .map_or(now, |before| before.since),
        };
        if before == Some(&status) {
            return Ok(None);
        }
        let kept = Kept {
            focused: windows
                .iter()
                .any(|seen| Some(seen.id) == window && seen.focused),
            status: status.clone(),
        };
        match at {
            Some(at) => self.kept[at] = kept,
            None => self.kept.push(kept),
        }
        Ok(Some(status))
    }

    /// Let go of what is over, by the windows as they are now. `exists`
    /// says of a window that is not among them whether it is still there.
    /// What went, each as cleared.
    pub fn tidy(
        &mut self,
        windows: &[Seen],
        exists: impl Fn(WindowId) -> bool,
        now: SystemTime,
    ) -> Vec<ProgramStatusData> {
        let mut gone = Vec::new();
        self.kept.retain_mut(|kept| {
            let ended = matches!(kept.status.state, ProgramState::Done | ProgramState::Error);
            let over = match kept.status.window {
                Some(id) => {
                    let seen = windows.iter().find(|window| window.id == id);
                    let focused = seen.is_some_and(|window| window.focused);
                    let came_back = focused && !kept.focused;
                    kept.focused = focused;
                    (seen.is_none() && !exists(id)) || (ended && came_back)
                }
                None => {
                    ended
                        && now
                            .duration_since(kept.status.since)
                            .is_ok_and(|age| age >= KEPT)
                }
            };
            if over {
                gone.push(cleared(kept.status.clone()));
            }
            !over
        });
        gone
    }

    /// Have the windows of programs that wait ask for attention, but for
    /// the one with the keyboard: it has it.
    pub fn mark(&self, monitors: &mut [MonitorData], active: Option<WindowId>) {
        let waits = |id: WindowId| {
            self.kept.iter().any(|kept| {
                kept.status.window == Some(id) && kept.status.state == ProgramState::Waiting
            })
        };
        for monitor in monitors {
            for workspace in
                std::iter::once(&mut monitor.workspace).chain(monitor.workspaces.iter_mut())
            {
                for window in &mut workspace.detailed_windows {
                    window.is_urgent |= active != Some(window.handle) && waits(window.handle);
                }
            }
        }
    }
}

fn cleared(status: ProgramStatusData) -> ProgramStatusData {
    ProgramStatusData {
        state: ProgramState::Clear,
        ..status
    }
}

/// What subscribers are told of a status (`status.changed`).
pub fn fields(status: &ProgramStatusData) -> Vec<(String, String)> {
    let mut fields = vec![
        ("id".to_string(), status.id.clone()),
        ("state".to_string(), status.state.word().to_string()),
        ("text".to_string(), status.text.clone()),
    ];
    if let Some(progress) = status.progress {
        fields.push(("progress".to_string(), progress.to_string()));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [Seen; 4] = [
        seen(1, 100, false),
        seen(2, 200, true),
        seen(3, 300, false),
        seen(4, 300, false),
    ];

    const fn seen(id: isize, pid: u32, focused: bool) -> Seen {
        Seen {
            id: WindowId(id as _),
            pid: Some(pid),
            focused,
        }
    }

    fn said(state: ProgramState, processes: &[u32]) -> Said {
        Said {
            state,
            text: String::new(),
            progress: None,
            id: String::new(),
            window: None,
            processes: processes.to_vec(),
        }
    }

    #[test]
    fn a_status_is_of_the_nearest_process_with_a_window() {
        assert_eq!(window_of(&[7, 100, 200], &SCREEN), Some(WindowId(1)));
        assert_eq!(window_of(&[7, 8], &SCREEN), None);
        // Two windows of one process: not guessed at.
        assert_eq!(window_of(&[7, 300, 200], &SCREEN), None);
        let mut screen = SCREEN;
        screen[3].focused = true;
        assert_eq!(window_of(&[7, 300], &screen), Some(WindowId(4)));
    }

    #[test]
    fn a_window_has_one_status_unless_they_are_named() {
        let (mut statuses, now) = (Statuses::default(), SystemTime::now());
        let mut say = |said: Said| statuses.say(said, &SCREEN, now).unwrap();
        assert!(say(said(ProgramState::Working, &[7, 100])).is_some());
        // Another script in the same window; and the same said again.
        assert!(say(said(ProgramState::Waiting, &[8, 100])).is_some());
        assert!(say(said(ProgramState::Waiting, &[9, 100])).is_none());
        let named = Said {
            id: "tests".to_string(),
            text: " two\nlines ".to_string(),
            progress: Some(250),
            ..said(ProgramState::Working, &[8, 100])
        };
        let status = say(named).unwrap();
        assert_eq!(
            (status.text.as_str(), status.progress),
            ("two lines", Some(100))
        );
        assert_eq!(
            say(said(ProgramState::Clear, &[100])).unwrap().state,
            ProgramState::Clear
        );
        assert!(say(said(ProgramState::Clear, &[100])).is_none());
        assert_eq!(statuses.list(), [status]);
        let nowhere = Said {
            window: Some(77),
            ..said(ProgramState::Working, &[])
        };
        assert!(statuses.say(nowhere, &SCREEN, now).is_err());
    }

    #[test]
    fn an_end_is_told_until_it_was_seen() {
        let (mut statuses, now) = (Statuses::default(), SystemTime::now());
        // Said in the window with the keyboard: seen once it is come back to.
        statuses
            .say(said(ProgramState::Done, &[200]), &SCREEN, now)
            .unwrap();
        statuses
            .say(said(ProgramState::Working, &[100]), &SCREEN, now)
            .unwrap();
        assert!(statuses.tidy(&SCREEN, |_| true, now).is_empty());
        let mut elsewhere = SCREEN;
        (elsewhere[0].focused, elsewhere[1].focused) = (true, false);
        assert!(statuses.tidy(&elsewhere, |_| true, now).is_empty());
        let gone = statuses.tidy(&SCREEN, |_| true, now);
        assert_eq!((gone.len(), gone[0].window), (1, Some(WindowId(2))));
        // What still works stays, until its window goes.
        assert_eq!(statuses.list().len(), 1);
        assert!(statuses.tidy(&SCREEN[1..], |_| true, now).is_empty());
        assert_eq!(statuses.tidy(&SCREEN[1..], |_| false, now).len(), 1);
        assert!(statuses.is_empty());
    }

    #[test]
    fn the_end_of_a_program_without_a_window_is_told_for_a_while() {
        let (mut statuses, now) = (Statuses::default(), SystemTime::now());
        statuses
            .say(said(ProgramState::Error, &[7]), &SCREEN, now)
            .unwrap();
        statuses
            .say(said(ProgramState::Waiting, &[8]), &SCREEN, now)
            .unwrap();
        assert!(statuses.tidy(&SCREEN, |_| true, now + KEPT / 2).is_empty());
        assert_eq!(statuses.tidy(&SCREEN, |_| true, now + KEPT).len(), 1);
        assert_eq!(statuses.list()[0].state, ProgramState::Waiting);
    }
}
