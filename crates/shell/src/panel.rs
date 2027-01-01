//! The panel: the bar at an edge of each display.
//!
//! What it shows comes from the window manager: the workspaces of the
//! display (a click shows one), the layout, the title of the focused
//! window, and the time. How it looks is `desktop.shell.panel` of the
//! configuration, as it was for the bar this replaces.
//!
//! Everything here is the same on every system: what a display's part of
//! the window manager's state means for its panel, which of the window
//! manager's events change that, and the drawing of the modules. What
//! differs is who keeps the panel's room free, and that is with the
//! program's half for each system: on Linux the surface asks the
//! compositor for its room; on Windows the window manager keeps the room
//! and says where it is, and the surface is put there.

use gevrek_model::settings::{
    PanelAlign, PanelEdge, PanelFit, PanelModule, PanelProfile, PanelStyle, RunningPlace,
    TaskGrouping, TaskPress,
};
use gevrek_ui::brand_icons::BrandIcon;
use gevrek_ui::theme::{self, icons};
use serde_json::Value;

mod carried_out;
mod dates;
mod hints;
mod menus;
mod modules;
mod seen;
mod signs;
mod task_menus;
mod task_pictures;
mod taskbar;
mod where_it_is;

pub use carried_out::*;
pub use dates::*;
pub use hints::*;
pub use menus::*;
use modules::*;
pub use seen::*;
pub use signs::*;
pub use task_menus::*;
pub use task_pictures::*;
pub use taskbar::*;
pub use where_it_is::*;

/// What a panel is drawn from.
pub struct Shown<'a> {
    pub bar: &'a PanelProfile,
    /// The shell's shadow, for a panel that casts it (none: no shadow).
    pub shadow: Option<&'a gevrek_model::settings::ShellShadow>,
    /// Programs' icons in one colour, where it says (`desktop.shell.icon_tint`).
    pub icon_tint: Option<&'a gevrek_model::settings::IconTint>,
    pub view: &'a View,
    /// The colour of what is active where the panel has none of its own:
    /// the colour around the focused window.
    pub accent: egui::Color32,
    /// Notifications are kept from showing ("do not disturb").
    pub quiet: bool,
    /// How many notices the window manager has; their mark is there for
    /// as long as there are any, whatever stands on the panel.
    pub notices: usize,
    /// The keys' mode when it is not the usual one, else nothing.
    pub mode: &'a str,
    /// A film of a display is being taken.
    pub recording: bool,
    /// The mark while the microphone, the camera or the screen is in use,
    /// where it is shown (`desktop.shell.privacy`); it says the screen's
    /// sharing then, which has no mark of its own.
    pub privacy: Option<&'a gevrek_model::settings::PrivacyMark>,
    /// A display or a window is being shared with an application.
    pub sharing: bool,
    /// The display, to tell one panel's memory from another's.
    pub output: &'a str,
    /// The icons of programs that run in the background (the tray).
    pub tray: &'a [crate::tray::Item],
    /// The sound, the battery and the network, as far as they are known.
    pub system: &'a SystemView,
    /// The keyboard layout in use, where the window manager tells it.
    pub keyboard: Option<&'a KeyboardLayout>,
    /// What the later modules show (the machine's load, what is playing,
    /// the panel's own words), as far as it is known.
    pub extras: &'a Extras,
    /// How far the panel has slid out of sight: 0 in its place, 1 all
    /// the way out towards its edge of the display.
    pub slide: f32,
    /// What stands on the panel is being put in other places: each
    /// module is a piece to take and put down, and none does what it
    /// does otherwise.
    pub editing: bool,
    /// The programs pinned to this panel's taskbar (its list's), in
    /// their order.
    pub pins: &'a [Pinned],
    /// Where the taskbar's buttons were put down (by the programs'
    /// keys, see [`Slot::program`]): the order the shell keeps.
    pub order: &'a [String],
    /// The list of pins is locked: nothing is dragged to another place
    /// among them, off the panel or onto it.
    pub pins_locked: bool,
    /// Something another program drags is over the panel, here: where it
    /// would be pinned is shown (and said, [`Asked::pin_drop`]).
    pub drop_over: Option<egui::Pos2>,
    /// The keys of the command that goes to the taskbar's buttons by
    /// their numbers are held: the numbers are shown.
    pub numbers: bool,
    /// The taskbar has the keyboard: the arrows go from button to button,
    /// Enter presses one, Escape gives the keyboard back.
    pub keys: bool,
    /// What the taskbar's buttons show besides their windows: counts,
    /// progress, the programs that play.
    pub lively: &'a Lively,
}

/// What programs show on their taskbar buttons, and the programs that
/// play sound, as the shell heard them.
#[derive(Debug, Clone, Default)]
pub struct Lively {
    /// By the window (Windows: what a program told the taskbar of it).
    pub windows: std::collections::HashMap<u64, gevrek_system::badges::Badge>,
    /// By the program's desktop entry (Linux: its launcher entry).
    pub programs: std::collections::HashMap<String, gevrek_system::badges::Badge>,
    /// The programs that play now.
    pub sounds: Vec<Sound>,
}

/// A program that plays now: the sound server's number for what it plays,
/// its program's file, and whether it is muted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sound {
    pub id: u32,
    pub program: String,
    pub muted: bool,
}

impl Sound {
    /// The programs that play, of the sound server's list.
    pub fn of(streams: &[gevrek_system::sound::Stream]) -> Vec<Sound> {
        streams
            .iter()
            .filter(|stream| !stream.program.is_empty())
            .map(|stream| Sound {
                id: stream.id,
                program: stream.program.clone(),
                muted: stream.level.muted,
            })
            .collect()
    }
}

/// A program's desktop entry as its launcher entry names it (no
/// `.desktop`, small letters).
fn entry_key(id: &str) -> String {
    id.strip_suffix(".desktop").unwrap_or(id).to_lowercase()
}

/// What a button of the taskbar shows besides its windows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extra {
    pub badge: gevrek_system::badges::Badge,
    /// A window of it, or its program, asks for attention.
    pub urgent: bool,
    /// What its program plays (the sound server's numbers), and whether
    /// all of it is muted.
    pub sounds: Vec<u32>,
    pub muted: bool,
}

impl Extra {
    /// What a button with these windows, of the program `program` (a
    /// pin's key or an installed program's id), shows.
    pub fn of(lively: &Lively, program: Option<&str>, windows: &[&Task]) -> Extra {
        let mut badges: Vec<&gevrek_system::badges::Badge> = windows
            .iter()
            .filter_map(|task| lively.windows.get(&task.id))
            .collect();
        let mut keys: Vec<String> = windows
            .iter()
            .filter(|task| !task.app.is_empty())
            .map(|task| entry_key(&task.app))
            .collect();
        keys.extend(program.map(entry_key));
        keys.sort();
        keys.dedup();
        badges.extend(keys.iter().filter_map(|key| lively.programs.get(key)));
        let badge = gevrek_system::badges::Badge::joined(badges);
        let files: Vec<String> = windows
            .iter()
            .map(|task| gevrek_system::recent::file_name(&task.facts.exe))
            .filter(|file| !file.is_empty())
            .collect();
        let playing: Vec<&Sound> = lively
            .sounds
            .iter()
            .filter(|sound| files.contains(&gevrek_system::recent::file_name(&sound.program)))
            .collect();
        Extra {
            urgent: badge.urgent || windows.iter().any(|task| task.urgent),
            sounds: playing.iter().map(|sound| sound.id).collect(),
            muted: !playing.is_empty() && playing.iter().all(|sound| sound.muted),
            badge,
        }
    }

    /// What it says, after a button's name (for the hint, and for one
    /// who does not see the marks).
    pub fn words(&self) -> String {
        use gevrek_system::badges::ProgressState;
        let mut said = Vec::new();
        if let Some(count) = self.badge.count {
            said.push(format!("{count} new"));
        }
        if let Some(progress) = self.badge.progress {
            let part = progress
                .part
                .map(|part| format!("{}%", (part * 100.0).round() as i32));
            said.push(match (progress.state, part) {
                (ProgressState::Failed, _) => "stopped with an error".to_string(),
                (ProgressState::Paused, Some(part)) => format!("paused at {part}"),
                (ProgressState::Paused, None) => "paused".to_string(),
                (ProgressState::Going, Some(part)) => format!("{part} done"),
                (ProgressState::Going, None) => "busy".to_string(),
            });
        }
        if !self.badge.said.trim().is_empty() {
            said.push(self.badge.said.trim().to_string());
        }
        if self.urgent {
            said.push("asks for attention".to_string());
        }
        if !self.sounds.is_empty() {
            said.push(if self.muted { "muted" } else { "playing sound" }.to_string());
        }
        if said.is_empty() {
            String::new()
        } else {
            format!(" ({})", said.join(", "))
        }
    }
}

