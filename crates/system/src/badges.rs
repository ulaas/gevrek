//! What programs show on their taskbar buttons beside their icons: a
//! count (of new messages, of downloads), how far along a task is, a small
//! picture over the icon, and a wish to be looked at.
//!
//! On Linux a program says it on the session's bus, for its desktop entry
//! (the `com.canonical.Unity.LauncherEntry` signal `Update`, which
//! Firefox, Thunderbird, Telegram and the Electron programs send): what it
//! says is read here ([`of_launcher_entry`]), heard by the shell.
//!
//! On Windows a program tells the taskbar through `ITaskbarList3`, for one
//! of its windows: the system's own code, in the program, finds the first
//! window of the taskbar's class (`Shell_TrayWnd`) and sends to the window
//! that one names as its `TaskbandHWND`. The tray's host (`tray_host`)
//! has such a window in front of the real taskbar's; it names a window of
//! its own, which reads what is sent ([`told_band`]) and passes it on to
//! the real taskbar's. (Seen so on Windows 11: the progress is posted
//! as `WM_USER + 64` with the part done out of 0xFFFE and `+ 65` with the
//! state, the overlay's icon sent as `+ 79` and its words as `+ 85`.)

use crate::icons::Picture;
use std::sync::Arc;

/// How far along a program's task is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// The part done, from 0 to 1; `None` where the program does not know
    /// (it is busy: a band that moves).
    pub part: Option<f32>,
    pub state: ProgressState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressState {
    #[default]
    Going,
    Paused,
    Failed,
}

/// What a program shows on its button: on Linux for its program, on
/// Windows for one of its windows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Badge {
    /// A count (none where the program shows none).
    pub count: Option<i64>,
    pub progress: Option<Progress>,
    /// A small picture over the icon (Windows), and its words.
    pub overlay: Option<Arc<Picture>>,
    pub said: String,
    /// The program wants the person to look (Linux; on Windows that is
    /// the window's, told by the window manager).
    pub urgent: bool,
}

impl Badge {
    /// It shows nothing.
    pub fn is_empty(&self) -> bool {
        self.count.is_none() && self.progress.is_none() && self.overlay.is_none() && !self.urgent
    }

    /// Several badges as one button shows them: the counts added, the
    /// progress of the one furthest behind (a failure, then a pause, comes
    /// first), the first picture, and urgent where any is.
    pub fn joined<'a>(badges: impl IntoIterator<Item = &'a Badge>) -> Badge {
        let mut joined = Badge::default();
        for badge in badges {
            if let Some(count) = badge.count {
                joined.count = Some(joined.count.unwrap_or(0).saturating_add(count));
            }
            if let Some(progress) = badge.progress {
                joined.progress = Some(match joined.progress {
                    None => progress,
                    Some(before) => {
                        let weight = |progress: &Progress| match progress.state {
                            ProgressState::Failed => 0,
                            ProgressState::Paused => 1,
                            ProgressState::Going => 2,
                        };
                        let part = |progress: &Progress| progress.part.unwrap_or(2.0);
                        if (weight(&progress), part(&progress)) < (weight(&before), part(&before)) {
                            progress
                        } else {
                            before
                        }
                    }
                });
            }
            if joined.overlay.is_none() && badge.overlay.is_some() {
                joined.overlay = badge.overlay.clone();
                joined.said = badge.said.clone();
            }
            joined.urgent |= badge.urgent;
        }
        joined
    }
}

/// The desktop entry a launcher entry's address names (`application://
/// org.telegram.desktop.desktop` names `org.telegram.desktop`).
pub fn entry_of_address(address: &str) -> Option<String> {
    let entry = address.strip_prefix("application://")?;
    let entry = entry.strip_suffix(".desktop").unwrap_or(entry);
    (!entry.is_empty()).then(|| entry.to_string())
}

/// What a launcher entry's `Update` says, as a value of each property it
/// names: a property not named keeps what it was (`before`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EntrySaid {
    pub count: Option<i64>,
    pub count_visible: Option<bool>,
    pub progress: Option<f64>,
    pub progress_visible: Option<bool>,
    pub urgent: Option<bool>,
}

/// What a launcher entry shows after an `Update`, from what it showed
/// before (with what it said before that kept: a program may send the
/// count alone, then only that it is to be seen).
pub fn of_launcher_entry(before: &EntryKept, said: &EntrySaid) -> EntryKept {
    EntryKept {
        count: said.count.unwrap_or(before.count),
        count_visible: said.count_visible.unwrap_or(before.count_visible),
        progress: said.progress.unwrap_or(before.progress),
        progress_visible: said.progress_visible.unwrap_or(before.progress_visible),
        urgent: said.urgent.unwrap_or(before.urgent),
    }
}

/// All a launcher entry said, kept.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EntryKept {
    pub count: i64,
    pub count_visible: bool,
    pub progress: f64,
    pub progress_visible: bool,
    pub urgent: bool,
}

impl EntryKept {
    /// What its button shows.
    pub fn badge(&self) -> Badge {
        Badge {
            count: (self.count_visible && self.count > 0).then_some(self.count),
            progress: self.progress_visible.then(|| Progress {
                part: Some(self.progress.clamp(0.0, 1.0) as f32),
                state: ProgressState::Going,
            }),
            urgent: self.urgent,
            ..Badge::default()
        }
    }
}

/// What a message to the taskbar's band is (its number less `WM_USER`).
pub const BAND_PROGRESS_VALUE: u32 = 64;
pub const BAND_PROGRESS_STATE: u32 = 65;
pub const BAND_OVERLAY: u32 = 79;
pub const BAND_OVERLAY_WORDS: u32 = 85;

