//! The windows and the pinned programs.

use super::*;

/// A button of the taskbar is not shorter than this along the panel: a
/// window's picture, or a letter of its name.
pub const TASK_LEAST: f32 = 28.0;

/// A button narrower than this has no room for words beside its picture:
/// the picture alone. (One without a picture: a letter of its name.)
pub(super) const TASK_WORDS: f32 = 72.0;

pub(super) const TASK_WORDS_ALONE: f32 = 48.0;

/// How long the button is that stands for the windows there is no room
/// for.
pub const TASK_MORE: f32 = 30.0;

/// Where the taskbar notes how long it came to be in this frame, for the
/// group it stands in.
pub(super) fn task_long_id() -> egui::Id {
    egui::Id::unique("gevrek panel taskbar long")
}

/// How long each of `count` buttons of the taskbar is, and how many of
/// them stand, in a room of `room` with `gap` between two buttons.
///
/// All of them stand while each has [`TASK_LEAST`] at least: `wanted`
/// long, or shorter where that is more than its share of the room. Where
/// not even that is there, as many of the shortest as there is room for
/// beside the button that has the rest ([`TASK_MORE`]).
pub fn task_fit(room: f32, gap: f32, count: usize, wanted: f32) -> (f32, usize) {
    if count == 0 {
        return (TASK_LEAST, 0);
    }
    let each = (room - gap * (count as f32 - 1.0)) / count as f32;
    if each >= TASK_LEAST {
        return (each.min(wanted.max(TASK_LEAST)), count);
    }
    let fits = ((room - TASK_MORE) / (TASK_LEAST + gap)).floor().max(0.0) as usize;
    (TASK_LEAST, fits.min(count - 1))
}

/// What the windows of one program are known together by: what their
/// picture is looked for by, else what the program calls its windows.
/// None for a window that says neither (it stands alone).
pub(super) fn task_program(task: &Task) -> Option<&str> {
    [task.icon.as_str(), task.class.as_str()]
        .into_iter()
        .map(str::trim)
        .find(|said| !said.is_empty())
}

/// How long the thin line between pins is along the panel.
pub(super) const TASK_LINE_LONG: f32 = 9.0;

/// The sign of a window kept on top (a pin is a program pinned to the
/// panel).
pub const ON_TOP_SIGN: &str = icons::PICTURE_IN_PICTURE;

/// A program pinned to the taskbar, as the panel shows it (the shell
/// finds what it is: see `crate::pins`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pinned {
    /// What it is known by in its list (what a command names it by).
    /// Empty: it is a thin line between pins.
    pub key: String,
    /// What it is called: the program's name, the file's, or its own.
    pub name: String,
    /// What its picture is looked for by (see [`task_icon`]).
    pub icon: String,
    /// The pin as it is written down: which windows are its.
    pub pin: gevrek_system::pins::Pin,
    /// It starts an installed program that is not installed (any more):
    /// it stays, faded, and starts nothing.
    pub missing: bool,
    /// It was started a moment ago and has no window yet: it says so.
    pub starting: bool,
}

impl Pinned {
    /// A thin line between pins.
    pub fn is_line(&self) -> bool {
        self.key.is_empty()
    }

    /// Whether a window is one of its program's.
    pub fn has(&self, task: &Task) -> bool {
        !self.is_line()
            && gevrek_system::pins::is_pins(
                &self.pin,
                &task.facts,
                (!task.app.is_empty()).then_some(task.app.as_str()),
            )
    }
}

/// What the menu of a button of the taskbar is for: a window, a pinned
/// program, or both (a window of a pinned program; a window whose
/// program is installed is named by that program, to pin it).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskTarget {
    pub window: Option<u64>,
    pub pin: Option<String>,
}

impl TaskTarget {
    /// One number for the menu that is open, to know a second press on
    /// the same button.
    pub fn menu_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

impl std::hash::Hash for TaskTarget {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.pin.hash(state);
    }
}

/// What a window's program is known by in the order the taskbar keeps:
/// its installed program, else the strongest of what its window says of
/// itself; a window that says nothing stands by itself.
pub fn task_key(task: &Task) -> String {
    if !task.app.is_empty() {
        return format!("app:{}", task.app.to_lowercase());
    }
    let facts = &task.facts;
    [
        ("aumid", &facts.aumid),
        ("exe", &facts.exe),
        ("id", &facts.app_id),
        ("class", &facts.class),
    ]
    .into_iter()
    .find(|(_, said)| !said.trim().is_empty())
    .map(|(kind, said)| format!("{kind}:{}", said.trim().to_lowercase().replace('\\', "/")))
    .unwrap_or_else(|| format!("lone:{}", task.id))
}

/// One place of the taskbar: a pinned program (with its windows, where
/// it runs), the windows of a program that is not pinned, or a thin line.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot<'a> {
    pub pin: Option<&'a Pinned>,
    pub windows: Vec<&'a Task>,
    /// The line between the pinned programs and the others.
    pub line: bool,
}

impl Slot<'_> {
    /// A thin line: between pins, or after them.
    pub fn is_line(&self) -> bool {
        self.line || self.pin.is_some_and(Pinned::is_line)
    }

    /// What it is known by when it is taken and put down: a pinned
    /// program by its pin, one window by itself, the windows of one
    /// program by the program.
    pub fn key(&self) -> String {
        if self.is_line() {
            return "line".to_string();
        }
        match (self.pin, self.windows.as_slice()) {
            (Some(pin), _) => format!("pin:{}", pin.key),
            (None, [one]) => format!("window:{}", one.id),
            (None, windows) => windows
                .first()
                .map(|task| task_key(task))
                .unwrap_or_default(),
        }
    }

    /// What its program is known by in the order that is kept.
    pub fn program(&self) -> String {
        if self.is_line() {
            return "line".to_string();
        }
        match (self.pin, self.windows.first()) {
            (Some(pin), _) => format!("pin:{}", pin.key),
            (None, Some(task)) => task_key(task),
            (None, None) => String::new(),
        }
    }
}

/// The windows of one program under one button where `together`, else a
/// button each: in the order the windows have (a program's button where
/// its first window is).
pub(super) fn grouped<'a>(
    tasks: impl IntoIterator<Item = &'a Task>,
    together: bool,
) -> Vec<Vec<&'a Task>> {
    if !together {
        return tasks.into_iter().map(|task| vec![task]).collect();
    }
    let mut buttons: Vec<Vec<&Task>> = Vec::new();
    let tasks = tasks.into_iter();
    let mut positions = std::collections::HashMap::with_capacity(tasks.size_hint().0 / 2);
    for task in tasks {
        let Some(program) = task_program(task) else {
            buttons.push(vec![task]);
            continue;
        };
        let at = *positions.entry(program).or_insert_with(|| {
            buttons.push(Vec::new());
            buttons.len() - 1
        });
        buttons[at].push(task);
    }
    buttons
}

/// The places of the taskbar, in the order they stand. `all_fit`: there
/// is room for a button for every window.
///
/// Each pinned program stands where it was pinned: with the windows of
/// its program under it, or (where they stand apart: `grouping`) a
/// button for each of them in its place; one that does not run alone.
/// The programs that are not pinned stand by `running`: after the pinned
/// ones (with a line between, or none), among them where `order` puts
/// them, or not at all. A line stands at neither end, and never twice.
pub fn task_slots<'a>(
    pins: &'a [Pinned],
    tasks: &'a [Task],
    grouping: TaskGrouping,
    all_fit: bool,
    running: RunningPlace,
    order: &[String],
) -> Vec<Slot<'a>> {
    let together = match grouping {
        TaskGrouping::Never => false,
        TaskGrouping::WhenFull => !all_fit,
        TaskGrouping::Always => true,
    };
    // (A window is the first pin's whose program it is.)
    let mut owned = vec![Vec::new(); pins.len()];
    let mut unpinned = Vec::new();
    for task in tasks {
        if let Some(owner) = pins.iter().position(|pin| pin.has(task)) {
            owned[owner].push(task);
        } else if running != RunningPlace::Hidden {
            unpinned.push(task);
        }
    }
    let mut pinned = Vec::with_capacity(pins.len());
    for (pin, windows) in pins.iter().zip(owned) {
        if together || windows.len() <= 1 {
            pinned.push(Slot {
                pin: Some(pin),
                windows,
                line: false,
            });
        } else {
            pinned.extend(windows.into_iter().map(|task| Slot {
                pin: Some(pin),
                windows: vec![task],
                line: false,
            }));
        }
    }
    let loose: Vec<Slot> = grouped(unpinned, together)
        .into_iter()
        .map(|windows| Slot {
            pin: None,
            windows,
            line: false,
        })
        .collect();
    let slots = match running {
        RunningPlace::Mixed => mixed(pinned, loose, order),
        _ => {
            let mut slots = pinned;
            if running == RunningPlace::AfterSeparator && !loose.is_empty() {
                slots.push(Slot {
                    pin: None,
                    windows: Vec::new(),
                    line: true,
                });
            }
            slots.extend(loose);
            slots
        }
    };
    // (No line at an end, nor two together.)
    let mut tidy: Vec<Slot> = Vec::with_capacity(slots.len());
    for slot in slots {
        if slot.is_line() && tidy.last().is_none_or(Slot::is_line) {
            continue;
        }
        tidy.push(slot);
    }
    while tidy.last().is_some_and(Slot::is_line) {
        tidy.pop();
    }
    tidy
}

/// The pinned programs and the others in one run, as `order` has them
/// (what the taskbar keeps of where each was put down): a pinned program
/// it does not name stands after the one pinned before it; a program
/// that is not pinned and that it does not name comes at the end.
pub(super) fn mixed<'a>(
    pinned: Vec<Slot<'a>>,
    loose: Vec<Slot<'a>>,
    order: &[String],
) -> Vec<Slot<'a>> {
    let place = |slot: &Slot| {
        let program = slot.program();
        order
            .iter()
            .position(|known| *known == program)
            .map(|at| at as f64)
    };
    let mut ranked: Vec<(f64, Slot)> = Vec::new();
    let mut last = -1.0;
    for slot in pinned {
        let rank = place(&slot).unwrap_or(last + 0.001);
        last = rank;
        ranked.push((rank, slot));
    }
    for (index, slot) in loose.into_iter().enumerate() {
        let rank = place(&slot).unwrap_or(1.0e9 + index as f64);
        ranked.push((rank, slot));
    }
    // (Stable: two of one rank keep their order.)
    ranked.sort_by(|one, other| one.0.total_cmp(&other.0));
    ranked.into_iter().map(|(_, slot)| slot).collect()
}