/// A button of the taskbar as its number names it (from 1, pinned
/// programs and the others alike; not the lines).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbered {
    /// Its pin's key, or the id of the installed program its windows are.
    pub program: Option<String>,
    /// It is a pin (else a program that runs).
    pub pinned: bool,
    /// Its windows, in their order.
    pub windows: Vec<u64>,
    /// The one it shows, and the one with the keyboard among them.
    pub chosen: Option<u64>,
    pub has_keys: Option<u64>,
}

/// What the command that goes to a button by its number does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activation {
    /// To this window.
    Go(u64),
    /// Start this program (a pin's key, or an installed program's id).
    Start(String),
}

/// The `index`-th (from 1) of the taskbar's buttons, as the command that
/// goes to it does it: a program that does not run is started; one that
/// runs has its window shown, or, where it has the keyboard already, the
/// next of its windows; `another`: another window of it is started. None
/// where there is no such button, or nothing to do.
pub fn activated(numbered: &[Numbered], index: usize, another: bool) -> Option<Activation> {
    let button = numbered.get(index.checked_sub(1)?)?;
    if another || button.windows.is_empty() {
        return button.program.clone().map(Activation::Start);
    }
    match button.has_keys {
        Some(in_use) => {
            let at = button.windows.iter().position(|window| *window == in_use)?;
            let next = button.windows[(at + 1) % button.windows.len()];
            (next != in_use).then_some(Activation::Go(next))
        }
        None => button
            .chosen
            .or(button.windows.first().copied())
            .map(Activation::Go),
    }
}

/// Where among the pins of a taskbar something is put: in front of a pin
/// (by its key), or after the last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PinPlace {
    pub before: Option<String>,
}

/// What a panel's later modules show. Each is `None` where there is
/// nothing to say: its module then shows nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Extras {
    /// How busy the machine is.
    pub load: Option<gevrek_system::status::Load>,
    /// How busy its graphics card is.
    pub gpu: Option<gevrek_system::gpu::Gpu>,
    /// What is playing, in one line, and whether it plays now.
    pub playing: Option<(String, bool)>,
    /// What this panel's programs wrote (its `custom` and its copies),
    /// by the module's name, where it has one and it wrote something.
    pub custom: std::collections::BTreeMap<String, crate::live::Said>,
    /// How many windows of other machines are shown here.
    pub remote: usize,
    /// What programs are doing, the ones that want the person first.
    pub programs: Vec<crate::programs::Program>,
}

/// What the module of what is playing asks of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAsk {
    PlayPause,
    Next,
    /// (From the menu of a program's button.)
    Previous,
}

/// What the panel shows of the machine. Each is `None` where there is
/// nothing to say (no sound server, no battery, nobody to ask about the
/// network): its module then shows nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SystemView {
    /// How loud, in percent of full, and whether it is muted.
    pub volume: Option<(u32, bool)>,
    pub battery: Option<gevrek_system::status::Battery>,
    pub network: Option<gevrek_system::status::Network>,
    /// How bright the machine's own display is, in percent of the most.
    pub brightness: Option<u32>,
    /// The programs that use the microphone, the camera, the screen now.
    pub privacy: gevrek_system::privacy::InUse,
}

impl SystemView {
    /// What there is to say now.
    pub fn read() -> Self {
        Self::read_with(None)
    }

    /// What there is to say now; the network as `kept` has it where one
    /// is given (asking for it costs the start of a program on Linux, so
    /// whoever asks often asks for it only when it may be another).
    pub fn read_with(kept: Option<&SystemView>) -> Self {
        Self {
            volume: gevrek_system::sound::level(gevrek_system::sound::Device::Speaker)
                .map(|level| (level.percent, level.muted)),
            battery: gevrek_system::status::battery(),
            network: match kept {
                Some(kept) => kept.network.clone(),
                None => gevrek_system::status::network(),
            },
            brightness: gevrek_system::brightness::read().map(|now| now.percent()),
            privacy: gevrek_system::privacy::in_use(),
        }
    }
}

/// What the sound's module asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundAsk {
    /// Louder (or quieter) by so many percent of full.
    Step(i32),
    Mute,
}

/// The brand's sign for the sound, where it has one for how it is (it
/// has none for "muted" and "no sound": those stay the icon font's).
fn sound_sign(percent: u32, muted: bool) -> Option<gevrek_ui::brand_icons::BrandIcon> {
    (!muted && percent > 0).then_some(gevrek_ui::brand_icons::BrandIcon::Volume)
}

pub fn sound_icon(percent: u32, muted: bool) -> &'static str {
    match (muted, percent) {
        (true, _) => icons::SPEAKER_X,
        (_, 0) => icons::SPEAKER_NONE,
        (_, 1..=49) => icons::SPEAKER_LOW,
        _ => icons::SPEAKER_HIGH,
    }
}

/// The sign for how full the battery is.
pub fn battery_icon(battery: gevrek_system::status::Battery) -> &'static str {
    match (battery.charging, battery.percent) {
        (true, _) => icons::BATTERY_CHARGING,
        (_, 0..=9) => icons::BATTERY_EMPTY,
        (_, 10..=34) => icons::BATTERY_LOW,
        (_, 35..=64) => icons::BATTERY_MEDIUM,
        (_, 65..=89) => icons::BATTERY_HIGH,
        _ => icons::BATTERY_FULL,
    }
}

