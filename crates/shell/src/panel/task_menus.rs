//! What opens from a button of the taskbar.

use super::*;

/// How large the list of windows under a button of the taskbar is, in
/// points.
pub fn task_menu_size(count: usize) -> egui::Vec2 {
    egui::vec2(340.0, 14.0 + 32.0 * count.clamp(1, TASK_LINES) as f32)
}

/// The list under a button of the taskbar that stands for several
/// windows: each with its picture and its title, the one with the
/// keyboard marked. The window that was pressed, if one was.
pub fn task_menu(ui: &mut egui::Ui, palette: &theme::Palette, tasks: &[Task]) -> Option<u64> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            let (on, chose) = menu_keys(ui.ctx(), tasks.len(), |_| true, false);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (index, task) in tasks.iter().enumerate() {
                        let words = if task.title.trim().is_empty() {
                            task.class.trim()
                        } else {
                            task.title.trim()
                        };
                        let name: String = words.chars().take(42).collect();
                        // (A minimized one in the quiet colour, its
                        // picture faded, and said to be: as its button.)
                        let label = if task.minimized {
                            egui::RichText::new(format!("{name} (minimized)"))
                                .size(13.0)
                                .color(palette.muted)
                        } else {
                            egui::RichText::new(name).size(13.0)
                        };
                        let marked = task.focused && task.shown;
                        let faded = if task.minimized {
                            egui::Color32::WHITE.gamma_multiply(0.5)
                        } else {
                            egui::Color32::WHITE
                        };
                        let button = match task_picture(ui.ctx(), &task.icon, false) {
                            Some(picture) => egui::Button::image_and_text(
                                egui::Image::new((picture.id(), egui::Vec2::splat(16.0)))
                                    .tint(faded),
                                label,
                            )
                            .selected(marked),
                            None => egui::Button::selectable(marked, label),
                        }
                        .min_size(egui::vec2(ui.available_width(), 28.0));
                        let response = ui.add(button);
                        if on == Some(index) {
                            menu_mark(ui, response.rect, palette);
                            response.scroll_to_me(None);
                        }
                        if response.clicked() || (chose && on == Some(index)) {
                            chosen = Some(task.id);
                        }
                    }
                });
        });
    chosen
}

/// The pictures of a program's windows, a row of them (two rows at most
/// before they scroll), in points.
pub fn window_pictures_size(count: usize) -> egui::Vec2 {
    let across = count.clamp(1, WINDOW_PICTURES_ROW);
    let rows = count.div_ceil(WINDOW_PICTURES_ROW).clamp(1, 2);
    egui::vec2(
        12.0 + across as f32 * (WINDOW_PICTURE.x + 8.0),
        12.0 + rows as f32 * (WINDOW_PICTURE.y + 30.0),
    )
}

/// How large a window's picture is in the list of them, and how many
/// stand in a row.
pub(super) const WINDOW_PICTURE: egui::Vec2 = egui::vec2(208.0, 130.0);

pub(super) const WINDOW_PICTURES_ROW: usize = 4;