/// The buttons of the taskbar: the windows each stands for, in the order
/// the windows have (a program's button where its first window is).
/// `all_fit`: there is room for a button for every window.
pub fn task_buttons(tasks: &[Task], grouping: TaskGrouping, all_fit: bool) -> Vec<Vec<&Task>> {
    let together = match grouping {
        TaskGrouping::Never => false,
        TaskGrouping::WhenFull => !all_fit,
        TaskGrouping::Always => true,
    };
    grouped(tasks, together)
}

/// The windows of these ids as the view has them, in the order asked.
pub fn tasks_of_ids(view: &View, ids: &[u64]) -> Vec<Task> {
    ids.iter()
        .filter_map(|id| {
            view.all_tasks
                .iter()
                .chain(&view.tasks)
                .find(|task| task.id == *id)
                .cloned()
        })
        .collect()
}

/// How strong the words and the line around a minimized window's button
/// are, of the panel's text: fainter than any other button's, and still
/// above seven to one in the high-contrast palettes (white on black, and
/// black on white).
pub(super) const MINIMIZED_INK: f32 = 0.7;

/// How a window's button in the taskbar is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TaskLook {
    pub(super) fill: egui::Color32,
    /// The line around it, where it has one.
    pub(super) outline: Option<egui::Color32>,
    /// The accent's line at its edge: it has the keyboard.
    pub(super) keys_line: bool,
    /// What its picture is drawn through (white: as it is).
    pub(super) picture: egui::Color32,
}

/// The look of a window's button: `text` is the colour its words have,
/// `hovered` that the pointer is over it, `has_keys` that its window has
/// the keyboard, `minimized` that every window it stands for was
/// minimized by the person.
///
/// A minimized window's button is hollow: a line around it in place of a
/// fill, its picture faded, and no line of the accent's (nothing of it is
/// to be seen). That it is hollow says it as well as its colour does, so
/// it reads in a high-contrast palette too.
pub(super) fn task_look(
    text: egui::Color32,
    accent: egui::Color32,
    hovered: bool,
    has_keys: bool,
    minimized: bool,
) -> TaskLook {
    if minimized {
        return TaskLook {
            fill: if hovered {
                text.gamma_multiply(0.10)
            } else {
                egui::Color32::TRANSPARENT
            },
            outline: Some(text.gamma_multiply(MINIMIZED_INK)),
            keys_line: false,
            picture: egui::Color32::WHITE.gamma_multiply(0.5),
        };
    }
    let fill = match (hovered, has_keys) {
        (true, true) => accent.gamma_multiply(0.36),
        (false, true) => accent.gamma_multiply(0.24),
        (true, false) => text.gamma_multiply(0.14),
        (false, false) => text.gamma_multiply(0.06),
    };
    TaskLook {
        fill,
        outline: None,
        keys_line: has_keys,
        picture: egui::Color32::WHITE,
    }
}

/// How long a button that begins to ask for attention bounces, and how
/// high (the first time), in seconds and points.
pub(super) const BOUNCE_TIME: f32 = 1.2;

pub(super) const BOUNCE_HEIGHT: f32 = 6.0;

/// The pill under the button whose window is in use: how long, and how
/// long it takes to slide to another; and how far apart the dots for a
/// button's windows are.
pub(super) const PILL_LONG: f32 = 18.0;

pub(super) const PILL_TIME: f32 = 0.18;

pub(super) const DOT_APART: f32 = 5.5;

/// The colours of a progress that is paused, of one that failed, of a
/// count, and of the glow of a button that asks for attention.
pub(super) const PAUSED: egui::Color32 = egui::Color32::from_rgb(232, 172, 44);

pub(super) const FAILED: egui::Color32 = egui::Color32::from_rgb(226, 72, 72);

pub(super) const COUNT: egui::Color32 = egui::Color32::from_rgb(214, 58, 64);

pub(super) const ATTENTION: egui::Color32 = egui::Color32::from_rgb(255, 168, 64);

/// A place on its way from one to another (`part` from 0 to 1).
pub(super) fn between(from: egui::Rect, to: egui::Rect, part: f32) -> egui::Rect {
    egui::Rect::from_min_max(from.min.lerp(to.min, part), from.max.lerp(to.max, part))
}

/// How long buttons take to grow when the pointer comes, or to shrink
/// back when it goes, in seconds.
pub(super) const MAGNIFY_TIME: f32 = 0.14;

/// How far from the pointer magnification reaches, in buttons.
pub(super) const MAGNIFY_REACH: f32 = 2.5;

/// How a button whose middle is this far along the taskbar from the
/// pointer, and this long, is moved aside and how much larger it is,
/// where the bar grows by `much` (1: twice as large) under the pointer
/// and not at all `reach` away. The bar is stretched as a bell under the
/// pointer, which stays where it is; a button takes what its own stretch
/// of the bar became, so that buttons lie side by side still.
pub(super) fn magnified_at(from: f32, long: f32, reach: f32, much: f32) -> (f32, f32) {
    let reach = reach.max(1.0);
    // (How far a place is moved: the bell summed from the pointer to it.)
    let moved = |at: f32| {
        let part = (at / reach).clamp(-1.0, 1.0);
        much * reach
            * (part / 2.0 + (part * std::f32::consts::PI).sin() / (2.0 * std::f32::consts::PI))
    };
    let (start, end) = (from - long / 2.0, from + long / 2.0);
    let aside = (moved(start) + moved(end)) / 2.0;
    let scale = 1.0 + (moved(end) - moved(start)) / long.max(1.0);
    (aside, scale)
}