/// What a frame of a panel asks its program to do.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Asked {
    /// Show this workspace (its place among the tabs).
    pub show: Option<usize>,
    /// Go to this window (a button of the taskbar).
    pub go: Option<u64>,
    /// The other button was pressed on a window of the taskbar: the
    /// menu of what can be done with it, next to this rectangle.
    pub task_actions: Option<(egui::Rect, TaskTarget)>,
    /// A button of the taskbar that stands for several windows was
    /// pressed (the windows of one program, or those there is no room
    /// for): list these next to this rectangle.
    pub task_menu: Option<(egui::Rect, Vec<u64>)>,
    /// Give this workspace (its place among the tabs) another name: its
    /// tab was right-clicked.
    pub rename: Option<usize>,
    /// The taskbar's own button was pressed: show the windows of every
    /// workspace (true), or of the shown one only.
    pub all_tasks: Option<bool>,
    /// The layout was pressed: open, or put away, the menu of layouts
    /// next to this rectangle.
    pub layout_menu: Option<egui::Rect>,
    /// The notices' mark was pressed: show them next to this rectangle.
    pub notices: Option<egui::Rect>,
    /// The remote windows were pressed: list them next to this rectangle.
    pub remote_menu: Option<egui::Rect>,
    /// What programs do was pressed: list them next to this rectangle.
    pub programs_menu: Option<egui::Rect>,
    /// A button that opens something of the shell's was pressed.
    pub pressed: Option<PanelModule>,
    /// The other button was pressed on the launcher's button: the menu
    /// of the system's own tools, next to this rectangle (on Windows).
    pub launcher_menu: Option<egui::Rect>,
    /// An icon of the tray was pressed: which, whether its menu is asked
    /// for (the other button, or an icon that is only a menu), and the
    /// rectangle a menu is shown next to.
    pub tray: Option<(String, bool, egui::Rect)>,
    /// The icon of the tray the pointer is over (the wheel is its then).
    pub over_tray: Option<String>,
    /// The wheel was turned over an icon of the tray: which, and by how
    /// many notches (away from the user is more than nothing).
    pub tray_wheel: Option<(String, i32)>,
    /// The middle button was pressed on an icon of the tray.
    pub tray_middle: Option<String>,
    /// The sound's module was pressed, or the wheel turned over it.
    pub sound: Option<SoundAsk>,
    /// The pointer is over the sound's module (the wheel is its then).
    pub over_sound: bool,
    /// The recording's mark was pressed: end the recording.
    pub end_recording: bool,
    /// The privacy mark was pressed: who uses what is listed next to
    /// this rectangle.
    pub privacy_menu: Option<egui::Rect>,
    /// The sharing's mark was pressed: end the sharing.
    pub end_sharing: bool,
    /// The same with the other button: show something else.
    pub share_other: bool,
    /// The sound's module was pressed with the other button: open, or
    /// put away, the menu of devices next to this rectangle.
    pub sound_menu: Option<egui::Rect>,
    /// The wheel turned over the brightness: brighter (or darker) by so
    /// many percent of the most.
    pub brightness: Option<i32>,
    /// The pointer is over the brightness (the wheel is its then).
    pub over_brightness: bool,
    /// The keyboard's layout was pressed: go to the next one (true) or
    /// the one before.
    pub keyboard: Option<bool>,
    /// The other button was pressed on the panel itself, where nothing
    /// stands: the panel's own menu, at this place.
    pub panel_menu: Option<egui::Rect>,
    /// Commands to send the window manager, as JSON: what presses or the
    /// wheel were set to do (`presses`).
    pub run: Vec<String>,
    /// What the presses do of the module the pointer is over, where they
    /// say what the wheel does (the wheel is theirs then).
    pub over_presses: Option<gevrek_model::settings::Presses>,
    /// The pointer is on the panel where nothing takes the wheel, and the
    /// panel's `presses` say what it does there.
    pub over_ground: bool,
    /// A module was taken and put down elsewhere while the panel's
    /// modules are being placed: from where (its side: 0 the left, 1 the
    /// middle, 2 the right; and its place there) to where.
    pub module_moved: Option<((usize, usize), (usize, usize))>,
    /// A module was put down onto the middle of another while they are
    /// being placed: it joins that one's group (`group_onto`).
    pub module_grouped: Option<((usize, usize), (usize, usize))>,
    /// Where each module stands (its side, its place there), noted while
    /// the modules are being placed.
    pub pieces: Vec<(usize, usize, egui::Rect)>,
    /// The clock was pressed: open, or put away, the month's calendar
    /// next to this rectangle.
    pub calendar: Option<egui::Rect>,
    /// What is playing was pressed: pause or go on, or the next piece.
    pub media: Option<MediaAsk>,
    /// The panel's own words were pressed (its `custom`, or a copy of
    /// it, by its name), which has a program to start then.
    pub custom_pressed: Option<String>,
    /// The same with the other button, for a program that runs on.
    pub custom_second: Option<String>,
    /// The middle button was pressed on a window's button of the
    /// taskbar: that window is to be closed.
    pub close_window: Option<u64>,
    /// A button of the taskbar was dragged and let go on another's (by
    /// their keys, see [`Slot::key`]): the first is to stand where the
    /// second does.
    pub slot_moved: Option<(String, String)>,
    /// The buttons of the taskbar as they stand, by their keys and their
    /// programs' (see [`Slot::program`]).
    pub slots: Vec<(String, String)>,
    /// A pinned program was pressed (or a window's button with Shift):
    /// start it, by its pin's key (or its installed program's id).
    pub open_pin: Option<String>,
    /// What is dragged over the panel would be pinned here, if it were
    /// dropped now (none: it is no place to drop on).
    pub pin_drop: Option<PinPlace>,
    /// A window's button was put down among the pins: its program is to
    /// be pinned there.
    pub window_pinned: Option<(u64, PinPlace)>,
    /// A pin was dragged off the panel and let go: take it off (its key).
    pub unpin: Option<String>,
    /// The taskbar's buttons as their numbers name them.
    pub numbered: Vec<Numbered>,
    /// The pointer is over a button of several windows: they, and the
    /// place of the one in use among them (the wheel goes through them).
    pub over_windows: Option<(Vec<u64>, usize)>,
    /// The window in use was pressed again: minimize it.
    pub minimize: bool,
    /// The taskbar gives the keyboard back.
    pub leave_keys: bool,
    /// A program's sign that it plays was pressed: what it plays muted,
    /// or heard again (the sound server's numbers).
    pub mute: Option<Vec<u32>>,
    /// The button whose menu is asked for (`task_actions`): what it showed,
    /// and its windows.
    pub task_extra: Option<(Extra, Vec<u64>)>,
    /// The pointer rests on a window's button of the taskbar: the button
    /// and its window (for the window's picture beside it).
    pub over_task: Option<(egui::Rect, u64)>,
    /// The parts of the panel's surface that are the panel: what the
    /// pointer reaches (the rest lets clicks through to what is under).
    pub reach: Vec<egui::Rect>,
    /// The pointer rests on something that has a word to say about
    /// itself: where it is, and the word.
    pub hint: Option<(egui::Rect, String)>,
}

fn hint_id() -> egui::Id {
    egui::Id::unique("gevrek panel hint")
}

/// A word about what the pointer rests on. Not the toolkit's own: that
/// one is drawn inside the panel's surface, which is as low as the panel
/// and cuts it off. This one is noted, and shown by the shell on a
/// surface of its own under the panel (or over it, at the bottom).
///
/// The same words are what a screen reader is told of it: a button where
/// it is pressed, else words (and, where it says, whether it is the one
/// in use).
trait Hinted {
    fn hint(self, text: impl Into<String>) -> Self;
    fn hint_in_use(self, text: impl Into<String>, in_use: bool) -> Self;
}

impl Hinted for egui::Response {
    fn hint(self, text: impl Into<String>) -> Self {
        said(self, text.into(), None)
    }

    fn hint_in_use(self, text: impl Into<String>, in_use: bool) -> Self {
        said(self, text.into(), Some(in_use))
    }
}

fn said(response: egui::Response, text: String, in_use: Option<bool>) -> egui::Response {
    let role = if response.sense.senses_click() {
        egui::Role::Button
    } else {
        egui::Role::Label
    };
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(role, response.enabled(), &text);
        info.selected = in_use;
        info
    });
    if response.hovered() || response.contains_pointer() {
        let noted = Some((response.rect, text));
        response
            .ctx
            .data_mut(|data| data.insert_temp(hint_id(), noted));
    }
    response
}

/// The part of a panel's surface the panel is drawn on: so long, at the
/// start, in the middle or at the end of the surface (from the left; down
/// a side, from the top).
pub fn strip_of(whole: egui::Rect, length: f32, align: PanelAlign, upright: bool) -> egui::Rect {
    let most = if upright {
        whole.height()
    } else {
        whole.width()
    };
    let length = length.min(most).max(0.0);
    let (from, middle, to) = if upright {
        (whole.top(), whole.center().y, whole.bottom())
    } else {
        (whole.left(), whole.center().x, whole.right())
    };
    let start = match align {
        PanelAlign::Start => from,
        PanelAlign::Centre => middle - length / 2.0,
        PanelAlign::End => to - length,
    };
    if upright {
        egui::Rect::from_min_size(
            egui::pos2(whole.left(), start),
            egui::vec2(whole.width(), length),
        )
    } else {
        egui::Rect::from_min_size(
            egui::pos2(start, whole.top()),
            egui::vec2(length, whole.height()),
        )
    }
}

/// How long something that moves takes that takes `seconds` at the
/// desktop's usual speed: as fast as `animations.speed` makes egui's own
/// (none where less motion is wanted).
fn moving(ui: &egui::Ui, seconds: f32) -> f32 {
    seconds * ui.style().animation_time / 0.12
}

/// What a side of a panel draws, one after the other: a module alone, or
/// a group (`groups`) of two or more of its modules, all of them where the
/// first of them stands, in the group's order.
#[derive(Debug, Clone, PartialEq)]
enum Unit {
    One(usize),
    /// The group's place in `groups`, and its modules' places on the side.
    Group(usize, Vec<usize>),
}

fn units_of(bar: &PanelProfile, modules: &[PanelModule]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut drawn = Vec::new();
    for (index, module) in modules.iter().enumerate() {
        let group = (!module.may_repeat())
            .then(|| bar.group_of(&module.key()))
            .flatten();
        let Some(group) = group else {
            units.push(Unit::One(index));
            continue;
        };
        if drawn.contains(&group) {
            continue;
        }
        let members: Vec<usize> = bar.groups[group]
            .modules
            .iter()
            .filter_map(|name| {
                modules
                    .iter()
                    .position(|module| !module.may_repeat() && module.key() == *name)
            })
            .collect();
        if members.len() < 2 {
            units.push(Unit::One(index));
        } else {
            drawn.push(group);
            units.push(Unit::Group(group, members));
        }
    }
    units
}

/// How far a group that folds is open: open while the pointer is on what
/// it showed the frame before, eased; all of it while the panel is
/// being placed by dragging.
fn fold_open(ui: &egui::Ui, id: egui::Id, editing: bool) -> f32 {
    if editing {
        return 1.0;
    }
    let context = ui.ctx();
    let frame = context.cumulative_frame_nr();
    let on = context
        .data(|data| data.get_temp::<(u64, egui::Rect)>(id.with("stood")))
        .filter(|(when, _)| *when + 1 >= frame)
        .zip(context.pointer_hover_pos())
        .is_some_and(|((_, rect), pointer)| rect.expand(2.0).contains(pointer));
    let time = moving(ui, 0.18);
    context.animate_bool_with_time(id.with("open"), on, time)
}