/// The windows of a program's button with their pictures (`picture`: a
/// window's, once it was taken; until then its program's icon), each
/// with its title under it, the one with the keyboard marked. The window
/// that was pressed, if one was.
pub fn window_pictures(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    tasks: &[Task],
    picture: &dyn Fn(u64) -> Option<(egui::TextureId, egui::Vec2)>,
) -> Option<u64> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            let (on, chose) = menu_keys(ui.ctx(), tasks.len(), |_| true, false);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    for row in tasks.chunks(WINDOW_PICTURES_ROW).enumerate() {
                        let (row, tasks) = row;
                        ui.horizontal(|ui| {
                            for (place, task) in tasks.iter().enumerate() {
                                let index = row * WINDOW_PICTURES_ROW + place;
                                let (rect, response) = ui.allocate_exact_size(
                                    WINDOW_PICTURE + egui::vec2(0.0, 22.0),
                                    egui::Sense::click(),
                                );
                                let marked = task.focused && task.shown;
                                let fill = if response.hovered() || on == Some(index) {
                                    palette.text.gamma_multiply(0.12)
                                } else if marked {
                                    palette.accent.gamma_multiply(0.16)
                                } else {
                                    egui::Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(rect, 8.0, fill);
                                if marked {
                                    ui.painter().rect_stroke(
                                        rect,
                                        8.0,
                                        egui::Stroke::new(1.5, palette.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                let room = egui::Rect::from_min_size(
                                    rect.min + egui::vec2(6.0, 6.0),
                                    WINDOW_PICTURE - egui::vec2(12.0, 8.0),
                                );
                                let faded = if task.minimized {
                                    egui::Color32::WHITE.gamma_multiply(0.5)
                                } else {
                                    egui::Color32::WHITE
                                };
                                let whole = egui::Rect::from_min_max(
                                    egui::Pos2::ZERO,
                                    egui::pos2(1.0, 1.0),
                                );
                                match picture(task.id) {
                                    Some((texture, size)) if size.x > 0.0 && size.y > 0.0 => {
                                        // (As large as fits, its shape kept.)
                                        let scale =
                                            (room.width() / size.x).min(room.height() / size.y);
                                        let shown = egui::Rect::from_center_size(
                                            room.center(),
                                            size * scale,
                                        );
                                        ui.painter().image(texture, shown, whole, faded);
                                    }
                                    _ => {
                                        if let Some(icon) =
                                            task_picture(ui.ctx(), &task.icon, false)
                                        {
                                            ui.painter().image(
                                                icon.id(),
                                                egui::Rect::from_center_size(
                                                    room.center(),
                                                    egui::Vec2::splat(40.0),
                                                ),
                                                whole,
                                                faded,
                                            );
                                        }
                                    }
                                }
                                let words = if task.title.trim().is_empty() {
                                    task.class.trim()
                                } else {
                                    task.title.trim()
                                };
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    words.to_string(),
                                    egui::FontId::proportional(12.5),
                                    if task.minimized {
                                        palette.muted
                                    } else {
                                        palette.text
                                    },
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(
                                    rect.width() - 12.0,
                                );
                                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.center().x - galley.size().x / 2.0,
                                        rect.bottom() - 18.0,
                                    ),
                                    galley,
                                    palette.text,
                                );
                                if on == Some(index) {
                                    menu_mark(ui, rect, palette);
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() || (chose && on == Some(index)) {
                                    chosen = Some(task.id);
                                }
                            }
                        });
                    }
                });
        });
    chosen
}

/// What can be done with a button of the taskbar: the menu the other
/// button opens on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskAction {
    /// Start its program (another window of it, where it runs).
    Open,
    /// Pin its program to the panel's taskbar, or take it off.
    Pin,
    /// To the middle of this display, floating; chosen again for the
    /// window, back as it was.
    Centre,
    /// Kept above the other windows, or not: a floating window only, one
    /// on each workspace (the window manager lets the one before go).
    OnTop,
    /// The pins locked, or no longer.
    Lock,
    /// A line that names what follows it.
    Heading,
    /// One of its program's own actions (a desktop entry's).
    Action,
    /// A file it opened lately: opened again.
    Recent,
    /// What it plays: played or paused, the next, the one before.
    Media,
    /// What it plays muted, or heard again.
    Mute,
    /// Its window closed.
    Close,
    /// All its windows closed.
    CloseAll,
    /// A display's own pins forgotten: the panel's shown there again.
    SharePins,
}

impl TaskAction {
    /// What can be done with a window.
    pub const OF_WINDOW: [TaskAction; 2] = [TaskAction::Centre, TaskAction::OnTop];

    /// Whether it can be chosen for this window.
    pub fn live(self, task: &Task) -> bool {
        match self {
            TaskAction::OnTop => task.floating || task.on_top,
            TaskAction::Heading => false,
            _ => true,
        }
    }

    /// What its line says for this window.
    pub fn words(self, task: &Task) -> &'static str {
        match self {
            TaskAction::Centre => "Centre on this display, or put back",
            TaskAction::OnTop if self.live(task) => "Keep on top",
            TaskAction::OnTop => "Keep on top (floating windows only)",
            TaskAction::Open => "Open another window",
            TaskAction::Pin => "Pin to panel",
            TaskAction::Lock => "Lock pinned programs",
            TaskAction::Mute => "Mute",
            TaskAction::SharePins => "Same pins as the other displays",
            TaskAction::Close => "Close window",
            TaskAction::CloseAll => "Close all windows",
            TaskAction::Heading | TaskAction::Action | TaskAction::Recent | TaskAction::Media => "",
        }
    }

    /// The command that does it for this window, on this panel's display.
    pub fn command(self, view: &View, task: &Task) -> Option<String> {
        use gevrek_model::command::{DispatchCommand, WindowSelector};
        match self {
            TaskAction::Centre => centre_window(view, task.id),
            TaskAction::OnTop => serde_json::to_string(&DispatchCommand::SetWindowPinned {
                selector: WindowSelector::Handle(task.id as i64),
                enabled: !task.on_top,
            })
            .ok(),
            _ => None,
        }
    }
}