/// What a button shows besides its windows, drawn over it: the glow of
/// one that asks for attention (breathing, or still where less motion is
/// asked for), its progress along its edge (a band that moves while its
/// program does not know how far along it is), its count in its upper
/// corner, the program's own small picture in its lower one, and a
/// speaker in the other upper corner where its program plays (crossed
/// where it is muted). Where the speaker is, to be pressed; and whether
/// anything moves.
pub(super) fn draw_extra(
    painter: &egui::Painter,
    place: egui::Rect,
    extra: &Extra,
    accent: egui::Color32,
    text: egui::Color32,
    now: f64,
    still: bool,
) -> (Option<egui::Rect>, bool) {
    use gevrek_system::badges::ProgressState;
    let mut moving = false;
    if extra.urgent {
        let breath = if still {
            0.6
        } else {
            moving = true;
            ((now * std::f64::consts::TAU / 2.0).sin() * 0.5 + 0.5) as f32
        };
        painter.rect_filled(place, 8.0, ATTENTION.gamma_multiply(0.10 + 0.14 * breath));
        painter.rect_stroke(
            place,
            8.0,
            egui::Stroke::new(1.5, ATTENTION.gamma_multiply(0.45 + 0.45 * breath)),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(progress) = extra.badge.progress {
        let trough = egui::Rect::from_min_max(
            egui::pos2(place.left() + 6.0, place.bottom() - 6.5),
            egui::pos2(place.right() - 6.0, place.bottom() - 4.0),
        );
        painter.rect_filled(trough, 1.5, text.gamma_multiply(0.18));
        let colour = match progress.state {
            ProgressState::Going => accent,
            ProgressState::Paused => PAUSED,
            ProgressState::Failed => FAILED,
        };
        let done = match progress.part {
            Some(part) => egui::Rect::from_min_max(
                trough.min,
                egui::pos2(
                    trough.left() + trough.width() * part.clamp(0.0, 1.0),
                    trough.bottom(),
                ),
            ),
            // (Busy: a band a third as long that goes along, round.)
            None => {
                let band = trough.width() / 3.0;
                let start = if still {
                    trough.width() / 3.0
                } else {
                    moving = true;
                    ((now * 0.8).fract() as f32) * (trough.width() + band) - band
                };
                egui::Rect::from_min_max(
                    egui::pos2(trough.left() + start.max(0.0), trough.top()),
                    egui::pos2(
                        (trough.left() + start + band).min(trough.right()),
                        trough.bottom(),
                    ),
                )
            }
        };
        if done.width() > 0.0 {
            painter.rect_filled(done, 1.5, colour);
        }
    }
    if let Some(count) = extra.badge.count {
        let said = if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        };
        let words =
            painter.layout_no_wrap(said, egui::FontId::proportional(9.0), egui::Color32::WHITE);
        let size = egui::vec2((words.size().x + 7.0).max(13.0), 13.0);
        let bubble = egui::Rect::from_min_size(
            egui::pos2(place.right() - size.x - 1.0, place.top() + 1.0),
            size,
        );
        painter.rect_filled(bubble, 6.5, COUNT);
        painter.galley(
            bubble.center() - words.size() / 2.0,
            words,
            egui::Color32::WHITE,
        );
    }
    if let Some(overlay) = &extra.badge.overlay {
        let texture = overlay_texture(painter.ctx(), overlay);
        let corner = egui::Rect::from_min_size(
            place.right_bottom() - egui::vec2(15.0, 16.0),
            egui::Vec2::splat(13.0),
        );
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        painter.image(texture.id(), corner, whole, egui::Color32::WHITE);
    }
    let speaker = (!extra.sounds.is_empty()).then(|| {
        let sign = egui::Rect::from_min_size(
            place.left_top() + egui::vec2(2.0, 1.0),
            egui::Vec2::splat(12.0),
        );
        painter.text(
            sign.center(),
            egui::Align2::CENTER_CENTER,
            if extra.muted {
                icons::SPEAKER_X
            } else {
                icons::SPEAKER_HIGH
            },
            egui::FontId::proportional(10.0),
            if extra.muted {
                text.gamma_multiply(0.6)
            } else {
                text
            },
        );
        sign.expand(3.0)
    });
    (speaker, moving)
}

/// A program's small picture over its button, made into one to draw once
/// (by the picture it is: another picture, another).
pub(super) fn overlay_texture(
    context: &egui::Context,
    picture: &std::sync::Arc<gevrek_system::icons::Picture>,
) -> egui::TextureHandle {
    type Kept = std::collections::HashMap<usize, egui::TextureHandle>;
    let key = std::sync::Arc::as_ptr(picture) as usize;
    let id = egui::Id::unique("gevrek-taskbar-overlays");
    if let Some(texture) = context.data(|data| {
        data.get_temp::<Kept>(id)
            .and_then(|kept| kept.get(&key).cloned())
    }) {
        return texture;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [picture.width as usize, picture.height as usize],
        &picture.pixels,
    );
    let texture = context.load_texture(
        format!("overlay-{key:x}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    context.data_mut(|data| {
        let kept = data.get_temp_mut_or_default::<Kept>(id);
        // (A few: the pictures programs show now.)
        if kept.len() > 32 {
            kept.clear();
        }
        kept.insert(key, texture.clone());
    });
    texture
}

/// The windows of a taskbar in the order the person put their buttons
/// in: those `order` names first, in its order; the others after them,
/// as they came.
pub fn in_order(mut tasks: Vec<Task>, order: &[u64]) -> Vec<Task> {
    if order.is_empty() {
        return tasks;
    }
    let place = |task: &Task| {
        order
            .iter()
            .position(|window| *window == task.id)
            .unwrap_or(usize::MAX)
    };
    // (Stable: what is not named keeps its order among itself.)
    tasks.sort_by_key(place);
    tasks
}

/// The order after the button of `moved` was put down on the button of
/// `onto`: `moved` stands where `onto` stood, and what was between them
/// moves one place towards where `moved` came from. `shown` is the order
/// the buttons stand in now. (A window that is not among them: as it is.)
pub fn reordered(shown: &[u64], moved: u64, onto: u64) -> Vec<u64> {
    let mut order = shown.to_vec();
    let (Some(from), Some(to)) = (
        order.iter().position(|window| *window == moved),
        order.iter().position(|window| *window == onto),
    ) else {
        return order;
    };
    let window = order.remove(from);
    order.insert(to, window);
    order
}

/// What a panel's later modules show on this panel: what all panels
/// show of it, and what this panel's own program wrote.
pub fn extras_of(
    load: Option<gevrek_system::status::Load>,
    gpu: Option<gevrek_system::gpu::Gpu>,
    playing: Option<(String, bool)>,
    custom: &std::collections::HashMap<String, crate::live::Said>,
    panel: &str,
) -> Extras {
    let mine = format!("{panel}/");
    Extras {
        load,
        gpu,
        playing,
        custom: custom
            .iter()
            .filter_map(|(key, line)| {
                let module = key.strip_prefix(&mine)?;
                Some((module.to_string(), line.clone()))
            })
            .collect(),
        remote: 0,
        programs: Vec::new(),
    }
}

/// What the line a panel's module `custom` (or a copy of it) wrote is
/// kept by: the panel's id and the module's name.
pub fn custom_key(panel: &str, module: &str) -> String {
    format!("{panel}/{module}")
}

/// The taskbar: its own button (whose windows it has), the programs
/// pinned to it, and a button for each window. Pinned programs stand in
/// the order they were put in, each lit where it runs (with its windows
/// under it); the windows of the programs that are not pinned stand
/// after them, among them or not at all (`running`). It is never longer
/// than the room it has (`ink.room`): the windows' buttons get shorter,
/// down to a window's picture alone; then the windows of one program
/// stand under one button (where the settings let them); and the windows
/// there is still no room for are behind a button that lists them. A
/// pinned program that does not run always has its place.
pub(super) fn draw_tasks(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
    let (bar, view, accent) = (shown.bar, shown.view, ink.accent);
    let upright = ink.upright;
    let across = across_of(ui, upright);
    // (Along the panel, across it.)
    let along = |long: f32| {
        if upright {
            egui::vec2(across, long)
        } else {
            egui::vec2(long, across)
        }
    };
    let quiet = ink.text.gamma_multiply(0.55);
    // Whose windows it has: every workspace's, or the shown one's. Its
    // own small button says which, and changes it.
    let all = bar.tasks_of_all_workspaces;
    let tasks = if all { &view.all_tasks } else { &view.tasks };
    let pins = shown.pins;
    let gap = if upright {
        ui.spacing().item_spacing.y
    } else {
        ui.spacing().item_spacing.x
    };
    // The room the windows' buttons have: the taskbar's, less its own
    // button (as long as `cell` makes one that has a sign and no words).
    let own = if upright {
        27.0 * ink.size
    } else {
        across.max(26.0 * ink.size)
    };
    let room = (ink.room - own - gap).max(0.0);
    // Along a panel that lies: as wide as the setting says, or narrower
    // when the buttons would not fit beside each other. Down a side: a
    // square each.
    let natural = !upright && bar.task_width == 0;
    let wanted = if upright {
        TASK_LEAST
    } else if natural {
        f32::INFINITY
    } else {
        bar.task_width as f32
    };
    // A pinned program that does not run is a square; a line between
    // pins is thin. What they leave is the windows'.
    let square = if upright {
        TASK_LEAST
    } else {
        across.clamp(TASK_LEAST, 40.0)
    };
    let fixed_room = |slots: &[Slot]| {
        slots
            .iter()
            .filter(|slot| slot.windows.is_empty())
            .map(|slot| {
                gap + if slot.is_line() {
                    TASK_LINE_LONG
                } else {
                    square
                }
            })
            .sum::<f32>()
    };
    let apart = task_slots(
        pins,
        tasks,
        bar.task_grouping,
        true,
        bar.running,
        shown.order,
    );
    let apart_windows = apart.iter().filter(|slot| !slot.windows.is_empty()).count();
    let all_fit = task_fit(
        (room - fixed_room(&apart)).max(0.0),
        gap,
        apart_windows,
        wanted,
    )
    .1 == apart_windows;
    let slots = if all_fit || bar.task_grouping != TaskGrouping::WhenFull {
        apart
    } else {
        task_slots(
            pins,
            tasks,
            bar.task_grouping,
            false,
            bar.running,
            shown.order,
        )
    };
    let window_slots = slots.iter().filter(|slot| !slot.windows.is_empty()).count();
    let (each, fits) = task_fit(
        (room - fixed_room(&slots)).max(0.0),
        gap,
        window_slots,
        wanted,
    );

    // What each button says, and how long it is.
    struct Button<'a> {
        pin: Option<&'a Pinned>,
        /// A thin line between pins.
        line: bool,
        windows: &'a [&'a Task],
        /// The window it shows: the one with the keyboard among its own.
        /// None for a pinned program that does not run.
        chosen: Option<&'a Task>,
        picture: Option<egui::TextureHandle>,
        has_keys: bool,
        /// Every window it stands for is minimized.
        minimized: bool,
        colour: egui::Color32,
        long: f32,
        /// What it is known by when it is taken and put down, and what
        /// its program is known by in the order.
        key: String,
        program: String,
    }
    let font = ink.font(12.5);
    // The windows' buttons there is room for, in order, and those there
    // is no room for.
    let mut windows_drawn = 0;
    let mut hidden: Vec<&Task> = Vec::new();
    let mut drawn: Vec<Button> = Vec::new();
    for slot in &slots {
        let key = slot.key();
        let program = slot.program();
        if slot.is_line() {
            drawn.push(Button {
                pin: slot.pin,
                line: true,
                windows: &[],
                chosen: None,
                picture: None,
                has_keys: false,
                minimized: false,
                colour: quiet,
                long: TASK_LINE_LONG,
                key,
                program,
            });
            continue;
        }
        if slot.windows.is_empty() {
            let pin = slot.pin.expect("a slot without windows is a pin's");
            drawn.push(Button {
                pin: Some(pin),
                line: false,
                windows: &[],
                chosen: None,
                picture: task_picture(ui.ctx(), &pin.icon, ink.tint.is_some()),
                has_keys: false,
                minimized: false,
                colour: if pin.missing {
                    ink.text.gamma_multiply(0.45)
                } else {
                    ink.text.gamma_multiply(0.78)
                },
                long: square,
                key,
                program,
            });
            continue;
        }
        if windows_drawn >= fits {
            hidden.extend(slot.windows.iter().copied());
            continue;
        }
        windows_drawn += 1;
        let windows = slot.windows.as_slice();
        let chosen = windows
            .iter()
            .find(|task| task.focused && task.shown)
            .or_else(|| windows.iter().find(|task| task.focused))
            .or_else(|| windows.iter().find(|task| !task.minimized))
            .copied()
            .unwrap_or(windows[0]);
        let minimized = windows.iter().all(|task| task.minimized);
        // The one with the keyboard stands out, as the shown workspace
        // does among the tabs, more quietly.
        let has_keys = view.focused && windows.iter().any(|task| task.focused && task.shown);
        // (One on a workspace that is not shown reads fainter.)
        let text = if windows.iter().any(|task| task.shown) {
            ink.text
        } else {
            ink.text.gamma_multiply(0.6)
        };
        // (A pinned program's own picture before its window's: the
        // same as where it does not run.)
        let picture = slot
            .pin
            .and_then(|pin| task_picture(ui.ctx(), &pin.icon, ink.tint.is_some()))
            .or_else(|| task_picture(ui.ctx(), &chosen.icon, ink.tint.is_some()));
        drawn.push(Button {
            pin: slot.pin,
            line: false,
            windows,
            chosen: Some(chosen),
            picture,
            has_keys,
            minimized,
            colour: if has_keys {
                text
            } else if minimized {
                text.gamma_multiply(MINIMIZED_INK)
            } else {
                text.gamma_multiply(0.78)
            },
            long: each,
            key,
            program,
        });
    }
    // (Away from the panel's edge: where a button bounces to.)
    let away = match bar.edge {
        PanelEdge::Top => egui::vec2(0.0, 1.0),
        PanelEdge::Left => egui::vec2(1.0, 0.0),
        PanelEdge::Right => egui::vec2(-1.0, 0.0),
        _ => egui::vec2(0.0, -1.0),
    };
    // (The room a button's picture takes before its words, and the count
    // of its windows after them.)
    let before_words = |button: &Button| if button.picture.is_some() { 22.0 } else { 0.0 };
    // (A window kept on top has a sign there, too.)
    let on_top = |button: &Button| button.windows.iter().any(|task| task.on_top);
    let after = |button: &Button| {
        let count = if button.windows.len() > 1 { 16.0 } else { 0.0 };
        count + if on_top(button) { 14.0 } else { 0.0 }
    };
    let label_of = |button: &Button| -> String {
        match (button.chosen, button.pin) {
            (Some(task), _) => task_label(task),
            (None, Some(pin)) => pin.name.clone(),
            (None, None) => String::new(),
        }
    };
    if natural {
        // Each as wide as its words, while they all have room so; else
        // none wider than its share.
        let windows_room = (room - fixed_room(&slots)).max(0.0);
        let wide: Vec<Option<f32>> = drawn
            .iter()
            .map(|button| {
                button.chosen.map(|_| {
                    let words =
                        ui.painter()
                            .layout_no_wrap(label_of(button), font.clone(), button.colour);
                    words.size().x + 18.0 + before_words(button) + after(button)
                })
            })
            .collect();
        let count = wide.iter().flatten().count();
        let together = wide.iter().flatten().sum::<f32>() + gap * (count as f32 - 1.0).max(0.0);
        for (button, wide) in drawn.iter_mut().zip(wide) {
            if let Some(wide) = wide {
                button.long = if together <= windows_room {
                    wide.max(TASK_LEAST)
                } else {
                    wide.clamp(TASK_LEAST, each)
                };
            }
        }
    }

    // How the buttons move: where each was drawn, on its way to where it
    // stands now; the one that is taken and carried; those that came.
    let context = ui.ctx().clone();
    let now = ui.input(|input| input.time);
    // (Less motion, where that is asked: the style has no animation then.)
    let still = ui.style().animation_time <= 0.0;
    let (slide_time, grow_time) = if still {
        (0.0, 0.0)
    } else {
        (moving(ui, TASK_SLIDE), moving(ui, TASK_GROW))
    };
    let motion_id = egui::Id::unique("gevrek-taskbar-motion");
    // (The panel lays its groups out once where nothing is seen, to know
    // how long they are: that reads what is kept and keeps nothing.)
    let measuring = !ui.is_visible();
    let mut motion: Motion = context
        .data_mut(|data| data.get_temp(motion_id))
        .unwrap_or_default();
    // Layout runs off screen before the interactive pass. Registering the
    // same task IDs there can steal clicks and duplicates animation work.
    if measuring && motion.lifted.is_none() && shown.drop_over.is_none() {
        let long = own
            + drawn.iter().map(|button| gap + button.long).sum::<f32>()
            + if hidden.is_empty() {
                0.0
            } else {
                gap + TASK_MORE
            };
        ui.allocate_exact_size(along(long), egui::Sense::hover());
        context.data_mut(|data| data.insert_temp(task_long_id(), long));
        return;
    }
    // Progress, counts and attention only matter when painting.
    let extras: Vec<Extra> = drawn
        .iter()
        .map(|button| {
            if button.line {
                return Extra::default();
            }
            Extra::of(
                shown.lively,
                button.pin.map(|pin| pin.key.as_str()),
                button.windows,
            )
        })
        .collect();
    let reversed = matches!(
        ui.layout().main_dir(),
        egui::Direction::RightToLeft | egui::Direction::BottomUp
    );
    let along_of = |at: egui::Pos2| if upright { at.y } else { at.x };
    let min_along = |place: egui::Rect| if upright { place.top() } else { place.left() };
    // (Places are kept from where the taskbar begins, which goes with
    // the panel when it slides and with what stands before it.)
    let origin = {
        let room = ui.max_rect();
        match (upright, reversed) {
            (false, false) => room.left(),
            (false, true) => room.right(),
            (true, false) => room.top(),
            (true, true) => room.bottom(),
        }
    };
    let pins_open = !bar.pins.is_empty() && !shown.pins_locked;
    // Magnification: how much the buttons grow under the pointer (as far
    // as the panel's thickness lets them; never with less motion), and
    // how much of it there is now (it comes and goes softly).
    let magnify = {
        let thickness = if upright {
            context.content_rect().width()
        } else {
            context.content_rect().height()
        };
        let room = ((thickness - 2.0) / across.max(1.0) - 1.0).max(0.0);
        (f32::from(bar.magnify.min(100)) / 100.0).min(room)
    };
    // (It reaches as far as a few of the taskbar's buttons, as long as
    // they are on the whole.)
    let magnify_reach = {
        let buttons: Vec<f32> = drawn
            .iter()
            .filter(|one| !one.line)
            .map(|one| one.long)
            .collect();
        MAGNIFY_REACH * (buttons.iter().sum::<f32>() / buttons.len().max(1) as f32).max(across)
    };
    let magnified = if magnify > 0.0 && !still && !measuring {
        let over = motion.lifted.is_none()
            && ui
                .input(|input| input.pointer.hover_pos())
                .filter(|at| ui.max_rect().expand(2.0).contains(*at))
                .map(|at| {
                    motion.magnified_at = Some(along_of(at));
                })
                .is_some();
        let strength = context.animate_bool_with_time(
            egui::Id::unique("gevrek-taskbar-magnified"),
            over,
            MAGNIFY_TIME,
        );
        motion
            .magnified_at
            .filter(|_| strength > 0.0)
            .map(|at| (at, magnify * strength))
    } else {
        None
    };

    // The buttons in blocks: a pinned program's windows that have a button
    // each go together, as one.
    let mut blocks: Vec<Block> = Vec::new();
    for (index, button) in drawn.iter().enumerate() {
        match blocks.last_mut() {
            Some(block) if !button.line && !drawn[block.last].line && block.key == button.key => {
                block.last = index;
            }
            _ => blocks.push(Block {
                key: button.key.clone(),
                first: index,
                last: index,
                pinned: button.pin.is_some_and(|pin| !pin.is_line()),
                line: button.line,
                // (The line between the pinned programs and the others.)
                parting: button.line && button.pin.is_none(),
            }),
        }
    }
    // (Where the pointer was last, while something is carried: a system
    // may say the pointer left the panel though the button is held.)
    let pointer = ui
        .input(|input| input.pointer.interact_pos())
        .or(motion.lifted.as_ref().and(motion.pointer));
    // The block that is carried: still held, and still there.
    if let Some(lifted) = &motion.lifted {
        let held = context.is_being_dragged(lifted.grabbed)
            || context.drag_stopped_id() == Some(lifted.grabbed);
        if !held || pointer.is_none() || !blocks.iter().any(|block| block.key == lifted.key) {
            motion.lifted = None;
        }
    }
    let let_go = motion
        .lifted
        .as_ref()
        .is_some_and(|lifted| context.drag_stopped_id() == Some(lifted.grabbed));
    let lifted_block = motion
        .lifted
        .as_ref()
        .and_then(|lifted| blocks.iter().position(|block| block.key == lifted.key));
    // What a button is known by from frame to frame: its block's key and
    // its place in the block; a line by what stands before it.
    let tween_key = |index: usize, block: &Block| -> String {
        if block.line {
            match index.checked_sub(1) {
                Some(previous) => format!("line:{}", drawn[previous].key),
                None => "line:".to_string(),
            }
        } else {
            format!("{}#{}", block.key, index - block.first)
        }
    };
    // Where a block stood in the last frame.
    let reach_of = |motion: &Motion, block: &Block| -> Option<egui::Rect> {
        let mut reach: Option<egui::Rect> = None;
        for index in block.first..=block.last {
            if let Some(home) = motion.homes.get(&tween_key(index, block)) {
                reach = Some(reach.map_or(*home, |reach| reach.union(*home)));
            }
        }
        reach
    };
    let middle_of = |motion: &Motion, block: &Block| {
        reach_of(motion, block).map(|reach| along_of(reach.center()))
    };
    // (The middle of the taskbar's row, across the panel.)
    let row = {
        let room = ui.max_rect();
        if upright {
            room.center().x
        } else {
            room.center().y
        }
    };
    // (Before another, in the order they stand: further from where the
    // taskbar begins is after.)
    let earlier = |one: f32, other: f32| if reversed { one > other } else { one < other };
    // Where a block put down among `candidates` (blocks in their order)
    // goes, with its middle at `at`: in front of the first whose middle
    // is past it.
    let place_among = |motion: &Motion, candidates: &[usize], at: f32| -> usize {
        candidates
            .iter()
            .filter(|candidate| {
                middle_of(motion, &blocks[**candidate]).is_some_and(|middle| earlier(middle, at))
            })
            .count()
    };
    // Put `spot` into `order` in front of the `place`-th of `candidates`
    // (after the last of them where it is past them all).
    fn put_in(order: &mut Vec<Spot>, spot: Spot, candidates: &[usize], place: usize) {
        let at = match candidates.get(place) {
            Some(next) => order
                .iter()
                .position(|known| *known == Spot::Block(*next))
                .unwrap_or(order.len()),
            None => match candidates.last() {
                Some(last) => order
                    .iter()
                    .position(|known| *known == Spot::Block(*last))
                    .map_or(order.len(), |at| at + 1),
                None => 0,
            },
        };
        order.insert(at, spot);
    }
    let mut order: Vec<Spot> = (0..blocks.len()).map(Spot::Block).collect();
    // The carried block: where it would go, or nowhere when it is off the
    // panel (a pin that is let go there is taken off).
    let mut carried: Option<(usize, f32, bool)> = None;
    if let (Some(lifted), Some(index), Some(at)) = (&motion.lifted, lifted_block, pointer) {
        let block = &blocks[index];
        let whole = context.content_rect();
        let across_at = if upright { at.x } else { at.y };
        let (low, high) = if upright {
            (whole.left(), whole.right())
        } else {
            (whole.top(), whole.bottom())
        };
        let off = block.pinned && pins_open && (across_at < low - 6.0 || across_at > high + 6.0);
        let length: f32 = (block.first..=block.last)
            .map(|button| drawn[button].long)
            .sum::<f32>()
            + gap * (block.last - block.first) as f32;
        let start = along_of(at) - lifted.grab;
        let middle = start + length / 2.0;
        order.retain(|spot| *spot != Spot::Block(index));
        if !off {
            let mixed = bar.running == RunningPlace::Mixed;
            let candidates: Vec<usize> = (0..blocks.len())
                .filter(|other| *other != index)
                .filter(|other| {
                    let other = &blocks[*other];
                    if mixed {
                        !other.line
                    } else if block.pinned {
                        other.pinned
                    } else {
                        // (A window's button may go among the pins, and is
                        // pinned there.)
                        (!other.line && !other.pinned)
                            || (pins_open && (other.pinned || other.parting))
                    }
                })
                .collect();
            let place = place_among(&motion, &candidates, middle);
            put_in(&mut order, Spot::Block(index), &candidates, place);
        }
        carried = Some((index, start, off));
    }
    // Something another program drags over the panel: a place among the
    // pins opens where it would be pinned.
    if let (Some(at), true) = (shown.drop_over, pins_open) {
        let candidates: Vec<usize> = (0..blocks.len())
            .filter(|one| blocks[*one].pinned)
            .collect();
        let place = place_among(&motion, &candidates, along_of(at));
        put_in(&mut order, Spot::Phantom, &candidates, place);
        asked.pin_drop = Some(PinPlace {
            before: candidates
                .get(place)
                .and_then(|next| blocks[*next].key.strip_prefix("pin:"))
                .map(str::to_string),
        });
    }

    // The buttons by their numbers (not the lines), as the command that
    // goes to them, and the keyboard, count them.
    let mut number_of: Vec<Option<usize>> = Vec::with_capacity(drawn.len());
    for button in &drawn {
        if button.line {
            number_of.push(None);
            continue;
        }
        number_of.push(Some(asked.numbered.len()));
        let has_keys = button
            .windows
            .iter()
            .find(|task| task.focused && task.shown && view.focused)
            .map(|task| task.id);
        asked.numbered.push(Numbered {
            program: button.pin.map(|pin| pin.key.clone()).or_else(|| {
                button
                    .chosen
                    .map(|task| task.app.clone())
                    .filter(|app| !app.is_empty())
            }),
            pinned: button.pin.is_some(),
            windows: button.windows.iter().map(|task| task.id).collect(),
            chosen: button.chosen.map(|task| task.id),
            has_keys,
        });
    }
    // With the keyboard: the button it is on, and what was pressed on it
    // (Enter, with Shift another window; Shift+F10 its menu).
    let mut key_press: Option<(usize, bool)> = None;
    let mut key_menu: Option<usize> = None;
    if shown.keys && !measuring {
        let count = asked.numbered.len();
        let mut on = motion
            .selected
            .filter(|on| *on < count)
            .or_else(|| {
                asked
                    .numbered
                    .iter()
                    .position(|button| button.has_keys.is_some())
            })
            .unwrap_or(0);
        let (focused, pressed) = ui.input(|input| {
            let pressed: Vec<(egui::Key, egui::Modifiers)> = input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect();
            (input.focused, pressed)
        });
        for (key, modifiers) in pressed {
            use egui::Key;
            let (back, on_key) = if reversed {
                (Key::ArrowRight, Key::ArrowLeft)
            } else {
                (Key::ArrowLeft, Key::ArrowRight)
            };
            match key {
                _ if count == 0 => {}
                Key::Escape => asked.leave_keys = true,
                Key::Home => on = 0,
                Key::End => on = count - 1,
                Key::ArrowUp if upright => on = on.saturating_sub(1),
                Key::ArrowDown if upright => on = (on + 1).min(count - 1),
                _ if key == back => on = on.saturating_sub(1),
                _ if key == on_key => on = (on + 1).min(count - 1),
                Key::Enter | Key::Space => key_press = Some((on, modifiers.shift)),
                Key::F10 if modifiers.shift => key_menu = Some(on),
                _ => {}
            }
        }
        // (The keyboard went elsewhere: the taskbar has it no longer.)
        if motion.had_keyboard && !focused {
            asked.leave_keys = true;
        }
        motion.had_keyboard = focused;
        motion.selected = Some(on);
        if key_press.is_some() {
            asked.leave_keys = true;
        }
    } else if !measuring {
        motion.selected = None;
        motion.had_keyboard = false;
    }
    let selected = motion.selected.filter(|_| shown.keys);
    // What a press on a button is, by the pointer or the keyboard: its
    // number's press, with Shift or not.
    let shift_held = ui.input(|input| input.modifiers.shift);
    let pressed_here = |index: usize, response: &egui::Response| -> Option<bool> {
        if response.clicked() {
            return Some(shift_held);
        }
        let number = number_of[index]?;
        key_press
            .filter(|(on, _)| *on == number)
            .map(|(_, with_shift)| with_shift)
    };
    let menu_here = |index: usize, response: &egui::Response| {
        response.secondary_clicked() || (number_of[index].is_some() && key_menu == number_of[index])
    };
    // Its number where the numbers are shown, and a ring where the
    // keyboard is on it.
    let mark = |painter: &egui::Painter, index: usize, place: egui::Rect| {
        let Some(number) = number_of[index] else {
            return;
        };
        if selected == Some(number) {
            painter.rect_stroke(
                place.expand(1.0),
                9.0,
                egui::Stroke::new(2.0, accent),
                egui::StrokeKind::Outside,
            );
        }
        if shown.numbers && number < 9 {
            let centre = place.left_top() + egui::vec2(7.0, 7.0);
            painter.circle_filled(centre, 6.5, accent);
            painter.text(
                centre,
                egui::Align2::CENTER_CENTER,
                (number + 1).to_string(),
                ink.font(9.5),
                egui::Color32::BLACK,
            );
        }
    };

    // In the order they stand along the panel (where the panel's end is
    // laid out from its edge inwards, the last comes first).
    enum Piece {
        Own,
        Button(usize),
        Phantom,
        More,
    }
    let mut pieces = vec![Piece::Own];
    for spot in &order {
        match spot {
            Spot::Block(index) => {
                pieces.extend((blocks[*index].first..=blocks[*index].last).map(Piece::Button))
            }
            Spot::Phantom => pieces.push(Piece::Phantom),
        }
    }
    if !hidden.is_empty() {
        pieces.push(Piece::More);
    }
    if reversed {
        pieces.reverse();
    }
    let mut reached: Option<egui::Rect> = None;
    let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let mut homes: std::collections::HashMap<String, egui::Rect> = Default::default();
    let mut places: std::collections::HashMap<String, Tween> = Default::default();
    let mut moving = false;
    // Where a button is put, how it is pressed, and what draws it: on a
    // layer of its own, moved from where it was drawn last towards where
    // it stands (or carried under the pointer), and grown when it is new.
    let mut stage = |ui: &mut egui::Ui,
                     motion: &mut Motion,
                     index: usize,
                     long: f32,
                     sense: egui::Sense|
     -> (egui::Rect, egui::Response, egui::Painter) {
        let block_index = blocks
            .iter()
            .position(|block| (block.first..=block.last).contains(&index))
            .expect("every button is in a block");
        let block = &blocks[block_index];
        let key = tween_key(index, block);
        let id = if measuring {
            ui.scope_id().with(("measure-task", &key))
        } else {
            egui::Id::unique(("gevrek-task", &key))
        };
        let carried_here = carried.filter(|(carried, ..)| *carried == block_index);
        // (Off the panel it has no place on it: only the pointer's.)
        let place = match carried_here {
            Some((_, start, true)) => {
                // (Drawn on the panel's row still, faded.)
                let start = if upright {
                    egui::pos2(row - across / 2.0, start)
                } else {
                    egui::pos2(start, row - across / 2.0)
                };
                egui::Rect::from_min_size(start, egui::Vec2::ZERO)
            }
            _ => ui.allocate_exact_size(along(long), egui::Sense::hover()).0,
        };
        let response = ui.interact(place, id, sense);
        let size = along(long);
        let drawn_place = egui::Rect::from_min_size(place.min, size);
        homes.insert(key.clone(), drawn_place);
        let target = min_along(drawn_place) - origin;
        let mut tween = motion.places.get(&key).copied();
        let mut grown = 1.0;
        let offset;
        let layer_order;
        match carried_here {
            Some((_, start, _)) => {
                // Carried: its block's start under the pointer, as it
                // was taken; this button where it is in the block.
                let mut along_block = start;
                let visual: Vec<usize> = if reversed {
                    (block.first..=block.last).rev().collect()
                } else {
                    (block.first..=block.last).collect()
                };
                for one in visual {
                    if one == index {
                        break;
                    }
                    along_block += drawn[one].long + gap;
                }
                let at = along_block - origin;
                offset = at - target;
                tween = Some(Tween::at(at));
                layer_order = egui::Order::Foreground;
            }
            None => {
                match &mut tween {
                    Some(tween) => tween.toward(target, now, slide_time),
                    None => {
                        tween = Some(Tween::at(target));
                        if motion.seen && grow_time > 0.0 {
                            motion.born.insert(key.clone(), now);
                        }
                    }
                }
                let tween = tween.as_ref().expect("set");
                offset = tween.value(now, slide_time) - target;
                if tween.moving(now, slide_time) {
                    moving = true;
                }
                if let Some(born) = motion.born.get(&key) {
                    let part = ((now - born) / grow_time.max(0.001) as f64).clamp(0.0, 1.0) as f32;
                    grown = ease(part);
                    if part < 1.0 {
                        moving = true;
                    }
                }
                layer_order = egui::Order::Middle;
            }
        }
        places.insert(key.clone(), tween.expect("set"));
        let layer = egui::LayerId::new(layer_order, id);
        let centre = drawn_place.center().to_vec2();
        let moved = if upright {
            egui::vec2(0.0, offset)
        } else {
            egui::vec2(offset, 0.0)
        };
        // One that begins to ask for attention bounces, three times, each
        // lower (not where less motion is asked for: it glows alone).
        let mut moved = moved;
        if carried_here.is_none() && extras[index].urgent {
            let since = *motion.urgent.entry(key.clone()).or_insert(now);
            let part = ((now - since) / BOUNCE_TIME as f64) as f32;
            if part < 1.0 && !still {
                let up = (part * 3.0 * std::f32::consts::PI).sin().abs() * (1.0 - part);
                moved += away * BOUNCE_HEIGHT * up;
                moving = true;
            }
        } else if !measuring {
            motion.urgent.remove(&key);
        }
        // Under the pointer it grows, and those beside it move aside.
        let mut grown_by = grown;
        if let (Some((at, much)), None) = (magnified, carried_here) {
            let (aside, scale) = magnified_at(
                along_of(drawn_place.center()) - at,
                long,
                magnify_reach,
                much,
            );
            moved += if upright {
                egui::vec2(0.0, aside)
            } else {
                egui::vec2(aside, 0.0)
            };
            grown_by *= scale;
        }
        if !measuring {
            context.set_transform_layer(
                layer,
                egui::emath::TSTransform::new(moved + centre * (1.0 - grown_by), grown_by),
            );
        }
        let mut painter = ui.painter().clone().with_layer_id(layer);
        painter.set_clip_rect(context.content_rect().expand(across * 4.0));
        let off = carried_here.is_some_and(|(_, _, off)| off);
        painter.multiply_opacity(grown * if off { 0.55 } else { 1.0 });
        (drawn_place, response, painter)
    };
    // A button that is taken begins to be carried, with its block (a
    // pin only where the pins are not locked).
    let take = |motion: &mut Motion, response: &egui::Response, index: usize| {
        if !response.drag_started() || motion.lifted.is_some() {
            return;
        }
        let Some(block) = blocks
            .iter()
            .find(|block| (block.first..=block.last).contains(&index))
        else {
            return;
        };
        if block.line || (block.pinned && !pins_open) {
            return;
        }
        let start = reach_of(motion, block)
            .unwrap_or(response.rect)
            .union(response.rect);
        // (Where it was pressed: a drag is known only once the pointer
        // has gone a little way.)
        let pressed = response.ctx.input(|input| input.pointer.press_origin());
        if let Some(at) = pressed.or(pointer) {
            motion.lifted = Some(Lifted {
                key: block.key.clone(),
                grabbed: response.id,
                grab: along_of(at) - min_along(start),
            });
        }
    };
    let mut phantom_moving = false;
    let mut starting_moved = false;
    let mut extras_moved = false;
    // (Where the pill of the window in use is to stand.)
    let mut pill_to: Option<egui::Rect> = None;
    for piece in pieces {
        let place = match piece {
            Piece::Own => {
                let scope = cell(
                    ui,
                    ink,
                    &Cell {
                        sign: Sign::Font(if all { icons::STACK } else { icons::APP_WINDOW }),
                        words: None,
                        colour: if all { accent } else { quiet },
                        fill: None,
                        pressed: true,
                    },
                )
                .hint(if all {
                    "The windows of every workspace. A press shows this workspace's only."
                } else {
                    "The windows of this workspace. A press shows every workspace's."
                });
                if scope.clicked() {
                    asked.all_tasks = Some(!all);
                }
                scope.rect
            }
            Piece::Phantom => {
                // Where what is dragged over the panel would be pinned:
                // a place that opens, outlined in the accent.
                let (place, _) = ui.allocate_exact_size(along(square), egui::Sense::hover());
                let born = *motion.born.entry("drop".to_string()).or_insert(now);
                let part = if grow_time > 0.0 {
                    ((now - born) / grow_time as f64).clamp(0.0, 1.0) as f32
                } else {
                    1.0
                };
                if part < 1.0 {
                    phantom_moving = true;
                }
                let shown_place = place.shrink(3.0 + 6.0 * (1.0 - ease(part)));
                ui.painter()
                    .rect_filled(shown_place, 8.0, accent.gamma_multiply(0.16));
                ui.painter().rect_stroke(
                    shown_place,
                    8.0,
                    egui::Stroke::new(1.5, accent.gamma_multiply(0.9)),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    shown_place.center(),
                    egui::Align2::CENTER_CENTER,
                    "+",
                    ink.font(15.0),
                    accent,
                );
                place
            }
            Piece::Button(index) if drawn[index].line => {
                // A thin line between pins, or between the pinned
                // programs and the others.
                let (place, _, painter) =
                    stage(ui, &mut motion, index, TASK_LINE_LONG, egui::Sense::hover());
                let line = if upright {
                    egui::Rect::from_center_size(place.center(), egui::vec2(across * 0.5, 1.0))
                } else {
                    egui::Rect::from_center_size(place.center(), egui::vec2(1.0, across * 0.55))
                };
                painter.rect_filled(line, 0.0, quiet.gamma_multiply(0.7));
                place
            }
            Piece::Button(index) if drawn[index].chosen.is_none() => {
                // A pinned program that does not run: its picture alone
                // (a letter of its name where it has none), lit under
                // the pointer. A press starts it.
                let button = &drawn[index];
                let pin = button.pin.expect("a pinned program");
                let long = button.long;
                let (place, response, painter) =
                    stage(ui, &mut motion, index, long, egui::Sense::click_and_drag());
                let button = &drawn[index];
                take(&mut motion, &response, index);
                if response.hovered() && motion.lifted.is_none() {
                    painter.rect_filled(place, 8.0, ink.text.gamma_multiply(0.14));
                }
                if pin.starting {
                    // Started, its window not there yet: it breathes (or,
                    // with less motion, is lit and dotted).
                    let breath = if still {
                        0.5
                    } else {
                        starting_moved = true;
                        ((now * std::f64::consts::TAU / 1.2).sin() * 0.5 + 0.5) as f32
                    };
                    painter.rect_filled(place, 8.0, accent.gamma_multiply(0.10 + 0.18 * breath));
                    for dot in 0..3 {
                        let lit = if still {
                            0.8
                        } else {
                            let phase = (now * 2.5 - dot as f64 * 0.25).rem_euclid(1.0) as f32;
                            0.35 + 0.65 * (1.0 - (phase * 2.0 - 1.0).abs())
                        };
                        let at = if upright {
                            egui::pos2(
                                place.right() - 3.0,
                                place.center().y + (dot as f32 - 1.0) * 4.0,
                            )
                        } else {
                            egui::pos2(
                                place.center().x + (dot as f32 - 1.0) * 4.0,
                                place.bottom() - 3.0,
                            )
                        };
                        painter.circle_filled(at, 1.4, accent.gamma_multiply(lit));
                    }
                }
                let side = if upright {
                    18.0
                } else {
                    18.0_f32.min(place.height() - 6.0)
                };
                match &button.picture {
                    Some(picture) => {
                        painter.image(
                            picture.id(),
                            egui::Rect::from_center_size(place.center(), egui::Vec2::splat(side)),
                            whole,
                            tinted(
                                ink,
                                if pin.missing {
                                    egui::Color32::WHITE.gamma_multiply(0.4)
                                } else {
                                    egui::Color32::WHITE
                                },
                            ),
                        );
                    }
                    None => {
                        let letter = pin
                            .name
                            .chars()
                            .next()
                            .map(|letter| letter.to_uppercase().to_string())
                            .unwrap_or_default();
                        painter.text(
                            place.center(),
                            egui::Align2::CENTER_CENTER,
                            letter,
                            ink.font(13.0),
                            button.colour,
                        );
                    }
                }
                let (speaker, extra_moving) = if motion.lifted.is_none() {
                    draw_extra(
                        &painter,
                        place,
                        &extras[index],
                        accent,
                        ink.text,
                        now,
                        still,
                    )
                } else {
                    (None, false)
                };
                extras_moved |= extra_moving;
                let on_speaker = speaker.is_some_and(|speaker| {
                    response.clicked()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|at| speaker.contains(at))
                });
                if on_speaker {
                    asked.mute = Some(extras[index].sounds.clone());
                }
                if pin.missing {
                    // Not installed (any more): said in its corner.
                    painter.text(
                        place.right_bottom() - egui::vec2(4.0, 2.0),
                        egui::Align2::RIGHT_BOTTOM,
                        "?",
                        ink.font(10.0),
                        ink.text,
                    );
                }
                mark(&painter, index, place);
                let words = extras[index].words();
                let response = if pin.missing {
                    response.hint(format!(
                        "{} is not installed. Its pin stays, and works again when it is.",
                        pin.name
                    ))
                } else if pin.starting {
                    response.hint(format!("{}{words} is starting.", pin.name))
                } else {
                    response.hint(format!("{}{words}. A press opens it.", pin.name))
                };
                if (pressed_here(index, &response).is_some() || response.middle_clicked())
                    && !pin.missing
                    && !on_speaker
                {
                    asked.open_pin = Some(pin.key.clone());
                }
                if menu_here(index, &response) {
                    asked.task_extra = Some((extras[index].clone(), Vec::new()));
                    asked.task_actions = Some((
                        response.rect,
                        TaskTarget {
                            window: None,
                            pin: Some(pin.key.clone()),
                        },
                    ));
                }
                place
            }
            Piece::Button(index) => {
                let button = &drawn[index];
                let chosen = button.chosen.expect("a button with windows");
                let many = button.windows.len() > 1;
                // (No room for words: its picture alone, or a letter.)
                let narrow = upright
                    || button.long
                        < if button.picture.is_some() {
                            TASK_WORDS
                        } else {
                            TASK_WORDS_ALONE
                        };
                let label = label_of(button);
                let said = if !narrow {
                    label
                } else if button.picture.is_none() {
                    label
                        .chars()
                        .next()
                        .map(|letter| letter.to_uppercase().to_string())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let mut job =
                    egui::text::LayoutJob::simple_singleline(said, font.clone(), button.colour);
                if !narrow {
                    // A button is as wide as it is, whatever its title
                    // says: a title that changes moves no button.
                    job.wrap = egui::text::TextWrapping::truncate_at_width(
                        (button.long - 18.0 - before_words(button) - after(button)).max(8.0),
                    );
                }
                let words = ui.fonts_mut(|fonts| fonts.layout_job(job));
                // (Pressed, or taken and put down at another place.)
                let long = button.long;
                let (place, response, painter) =
                    stage(ui, &mut motion, index, long, egui::Sense::click_and_drag());
                let button = &drawn[index];
                take(&mut motion, &response, index);
                if !many && response.hovered() && !response.dragged() {
                    asked.over_task = Some((place, chosen.id));
                }
                let look = task_look(
                    ink.text,
                    accent,
                    response.hovered() && motion.lifted.is_none(),
                    button.has_keys,
                    button.minimized,
                );
                painter.rect_filled(place, 8.0, look.fill);
                if look.keys_line {
                    painter.rect_stroke(
                        place,
                        8.,
                        egui::Stroke::new(1., accent.gamma_multiply(0.42)),
                        egui::StrokeKind::Inside,
                    );
                }
                if let Some(outline) = look.outline {
                    painter.rect_stroke(
                        place,
                        8.0,
                        egui::Stroke::new(1.0, outline),
                        egui::StrokeKind::Inside,
                    );
                }
                // Its windows at its edge: a dot for each (four at most),
                // the one in use a pill of the accent's instead, which
                // slides to another button when that one's window comes
                // into use (drawn after the buttons).
                {
                    let count = button.windows.len().clamp(1, 4);
                    let dots = if look.keys_line { count - 1 } else { count };
                    let whole_long = if look.keys_line {
                        PILL_LONG + dots as f32 * DOT_APART
                    } else {
                        (dots as f32 - 1.0).max(0.0) * DOT_APART
                    };
                    let at_edge = |along: f32| {
                        if upright {
                            egui::pos2(place.left() + 2.0, place.center().y + along)
                        } else {
                            egui::pos2(place.center().x + along, place.bottom() - 2.0)
                        }
                    };
                    let mut along = -whole_long / 2.0;
                    if look.keys_line {
                        let centre = at_edge(along + PILL_LONG / 2.0);
                        let size = if upright {
                            egui::vec2(2.5, PILL_LONG)
                        } else {
                            egui::vec2(PILL_LONG, 2.5)
                        };
                        pill_to = Some(egui::Rect::from_center_size(centre, size));
                        along += PILL_LONG + DOT_APART / 2.0;
                    }
                    let dot = button.colour.gamma_multiply(0.75);
                    for _ in 0..dots {
                        painter.circle_filled(at_edge(along), 1.6, dot);
                        along += DOT_APART;
                    }
                }
                match (&button.picture, narrow) {
                    (Some(picture), true) => {
                        let side = if upright { 18.0 } else { 16.0 };
                        painter.image(
                            picture.id(),
                            egui::Rect::from_center_size(place.center(), egui::Vec2::splat(side)),
                            whole,
                            tinted(ink, look.picture),
                        );
                    }
                    (Some(picture), false) => {
                        painter.image(
                            picture.id(),
                            egui::Rect::from_center_size(
                                egui::pos2(place.left() + 17.0, place.center().y),
                                egui::Vec2::splat(16.0),
                            ),
                            whole,
                            tinted(ink, look.picture),
                        );
                        painter.galley(
                            egui::pos2(
                                place.left() + 9.0 + before_words(button),
                                place.center().y - words.size().y / 2.0,
                            ),
                            words,
                            button.colour,
                        );
                    }
                    (None, true) => {
                        painter.galley(place.center() - words.size() / 2.0, words, button.colour);
                    }
                    (None, false) => {
                        // (In the middle of what the count leaves.)
                        let middle = place.center() - egui::vec2(after(button) / 2.0, 0.0);
                        painter.galley(middle - words.size() / 2.0, words, button.colour);
                    }
                }
                if many {
                    // How many windows it stands for: after its words,
                    // or small in its corner where it has none.
                    let count = button.windows.len().to_string();
                    if narrow {
                        painter.text(
                            place.right_bottom() - egui::vec2(2.0, 1.0),
                            egui::Align2::RIGHT_BOTTOM,
                            count,
                            ink.font(9.0),
                            ink.text,
                        );
                    } else {
                        painter.text(
                            egui::pos2(place.right() - 8.0, place.center().y),
                            egui::Align2::RIGHT_CENTER,
                            count,
                            ink.font(11.0),
                            quiet,
                        );
                    }
                }
                if on_top(button) {
                    // Kept on top: a sign of the accent's, before the
                    // count where there are words, else small in its
                    // upper corner (the count has the lower one).
                    let (at, size) = if narrow {
                        (place.right_top() + egui::vec2(-5.0, 5.0), 9.0)
                    } else {
                        let count = if many { 16.0 } else { 0.0 };
                        (
                            egui::pos2(place.right() - 13.0 - count, place.center().y),
                            11.0,
                        )
                    };
                    painter.text(
                        at,
                        egui::Align2::CENTER_CENTER,
                        ON_TOP_SIGN,
                        ink.sign_font(size),
                        accent,
                    );
                }
                let (speaker, extra_moving) = if motion.lifted.is_none() {
                    draw_extra(
                        &painter,
                        place,
                        &extras[index],
                        accent,
                        ink.text,
                        now,
                        still,
                    )
                } else {
                    (None, false)
                };
                extras_moved |= extra_moving;
                let on_speaker = speaker.is_some_and(|speaker| {
                    response.clicked()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|at| speaker.contains(at))
                });
                if on_speaker {
                    asked.mute = Some(extras[index].sounds.clone());
                }
                let words = extras[index].words();
                mark(&painter, index, place);
                // (What the other button's menu is for: this window, and
                // its pin where it has one.)
                let target = TaskTarget {
                    window: Some(chosen.id),
                    pin: button
                        .pin
                        .map(|pin| pin.key.clone())
                        .or_else(|| (!chosen.app.is_empty()).then(|| chosen.app.clone())),
                };
                // (Shift and a press: another window of its program.)
                let pressed = if on_speaker {
                    None
                } else {
                    pressed_here(index, &response)
                };
                let open_another = target.pin.clone().filter(|_| pressed == Some(true));
                if many {
                    let ids: Vec<u64> = button.windows.iter().map(|task| task.id).collect();
                    // (The one in use among them, else the one it shows.)
                    let in_use = button
                        .windows
                        .iter()
                        .position(|task| task.focused && task.shown && view.focused);
                    let at = in_use
                        .or_else(|| button.windows.iter().position(|task| task.id == chosen.id))
                        .unwrap_or(0);
                    let cycle = bar.task_press == TaskPress::Cycle;
                    let response = response.hint_in_use(if cycle {
                        format!(
                            "{} windows: {}{words}. A press goes to the next, the wheel through them.",
                            button.windows.len(),
                            label_of(button)
                        )
                    } else {
                        format!(
                            "{} windows: {}{words}. A press lists them, the wheel goes through them.",
                            button.windows.len(),
                            label_of(button)
                        )
                    }, in_use.is_some());
                    if response.hovered() && motion.lifted.is_none() {
                        asked.over_windows = Some((ids.clone(), at));
                    }
                    if pressed.is_some() {
                        match open_another {
                            Some(pin) => asked.open_pin = Some(pin),
                            // Through them: the next after the one in use,
                            // or the one it shows.
                            None if cycle => {
                                asked.go = Some(match in_use {
                                    Some(in_use) => ids[(in_use + 1) % ids.len()],
                                    None => chosen.id,
                                })
                            }
                            // The windows it stands for, to choose one from.
                            None => asked.task_menu = Some((response.rect, ids)),
                        }
                    }
                    if menu_here(index, &response) {
                        asked.task_extra = Some((
                            extras[index].clone(),
                            button.windows.iter().map(|task| task.id).collect(),
                        ));
                        asked.task_actions = Some((response.rect, target));
                    }
                } else {
                    let response = if button.minimized {
                        response.hint(format!(
                            "{}{words} (minimized). A press brings it back.",
                            chosen.title
                        ))
                    } else if chosen.on_top {
                        response.hint_in_use(
                            format!("{}{words} (kept on top)", chosen.title),
                            chosen.focused && view.focused,
                        )
                    } else {
                        response.hint_in_use(
                            format!("{}{words}", chosen.title),
                            chosen.focused && view.focused,
                        )
                    };
                    if pressed.is_some() {
                        match open_another {
                            Some(pin) => asked.open_pin = Some(pin),
                            None if !button.has_keys => asked.go = Some(chosen.id),
                            // The window in use, pressed again.
                            None if bar.task_press == TaskPress::Minimize => asked.minimize = true,
                            None => {}
                        }
                    }
                    // The middle button closes the window, as on a tab.
                    if response.middle_clicked() {
                        asked.close_window = Some(chosen.id);
                    }
                    // The other button: the menu of what can be done with
                    // the window (`task_lines`).
                    if menu_here(index, &response) {
                        asked.task_extra = Some((
                            extras[index].clone(),
                            button.windows.iter().map(|task| task.id).collect(),
                        ));
                        asked.task_actions = Some((response.rect, target));
                    }
                }
                place
            }
            Piece::More => {
                // Those there is no room for are said to be there, and a
                // press lists them. (It is the accent's where the window
                // with the keyboard is among them.)
                let (place, response) =
                    ui.allocate_exact_size(along(TASK_MORE), egui::Sense::click());
                let has_keys = view.focused && hidden.iter().any(|task| task.focused && task.shown);
                let fill = match (response.hovered(), has_keys) {
                    (true, true) => accent.gamma_multiply(0.36),
                    (false, true) => accent.gamma_multiply(0.24),
                    (true, false) => ink.text.gamma_multiply(0.14),
                    (false, false) => ink.text.gamma_multiply(0.06),
                };
                ui.painter().rect_filled(place, 8.0, fill);
                ui.painter().text(
                    place.center(),
                    egui::Align2::CENTER_CENTER,
                    if hidden.len() > 99 {
                        "+".to_string()
                    } else {
                        format!("+{}", hidden.len())
                    },
                    ink.font(if hidden.len() > 9 { 10.5 } else { 12.0 }),
                    if has_keys { ink.text } else { quiet },
                );
                let response = response.hint(format!(
                    "{} more windows. A press lists them.",
                    hidden.len()
                ));
                if response.clicked() {
                    let ids = hidden.iter().map(|task| task.id).collect();
                    asked.task_menu = Some((response.rect, ids));
                }
                place
            }
        };
        // (One carried off the panel takes no room on it.)
        if place.area() > 0.0 {
            reached = Some(reached.map_or(place, |reached| reached.union(place)));
        }
    }
    // The buttons in the order they stand, for the order that is kept.
    asked.slots = drawn
        .iter()
        .filter(|button| !button.line)
        .map(|button| (button.key.clone(), button.program.clone()))
        .collect();
    // The carried block was let go: where it stands now is kept, it is
    // pinned where it was put among the pins, or it is taken off where it
    // was let go off the panel (in a puff).
    if let (true, Some((index, start, off))) = (let_go, carried) {
        let block = &blocks[index];
        if off {
            if let Some(pin) = drawn[block.first].pin {
                asked.unpin = Some(pin.key.clone());
                if !still {
                    let centre = if upright {
                        egui::pos2(row, start + square / 2.0)
                    } else {
                        egui::pos2(start + square / 2.0, row)
                    };
                    motion.puffs.push((centre, now));
                }
            }
        } else {
            let spots: Vec<usize> = order
                .iter()
                .filter_map(|spot| match spot {
                    Spot::Block(one) => Some(*one),
                    Spot::Phantom => None,
                })
                .collect();
            let parting = spots.iter().position(|one| blocks[*one].parting);
            let now_at = spots.iter().position(|one| *one == index).unwrap_or(0);
            let among_pins = !block.pinned
                && bar.running != RunningPlace::Mixed
                && blocks.iter().any(|one| one.parting)
                && parting.is_some_and(|parting| now_at < parting);
            if among_pins {
                let next = spots[now_at + 1..]
                    .iter()
                    .map(|one| &blocks[*one])
                    .take_while(|one| !one.parting)
                    .find(|one| one.pinned)
                    .and_then(|one| one.key.strip_prefix("pin:"))
                    .map(str::to_string);
                if let Some(chosen) = drawn[block.first].chosen {
                    asked.window_pinned = Some((chosen.id, PinPlace { before: next }));
                }
            } else {
                let keys = |spots: &[usize]| -> Vec<String> {
                    spots
                        .iter()
                        .map(|one| &blocks[*one])
                        .filter(|one| !one.line)
                        .map(|one| one.key.clone())
                        .collect()
                };
                let was: Vec<usize> = (0..blocks.len()).collect();
                let (was, is) = (keys(&was), keys(&spots));
                if was != is {
                    if let Some(onto) = is
                        .iter()
                        .position(|key| *key == block.key)
                        .and_then(|at| was.get(at))
                    {
                        asked.slot_moved = Some((block.key.clone(), onto.clone()));
                    }
                }
            }
        }
        motion.lifted = None;
    }
    if measuring {
        // (Its length, as below; nothing else.)
        let long = reached.map_or(0.0, |reached| {
            if upright {
                reached.height()
            } else {
                reached.width()
            }
        });
        context.data_mut(|data| data.insert_temp(task_long_id(), long));
        return;
    }
    if motion.lifted.is_some() {
        context.set_cursor_icon(egui::CursorIcon::Grabbing);
        // (No word about what the pointer passes over while it carries
        // something; where it would take a pin off, that.)
        let words = carried.filter(|(.., off)| *off).and_then(|(index, ..)| {
            drawn[blocks[index].first]
                .pin
                .map(|pin| format!("Let go to unpin {}", pin.name))
        });
        let noted = words.and_then(|words| {
            pointer.map(|at| {
                (
                    egui::Rect::from_center_size(at, egui::Vec2::splat(24.0)),
                    words,
                )
            })
        });
        context.data_mut(|data| data.insert_temp(hint_id(), noted));
    }
    moving |= phantom_moving || starting_moved || extras_moved;
    // The pill of the window in use: where its button is, slid there from
    // where it was (at once where less motion is asked for).
    match (motion.pill, pill_to) {
        (_, None) => motion.pill = None,
        (None, Some(to)) => motion.pill = Some((to, to, now)),
        (Some((from, before, since)), Some(to)) if before != to => {
            let part = ((now - since) / PILL_TIME as f64).clamp(0.0, 1.0) as f32;
            let at = if still {
                to
            } else {
                between(from, before, ease(part))
            };
            motion.pill = Some((at, to, now));
        }
        _ => {}
    }
    if let Some((from, to, since)) = motion.pill {
        let part = ((now - since) / PILL_TIME as f64).clamp(0.0, 1.0) as f32;
        let at = if still {
            to
        } else {
            between(from, to, ease(part))
        };
        if part < 1.0 && !still {
            moving = true;
        }
        if motion.lifted.is_none() {
            let painter = context.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("gevrek-taskbar-pill"),
            ));
            painter.rect_filled(at, 1.5, accent);
        }
    }
    // A pin that was taken off goes in a puff: a ring that grows and
    // fades, and bits that fly from it.
    motion
        .puffs
        .retain(|(_, since)| now - since < PUFF_TIME as f64);
    if !motion.puffs.is_empty() {
        let painter = context.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("gevrek-taskbar-puffs"),
        ));
        for (centre, since) in &motion.puffs {
            let part = ((now - since) / PUFF_TIME as f64) as f32;
            let fading = (1.0 - part).powi(2);
            painter.circle_stroke(
                *centre,
                5.0 + 13.0 * ease(part),
                egui::Stroke::new(
                    2.0 * (1.0 - part) + 0.5,
                    ink.text.gamma_multiply(0.7 * fading),
                ),
            );
            for bit in 0..8 {
                let angle = bit as f32 * std::f32::consts::TAU / 8.0 + 0.3;
                let reach = 4.0 + 18.0 * ease(part);
                let at = *centre + egui::vec2(angle.cos(), angle.sin()) * reach;
                painter.circle_filled(at, 1.8 * (1.0 - part) + 0.4, accent.gamma_multiply(fading));
            }
        }
        moving = true;
    }
    // (A place that opened for something dragged over the panel opens
    // again the next time.)
    if shown.drop_over.is_none() {
        motion.born.remove("drop");
    }
    // Those that are no longer there are forgotten; one that comes back
    // grows again.
    motion.born.retain(|key, born| {
        (places.contains_key(key) || key == "drop") && now - *born < grow_time as f64 + 0.1
    });
    motion.urgent.retain(|key, _| places.contains_key(key));
    motion.places = places;
    motion.homes = homes;
    motion.pointer = pointer;
    motion.seen = true;
    if moving {
        context.request_repaint();
    }
    context.data_mut(|data| data.insert_temp(motion_id, motion));
    // How long it came to be: its group gives the rest of its room to
    // what else stands in it.
    let long = reached.map_or(0.0, |reached| {
        if upright {
            reached.height()
        } else {
            reached.width()
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(task_long_id(), long));
}

/// How long a button of the taskbar takes to slide to its new place, and
/// to grow when it comes, in seconds.
pub(super) const TASK_SLIDE: f32 = 0.2;

pub(super) const TASK_GROW: f32 = 0.22;

/// How long the puff of a pin that is taken off lasts.
pub(super) const PUFF_TIME: f32 = 0.42;

/// Fast at first, slow at the end.
pub(super) fn ease(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    1.0 - (1.0 - part).powi(3)
}

/// A value on its way from one to another, from a moment on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tween {
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) since: f64,
}