/// Note where a group that folds stands in this frame: all its modules
/// and the room between them. (Not while a group is measured, off where
/// nothing is seen.)
fn note_fold(ui: &egui::Ui, id: egui::Id, stood: egui::Rect) {
    if !ui.is_visible() || !stood.is_positive() {
        return;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    ui.ctx().data_mut(|data| {
        let key = id.with("stood");
        let all = match data.get_temp::<(u64, egui::Rect)>(key) {
            Some((when, before)) if when == frame => before.union(stood),
            _ => stood,
        };
        data.insert_temp(key, (frame, all));
    });
}

/// Draw a module that folds, `open` of the way out: all of it, cut to
/// that much of how long it was the frame before, and taking that much
/// room. Closed, it is not drawn.
fn folded(
    ui: &mut egui::Ui,
    id: egui::Id,
    open: f32,
    draw: impl FnOnce(&mut egui::Ui),
) -> egui::Rect {
    if open <= 0.001 {
        return egui::Rect::NOTHING;
    }
    let room = ui.available_rect_before_wrap();
    let direction = ui.layout().main_dir();
    // The start of the room, so long along the panel.
    let start = |long: f32| match direction {
        egui::Direction::LeftToRight => room.with_max_x(room.min.x + long),
        egui::Direction::RightToLeft => room.with_min_x(room.max.x - long),
        egui::Direction::TopDown => room.with_max_y(room.min.y + long),
        egui::Direction::BottomUp => room.with_min_y(room.max.y - long),
    };
    let before: f32 = ui.ctx().data(|data| data.get_temp(id)).unwrap_or(0.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(room)
            .layout(*ui.layout()),
    );
    child.set_clip_rect(start(before * open).intersect(ui.clip_rect()));
    draw(&mut child);
    let content = child.min_rect();
    let full = if direction.is_horizontal() {
        content.width()
    } else {
        content.height()
    };
    ui.ctx().data_mut(|data| data.insert_temp(id, full));
    if full < 0.5 {
        return egui::Rect::NOTHING;
    }
    let taken = start(full * open);
    ui.allocate_rect(taken, egui::Sense::hover());
    taken
}

/// A module has a pill behind it where the panel has them: not a gap
/// nor a line between two others.
fn has_capsule(module: &PanelModule) -> bool {
    !matches!(module.kind(), PanelModule::Spacer | PanelModule::Separator)
}

/// What a pill is filled with, and the colours of what is drawn on it:
/// on the accent, the words' colour or one of its own, in what reads on
/// it.
fn capsule_colours(
    bar: &PanelProfile,
    capsule: &gevrek_model::settings::PanelCapsule,
    ink: &Ink,
) -> (egui::Color32, Ink) {
    use gevrek_model::settings::CapsuleFill;
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    let solid = match (capsule.colour, capsule.fill) {
        (Some(own), _) => Some(rgb(own)),
        (None, CapsuleFill::Accent) => Some(ink.accent),
        (None, CapsuleFill::Text) => Some(ink.text),
        (None, CapsuleFill::Panel) => None,
        (None, CapsuleFill::Raised) => None,
    };
    let fill = match (solid, capsule.fill) {
        (Some(colour), _) => colour,
        (None, CapsuleFill::Panel) => rgb(bar.background),
        (None, _) => ink.text.gamma_multiply(0.12),
    }
    .gamma_multiply(f32::from(capsule.opacity) / 255.0);
    let mut on = *ink;
    // (Where it is solid enough to be what the words lie on.)
    if solid.is_some() && capsule.opacity >= 128 {
        let reads = if theme::luminance(fill) > 0.5 {
            egui::Color32::from_rgb(20, 20, 24)
        } else {
            egui::Color32::WHITE
        };
        on.text = reads;
        on.accent = reads;
    }
    (fill, on)
}

/// Draw a module on a pill: room at its ends (`padding`), the pill across
/// the panel less `inset`, behind it. Where the module draws nothing,
/// nothing is drawn and no room is taken. Where it stands.
fn in_capsule(
    ui: &mut egui::Ui,
    bar: &PanelProfile,
    capsule: &gevrek_model::settings::PanelCapsule,
    ink: &Ink,
    salt: (usize, usize),
    draw: impl FnOnce(&mut egui::Ui, &Ink),
) -> egui::Rect {
    let pad = capsule.padding.min(40) as f32;
    let inset = capsule.inset.min(20) as f32;
    let (fill, on) = capsule_colours(bar, capsule, ink);
    // (Painted before what is on it.)
    let behind = ui.painter().add(egui::Shape::Noop);
    let room = ui.available_rect_before_wrap();
    let direction = ui.layout().main_dir();
    let inner = match direction {
        egui::Direction::LeftToRight => room.with_min_x(room.min.x + pad),
        egui::Direction::RightToLeft => room.with_max_x(room.max.x - pad),
        egui::Direction::TopDown => room.with_min_y(room.min.y + pad),
        egui::Direction::BottomUp => room.with_max_y(room.max.y - pad),
    };
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("panel-capsule", salt))
            .max_rect(inner)
            .layout(*ui.layout()),
    );
    draw(&mut child, &on);
    let content = child.min_rect();
    let across = direction.is_horizontal();
    let long = if across {
        content.width()
    } else {
        content.height()
    };
    if long < 0.5 {
        return egui::Rect::NOTHING;
    }
    // Along the panel: the module and its room; across it: the panel's
    // thickness, less the inset.
    let (taken, pill) = if across {
        let along = (content.left() - pad)..=(content.right() + pad);
        (
            egui::Rect::from_x_y_ranges(along.clone(), room.y_range()),
            egui::Rect::from_x_y_ranges(along, (room.top() + inset)..=(room.bottom() - inset)),
        )
    } else {
        let along = (content.top() - pad)..=(content.bottom() + pad);
        (
            egui::Rect::from_x_y_ranges(room.x_range(), along.clone()),
            egui::Rect::from_x_y_ranges((room.left() + inset)..=(room.right() - inset), along),
        )
    };
    ui.allocate_rect(taken, egui::Sense::hover());
    let thick = if across { pill.height() } else { pill.width() };
    let radius = capsule
        .radius
        .map_or(thick / 2.0, |radius| radius.min(100) as f32)
        .min(thick / 2.0)
        .max(0.0);
    let mut shapes = vec![egui::Shape::rect_filled(pill, radius, fill)];
    if capsule.outline > 0 {
        let colour = capsule
            .outline_colour
            .map_or(ink.text.gamma_multiply(0.22), |(r, g, b)| {
                egui::Color32::from_rgb(r, g, b)
            });
        shapes.push(egui::Shape::rect_stroke(
            pill,
            radius,
            egui::Stroke::new(f32::from(capsule.outline.min(8)), colour),
            egui::StrokeKind::Inside,
        ));
    }
    ui.painter().set(behind, egui::Shape::Vec(shapes));
    taken
}

/// The colours the modules are drawn in.
#[derive(Clone, Copy)]
struct Ink {
    text: egui::Color32,
    accent: egui::Color32,
    /// The panel goes down a side: what it shows stands under each
    /// other and is kept narrow.
    upright: bool,
    /// How words are written there: turned a quarter (a word is as long
    /// as it is), upright and short, or not at all.
    side: gevrek_model::settings::SideText,
    /// How long a module that takes what room there is (the taskbar)
    /// may be: as long as its group may be, less what else stands in
    /// the group.
    room: f32,
    /// The font of its words (the panel's `font`, or a module's own);
    /// none: the one the surface is written in.
    face: Option<&'static gevrek_ui::fonts::Installed>,
    /// How large its words and signs are, of their usual size (the panel's
    /// `text_size`, times a module's own `size`).
    size: f32,
    /// The colour of its signs that are in its words' colour (a module's
    /// own look); none: that colour.
    icon: Option<egui::Color32>,
    /// Its sign alone, its words sliding out under the pointer (a
    /// module's own look, `peek`): what the module is known by for it,
    /// the same where it is measured and where it is drawn.
    peek: Option<egui::Id>,
    /// Programs' icons in this one colour (the taskbar's, the tray's,
    /// where `icon_tint` says).
    tint: Option<egui::Color32>,
}