/// What a line of a button's menu does in the shell itself (else it sends
/// its command to the window manager).
#[derive(Debug, Clone, PartialEq)]
pub enum Doing {
    /// Start a program, or open a file, as a pin is.
    Start(crate::pins::Start),
    /// Ask the player.
    Media(MediaAsk),
    /// What it plays muted, or heard again (the sound server's numbers).
    Mute(Vec<u32>),
    /// These windows closed.
    Close(Vec<u64>),
}

/// What a button's menu offers besides the pins' and its window's lines,
/// as the shell found it for the button's program.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Jump {
    /// Its program's own actions: their names and what each starts.
    pub actions: Vec<(String, Vec<String>)>,
    /// The files it opened lately.
    pub recent: Vec<gevrek_system::recent::Recent>,
    /// What it plays, as its player says: one line of it, and whether it
    /// plays now.
    pub playing: Option<(String, bool)>,
    /// What the button showed when it was pressed (what it plays), and
    /// its windows.
    pub extra: Extra,
    pub windows: Vec<u64>,
    /// The panel's list on this display is the display's own (changed
    /// there): it can be its panel's again.
    pub own_list: bool,
}

/// Whether a player (by the name it goes by: `firefox`, `Spotify`) is the
/// program of this name or file.
pub fn plays_for(player: &str, name: &str, exe: &str) -> bool {
    let player = player.trim().to_lowercase();
    if player.is_empty() {
        return false;
    }
    let file = gevrek_system::recent::file_name(exe);
    let name = name.trim().to_lowercase();
    // (A player names itself with what stands after its program's name:
    // `firefox.instance_1_23`, `chromium.instance4`.)
    let first = player.split(['.', ' ']).next().unwrap_or_default();
    (!file.is_empty() && (player == file || first == file))
        || (!name.is_empty()
            && (player == name || first == name || name.split(' ').next() == Some(first)))
}