impl Tween {
    pub(super) fn at(value: f32) -> Tween {
        Tween {
            from: value,
            to: value,
            since: 0.0,
        }
    }

    pub(super) fn value(&self, now: f64, time: f32) -> f32 {
        if time <= 0.0 {
            return self.to;
        }
        let part = ((now - self.since) / time as f64) as f32;
        self.from + (self.to - self.from) * ease(part)
    }

    pub(super) fn moving(&self, now: f64, time: f32) -> bool {
        self.from != self.to && now - self.since < time as f64
    }

    /// On its way to another value from where it is now.
    pub(super) fn toward(&mut self, to: f32, now: f64, time: f32) {
        if (to - self.to).abs() > 0.01 {
            self.from = self.value(now, time);
            self.to = to;
            self.since = now;
        }
    }
}

/// What the taskbar keeps of its buttons from frame to frame.
#[derive(Debug, Clone, Default)]
pub(super) struct Motion {
    /// Where each was drawn (from where the taskbar begins), and on its
    /// way to.
    pub(super) places: std::collections::HashMap<String, Tween>,
    /// Where each stood in the last frame.
    pub(super) homes: std::collections::HashMap<String, egui::Rect>,
    /// When those that came came.
    pub(super) born: std::collections::HashMap<String, f64>,
    /// The block that is taken and carried.
    pub(super) lifted: Option<Lifted>,
    /// Where pins were taken off, and when.
    pub(super) puffs: Vec<(egui::Pos2, f64)>,
    /// Where the pointer was in the last frame.
    pub(super) pointer: Option<egui::Pos2>,
    /// The button the keyboard is on (by its number), while the taskbar
    /// has it; and whether the panel had the keyboard in the last frame.
    pub(super) selected: Option<usize>,
    pub(super) had_keyboard: bool,
    /// A frame was drawn before (the first draws nothing growing).
    pub(super) seen: bool,
    /// The buttons that ask for attention (by their keys), and since
    /// when: they bounce when they begin.
    pub(super) urgent: std::collections::HashMap<String, f64>,
    /// The pill under the button whose window is in use: from where, to
    /// where, since when.
    pub(super) pill: Option<(egui::Rect, egui::Rect, f64)>,
    /// Where along the taskbar the pointer was last over it, for the
    /// buttons that grow under it to shrink back around that place.
    pub(super) magnified_at: Option<f32>,
}

#[derive(Debug, Clone)]
pub(super) struct Lifted {
    /// Its block's key.
    pub(super) key: String,
    /// The button that was taken.
    pub(super) grabbed: egui::Id,
    /// How far along the block from its start it was taken.
    pub(super) grab: f32,
}

/// Buttons that go together: a pinned program's windows with a button
/// each; else one button.
#[derive(Debug, Clone)]
pub(super) struct Block {
    pub(super) key: String,
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) pinned: bool,
    pub(super) line: bool,
    pub(super) parting: bool,
}

/// What stands along the taskbar, in its order: a block, or the place
/// that opens for something dragged over the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    Block(usize),
    Phantom,
}

/// How many windows the list of them shows at once (more are scrolled).
pub(super) const TASK_LINES: usize = 12;