/// Draw a panel. `wheel` is what the wheel has turned over this panel and
/// not yet been counted for: with it, the wheel anywhere over the panel
/// goes through the workspaces.
pub fn draw(ui: &mut egui::Ui, shown: &Shown, mut wheel: Option<&mut Wheel>) -> Asked {
    let context = ui.ctx().clone();
    let bar = shown.bar;
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    // (Before anything is measured: a module is as wide where it is drawn.)
    gevrek_ui::fonts::with_families(
        &context,
        std::iter::once(bar.font.as_str()).chain(bar.looks.values().map(|look| look.font.as_str())),
    );
    let ink = Ink {
        text: rgb(bar.text),
        accent: bar.accent.map_or(shown.accent, rgb),
        upright: bar.edge.is_upright(),
        side: bar.side_text,
        room: f32::INFINITY,
        face: gevrek_ui::fonts::family(&context, &bar.font),
        size: bar.text_size.clamp(50, 200) as f32 / 100.0,
        icon: None,
        peek: None,
        tint: None,
    };
    let (red, green, blue) = bar.background;
    let background = egui::Color32::from_rgba_unmultiplied(red, green, blue, bar.opacity);
    let mut asked = Asked::default();
    // What the wheel turned in this frame: over the sound's module it
    // makes louder and quieter, anywhere else on the panel it goes through
    // the workspaces (decided below, when the modules have their places).
    let turned: f32 = context.input(|input| {
        input
            .events
            .iter()
            .map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => notches(*unit, delta.y),
                _ => 0.0,
            })
            .sum()
    });
    let padding = bar.padding.min(60) as f32;
    let spacing = bar.spacing.min(40) as f32;
    let radius = corners_of(bar, [false; 4]);
    // As wide as what it shows.
    let fitted = bar.width == 0 && bar.fit == PanelFit::Content;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            // The surface reaches from side to side (down a side: from
            // top to bottom); the panel is the part of it that is drawn
            // (and that the pointer reaches).
            let upright = bar.edge.is_upright();
            // (Slid towards its edge by as much of its thickness as it is
            // out of sight: what stands on it goes with it.)
            let whole = {
                // (Without its overhang, which only its shadow is drawn on.)
                let deeper = overhang(bar, shown.shadow) as f32;
                let rect = ui.max_rect();
                let rect = match bar.edge {
                    PanelEdge::Top => rect.with_max_y(rect.max.y - deeper),
                    PanelEdge::Bottom => rect.with_min_y(rect.min.y + deeper),
                    PanelEdge::Left => rect.with_max_x(rect.max.x - deeper),
                    PanelEdge::Right => rect.with_min_x(rect.min.x + deeper),
                };
                let by = eased(shown.slide) * if upright { rect.width() } else { rect.height() };
                rect.translate(match bar.edge {
                    PanelEdge::Top => egui::vec2(0.0, -by),
                    PanelEdge::Bottom => egui::vec2(0.0, by),
                    PanelEdge::Left => egui::vec2(-by, 0.0),
                    PanelEdge::Right => egui::vec2(by, 0.0),
                })
            };
            let long = |rect: egui::Rect| {
                if upright {
                    rect.height()
                } else {
                    rect.width()
                }
            };
            // (Along the panel, across it.)
            let along = |long: f32, across: f32| {
                if upright {
                    egui::vec2(across, long)
                } else {
                    egui::vec2(long, across)
                }
            };
            let forward = if upright {
                egui::Layout::top_down(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            let backward = if upright {
                egui::Layout::bottom_up(egui::Align::Center)
            } else {
                egui::Layout::right_to_left(egui::Align::Center)
            };
            let group = |ui: &mut egui::Ui,
                         modules: &[PanelModule],
                         marks: bool,
                         reversed: bool,
                         ink: &Ink,
                         asked: &mut Asked|
             -> Option<egui::Rect> {
                if modules.is_empty() && !marks {
                    return None;
                }
                // (While the modules are being placed, where each one
                // stands is noted: its side and its place there.)
                let side = if std::ptr::eq(modules, bar.left.as_slice()) {
                    0
                } else if std::ptr::eq(modules, bar.centre.as_slice()) {
                    1
                } else {
                    2
                };
                // One module as it is drawn; where it stood when that is
                // asked (`need`), or it is being placed by dragging.
                // (`base`: the colours it is drawn in, the panel's or its
                // group's pill's; `pilled`: it stands on its group's pill,
                // and has none of its own.)
                let drawn = |ui: &mut egui::Ui,
                             index: usize,
                             asked: &mut Asked,
                             need: bool,
                             base: &Ink,
                             pilled: bool|
                 -> egui::Rect {
                    let module = &modules[index];
                    // Its own look over the panel's; one that only shows
                    // asks for nothing.
                    let look = bar.looks.get(&module.key());
                    let mut own = base.with_look(&context, look);
                    // (Programs' icons in one colour, where it says.)
                    if let Some(tint) = shown.icon_tint {
                        let here = match module.kind() {
                            PanelModule::Taskbar => tint.taskbar,
                            PanelModule::Tray => tint.tray,
                            _ => false,
                        };
                        if here {
                            own.tint = Some(tint.colour.map_or(own.text, |(red, green, blue)| {
                                egui::Color32::from_rgb(red, green, blue)
                            }));
                        }
                    }
                    if look.is_some_and(|look| look.peek) {
                        own.peek =
                            Some(egui::Id::unique(("panel-peek", shown.output, side, index)));
                    }
                    let ink = &own;
                    let passive = look.is_some_and(|look| look.passive);
                    let mut nothing = Asked::default();
                    let asked = if passive { &mut nothing } else { asked };
                    // (On a pill of its own, where the panel has them.)
                    let capsule = match look {
                        _ if pilled => None,
                        Some(look) if look.no_capsule => None,
                        Some(look) => look.capsule.as_ref().or(bar.capsule.as_ref()),
                        None => bar.capsule.as_ref(),
                    }
                    .filter(|_| has_capsule(module));
                    if let Some(capsule) = capsule {
                        let stood = in_capsule(ui, bar, capsule, ink, (side, index), |ui, ink| {
                            draw_module(ui, module, shown, ink, asked);
                        });
                        if shown.editing && long(stood) > 0.5 {
                            asked.pieces.push((side, index, stood));
                        }
                        return stood;
                    }
                    if !shown.editing && !need {
                        draw_module(ui, module, shown, ink, asked);
                        return egui::Rect::NOTHING;
                    }
                    let stood = ui
                        .scope(|ui| draw_module(ui, module, shown, ink, asked))
                        .response
                        .rect;
                    if shown.editing && long(stood) > 0.5 {
                        asked.pieces.push((side, index, stood));
                    }
                    stood
                };
                // The same, its presses and the wheel over it doing what
                // its `presses` say instead of what they would (not while
                // the modules are being placed).
                let plain = |ui: &mut egui::Ui,
                             index: usize,
                             asked: &mut Asked,
                             need: bool,
                             base: &Ink,
                             pilled: bool|
                 -> egui::Rect {
                    let presses = bar
                        .looks
                        .get(&modules[index].key())
                        .map(|look| &look.presses)
                        .filter(|presses| !presses.is_empty() && !shown.editing);
                    let Some(presses) = presses else {
                        return drawn(ui, index, asked, need, base, pilled);
                    };
                    let before = asked.clone();
                    let stood = drawn(ui, index, asked, true, base, pilled);
                    if !ui.is_visible() || !ui.rect_contains_pointer(stood) {
                        return stood;
                    }
                    if presses.has_wheel() {
                        asked.over_presses = Some(presses.clone());
                    }
                    if let Some(action) = pressed_with(ui, presses) {
                        // (What it asked itself is dropped.)
                        let over = asked.over_presses.take();
                        *asked = before;
                        asked.over_presses = over;
                        run(asked, action);
                    }
                    stood
                };
                // A module alone, or a group (`groups`): its modules on one
                // pill (the group's own, or the panel's where it has them),
                // where it folds the first as it is and the others as far
                // open as the group is.
                let one = |ui: &mut egui::Ui, unit: &Unit, asked: &mut Asked| {
                    let (group, members) = match unit {
                        Unit::One(index) => {
                            plain(ui, *index, asked, false, ink, false);
                            return;
                        }
                        Unit::Group(group, members) => (&bar.groups[*group], members),
                    };
                    let number = match unit {
                        Unit::Group(number, _) => *number,
                        Unit::One(_) => 0,
                    };
                    let id = egui::Id::unique(("panel-group", shown.output, side, number));
                    let capsule = group.capsule.as_ref().or(bar.capsule.as_ref());
                    let pilled = capsule.is_some();
                    let order: Vec<usize> = if reversed {
                        members.iter().rev().copied().collect()
                    } else {
                        members.clone()
                    };
                    let all = |ui: &mut egui::Ui, base: &Ink, asked: &mut Asked| {
                        ui.spacing_mut().item_spacing = egui::vec2(spacing, spacing);
                        for &index in &order {
                            if group.fold && index != members[0] {
                                // (Open while it is being placed by dragging.)
                                let open = fold_open(ui, id, shown.editing);
                                folded(ui, id.with(index), open, |ui| {
                                    plain(ui, index, asked, false, base, pilled);
                                });
                            } else {
                                plain(ui, index, asked, false, base, pilled);
                            }
                        }
                    };
                    let stood = match capsule {
                        Some(capsule) => {
                            in_capsule(ui, bar, capsule, ink, (side, 1000 + number), |ui, on| {
                                all(ui, on, asked)
                            })
                        }
                        None => ui.scope(|ui| all(ui, ink, asked)).response.rect,
                    };
                    if group.fold {
                        note_fold(ui, id, stood);
                    }
                };
                let units = units_of(bar, modules);
                let rect = ui
                    .scope(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(spacing, spacing);
                        if reversed {
                            // The last one stands at the edge.
                            for unit in units.iter().rev() {
                                one(ui, unit, asked);
                            }
                            if marks {
                                draw_marks(ui, shown, ink, asked);
                            }
                        } else {
                            if marks {
                                draw_marks(ui, shown, ink, asked);
                            }
                            for unit in &units {
                                one(ui, unit, asked);
                            }
                        }
                    })
                    .response
                    .rect;
                (long(rect) > 0.5).then_some(rect)
            };
            // What stands in a group beside its taskbar: the taskbar has
            // the rest of the room its group may take, and no more of it.
            let beside_id =
                |slot: usize| egui::Id::unique(("panel-beside-tasks", shown.output, slot));
            // The colours of a group, with the room it may take: a
            // taskbar's group less what stands beside the taskbar.
            let ink_of = |slot: usize, most: f32, tasks: bool| {
                let beside: f32 = if tasks {
                    context
                        .data(|data| data.get_temp(beside_id(slot)))
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                Ink {
                    room: (most - beside).max(0.0),
                    ..ink
                }
            };
            // (`all`: how long the group came to be, its taskbar with it.
            // Nothing is noted for a group without one.)
            let note_tasks = |slot: usize, all: f32| {
                let Some(tasks) = context.data_mut(|data| data.remove_temp::<f32>(task_long_id()))
                else {
                    return;
                };
                let beside = (all - tasks).max(0.0);
                let before: f32 = context
                    .data(|data| data.get_temp(beside_id(slot)))
                    .unwrap_or(0.0);
                if (beside - before).abs() > 0.5 {
                    context.data_mut(|data| data.insert_temp(beside_id(slot), beside));
                    context.request_repaint();
                }
            };
            // How long a group comes to be (and its taskbar, where it has
            // one): found in this very frame, by laying it out where
            // nothing of it is seen or reached, before it is drawn in its
            // place. (The groups used to be placed by how long they were
            // in the frame before, and a panel took a frame or two to
            // settle after anything on it changed.)
            let across_whole = if upright {
                whole.width()
            } else {
                whole.height()
            };
            let measure = |ui: &mut egui::Ui,
                           slot: usize,
                           modules: &[PanelModule],
                           marks: bool,
                           ink: &Ink|
             -> (f32, Option<f32>) {
                if modules.is_empty() && !marks {
                    return (0.0, None);
                }
                let place = egui::Rect::from_min_size(
                    egui::pos2(-40_000.0, -40_000.0 - 400.0 * slot as f32),
                    along(20_000.0, across_whole),
                );
                let mut apart = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("panel-measure", slot))
                        .max_rect(place)
                        .layout(forward)
                        .invisible(),
                );
                apart.spacing_mut().item_spacing = egui::Vec2::ZERO;
                // (What it would ask is asked by the one that is drawn.)
                let mut nothing = Asked::default();
                let rect = group(&mut apart, modules, marks, false, ink, &mut nothing);
                let tasks = context.data_mut(|data| data.remove_temp::<f32>(task_long_id()));
                (rect.map_or(0.0, long), tasks)
            };
            // A taskbar's group in the room it may take. What stands
            // beside the taskbar is found in the same go: where that is
            // another than was known, the group is laid out once more
            // with it.
            let measure_tasks = |ui: &mut egui::Ui,
                                 slot: usize,
                                 modules: &[PanelModule],
                                 marks: bool,
                                 most: f32|
             -> f32 {
                let mut length = 0.0;
                for _ in 0..2 {
                    let (all, tasks) = measure(ui, slot, modules, marks, &ink_of(slot, most, true));
                    length = all;
                    let Some(tasks) = tasks else {
                        break;
                    };
                    let beside = (all - tasks).max(0.0);
                    let before: f32 = context
                        .data(|data| data.get_temp(beside_id(slot)))
                        .unwrap_or(0.0);
                    if (beside - before).abs() <= 0.5 {
                        break;
                    }
                    context.data_mut(|data| data.insert_temp(beside_id(slot), beside));
                }
                length
            };
            let has_tasks = |modules: &[PanelModule]| {
                modules
                    .iter()
                    .any(|module| module.kind() == PanelModule::Taskbar)
            };
            let between = if bar.style == PanelStyle::Islands {
                padding * 2.0 + spacing
            } else {
                spacing * 2.0
            };
            // As wide as what it shows: how long the run of its groups
            // comes to be, with the room between them.
            let natural: Option<f32> = fitted.then(|| {
                // (The run is not longer than the display: a taskbar in
                // it has what the rest of the run leaves of that.)
                let most = long(whole) - padding * 2.0;
                let tasks_there =
                    has_tasks(&bar.left) || has_tasks(&bar.centre) || has_tasks(&bar.right);
                let mut run = 0.0;
                for _ in 0..2 {
                    let ink = ink_of(3, most, tasks_there);
                    let mut tasks = None;
                    let mut lengths = [0.0f32; 3];
                    for (slot, (modules, marks)) in
                        [(&bar.left, false), (&bar.centre, false), (&bar.right, true)]
                            .into_iter()
                            .enumerate()
                    {
                        let (length, its_tasks) = measure(ui, slot, modules, marks, &ink);
                        lengths[slot] = length;
                        tasks = tasks.or(its_tasks);
                    }
                    // From where the first group begins to where the last
                    // one ends, as they are laid out one after the other.
                    let mut cursor = 0.0;
                    let mut ends: Option<(f32, f32)> = None;
                    let mut stands = |from: f32, long: f32| {
                        if long > 0.5 {
                            ends = Some((ends.map_or(from, |(start, _)| start), from + long));
                        }
                    };
                    stands(cursor, lengths[0]);
                    cursor += lengths[0];
                    if lengths[0] > 0.5 && !bar.centre.is_empty() {
                        cursor += between;
                    }
                    stands(cursor, lengths[1]);
                    cursor += lengths[1];
                    if lengths[0] > 0.5 || lengths[1] > 0.5 {
                        cursor += between;
                    }
                    stands(cursor, lengths[2]);
                    run = ends.map_or(0.0, |(start, end)| end - start);
                    let Some(tasks) = tasks else {
                        break;
                    };
                    let beside = (run - tasks).max(0.0);
                    let before: f32 = context
                        .data(|data| data.get_temp(beside_id(3)))
                        .unwrap_or(0.0);
                    if (beside - before).abs() <= 0.5 {
                        break;
                    }
                    context.data_mut(|data| data.insert_temp(beside_id(3), beside));
                }
                run + padding * 2.0
            });
            let length = if bar.width > 0 {
                bar.width as f32
            } else if fitted {
                natural.unwrap_or(long(whole))
            } else {
                long(whole)
            }
            .min(long(whole))
            .max(1.0);
            let strip = strip_of(whole, length, bar.align, upright);
            let cast = shadow_of(bar, shown.shadow);
            let outline = outline_of(bar, ink.text);
            if bar.style == PanelStyle::Bar {
                // (Its corners square where they curve outward.)
                let (curves, squared) = flares(bar, strip, whole, ui.max_rect());
                let radius = corners_of(bar, squared);
                if let Some(cast) = cast {
                    ui.painter().add(cast.as_shape(strip, radius));
                }
                ui.painter().rect_filled(strip, radius, background);
                // A hairline facing the desktop keeps a flush panel legible
                // against a dark wallpaper without adding a second outline.
                if outline.is_none()
                    && radius == egui::CornerRadius::ZERO
                    && curves.is_empty()
                    && bar.opacity > 0
                {
                    let (a, b) = match bar.edge {
                        PanelEdge::Top => (strip.left_bottom(), strip.right_bottom()),
                        PanelEdge::Bottom => (strip.left_top(), strip.right_top()),
                        PanelEdge::Left => (strip.right_top(), strip.right_bottom()),
                        PanelEdge::Right => (strip.left_top(), strip.left_bottom()),
                    };
                    let opacity = bar.opacity as f32 / 255.;
                    let mut mesh = egui::Mesh::default();
                    let normal = if upright {
                        egui::vec2((strip.center().x - a.x).signum(), 0.)
                    } else {
                        egui::vec2(0., (strip.center().y - a.y).signum())
                    };
                    for (point, colour) in [
                        (a, ink.accent.gamma_multiply(0.65 * opacity)),
                        (a + (b - a) * 0.46, ink.text.gamma_multiply(0.1 * opacity)),
                        (b, ink.accent.gamma_multiply(0.32 * opacity)),
                    ] {
                        mesh.colored_vertex(point, colour);
                        mesh.colored_vertex(point + normal, colour);
                    }
                    for i in [0, 2] {
                        mesh.add_triangle(i, i + 1, i + 2);
                        mesh.add_triangle(i + 1, i + 3, i + 2);
                    }
                    ui.painter().add(mesh);
                }
                if let Some(outline) = outline {
                    ui.painter()
                        .rect_stroke(strip, radius, outline, egui::StrokeKind::Inside);
                }
                for curve in &curves {
                    // (The strip's line where a curve goes on from it is
                    // the curve's.)
                    if let Some(outline) = outline {
                        // (Where the square touches the strip: a line.)
                        let band = curve
                            .square()
                            .intersect(strip)
                            .expand(outline.width)
                            .intersect(strip);
                        if band.is_positive() {
                            ui.painter().rect_filled(band, 0, background);
                        }
                    }
                    ui.painter().extend(curve.shapes(background, outline));
                }
            }
            // The panel itself, under what stands on it: the other button
            // on it, where nothing stands, asks for the panel's own menu.
            // (Before the modules: each of them is over it, and hears its
            // own presses.)
            let ground = ui.interact(
                strip,
                egui::Id::unique(("panel-ground", shown.output)),
                egui::Sense::click(),
            );
            // (What its `presses` say instead, where they say it; its menu
            // alone while its modules are being placed.)
            let own = &bar.presses;
            let instead = (!shown.editing
                && (ground.clicked() || ground.secondary_clicked() || ground.middle_clicked()))
            .then(|| pressed_with(ui, own))
            .flatten();
            if let Some(action) = instead {
                run(&mut asked, action);
            } else if ground.secondary_clicked() {
                let at = ground
                    .interact_pointer_pos()
                    .unwrap_or_else(|| strip.center());
                asked.panel_menu = Some(egui::Rect::from_center_size(at, egui::vec2(2.0, 2.0)));
            }
            asked.over_ground = !shown.editing && own.has_wheel() && ground.hovered();
            // The pieces of an island panel are painted behind what
            // stands on them, once that has its place.
            let islands: Vec<egui::layers::ShapeIdx> = (0..3)
                .map(|_| ui.painter().add(egui::Shape::Noop))
                .collect();
            // (Their shadows under all of them, their lines on each.)
            let island_lines: Vec<egui::layers::ShapeIdx> = (0..3)
                .map(|_| ui.painter().add(egui::Shape::Noop))
                .collect();
            let inner = strip.shrink2(along(padding.min(long(strip) / 2.0), 0.0));
            // Where the three groups ended up.
            let mut groups: [Option<egui::Rect>; 3] = [None; 3];
            if fitted {
                // One run: the left, the middle, the right, with room
                // between the groups.
                let tasks_there =
                    has_tasks(&bar.left) || has_tasks(&bar.centre) || has_tasks(&bar.right);
                let ink = ink_of(3, long(whole) - padding * 2.0, tasks_there);
                let builder = egui::UiBuilder::new().max_rect(inner).layout(forward);
                ui.scope_builder(builder, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    groups[0] = group(ui, &bar.left, false, false, &ink, &mut asked);
                    if groups[0].is_some() && !bar.centre.is_empty() {
                        ui.add_space(between);
                    }
                    groups[1] = group(ui, &bar.centre, false, false, &ink, &mut asked);
                    if groups[0].is_some() || groups[1].is_some() {
                        ui.add_space(between);
                    }
                    groups[2] = group(ui, &bar.right, true, false, &ink, &mut asked);
                });
                let run = groups
                    .iter()
                    .flatten()
                    .fold(None, |all: Option<egui::Rect>, one| {
                        Some(all.map_or(*one, |all| all.union(*one)))
                    })
                    .map_or(0.0, long);
                note_tasks(3, run);
            } else {
                // The three groups, each as long as it comes to be: each
                // may reach up to where its neighbours stand (the middle
                // one stays in the middle), and no further.
                let (first, middle, last) = if upright {
                    (inner.top(), strip.center().y, inner.bottom())
                } else {
                    (inner.left(), strip.center().x, inner.right())
                };
                // (A group, with the room between it and the next.)
                let gap = if bar.style == PanelStyle::Islands {
                    between
                } else {
                    spacing
                };
                let kept = |long: f32| if long > 0.0 { long + gap } else { 0.0 };
                // (Beside a notch: where the first group ends at the
                // latest, and where the middle one begins, which stands
                // after the camera there.)
                let camera = shown
                    .view
                    .camera
                    .filter(|_| bar.edge == PanelEdge::Top)
                    .map(|(from, to)| (whole.left() + from - gap, whole.left() + to + gap));
                // The room a group may take, by how long the others are.
                let most_of = |slot: usize, lengths: &[f32; 3]| -> f32 {
                    if let Some((before, after)) = camera {
                        return match slot {
                            0 => before - first,
                            2 => last - after - kept(lengths[1]),
                            _ => last - after - kept(lengths[2]),
                        }
                        .max(0.0);
                    }
                    let half = kept(lengths[1] / 2.0);
                    match slot {
                        0 => (last - kept(lengths[2]) - first).min(if half > 0.0 {
                            middle - half - first
                        } else {
                            f32::INFINITY
                        }),
                        2 => (last - first - kept(lengths[0])).min(if half > 0.0 {
                            last - middle - half
                        } else {
                            f32::INFINITY
                        }),
                        _ => {
                            2.0 * (middle - first - kept(lengths[0]))
                                .min(last - kept(lengths[2]) - middle)
                        }
                    }
                };
                let sides: [(&[PanelModule], bool); 3] =
                    [(&bar.left, false), (&bar.centre, false), (&bar.right, true)];
                // Those without a taskbar first: they are as long as they
                // are. One that is longer than its room then (a title that
                // runs down a side is as long as it may be) once more, in
                // its room. Then a taskbar's group, in the room the others
                // leave it.
                let mut lengths = [0.0f32; 3];
                for (slot, (modules, marks)) in sides.iter().enumerate() {
                    if !has_tasks(modules) {
                        lengths[slot] = measure(ui, slot, modules, *marks, &ink).0;
                    }
                }
                for (slot, (modules, marks)) in sides.iter().enumerate() {
                    let most = most_of(slot, &lengths);
                    if !has_tasks(modules) && lengths[slot] > most + 0.5 {
                        lengths[slot] =
                            measure(ui, slot, modules, *marks, &ink_of(slot, most, false)).0;
                    }
                }
                for (slot, (modules, marks)) in sides.iter().enumerate() {
                    if has_tasks(modules) {
                        lengths[slot] =
                            measure_tasks(ui, slot, modules, *marks, most_of(slot, &lengths));
                    }
                }
                let [_, centre_long, end_long] = lengths;
                let start_ink = ink_of(0, most_of(0, &lengths), has_tasks(&bar.left));
                let centre_ink = ink_of(1, most_of(1, &lengths), has_tasks(&bar.centre));
                let end_ink = ink_of(2, most_of(2, &lengths), has_tasks(&bar.right));
                let builder = egui::UiBuilder::new().max_rect(inner).layout(forward);
                ui.scope_builder(builder, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    groups[0] = group(ui, &bar.left, false, false, &start_ink, &mut asked);
                    note_tasks(0, groups[0].map_or(0.0, long));
                    if !upright {
                        ui.with_layout(backward, |ui| {
                            groups[2] = group(ui, &bar.right, true, true, &end_ink, &mut asked);
                            note_tasks(2, groups[2].map_or(0.0, long));
                        });
                    }
                });
                if upright {
                    // Down a side it is laid out from the top as the rest
                    // is (from the bottom up, what a module shows under
                    // each other came out the wrong way round), and put
                    // at the end by how long it is.
                    let place = egui::Rect::from_min_max(
                        egui::pos2(inner.left(), inner.bottom() - end_long.max(1.0)),
                        inner.right_bottom(),
                    );
                    let builder = egui::UiBuilder::new().max_rect(place).layout(forward);
                    ui.scope_builder(builder, |ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        groups[2] = group(ui, &bar.right, true, false, &end_ink, &mut asked);
                        note_tasks(2, groups[2].map_or(0.0, long));
                    });
                }
                if !bar.centre.is_empty() {
                    // In the middle of the panel whatever stands at its
                    // ends: placed by how long it is.
                    let across = if upright {
                        strip.width()
                    } else {
                        strip.height()
                    };
                    let size = along(centre_long.max(1.0), across);
                    let place = match camera {
                        Some((_, after)) => {
                            egui::Rect::from_min_size(egui::pos2(after, strip.top()), size)
                        }
                        None => egui::Rect::from_center_size(strip.center(), size),
                    };
                    let builder = egui::UiBuilder::new().max_rect(place).layout(forward);
                    ui.scope_builder(builder, |ui| {
                        groups[1] = group(ui, &bar.centre, false, false, &centre_ink, &mut asked);
                        note_tasks(1, groups[1].map_or(0.0, long));
                    });
                }
            }
            // The modules are being placed: each is a piece, with a line
            // around it, that is taken and put down on another's place
            // (it stands before that one then) or on the panel beside
            // them (at the end of the side that part of the panel is).
            // What a module does otherwise it does not do meanwhile: the
            // pieces lie over the modules and hear the presses.
            if shown.editing {
                let pieces = std::mem::take(&mut asked.pieces);
                let mut let_go: Option<((usize, usize), egui::Pos2)> = None;
                for (side, index, stood) in &pieces {
                    let piece = ui.interact(
                        stood.expand(1.0),
                        egui::Id::unique(("panel-piece", shown.output, *side, *index)),
                        egui::Sense::click_and_drag(),
                    );
                    let taken = piece.dragged();
                    ui.painter().rect_stroke(
                        stood.expand(1.0),
                        7.0,
                        egui::Stroke::new(
                            if taken || piece.hovered() { 1.5 } else { 1.0 },
                            if taken {
                                ink.accent
                            } else {
                                ink.accent.gamma_multiply(0.55)
                            },
                        ),
                        egui::StrokeKind::Outside,
                    );
                    if taken {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if piece.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if piece.drag_stopped() {
                        if let Some(at) = ui.ctx().pointer_interact_pos() {
                            let_go = Some(((*side, *index), at));
                        }
                    }
                }
                // (Over the middle of another piece, the one taken would
                // join it in a group: that piece is filled.)
                let middle = |stood: &egui::Rect, at: egui::Pos2| {
                    let (start, length, here) = if upright {
                        (stood.top(), stood.height(), at.y)
                    } else {
                        (stood.left(), stood.width(), at.x)
                    };
                    let part = (here - start) / length.max(1.0);
                    stood.contains(at) && (0.25..=0.75).contains(&part)
                };
                let taken = pieces.iter().find(|(side, index, _)| {
                    ui.ctx().is_being_dragged(egui::Id::unique((
                        "panel-piece",
                        shown.output,
                        *side,
                        *index,
                    )))
                });
                if let (Some((from_side, from_index, _)), Some(at)) =
                    (taken, ui.ctx().pointer_interact_pos())
                {
                    if let Some((_, _, stood)) = pieces.iter().find(|(side, index, stood)| {
                        (*side, *index) != (*from_side, *from_index) && middle(stood, at)
                    }) {
                        ui.painter().rect_filled(
                            stood.expand(1.0),
                            7.0,
                            ink.accent.gamma_multiply(0.25),
                        );
                    }
                }
                if let Some((from, at)) = let_go {
                    let onto = pieces
                        .iter()
                        .find(|(side, index, stood)| (*side, *index) != from && stood.contains(at))
                        .map(|(side, index, _)| (*side, *index));
                    let grouped = pieces
                        .iter()
                        .find(|(side, index, stood)| (*side, *index) != from && middle(stood, at))
                        .map(|(side, index, _)| (*side, *index));
                    // (Beside the pieces: by the third of the panel it is.)
                    let beside = strip.contains(at).then(|| {
                        let part = if upright {
                            (at.y - strip.top()) / strip.height().max(1.0)
                        } else {
                            (at.x - strip.left()) / strip.width().max(1.0)
                        };
                        let side = if part < 1.0 / 3.0 {
                            0
                        } else if part < 2.0 / 3.0 {
                            1
                        } else {
                            2
                        };
                        (side, usize::MAX)
                    });
                    if let Some(onto) = grouped {
                        asked.module_grouped = Some((from, onto));
                    } else if let Some(to) = onto.or(beside) {
                        asked.module_moved = Some((from, to));
                    }
                }
                asked.pieces = pieces;
            }
            // What the pointer reaches: the strip, or the pieces.
            // (Where its presses go through where nothing stands, what it
            // shows alone, as the pieces are.)
            asked.reach = match bar.style {
                PanelStyle::Bar if !bar.presses_through || shown.editing => vec![strip],
                PanelStyle::Bar | PanelStyle::Islands | PanelStyle::Bare => groups
                    .iter()
                    .flatten()
                    .map(|rect| {
                        if upright {
                            egui::Rect::from_x_y_ranges(
                                strip.x_range(),
                                (rect.top() - padding)..=(rect.bottom() + padding),
                            )
                        } else {
                            egui::Rect::from_x_y_ranges(
                                (rect.left() - padding)..=(rect.right() + padding),
                                strip.y_range(),
                            )
                        }
                    })
                    .collect(),
            };
            if bar.style == PanelStyle::Islands {
                for ((slot, line), piece) in islands.iter().zip(&island_lines).zip(&asked.reach) {
                    let filled = egui::Shape::rect_filled(*piece, radius, background);
                    ui.painter().set(
                        *slot,
                        match cast {
                            Some(cast) => {
                                egui::Shape::Vec(vec![cast.as_shape(*piece, radius).into(), filled])
                            }
                            None => filled,
                        },
                    );
                    if let Some(outline) = outline {
                        ui.painter().set(
                            *line,
                            egui::Shape::rect_stroke(
                                *piece,
                                radius,
                                outline,
                                egui::StrokeKind::Inside,
                            ),
                        );
                    }
                }
            }
            crate::coach::ring_within(ui, strip, radius);
        });
    asked.hint = context
        .data_mut(|data| data.remove_temp::<Option<(egui::Rect, String)>>(hint_id()))
        .flatten();
    if turned != 0.0 {
        // (A notch a command, in whole notches.)
        let notches = |wheel: Option<&mut Wheel>| match wheel {
            Some(wheel) => wheel.steps(turned),
            None => (turned.abs().ceil().max(1.0) as i32) * turned.signum() as i32,
        };
        if let Some(presses) = asked.over_presses.clone() {
            // The wheel over a module is what its `presses` say.
            let steps = notches(wheel.as_deref_mut());
            turn_with(&mut asked, &presses, steps);
        } else if let Some(key) = asked.over_tray.clone() {
            // The wheel over an icon of the tray is its program's.
            let notches = turned.abs().ceil().max(1.0) as i32;
            asked.tray_wheel = Some((key, if turned > 0.0 { notches } else { -notches }));
        } else if asked.over_sound {
            // Away from the user: louder. A notch is five percent.
            let notches = turned.abs().ceil().max(1.0) as i32;
            asked.sound = Some(SoundAsk::Step(if turned > 0.0 { 5 } else { -5 } * notches));
        } else if asked.over_brightness {
            // Away from the user: brighter. A notch is five percent.
            let notches = turned.abs().ceil().max(1.0) as i32;
            asked.brightness = Some(if turned > 0.0 { 5 } else { -5 } * notches);
        } else if let (Some((windows, at)), Some(wheel)) =
            (asked.over_windows.clone(), wheel.as_mut())
        {
            // Over a program's several windows: through them, a notch a
            // window (away from the user: the one before).
            let steps = wheel.steps(turned);
            if steps != 0 && !windows.is_empty() {
                let next = (at as i32 + steps).rem_euclid(windows.len() as i32) as usize;
                asked.go = Some(windows[next]);
            }
        } else if asked.over_ground {
            // On the panel itself: what its `presses` say.
            let steps = notches(wheel.as_deref_mut());
            turn_with(&mut asked, &bar.presses, steps);
        } else if let Some(wheel) = wheel {
            asked.show = wheel.turn(shown.view, turned, std::time::Instant::now());
        }
    }
    asked
}