/// What a button's menu offers from its program, found as it opens: the
/// program of the window or pin it was pressed on (`target`), its own
/// actions, the files it opened lately, and what it plays (where the
/// player in use, `playing`: its name, one line of it, whether it plays,
/// is its); with what the button showed and its windows (`pressed`).
pub fn jump_of(
    view: &View,
    target: &TaskTarget,
    pressed: Option<&(Extra, Vec<u64>)>,
    apps: &[gevrek_system::apps::App],
    playing: Option<(String, String, bool)>,
) -> Jump {
    use gevrek_system::recent;
    let task = target
        .window
        .and_then(|window| tasks_of_ids(view, &[window]).into_iter().next());
    let id = target
        .pin
        .clone()
        .or_else(|| task.as_ref().map(|task| task.app.clone()))
        .filter(|id| !id.is_empty());
    let app = id
        .as_deref()
        .and_then(|id| apps.iter().find(|app| app.id.eq_ignore_ascii_case(id)));
    let exe = task
        .as_ref()
        .map(|task| task.facts.exe.clone())
        .filter(|exe| !exe.is_empty())
        .or_else(|| app.and_then(|app| app.command.first().cloned()))
        .unwrap_or_default();
    let name = app.map(|app| app.name.clone()).unwrap_or_default();
    let program = recent::Program {
        names: [
            name.clone(),
            app.map(|app| app.id.clone()).unwrap_or_default(),
        ]
        .into_iter()
        .filter(|said| !said.is_empty())
        .collect(),
        exe: exe.clone(),
    };
    Jump {
        actions: app
            .map(|app| {
                app.actions
                    .iter()
                    .map(|action| (action.name.clone(), action.command.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        recent: recent::of_program(&program, recent::MOST),
        playing: playing
            .filter(|(player, ..)| plays_for(player, &name, &exe))
            .map(|(_, line, plays)| (line, plays)),
        extra: pressed.map(|(extra, _)| extra.clone()).unwrap_or_default(),
        windows: pressed
            .map(|(_, windows)| windows.clone())
            .unwrap_or_default(),
        own_list: false,
    }
}

/// The lines of a button's menu that come from its program: its actions,
/// the files it opened lately (under a line that says so), and what it
/// plays; first in the menu.
pub(super) fn jump_lines(jump: &Jump) -> Vec<TaskLine> {
    use crate::pins::Start;
    let mut lines = Vec::new();
    let line =
        |action: TaskAction, words: String, sign: &'static str, doing: Option<Doing>| TaskLine {
            action,
            words,
            sign,
            live: action != TaskAction::Heading,
            marked: false,
            command: None,
            doing,
        };
    for (name, command) in &jump.actions {
        if command.is_empty() {
            continue;
        }
        lines.push(line(
            TaskAction::Action,
            name.clone(),
            icons::LIGHTNING,
            Some(Doing::Start(Start::Command {
                exec: command.clone(),
                cwd: None,
            })),
        ));
    }
    if !jump.recent.is_empty() {
        lines.push(line(TaskAction::Heading, "Recent".to_string(), "", None));
        for recent in &jump.recent {
            lines.push(line(
                TaskAction::Recent,
                recent.name.chars().take(48).collect(),
                icons::FILE,
                Some(Doing::Start(Start::Open(
                    recent.path.to_string_lossy().into_owned(),
                ))),
            ));
        }
    }
    if let Some((said, playing)) = &jump.playing {
        lines.push(line(
            TaskAction::Heading,
            said.chars().take(48).collect(),
            "",
            None,
        ));
        lines.push(line(
            TaskAction::Media,
            if *playing { "Pause" } else { "Play" }.to_string(),
            if *playing { icons::PAUSE } else { icons::PLAY },
            Some(Doing::Media(MediaAsk::PlayPause)),
        ));
        lines.push(line(
            TaskAction::Media,
            "Next".to_string(),
            icons::SKIP_FORWARD,
            Some(Doing::Media(MediaAsk::Next)),
        ));
        lines.push(line(
            TaskAction::Media,
            "Previous".to_string(),
            icons::SKIP_BACK,
            Some(Doing::Media(MediaAsk::Previous)),
        ));
    }
    lines
}

/// One line of the menu of a button of the taskbar.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskLine {
    pub action: TaskAction,
    pub words: String,
    pub sign: &'static str,
    /// It can be chosen (else it is read, not pressed).
    pub live: bool,
    /// It is on: a check before it.
    pub marked: bool,
    /// What it sends the window manager when it is chosen.
    pub command: Option<String>,
    /// What the shell does itself when it is chosen.
    pub doing: Option<Doing>,
}

/// The command that asks something of the pins.
pub fn pins_command(action: gevrek_model::command::PinsAction) -> Option<String> {
    serde_json::to_string(&gevrek_model::command::DispatchCommand::Pins { action }).ok()
}

/// The lines of the menu of a button of the taskbar, for what it stands
/// for (`target`) on this panel (its pins are `pins`, of the list
/// `list`, `locked` or not; none where it shows no pinned programs):
/// start another window of its program, pin it or take it off, lock the
/// pins, and what can be done with its window. None where it stands for
/// nothing there is any more.
pub fn task_lines(
    view: &View,
    target: &TaskTarget,
    pins: &[Pinned],
    list: &str,
    locked: bool,
    jump: &Jump,
) -> Option<Vec<TaskLine>> {
    use gevrek_model::command::PinsAction;
    let task = target
        .window
        .and_then(|window| tasks_of_ids(view, &[window]).into_iter().next());
    if target.window.is_some() && task.is_none() {
        return None;
    }
    let list_named = (!list.is_empty()).then(|| list.to_string());
    // Its pin: the one it was pressed on, or the one its window is of.
    let pinned = target
        .pin
        .as_deref()
        .and_then(|key| pins.iter().find(|pin| pin.key == key))
        .or_else(|| {
            task.as_ref()
                .and_then(|task| pins.iter().find(|pin| pin.has(task)))
        });
    // (Its program's own first.)
    let mut lines = jump_lines(jump);
    // Another window of its program: of its pin, or of the installed
    // program its window is.
    let opened = pinned
        .filter(|pin| !pin.missing)
        .map(|pin| pin.key.clone())
        .or_else(|| target.pin.clone().filter(|_| pinned.is_none()));
    if let Some(pin) = opened {
        lines.push(TaskLine {
            action: TaskAction::Open,
            words: if task.is_some() {
                "Open another window".to_string()
            } else {
                "Open".to_string()
            },
            sign: icons::APP_WINDOW,
            live: true,
            marked: false,
            command: pins_command(PinsAction::Open {
                pin,
                list: list_named.clone(),
            }),
            doing: None,
        });
    }
    if !list.is_empty() {
        match (pinned, &task) {
            (Some(pin), _) => lines.push(TaskLine {
                action: TaskAction::Pin,
                words: "Unpin from panel".to_string(),
                sign: icons::PUSH_PIN_SLASH,
                live: true,
                marked: false,
                command: pins_command(PinsAction::Unpin {
                    pin: pin.key.clone(),
                    list: list_named.clone(),
                }),
                doing: None,
            }),
            (None, Some(task)) => lines.push(TaskLine {
                action: TaskAction::Pin,
                words: TaskAction::Pin.words(task).to_string(),
                sign: icons::PUSH_PIN,
                live: true,
                marked: false,
                command: pins_command(PinsAction::PinWindow {
                    window: task.id,
                    list: list_named.clone(),
                    at: None,
                }),
                doing: None,
            }),
            (None, None) => {}
        }
        // (On a pin: the pins kept where they are, or free again.)
        if pinned.is_some() {
            lines.push(TaskLine {
                action: TaskAction::Lock,
                words: "Lock pinned programs".to_string(),
                sign: if locked {
                    icons::LOCK
                } else {
                    icons::LOCK_OPEN
                },
                live: true,
                marked: locked,
                command: pins_command(PinsAction::Lock {
                    locked: Some(!locked),
                    list: list_named.clone(),
                }),
                doing: None,
            });
        }
        // (A display's own pins: the panel's again.)
        if jump.own_list {
            lines.push(TaskLine {
                action: TaskAction::SharePins,
                words: "Same pins as the other displays".to_string(),
                sign: icons::ARROW_COUNTER_CLOCKWISE,
                live: true,
                marked: false,
                command: pins_command(PinsAction::Reset {
                    list: list_named.clone(),
                }),
                doing: None,
            });
        }
    }
    // What it plays, muted or heard again.
    if !jump.extra.sounds.is_empty() {
        lines.push(TaskLine {
            action: TaskAction::Mute,
            words: if jump.extra.muted { "Unmute" } else { "Mute" }.to_string(),
            sign: if jump.extra.muted {
                icons::SPEAKER_HIGH
            } else {
                icons::SPEAKER_X
            },
            live: true,
            marked: false,
            command: None,
            doing: Some(Doing::Mute(jump.extra.sounds.clone())),
        });
    }
    if let Some(task) = &task {
        for action in TaskAction::OF_WINDOW {
            let (sign, marked) = match action {
                TaskAction::OnTop => (ON_TOP_SIGN, task.on_top),
                _ => (icons::ARROWS_IN, false),
            };
            lines.push(TaskLine {
                action,
                words: action.words(task).to_string(),
                sign,
                live: action.live(task),
                marked,
                command: action.command(view, task),
                doing: None,
            });
        }
    }
    // Its window closed, or all of them where it stands for several.
    if jump.windows.len() > 1 {
        lines.push(TaskLine {
            action: TaskAction::CloseAll,
            words: format!("Close all {} windows", jump.windows.len()),
            sign: icons::X,
            live: true,
            marked: false,
            command: None,
            doing: Some(Doing::Close(jump.windows.clone())),
        });
    } else if let Some(task) = &task {
        lines.push(TaskLine {
            action: TaskAction::Close,
            words: TaskAction::Close.words(task).to_string(),
            sign: icons::X,
            live: true,
            marked: false,
            command: None,
            doing: Some(Doing::Close(vec![task.id])),
        });
    }
    (!lines.is_empty()).then_some(lines)
}

/// The sign before a quick link's line, by what its file is called.
pub(super) fn quick_link_sign(key: &str) -> &'static str {
    match key {
        "Task Manager" => icons::CPU,
        "Windows Explorer" => icons::FOLDER,
        "Control Panel" => icons::GEAR,
        "Search" => icons::MAGNIFYING_GLASS,
        "Run" => icons::PLAY,
        "Desktop" => icons::DESKTOP,
        "Disk Management" => icons::HARD_DRIVES,
        "NetworkStatus" => icons::WIFI_HIGH,
        "PowerAndSleep" => icons::BATTERY_FULL,
        "SystemAbout" => icons::INFO,
        _ if ["PowerShell", "Command Prompt", "Terminal"]
            .iter()
            .any(|shell| key.contains(shell)) =>
        {
            icons::TERMINAL_WINDOW
        }
        _ => icons::APP_WINDOW,
    }
}

/// The lines of the menu of the launcher's button (the other button on
/// it) on Windows: what Windows offers for the other button on its Start
/// button (`groups`, as `gevrek_system::start_menu::quick_links` reads
/// them), each opened as the shell opens its shortcut, and gevrek's power
/// menu where Windows has its "Shut down or sign out": before the last
/// group. Where Windows has no such list, the few everyone looks for.
pub fn quick_link_lines(groups: &[Vec<gevrek_system::start_menu::QuickLink>]) -> Vec<TaskLine> {
    use crate::pins::Start;
    use gevrek_model::command::{DispatchCommand, ShellAction};
    let line = |words: &str, sign: &'static str, doing: Doing| TaskLine {
        action: TaskAction::Action,
        words: words.chars().take(48).collect(),
        sign,
        live: true,
        marked: false,
        command: None,
        doing: Some(doing),
    };
    let power = TaskLine {
        action: TaskAction::Action,
        words: "Shut down or sign out".to_string(),
        sign: icons::POWER,
        live: true,
        marked: false,
        command: serde_json::to_string(&DispatchCommand::Shell {
            action: ShellAction::PowerMenu,
        })
        .ok(),
        doing: None,
    };
    if groups.iter().all(|group| group.is_empty()) {
        let open = |what: &str| Doing::Start(Start::Open(what.to_string()));
        return vec![
            line("Task Manager", icons::CPU, open("taskmgr.exe")),
            line("Settings", icons::GEAR, open("ms-settings:")),
            line("File Explorer", icons::FOLDER, open("explorer.exe")),
            power,
        ];
    }
    let mut lines = Vec::new();
    let mut power = Some(power);
    for (index, group) in groups.iter().enumerate() {
        if index + 1 == groups.len() && groups.len() > 1 {
            lines.extend(power.take());
        }
        lines.extend(group.iter().map(|link| {
            let sign = quick_link_sign(&link.key);
            // Three of them Windows carries out in its taskbar, which is
            // put away while gevrek's panel stands (their shortcuts do
            // nothing then): gevrek does what they are for.
            let own = |command: DispatchCommand| TaskLine {
                command: serde_json::to_string(&command).ok(),
                doing: None,
                ..line(&link.name, sign, Doing::Close(Vec::new()))
            };
            match link.key.as_str() {
                "Search" => own(DispatchCommand::Shell {
                    action: ShellAction::Launcher,
                }),
                "Desktop" => own(DispatchCommand::ShowDesktop { on: None }),
                // (The system's dialog itself, asked for without the taskbar.)
                "Run" => line(
                    &link.name,
                    sign,
                    Doing::Start(Start::Command {
                        exec: vec!["rundll32.exe".to_string(), "shell32.dll,#61".to_string()],
                        cwd: None,
                    }),
                ),
                _ => line(
                    &link.name,
                    sign,
                    Doing::Start(Start::Open(link.file.to_string_lossy().into_owned())),
                ),
            }
        }));
    }
    lines.extend(power);
    lines
}