/// Of the states `ITaskbarList3::SetProgressState` takes.
const NO_PROGRESS: isize = 0;
const INDETERMINATE: isize = 1;
const NORMAL: isize = 2;
const ERROR: isize = 4;
const PAUSED: isize = 8;

/// What a window's progress is after a message to the band (`what`, its
/// number less `WM_USER`, and the value it carries); `None` where the
/// message is not about progress (the progress is as it was).
pub fn told_band(before: Option<Progress>, what: u32, value: isize) -> Option<Option<Progress>> {
    match what {
        BAND_PROGRESS_VALUE => {
            let part = (value.clamp(0, 0xFFFE) as f32) / 0xFFFE as f32;
            // (A value without a state set: the plain going one, as the
            // taskbar does; one that was busy is so no longer.)
            let state = before.map_or(ProgressState::Going, |before| before.state);
            Some(Some(Progress {
                part: Some(part),
                state,
            }))
        }
        BAND_PROGRESS_STATE => Some(match value {
            NO_PROGRESS => None,
            INDETERMINATE => Some(Progress {
                part: None,
                state: ProgressState::Going,
            }),
            NORMAL | ERROR | PAUSED => Some(Progress {
                part: before.and_then(|before| before.part).or(Some(0.0)),
                state: match value {
                    ERROR => ProgressState::Failed,
                    PAUSED => ProgressState::Paused,
                    _ => ProgressState::Going,
                },
            }),
            _ => before,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The messages as Windows 11 sent them for 30 of 100, a third,
    /// paused, failed, busy and none.
    #[test]
    fn what_a_program_tells_the_taskbar_of_its_progress_is_read() {
        let state = told_band(None, BAND_PROGRESS_STATE, 2).unwrap();
        assert_eq!(
            state.map(|progress| progress.state),
            Some(ProgressState::Going)
        );
        let value = told_band(state, BAND_PROGRESS_VALUE, 0x4CCC)
            .unwrap()
            .unwrap();
        assert!((value.part.unwrap() - 0.3).abs() < 0.001);
        let third = told_band(Some(value), BAND_PROGRESS_VALUE, 0x5555)
            .unwrap()
            .unwrap();
        assert!((third.part.unwrap() - 1.0 / 3.0).abs() < 0.001);
        let paused = told_band(Some(third), BAND_PROGRESS_STATE, 8)
            .unwrap()
            .unwrap();
        assert_eq!(paused.state, ProgressState::Paused);
        assert_eq!(paused.part, third.part);
        let failed = told_band(Some(paused), BAND_PROGRESS_STATE, 4)
            .unwrap()
            .unwrap();
        assert_eq!(failed.state, ProgressState::Failed);
        let busy = told_band(Some(failed), BAND_PROGRESS_STATE, 1)
            .unwrap()
            .unwrap();
        assert_eq!(busy.part, None);
        // A value while busy: a part again.
        let again = told_band(Some(busy), BAND_PROGRESS_VALUE, 0xFFFE)
            .unwrap()
            .unwrap();
        assert_eq!(again.part, Some(1.0));
        assert_eq!(told_band(Some(again), BAND_PROGRESS_STATE, 0), Some(None));
        assert_eq!(told_band(Some(again), BAND_OVERLAY, 0), None);
    }

    /// A launcher entry keeps what it said, a property at a time; a count
    /// that is not to be seen, or is nothing, is not shown.
    #[test]
    fn a_launcher_entry_says_its_count_and_progress_a_property_at_a_time() {
        assert_eq!(
            entry_of_address("application://org.telegram.desktop.desktop").as_deref(),
            Some("org.telegram.desktop")
        );
        assert_eq!(
            entry_of_address("application://firefox.desktop").as_deref(),
            Some("firefox")
        );
        assert_eq!(entry_of_address("file:///x"), None);
        let kept = of_launcher_entry(
            &EntryKept::default(),
            &EntrySaid {
                count: Some(3),
                ..Default::default()
            },
        );
        assert_eq!(kept.badge().count, None);
        let kept = of_launcher_entry(
            &kept,
            &EntrySaid {
                count_visible: Some(true),
                progress: Some(1.5),
                progress_visible: Some(true),
                ..Default::default()
            },
        );
        let badge = kept.badge();
        assert_eq!(badge.count, Some(3));
        assert_eq!(badge.progress.and_then(|progress| progress.part), Some(1.0));
        let kept = of_launcher_entry(
            &kept,
            &EntrySaid {
                count: Some(0),
                progress_visible: Some(false),
                urgent: Some(true),
                ..Default::default()
            },
        );
        let badge = kept.badge();
        assert_eq!(
            (badge.count, badge.progress, badge.urgent),
            (None, None, true)
        );
        assert!(!badge.is_empty());
        assert!(EntryKept::default().badge().is_empty());
    }

    /// A program's windows' badges on one button: counts added, the
    /// progress furthest behind (a failure first).
    #[test]
    fn several_badges_on_one_button_are_joined() {
        let going = |part: f32| Badge {
            progress: Some(Progress {
                part: Some(part),
                state: ProgressState::Going,
            }),
            ..Badge::default()
        };
        let counted = |count: i64| Badge {
            count: Some(count),
            ..Badge::default()
        };
        let joined = Badge::joined([&going(0.8), &going(0.2), &counted(2), &counted(5)]);
        assert_eq!(joined.count, Some(7));
        assert_eq!(
            joined.progress.and_then(|progress| progress.part),
            Some(0.2)
        );
        let failed = Badge {
            progress: Some(Progress {
                part: Some(0.9),
                state: ProgressState::Failed,
            }),
            ..Badge::default()
        };
        let joined = Badge::joined([&going(0.1), &failed]);
        assert_eq!(
            joined.progress.map(|progress| progress.state),
            Some(ProgressState::Failed)
        );
        assert!(Badge::joined([]).is_empty());
    }
}