/// The press of these `presses` that came now, by its button (on the
/// pointer's release, as a press is heard): left, middle, right.
fn pressed_with<'a>(
    ui: &egui::Ui,
    presses: &'a gevrek_model::settings::Presses,
) -> Option<&'a gevrek_model::settings::PressAction> {
    use egui::PointerButton;
    [
        (PointerButton::Primary, &presses.left),
        (PointerButton::Middle, &presses.middle),
        (PointerButton::Secondary, &presses.right),
    ]
    .into_iter()
    .find_map(|(button, action)| {
        action
            .as_ref()
            .filter(|_| ui.input(|input| input.pointer.button_clicked(button)))
    })
}

/// What a press set to do something asks: its command, or nothing.
fn run(asked: &mut Asked, action: &gevrek_model::settings::PressAction) {
    if let Some(json) = action
        .command()
        .and_then(|command| serde_json::to_string(command).ok())
    {
        asked.run.push(json);
    }
}

/// The wheel turned by `steps` notches (away from the user: more) where
/// `presses` say what it does: a command a notch, the way it was turned
/// (ten at the most); a way they say nothing of does nothing.
fn turn_with(asked: &mut Asked, presses: &gevrek_model::settings::Presses, steps: i32) {
    let action = if steps > 0 {
        &presses.wheel_up
    } else {
        &presses.wheel_down
    };
    if let Some(action) = action {
        for _ in 0..steps.unsigned_abs().min(10) {
            run(asked, action);
        }
    }
}

#[cfg(test)]
mod tests;