/// How large the menu of a button of the taskbar is, in points.
pub fn task_actions_size(lines: usize) -> egui::Vec2 {
    egui::vec2(320.0, 12.0 + (TRAY_LINE + 2.0) * lines.max(1) as f32)
}

/// The menu of a button of the taskbar (the other button on it): its
/// lines, the one that is on marked. A line that cannot be chosen is
/// read, not pressed. The line that was chosen, if one was.
pub fn task_actions(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    lines: &[TaskLine],
) -> Option<usize> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let (on, chose) = menu_keys(ui.ctx(), lines.len(), |index| lines[index].live, false);
            let font = egui::FontId::proportional(13.0);
            for (index, each) in lines.iter().enumerate() {
                let live = each.live;
                let (line, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), TRAY_LINE),
                    if live {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                if live && response.hovered() {
                    ui.painter()
                        .rect_filled(line, 6, palette.text.gamma_multiply(0.10));
                }
                if on == Some(index) {
                    menu_mark(ui, line, palette);
                }
                let ink = if live { palette.text } else { palette.muted };
                // (A check where it is on, as a menu's switch has.)
                if each.marked {
                    ui.painter().text(
                        egui::pos2(line.left() + 17.0, line.center().y),
                        egui::Align2::CENTER_CENTER,
                        icons::CHECK,
                        font.clone(),
                        palette.accent,
                    );
                }
                ui.painter().text(
                    egui::pos2(line.left() + 39.0, line.center().y),
                    egui::Align2::CENTER_CENTER,
                    each.sign,
                    font.clone(),
                    ink,
                );
                ui.painter().text(
                    egui::pos2(line.left() + 56.0, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    &each.words,
                    font.clone(),
                    ink,
                );
                if live && (response.clicked() || (chose && on == Some(index))) {
                    chosen = Some(index);
                }
            }
        });
    chosen
}
